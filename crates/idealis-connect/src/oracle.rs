//! Generation and shrinking for a `roracle` group.
//!
//! The group must have a reference and targets but no registered cases.
use crate::{
    Case, Effect, Error, Phase, Plan, Session, ShrinkStatus, TestResult, TestStatus, Verdict,
};
use roracle::{
    Counterexample, FailureSignature, Observation, OracleGroup, Origin, Reproduction, Retention,
    ShrinkState, Shrinking, Status, StreamConfig, Versioned,
};

/// Why shrink candidates were not taken.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rejections {
    pub matched: u64,
    /// The implementation failed in another way.
    pub different: u64,
    /// The reference had no usable value, so the candidate says nothing.
    pub reference_failed: u64,
}

impl Rejections {
    fn count<O>(&mut self, outcome: &Reproduction<O>) {
        match outcome {
            Reproduction::Same { .. } => (),
            Reproduction::Matched => self.matched += 1,
            Reproduction::Different { .. } => self.different += 1,
            Reproduction::ReferenceFailed { .. } => self.reference_failed += 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PropertyRun<I, O> {
    pub result: TestResult,
    pub rejections: Rejections,
    /// Present whenever a failure was found and still reproduces, even if shrinking stopped early.
    pub counterexample: Option<Counterexample<I, O>>,
}

/// An ID that names the seed and the position, stable across runs of the same generator version.
pub fn case_id(case: &Case) -> String {
    format!("seed-{}/case-{}", case.seed, case.index)
}

fn origin(case: &Case) -> Origin {
    Origin {
        seed: Some(case.seed.to_string()),
        generator: Some(Versioned::new(&case.generator_id, &case.generator_version)),
        index: Some(case.index.into()),
    }
}

fn failed(error: roracle::Error) -> Error {
    Error::protocol(error.0)
}

/// Session texts must have 1-256 bytes.
fn clip(text: &str) -> String {
    let mut end = text.len().min(256);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 {
        "no reason".into()
    } else {
        text[..end].into()
    }
}

struct Found<I> {
    signature: FailureSignature,
    original: roracle::Case<I>,
    origin: Origin,
}

fn first_check<I: Clone, O: Clone + PartialEq>(
    group: &mut OracleGroup<'_, I, O>,
    case: &Case,
    input: I,
) -> Result<(Verdict, Option<Found<I>>), Error> {
    let original = roracle::Case {
        id: case_id(case),
        input,
    };
    let config = StreamConfig {
        retain: Retention::All,
        stop_after_failed_cases: None,
    };
    let report = group
        .check_stream([original.clone()], config)
        .map_err(failed)?;
    let Some(failure) = report
        .failures()
        .find(|failure| failure.status != Status::Unknown)
        .or_else(|| report.failures().next())
    else {
        return Ok((Verdict::Matched {}, None));
    };
    let unusable = |observation: &Observation<O>| match observation {
        Observation::Unknown { reason } => Some(Verdict::Unknown {
            reason: clip(reason),
        }),
        Observation::Invalid { .. } => Some(Verdict::Invalid {}),
        Observation::Error { message } => Some(Verdict::Error {
            message: clip(message),
        }),
        _ => None,
    };
    if let Some(verdict) = unusable(failure.expected) {
        return Ok((verdict, None));
    }
    if failure.status == Status::Unknown {
        return Ok((unusable(failure.actual).expect("unknown actual"), None));
    }
    let signature = FailureSignature::of(&failure).map_err(failed)?;
    let verdict = Verdict::Mismatch {
        signature: session_signature(&signature),
    };
    let found = Found {
        signature,
        original,
        origin: origin(case),
    };
    Ok((verdict, Some(found)))
}

fn session_signature(signature: &FailureSignature) -> String {
    clip(&format!(
        "{:?} in {}",
        signature.status, signature.implementation
    ))
}

/// Generate cases, check them against the group, and shrink the first failure.
/// A smaller case is taken only if the same implementation fails in the same way.
pub fn check_property<I: Clone, O: Clone + PartialEq>(
    group: &mut OracleGroup<'_, I, O>,
    plan: Plan,
    decode: impl Fn(&Case) -> I,
) -> Result<PropertyRun<I, O>, Error> {
    let mut session = Session::property(plan)?;
    let mut found: Option<Found<I>> = None;
    let mut rejections = Rejections::default();
    loop {
        let (id, phase, case) = match session.effect() {
            Effect::Evaluate { id, phase, case } => (id, phase, case),
            Effect::Done { result } => {
                let counterexample = match found {
                    Some(found) => capture(group, found, &result, &decode)?,
                    None => None,
                };
                return Ok(PropertyRun {
                    result,
                    rejections,
                    counterexample,
                });
            }
        };
        let input = decode(&case);
        let verdict = match &found {
            None => {
                let (verdict, first) = first_check(group, &case, input)?;
                found = first;
                verdict
            }
            Some(found) => {
                let outcome = group.reproduce(&input, &found.signature).map_err(failed)?;
                if phase == Phase::Shrink {
                    rejections.count(&outcome);
                }
                match outcome {
                    Reproduction::Same { .. } => Verdict::Mismatch {
                        signature: session_signature(&found.signature),
                    },
                    Reproduction::Matched => Verdict::Matched {},
                    Reproduction::Different {
                        status: Status::Unknown,
                        ..
                    }
                    | Reproduction::ReferenceFailed {
                        status: Status::Unknown,
                    } => Verdict::Unknown {
                        reason: "unknown candidate".into(),
                    },
                    Reproduction::Different { .. } => Verdict::Mismatch {
                        signature: "another failure".into(),
                    },
                    Reproduction::ReferenceFailed { .. } => Verdict::Invalid {},
                }
            }
        };
        session.resume(id, verdict)?;
    }
}

fn capture<I: Clone, O: Clone + PartialEq>(
    group: &mut OracleGroup<'_, I, O>,
    found: Found<I>,
    result: &TestResult,
    decode: &impl Fn(&Case) -> I,
) -> Result<Option<Counterexample<I, O>>, Error> {
    let minimal = result
        .shrink
        .as_ref()
        .is_some_and(|shrink| shrink.status == ShrinkStatus::Minimal);
    let shrinking = Shrinking {
        state: if minimal {
            ShrinkState::Minimal
        } else {
            ShrinkState::Bounded
        },
        reason: result.reason.clone(),
        checks: result
            .shrink
            .as_ref()
            .map_or(0, |shrink| shrink.checks.into()),
    };
    let captured = group.capture(
        found.signature,
        found.original,
        result.counterexample.as_ref().map(decode),
        Some(found.origin),
        shrinking,
    );
    match captured {
        Ok(counterexample) => Ok(Some(counterexample)),
        // The session already reports that a flaky failure was not reproduced.
        Err(_) if result.status != TestStatus::Failed => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

#[derive(Clone, Debug)]
pub struct InputShrink<I, O> {
    pub counterexample: Counterexample<I, O>,
    pub rejections: Rejections,
}

/// Shrink an input of any type with the host's own candidates, without a generator.
/// `candidates` lists smaller inputs, best first. The first one that fails in the same way is taken,
/// and its candidates are tried next, until none is left or `max_checks` runs out.
pub fn shrink_input<I: Clone, O: Clone + PartialEq, C: IntoIterator<Item = I>>(
    group: &mut OracleGroup<'_, I, O>,
    signature: FailureSignature,
    original: roracle::Case<I>,
    origin: Option<Origin>,
    mut candidates: impl FnMut(&I) -> C,
    max_checks: u64,
) -> Result<InputShrink<I, O>, Error> {
    let mut rejections = Rejections::default();
    let mut current = original.input.clone();
    let mut shrinking = Shrinking {
        state: ShrinkState::Minimal,
        reason: None,
        checks: 0,
    };
    'smaller: loop {
        for candidate in candidates(&current) {
            if shrinking.checks == max_checks {
                shrinking.state = ShrinkState::Bounded;
                shrinking.reason = Some("checks".into());
                break 'smaller;
            }
            shrinking.checks += 1;
            let outcome = group.reproduce(&candidate, &signature).map_err(failed)?;
            rejections.count(&outcome);
            match outcome {
                Reproduction::Same { .. } => {
                    current = candidate;
                    continue 'smaller;
                }
                Reproduction::Different {
                    status: Status::Unknown,
                    ..
                }
                | Reproduction::ReferenceFailed {
                    status: Status::Unknown,
                } => {
                    shrinking.state = ShrinkState::Bounded;
                    shrinking.reason = Some("unknown candidate".into());
                }
                _ => (),
            }
        }
        break;
    }
    let counterexample = group
        .capture(signature, original, Some(current), origin, shrinking)
        .map_err(failed)?;
    Ok(InputShrink {
        counterexample,
        rejections,
    })
}
