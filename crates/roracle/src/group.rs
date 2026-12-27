use crate::comparator::judge;
use crate::report::{aggregate_cases, identities};
use crate::{
    Case, CaseReport, CheckReport, Comparator, ComparatorSpec, Comparison, Error, Failure,
    Measured, Observation, Status, Workload,
};
use std::collections::BTreeMap;

type Plain<'a, I, O> = Box<dyn FnMut(&I) -> Observation<O> + 'a>;
type SelfTimed<'a, I, O> = Box<dyn FnMut(&I, u32) -> Measured<O> + 'a>;

pub(crate) enum Callback<'a, I, O> {
    Plain(Plain<'a, I, O>),
    Measured(SelfTimed<'a, I, O>),
}

impl<I, O> Callback<'_, I, O> {
    pub fn observe(&mut self, input: &I) -> Observation<O> {
        match self {
            Self::Plain(run) => run(input),
            Self::Measured(run) => run(input, 1).observation,
        }
    }
}

pub(crate) struct Implementation<'a, I, O> {
    pub id: String,
    pub run: Callback<'a, I, O>,
}

pub struct OracleGroup<'a, I, O> {
    pub(crate) id: String,
    pub(crate) cases: Vec<Case<I>>,
    references: Vec<Implementation<'a, I, O>>,
    pub(crate) targets: Vec<Implementation<'a, I, O>>,
    pub(crate) comparator: Option<Comparator<'a, O>>,
    pub(crate) workloads: BTreeMap<String, Workload>,
}

