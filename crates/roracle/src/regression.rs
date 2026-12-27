use crate::statistics::{median, median_absolute_deviation};
use crate::{
    ConditionDifference, ConditionState, Error, Purpose, Recorded, Status, TimedCase, Timings,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegressionConfig {
    /// Smallest relative change of the median that counts, such as 0.1 for 10%.
    pub relative: f64,
    /// Smallest change in nanoseconds per iteration. A change must reach both limits.
    pub absolute_ns: f64,
    /// Largest accepted MAD divided by the median on either side.
    pub max_spread: f64,
    pub min_samples: u32,
}

impl Default for RegressionConfig {
    fn default() -> Self {
        Self {
            relative: 0.1,
            absolute_ns: 0.0,
            max_spread: 0.1,
            min_samples: 10,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Unchanged,
    Improved,
    Regressed,
    /// Too few samples or too much spread.
    Undecided,
    /// The input, the scope or the environment differs.
    Incomparable,
    /// The new run did not match its reference, so its times mean nothing.
    Failed,
    Added,
    Removed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegressionStatus {
    Passed,
    Regressed,
    Failed,
    /// Nothing regressed, but some rows could not be judged, or there were no rows.
    Undecided,
}

impl RegressionStatus {
    /// Distinct process exit codes for CI.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Passed => 0,
            Self::Regressed => 1,
            Self::Failed => 2,
            Self::Undecided => 3,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegressionRow {
    pub group: String,
    pub case: String,
    pub implementation: String,
    pub verdict: Verdict,
    pub before_ns: Option<f64>,
    pub after_ns: Option<f64>,
    /// `after / before - 1`. Only set for a judged row.
    pub change: Option<f64>,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegressionReport {
    pub version: u32,
    pub config: RegressionConfig,
    pub status: RegressionStatus,
    pub rows: Vec<RegressionRow>,
    /// `group/case` where every implementation regressed. Their speedups may look unchanged.
    pub slower_overall: Vec<String>,
    /// Differing or unrecorded conditions of each group.
    pub conditions: BTreeMap<String, Vec<ConditionDifference>>,
}

type Record = Recorded<Timings>;

fn by_group(records: &[Record]) -> Result<BTreeMap<&str, &Record>, Error> {
    let mut groups = BTreeMap::new();
    for record in records {
        if groups.insert(&*record.report.group, record).is_some() {
            return Err(Error(format!(
                "group {:?} is recorded twice; compare one round at a time",
                record.report.group
            )));
        }
    }
    Ok(groups)
}

/// Compare the time per iteration of each implementation, matched by group, case and ID.
pub fn compare_performance(
    before: &[Record],
    after: &[Record],
    config: &RegressionConfig,
) -> Result<RegressionReport, Error> {
    if [config.relative, config.absolute_ns, config.max_spread]
        .iter()
        .any(|limit| !limit.is_finite() || *limit < 0.0)
    {
        return Err(Error(
            "regression limits must be finite and nonnegative".into(),
        ));
    }
    let (old, new) = (by_group(before)?, by_group(after)?);
    let mut report = RegressionReport {
        version: 1,
        config: config.clone(),
        status: RegressionStatus::Undecided,
        rows: vec![],
        slower_overall: vec![],
        conditions: BTreeMap::new(),
    };
    let groups = old.keys().chain(new.keys()).copied();
    for group in groups.collect::<std::collections::BTreeSet<_>>() {
        let (old, new) = (old.get(group).copied(), new.get(group).copied());
        let mut blocked = vec![];
        if let (Some(old), Some(new)) = (old, new) {
            let conditions = old
                .provenance
                .differences(&new.provenance, Purpose::SamePerformance);
            blocked = blocking(&conditions, &old.report, &new.report);
            if !conditions.is_empty() {
                report.conditions.insert(group.into(), conditions);
            }
        }
        compare_group(group, old, new, &blocked, config, &mut report);
    }
    report.status = overall(&report.rows);
    Ok(report)
}

fn blocking(conditions: &[ConditionDifference], old: &Timings, new: &Timings) -> Vec<String> {
    let mut reasons = conditions
        .iter()
        .filter(|condition| condition.state != ConditionState::Unrecorded)
        .map(|condition| {
            let show = |value: &Option<String>| value.clone().unwrap_or("not recorded".into());
            let (left, right) = (show(&condition.left), show(&condition.right));
            format!("{} differs: {left} and {right}", condition.field)
        })
        .collect::<Vec<_>>();
    if (&old.scope, &old.basis) != (&new.scope, &new.basis) {
        reasons.push("the timing scope differs".into());
    }
    if old.comparator != new.comparator {
        reasons.push("the comparator differs".into());
    }
    if old.status != Status::Matched {
        reasons.push("the earlier run did not match its reference".into());
    }
    reasons
}

fn compare_group(
    group: &str,
    old: Option<&Record>,
    new: Option<&Record>,
    blocked: &[String],
    config: &RegressionConfig,
    report: &mut RegressionReport,
) {
    let cases = |record: Option<&Record>| -> Vec<TimedCase> {
        record.map_or(vec![], |record| record.report.cases.clone())
    };
    let (old_cases, new_cases) = (cases(old), cases(new));
    let failed = new.is_some_and(|new| new.report.status != Status::Matched);
    let find = |cases: &[TimedCase], id: &str| cases.iter().position(|case| case.id == id);
    let mut ids = old_cases.iter().map(|case| &case.id).collect::<Vec<_>>();
    ids.extend(
        new_cases
            .iter()
            .map(|case| &case.id)
            .filter(|id| find(&old_cases, id).is_none()),
    );
    for id in ids {
        let old = find(&old_cases, id).map(|index| &old_cases[index]);
        let new = find(&new_cases, id).map(|index| &new_cases[index]);
        let mut targets = Vec::<&str>::new();
        for target in [old, new]
            .into_iter()
            .flatten()
            .flat_map(|case| &case.targets)
        {
            if !targets.contains(&&*target.id) {
                targets.push(&target.id);
            }
        }
        let first = report.rows.len();
        for target in targets {
            let samples = |case: Option<&TimedCase>| {
                let target = case?.target(target)?;
                Some(target.samples_ns.clone())
            };
            let (before, after) = (samples(old), samples(new));
            let mut reasons = blocked.to_vec();
            if let (Some(old), Some(new)) = (old, new)
                && old.input != new.input
            {
                reasons.push("the input differs".into());
            }
            let (verdict, change) = match (&before, &after) {
                (None, _) => (Verdict::Added, None),
                (_, None) => (Verdict::Removed, None),
                _ if failed => {
                    reasons.insert(0, "the run did not match its reference".into());
                    (Verdict::Failed, None)
                }
                _ if !reasons.is_empty() => (Verdict::Incomparable, None),
                (Some(before), Some(after)) => judge(before, after, config, &mut reasons),
            };
            report.rows.push(RegressionRow {
                group: group.into(),
                case: id.clone(),
                implementation: target.into(),
                verdict,
                before_ns: before.as_deref().and_then(median),
                after_ns: after
                    .as_deref()
                    .filter(|_| verdict != Verdict::Failed)
                    .and_then(median),
                change,
                reasons,
            });
        }
        let rows = &report.rows[first..];
        if rows.len() > 1 && rows.iter().all(|row| row.verdict == Verdict::Regressed) {
            report.slower_overall.push(format!("{group}/{id}"));
        }
    }
}

fn judge(
    before: &[f64],
    after: &[f64],
    config: &RegressionConfig,
    reasons: &mut Vec<String>,
) -> (Verdict, Option<f64>) {
    let mut center = |name: &str, samples: &[f64]| {
        if samples.is_empty() || samples.len() < config.min_samples as usize {
            reasons.push(format!("{name}: only {} samples", samples.len()));
            return None;
        }
        let median = median(samples).filter(|median| *median > 0.0);
        let Some(median) = median else {
            reasons.push(format!("{name}: no positive time"));
            return None;
        };
        let spread = median_absolute_deviation(samples)? / median;
        if spread > config.max_spread {
            reasons.push(format!("{name}: spread {spread:.3} exceeds the limit"));
            return None;
        }
        Some(median)
    };
    let (old, new) = (center("before", before), center("after", after));
    let Some((old, new)) = old.zip(new) else {
        return (Verdict::Undecided, None);
    };
    let delta = new - old;
    // Compare in nanoseconds: `new / old - 1` would round an exact limit away.
    let counts =
        delta.abs() >= config.relative * old && delta.abs() >= config.absolute_ns && delta != 0.0;
    let verdict = match counts {
        false => Verdict::Unchanged,
        true if delta > 0.0 => Verdict::Regressed,
        true => Verdict::Improved,
    };
    (verdict, Some(delta / old))
}

fn overall(rows: &[RegressionRow]) -> RegressionStatus {
    let any = |wanted: &[Verdict]| rows.iter().any(|row| wanted.contains(&row.verdict));
    if any(&[Verdict::Failed]) {
        RegressionStatus::Failed
    } else if any(&[Verdict::Regressed]) {
        RegressionStatus::Regressed
    } else if any(&[Verdict::Undecided, Verdict::Incomparable, Verdict::Removed])
        || !any(&[Verdict::Unchanged, Verdict::Improved])
    {
        RegressionStatus::Undecided
    } else {
        RegressionStatus::Passed
    }
}
