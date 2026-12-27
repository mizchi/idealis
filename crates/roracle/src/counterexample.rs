use crate::comparator::judge;
use crate::{
    Case, CaseReport, CheckReport, ComparatorSpec, Comparison, Error, Failure, Observation,
    OracleGroup, Status, Versioned,
};
use serde::{Deserialize, Serialize};

/// What must stay the same while an input is made smaller.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FailureSignature {
    pub implementation: String,
    pub status: Status,
    /// The error message or the reason. `None` accepts any, and is always `None` for a mismatch.
    pub message: Option<String>,
}

fn message<O>(actual: &Observation<O>) -> Option<&str> {
    match actual {
        Observation::Error { message } => Some(message),
        Observation::Unknown { reason } | Observation::Invalid { reason } => Some(reason),
        Observation::Value { .. } | Observation::Allowed { .. } => None,
    }
}

impl FailureSignature {
    /// Rejects a failure of the reference, which says nothing about the implementation.
    pub fn of<I, O>(failure: &Failure<'_, I, O>) -> Result<Self, Error> {
        if message(failure.expected).is_some() {
            return Err(Error("the reference itself failed".into()));
        }
        Ok(Self {
            implementation: failure.implementation.into(),
            status: failure.status,
            message: message(failure.actual).map(Into::into),
        })
    }

    /// Accept any message with the same status, when messages contain input-dependent details.
    pub fn any_message(self) -> Self {
        Self {
            message: None,
            ..self
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reproduction<O> {
    Same {
        expected: Observation<O>,
        actual: Observation<O>,
    },
    Matched,
    /// The implementation failed in another way.
    Different {
        status: Status,
        actual: Observation<O>,
    },
    /// The reference gave no usable value for this input. The implementation was not run.
    ReferenceFailed {
        status: Status,
    },
}

/// Where the original input came from.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub seed: Option<String>,
    pub generator: Option<Versioned>,
    pub index: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShrinkState {
    /// Every candidate of the shrinker was tried and none was smaller.
    Minimal,
    /// The shrinker stopped early, so a smaller input may exist.
    Bounded,
    NotMinimized,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shrinking {
    pub state: ShrinkState,
    pub reason: Option<String>,
    pub checks: u64,
}

/// A failure saved as a regression fixture. `case` holds the input to replay.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Counterexample<I, O> {
    pub version: u32,
    pub group: String,
    pub reference: String,
    pub comparator: Option<ComparatorSpec>,
    pub signature: FailureSignature,
    pub original: Case<I>,
    pub case: Case<I>,
    /// What the reference returned for `case`.
    pub expected: Observation<O>,
    /// What the failing implementation returned for `case`. Never an expected value.
    pub actual: Observation<O>,
    pub origin: Option<Origin>,
    pub shrinking: Shrinking,
}

impl<I: Clone, O: Clone + PartialEq> OracleGroup<'_, I, O> {
    fn target_index(&self, id: &str) -> Result<usize, Error> {
        self.targets
            .iter()
            .position(|target| target.id == id)
            .ok_or_else(|| Error(format!("no registered implementation {id:?}")))
    }

    /// Run the reference and one implementation on a candidate input.
    pub fn reproduce(
        &mut self,
        input: &I,
        signature: &FailureSignature,
    ) -> Result<Reproduction<O>, Error> {
        self.validate(false)?;
        let target = self.target_index(&signature.implementation)?;
        let expected = self.run_reference(input);
        // Judge the reference by itself first: a failing reference must not count as a reproduction.
        if message(&expected).is_some()
            || matches!(&expected, Observation::Allowed { values } if values.is_empty())
        {
            let status = judge(self.comparator.as_ref(), &expected, &expected);
            return Ok(Reproduction::ReferenceFailed { status });
        }
        let actual = self.targets[target].run.observe(input);
        let status = judge(self.comparator.as_ref(), &expected, &actual);
        Ok(if status == Status::Matched {
            Reproduction::Matched
        } else if status == signature.status
            && (signature.message.is_none() || signature.message.as_deref() == message(&actual))
        {
            Reproduction::Same { expected, actual }
        } else {
            Reproduction::Different { status, actual }
        })
    }

    /// Check the smaller input again and build a fixture from it.
    /// Falls back to the original input when the smaller one no longer reproduces the failure.
    pub fn capture(
        &mut self,
        signature: FailureSignature,
        original: Case<I>,
        minimized: Option<I>,
        origin: Option<Origin>,
        mut shrinking: Shrinking,
    ) -> Result<Counterexample<I, O>, Error> {
        let mut found = None;
        if let Some(input) = minimized {
            match self.reproduce(&input, &signature)? {
                Reproduction::Same { expected, actual } => {
                    found = Some((input, expected, actual));
                }
                _ => {
                    shrinking.state = ShrinkState::NotMinimized;
                    shrinking.reason =
                        Some("the smaller input did not reproduce the failure".into());
                }
            }
        }
        let (input, expected, actual) = match found {
            Some(found) => found,
            None => match self.reproduce(&original.input, &signature)? {
                Reproduction::Same { expected, actual } => {
                    (original.input.clone(), expected, actual)
                }
                _ => {
                    return Err(Error(
                        "the original input did not reproduce the failure".into(),
                    ));
                }
            },
        };
        Ok(Counterexample {
            version: 1,
            group: self.id.clone(),
            reference: self.reference_id().into(),
            comparator: self.comparator_spec().cloned(),
            signature,
            case: Case {
                id: original.id.clone(),
                input,
            },
            original,
            expected,
            actual,
            origin,
            shrinking,
        })
    }

    /// Run only the recorded implementation against the recorded reference value.
    /// The result matches once the implementation is fixed.
    pub fn replay_counterexample(
        &mut self,
        saved: &Counterexample<I, O>,
    ) -> Result<CheckReport<I, O>, Error> {
        self.validate(false)?;
        if saved.version != 1 || saved.group != self.id || saved.reference != self.reference_id() {
            return Err(Error(
                "saved counterexample does not match group identities or version".into(),
            ));
        }
        self.require_comparator(saved.comparator.as_ref())?;
        let target = self.target_index(&saved.signature.implementation)?;
        let recorded = judge(self.comparator.as_ref(), &saved.expected, &saved.actual);
        if recorded != saved.signature.status || recorded == Status::Matched {
            return Err(Error("saved counterexample is inconsistent".into()));
        }
        let actual = self.targets[target].run.observe(&saved.case.input);
        Ok(CheckReport::new(
            self.id.clone(),
            saved.reference.clone(),
            vec![saved.signature.implementation.clone()],
            saved.comparator.clone(),
            vec![CaseReport {
                case: saved.case.clone(),
                reference: saved.expected.clone(),
                comparisons: vec![Comparison {
                    id: saved.signature.implementation.clone(),
                    status: judge(self.comparator.as_ref(), &saved.expected, &actual),
                    actual,
                }],
            }],
        ))
    }
}