impl<'a, I: Clone, O: Clone + PartialEq> OracleGroup<'a, I, O> {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            cases: vec![],
            references: vec![],
            targets: vec![],
            comparator: None,
            workloads: BTreeMap::new(),
        }
    }

    pub fn case(&mut self, id: impl Into<String>, input: I) -> &mut Self {
        self.cases.push(Case {
            id: id.into(),
            input,
        });
        self
    }

    /// A case with a declared size, for throughput and scaling.
    pub fn sized_case(&mut self, id: impl Into<String>, input: I, workload: Workload) -> &mut Self {
        let id = id.into();
        self.workloads.insert(id.clone(), workload);
        self.case(id, input)
    }

    pub fn reference(
        &mut self,
        id: impl Into<String>,
        run: impl FnMut(&I) -> Observation<O> + 'a,
    ) -> &mut Self {
        self.references.push(Implementation {
            id: id.into(),
            run: Callback::Plain(Box::new(run)),
        });
        self
    }

    pub fn test_function(
        &mut self,
        id: impl Into<String>,
        run: impl FnMut(&I) -> Observation<O> + 'a,
    ) -> &mut Self {
        self.targets.push(Implementation {
            id: id.into(),
            run: Callback::Plain(Box::new(run)),
        });
        self
    }

    /// Register a target that repeats its kernel and reports the time by itself.
    /// The second argument is the requested number of iterations. Checks request one.
    pub fn measured_function(
        &mut self,
        id: impl Into<String>,
        run: impl FnMut(&I, u32) -> Measured<O> + 'a,
    ) -> &mut Self {
        self.targets.push(Implementation {
            id: id.into(),
            run: Callback::Measured(Box::new(run)),
        });
        self
    }

    /// Replace `PartialEq` with an explicit rule in check, bench and replay.
    pub fn compare_with(&mut self, comparator: Comparator<'a, O>) -> &mut Self {
        self.comparator = Some(comparator);
        self
    }

    /// The registered comparator's reason for a mismatch, recomputed from the recorded observations.
    /// `None` without a comparator, or when the failure is not a mismatch.
    pub fn explain(&self, failure: &Failure<'_, I, O>) -> Option<String> {
        let comparator = self.comparator.as_ref()?;
        let Observation::Value { value: actual } = failure.actual else {
            return None;
        };
        let reason = |expected| (comparator.rule)(expected, actual).err();
        match failure.expected {
            Observation::Value { value } => reason(value),
            Observation::Allowed { values } if failure.status == Status::Mismatch => Some(
                values
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| Some(format!("value {index}: {}", reason(value)?)))
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            _ => None,
        }
    }

    pub(crate) fn run_reference(&mut self, input: &I) -> Observation<O> {
        self.references[0].run.observe(input)
    }

    pub(crate) fn reference_id(&self) -> &str {
        &self.references[0].id
    }

    pub(crate) fn target_ids(&self) -> Vec<String> {
        self.targets
            .iter()
            .map(|target| target.id.clone())
            .collect()
    }

    pub(crate) fn comparator_spec(&self) -> Option<&ComparatorSpec> {
        self.comparator.as_ref().map(Comparator::spec)
    }

    pub(crate) fn validate(&self, require_cases: bool) -> Result<(), Error> {
        identities(std::iter::once(self.id.as_str()))?;
        if let Some(spec) = self.comparator_spec() {
            identities(std::iter::once(spec.id.as_str()))?;
        }
        if self.references.len() != 1
            || self.targets.is_empty()
            || (require_cases && self.cases.is_empty())
        {
            return Err(Error(
                "register exactly one reference, at least one case and one target".into(),
            ));
        }
        identities(
            self.references
                .iter()
                .chain(&self.targets)
                .map(|implementation| implementation.id.as_str()),
        )?;
        identities(self.cases.iter().map(|case| case.id.as_str()))
    }

    pub fn check(&mut self) -> Result<CheckReport<I, O>, Error> {
        self.validate(true)?;
        let cases = (0..self.cases.len())
            .map(|index| self.observe(self.cases[index].clone()))
            .collect();
        Ok(self.report(cases))
    }

    pub(crate) fn observe(&mut self, case: Case<I>) -> CaseReport<I, O> {
        let reference = self.run_reference(&case.input);
        self.compare_targets(case, reference)
    }

    fn compare_targets(&mut self, case: Case<I>, reference: Observation<O>) -> CaseReport<I, O> {
        let comparisons = self
            .targets
            .iter_mut()
            .map(|target| {
                let actual = target.run.observe(&case.input);
                Comparison {
                    id: target.id.clone(),
                    status: judge(self.comparator.as_ref(), &reference, &actual),
                    actual,
                }
            })
            .collect();
        CaseReport {
            case,
            reference,
            comparisons,
        }
    }

    fn report(&self, cases: Vec<CaseReport<I, O>>) -> CheckReport<I, O> {
        CheckReport::new(
            self.id.clone(),
            self.reference_id().into(),
            self.target_ids(),
            self.comparator_spec().cloned(),
            cases,
        )
    }

    /// Re-run targets against recorded observations. The reference callback is not called.
    pub fn replay(&mut self, saved: &CheckReport<I, O>) -> Result<CheckReport<I, O>, Error>
    where
        I: PartialEq,
    {
        self.validate_replay(saved)?;
        let cases = saved
            .cases
            .iter()
            .map(|case| self.compare_targets(case.case.clone(), case.reference.clone()))
            .collect();
        Ok(self.report(cases))
    }

    pub(crate) fn require_comparator(&self, saved: Option<&ComparatorSpec>) -> Result<(), Error> {
        if saved != self.comparator_spec() {
            let name = |spec: Option<&ComparatorSpec>| match spec {
                Some(spec) => format!("{} v{} {}", spec.id, spec.version, spec.config),
                None => "exact equality".into(),
            };
            return Err(Error(format!(
                "saved report was compared with {}, but the group uses {}",
                name(saved),
                name(self.comparator_spec())
            )));
        }
        Ok(())
    }

    fn validate_replay(&self, saved: &CheckReport<I, O>) -> Result<(), Error>
    where
        I: PartialEq,
    {
        self.validate(false)?;
        let version = if saved.comparator.is_some() { 2 } else { 1 };
        if saved.version != version
            || saved.group != self.id
            || saved.reference != self.reference_id()
            || !saved
                .implementations
                .iter()
                .eq(self.targets.iter().map(|target| &target.id))
            || saved.cases.is_empty()
        {
            return Err(Error(
                "saved report does not match group identities or version".into(),
            ));
        }
        self.require_comparator(saved.comparator.as_ref())?;
        identities(saved.cases.iter().map(|case| case.case.id.as_str()))?;
        if !self.cases.is_empty()
            && !self
                .cases
                .iter()
                .eq(saved.cases.iter().map(|case| &case.case))
        {
            return Err(Error("registered cases differ from recorded inputs".into()));
        }
        for case in &saved.cases {
            if case.comparisons.len() != self.targets.len()
                || case
                    .comparisons
                    .iter()
                    .zip(&self.targets)
                    .any(|(comparison, target)| {
                        comparison.id != target.id
                            || comparison.status
                                != judge(
                                    self.comparator.as_ref(),
                                    &case.reference,
                                    &comparison.actual,
                                )
                    })
            {
                return Err(Error(
                    "saved comparison status or identity is inconsistent".into(),
                ));
            }
        }
        if aggregate_cases(&saved.cases) != saved.status {
            return Err(Error("saved aggregate status is inconsistent".into()));
        }
        Ok(())
    }
}
