use crate::ir::{
    SafetyActionCoverage, SafetyCoverage, SafetyCoverageReport, SafetyProgram, SafetyResult,
};

pub(super) trait Recording: Sync {
    type Output;
    const ENABLED: bool;
    fn new(program: &SafetyProgram) -> Self;
    fn record(&mut self, initial: bool, action: usize, work: u64, generated: u64, distinct: usize);
    fn finish(self, result: SafetyResult) -> Self::Output;
}

pub(super) struct NoCoverage;
impl Recording for NoCoverage {
    type Output = SafetyResult;
    const ENABLED: bool = false;
    fn new(_: &SafetyProgram) -> Self {
        Self
    }
    fn record(&mut self, _: bool, _: usize, _: u64, _: u64, _: usize) {}
    fn finish(self, result: SafetyResult) -> Self::Output {
        result
    }
}

pub(super) struct WithCoverage(SafetyCoverage);
impl Recording for WithCoverage {
    type Output = SafetyCoverageReport;
    const ENABLED: bool = true;
    fn new(program: &SafetyProgram) -> Self {
        Self(SafetyCoverage {
            initial: program
                .initial
                .iter()
                .map(|branch| SafetyActionCoverage {
                    name: branch.name.clone(),
                    ..SafetyActionCoverage::default()
                })
                .collect(),
            next: program
                .next
                .iter()
                .map(|branch| SafetyActionCoverage {
                    name: branch.name.clone(),
                    ..SafetyActionCoverage::default()
                })
                .collect(),
            unattributed_work: 0,
        })
    }
    fn record(&mut self, initial: bool, action: usize, work: u64, generated: u64, distinct: usize) {
        let row = if initial {
            &mut self.0.initial[action]
        } else {
            &mut self.0.next[action]
        };
        row.attempts += 1;
        row.enabled += u64::from(generated > 0);
        row.generated += generated;
        row.distinct += distinct;
        row.work += work;
    }
    fn finish(mut self, result: SafetyResult) -> Self::Output {
        self.0.unattributed_work = result.work
            - self
                .0
                .initial
                .iter()
                .chain(&self.0.next)
                .map(|row| row.work)
                .sum::<u64>();
        SafetyCoverageReport {
            result,
            coverage: self.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Recording, WithCoverage};
    use crate::ir::{SafetyActionCoverage, SafetyCoverage, SafetyResult};

    fn empty_row(name: &str) -> SafetyActionCoverage {
        SafetyActionCoverage {
            name: name.into(),
            ..SafetyActionCoverage::default()
        }
    }

    fn complete() -> SafetyResult {
        SafetyResult {
            status: "complete".into(),
            reason: None,
            states: 0,
            generated: 0,
            depth: 0,
            work: 0,
            violation: None,
        }
    }

    #[test]
    fn a_row_counts_past_the_u32_ceiling_in_one_record() {
        let mut row = empty_row("Step");
        row.attempts = 4_294_967_295;
        row.enabled = 4_294_967_295;
        row.generated = 4_294_967_295;
        row.work = 4_294_967_295;
        let mut coverage = WithCoverage(SafetyCoverage {
            initial: vec![],
            next: vec![row],
            unattributed_work: 0,
        });
        coverage.record(false, 0, 5_000_000_000, 5_000_000_000, 1);
        let mut result = complete();
        result.work = 9_294_967_295;
        let report = coverage.finish(result);
        let step = &report.coverage.next[0];
        assert_eq!(step.attempts, 4_294_967_296);
        assert_eq!(step.enabled, 4_294_967_296);
        assert_eq!(step.generated, 9_294_967_295);
        assert_eq!(step.work, 9_294_967_295);
        assert_eq!(step.distinct, 1);
        assert_eq!(report.coverage.unattributed_work, 0);
    }

    #[test]
    fn unattributed_work_is_the_result_minus_the_row_total_beyond_u32() {
        let mut first = empty_row("Init");
        first.work = 3_000_000_000;
        let mut second = empty_row("Step");
        second.work = 4_000_000_000;
        let coverage = WithCoverage(SafetyCoverage {
            initial: vec![first],
            next: vec![second],
            unattributed_work: 0,
        });
        let mut result = complete();
        result.work = 7_500_000_000;
        let report = coverage.finish(result);
        assert_eq!(report.coverage.unattributed_work, 500_000_000);
        assert_eq!(report.result.work, 7_500_000_000);
    }
}
