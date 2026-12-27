use crate::diagnose::{assert_matched, case_failures};
use crate::report::{identity_error, valid_identity};
use crate::{Case, CaseReport, CheckReport, ComparatorSpec, Error, Failure, OracleGroup, Status};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Debug;

/// Which finished cases keep their input and observations. It never stops the run.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Retention {
    All,
    /// The first failed cases, up to this number.
    Failures(usize),
    Summary,
}

impl Retention {
    pub const FIRST_FAILURE: Self = Self::Failures(1);
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StreamConfig {
    pub retain: Retention,
    /// Stop pulling cases once this many have failed. `None` runs every case.
    pub stop_after_failed_cases: Option<u64>,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            retain: Retention::FIRST_FAILURE,
            stop_after_failed_cases: None,
        }
    }
}

/// Number of comparisons, one for each case and target.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatusCounts {
    pub matched: u64,
    pub mismatch: u64,
    pub invalid: u64,
    pub unknown: u64,
    pub error: u64,
}

impl StatusCounts {
    fn add(&mut self, status: Status) {
        *match status {
            Status::Matched => &mut self.matched,
            Status::Mismatch => &mut self.mismatch,
            Status::Invalid => &mut self.invalid,
            Status::Unknown => &mut self.unknown,
            Status::Error => &mut self.error,
        } += 1;
    }
}

/// The result of a streamed check. It is not a replay record; see `into_check_report`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StreamReport<I, O> {
    pub group: String,
    pub reference: String,
    pub implementations: Vec<String>,
    pub comparator: Option<ComparatorSpec>,
    pub config: StreamConfig,
    /// Aggregated over every executed case, retained or not.
    pub status: Status,
    pub executed: u64,
    pub failed_cases: u64,
    pub counts: StatusCounts,
    /// True when `stop_after_failed_cases` left at least one case unexecuted.
    pub stopped: bool,
    pub retained: Vec<CaseReport<I, O>>,
}

impl<I, O> StreamReport<I, O> {
    /// Failures among the retained cases.
    pub fn failures(&self) -> impl Iterator<Item = Failure<'_, I, O>> {
        case_failures("check", &self.retained)
    }

    /// Fails unless every case was executed and retained.
    pub fn into_check_report(self) -> Result<CheckReport<I, O>, Error> {
        if self.stopped || self.executed != self.retained.len() as u64 {
            return Err(Error(
                "a partial stream report is not a replay record".into(),
            ));
        }
        Ok(CheckReport::new(
            self.group,
            self.reference,
            self.implementations,
            self.comparator,
            self.retained,
        ))
    }
}

impl<I: Debug, O: Debug> StreamReport<I, O> {
    #[track_caller]
    pub fn assert_matched(&self) {
        assert_matched(&self.group, self.status, self.failures());
    }
}

impl<I: Clone, O: Clone + PartialEq> OracleGroup<'_, I, O> {
    /// Check cases as they are pulled and drop the observations that `config` does not retain.
    /// Case IDs stay in memory to reject duplicates. The group must have no registered cases.
    pub fn check_stream(
        &mut self,
        cases: impl IntoIterator<Item = Case<I>>,
        config: StreamConfig,
    ) -> Result<StreamReport<I, O>, Error> {
        self.validate(false)?;
        if !self.cases.is_empty() {
            return Err(Error("check_stream takes its cases as an argument".into()));
        }
        if config.stop_after_failed_cases == Some(0) {
            return Err(Error("stop_after_failed_cases must be positive".into()));
        }
        let mut seen = BTreeSet::new();
        let mut report = StreamReport {
            group: self.id.clone(),
            reference: self.reference_id().into(),
            implementations: self.target_ids(),
            comparator: self.comparator_spec().cloned(),
            config,
            status: Status::Matched,
            executed: 0,
            failed_cases: 0,
            counts: StatusCounts::default(),
            stopped: false,
            retained: vec![],
        };
        let mut cases = cases.into_iter();
        while let Some(case) = cases.next() {
            if !valid_identity(&case.id) || !seen.insert(case.id.clone()) {
                return Err(identity_error());
            }
            let observed = self.observe(case);
            let statuses = || observed.comparisons.iter().map(|one| one.status);
            statuses().for_each(|status| report.counts.add(status));
            report.executed += 1;
            report.status = Status::aggregate(statuses().chain([report.status]));
            let failed = statuses().any(|status| status != Status::Matched);
            report.failed_cases += u64::from(failed);
            let retain = match config.retain {
                Retention::All => true,
                Retention::Failures(limit) => failed && report.retained.len() < limit,
                Retention::Summary => false,
            };
            if retain {
                report.retained.push(observed);
            }
            if failed && config.stop_after_failed_cases == Some(report.failed_cases) {
                report.stopped = cases.next().is_some();
                break;
            }
        }
        if report.executed == 0 {
            return Err(Error("register at least one case".into()));
        }
        Ok(report)
    }
}
