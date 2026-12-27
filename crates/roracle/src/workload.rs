use crate::statistics::median;
use crate::{Error, Status, Timings};
use serde::{Deserialize, Serialize};

/// The logical size of a case and the amount that one iteration processes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Workload {
    /// The value to order cases by, such as the side of a matrix.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub size: u64,
    pub size_unit: String,
    /// The numerator of the throughput.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub amount: u64,
    pub amount_unit: String,
}

impl Workload {
    fn linear(size: u64, unit: &str) -> Self {
        Self {
            size,
            size_unit: unit.into(),
            amount: size,
            amount_unit: unit.into(),
        }
    }

    pub fn elements(count: u64) -> Self {
        Self::linear(count, "element")
    }

    pub fn bytes(count: u64) -> Self {
        Self::linear(count, "byte")
    }

    /// Ordered by the side, with the number of elements as the amount.
    pub fn square_matrix(side: u32) -> Self {
        Self {
            size: side.into(),
            size_unit: "side".into(),
            amount: u64::from(side) * u64::from(side),
            amount_unit: "element".into(),
        }
    }
}

/// The change from the next smaller size of the same target.
/// It describes the two measured points and does not estimate a complexity.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Growth {
    pub from_case: String,
    pub size_ratio: f64,
    pub time_ratio: f64,
    /// `ln(time_ratio) / ln(size_ratio)`.
    pub exponent: f64,
    /// The faster one of this target and the baseline changed between the two sizes.
    pub crossed_baseline: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScalingRow {
    pub target: String,
    pub case: String,
    pub workload: Workload,
    pub median_ns: f64,
    /// `None` when the amount is zero.
    pub amount_per_second: Option<f64>,
    pub speedup: Option<f64>,
    /// `None` for the smallest size, after a size of zero, and between equal sizes.
    pub growth: Option<Growth>,
}

/// Rows for each target and size unit, from the smallest size. Cases without a workload are left out.
pub fn scaling(timings: &Timings) -> Result<Vec<ScalingRow>, Error> {
    if timings.status != Status::Matched {
        return Err(Error("a failed run has no comparable times".into()));
    }
    let mut cases = timings
        .cases
        .iter()
        .filter_map(|case| Some((case.workload.as_ref()?, case)))
        .collect::<Vec<_>>();
    cases.sort_by(|(a, _), (b, _)| (&a.size_unit, a.size).cmp(&(&b.size_unit, b.size)));
    let mut targets = Vec::<&str>::new();
    for target in cases.iter().flat_map(|(_, case)| &case.targets) {
        if !targets.contains(&&*target.id) {
            targets.push(&target.id);
        }
    }
    let mut rows = Vec::<ScalingRow>::new();
    for target in targets {
        let first = rows.len();
        for (workload, case) in &cases {
            let time = |id: &str| median(&case.target(id)?.samples_ns);
            let Some(median_ns) = time(target) else {
                continue;
            };
            let speedup = time(&timings.baseline).map(|baseline| baseline / median_ns);
            let growth = rows[first..].last().and_then(|previous| {
                let same_unit = previous.workload.size_unit == workload.size_unit;
                if !same_unit
                    || previous.workload.size == 0
                    || previous.workload.size == workload.size
                {
                    return None;
                }
                let size_ratio = workload.size as f64 / previous.workload.size as f64;
                let time_ratio = median_ns / previous.median_ns;
                Some(Growth {
                    from_case: previous.case.clone(),
                    size_ratio,
                    time_ratio,
                    exponent: time_ratio.ln() / size_ratio.ln(),
                    crossed_baseline: previous
                        .speedup
                        .zip(speedup)
                        .is_some_and(|(before, after)| (before - 1.0) * (after - 1.0) < 0.0),
                })
            });
            rows.push(ScalingRow {
                target: target.into(),
                case: case.id.clone(),
                workload: (*workload).clone(),
                median_ns,
                amount_per_second: (workload.amount > 0)
                    .then(|| workload.amount as f64 * 1e9 / median_ns),
                speedup,
                growth,
            });
        }
    }
    Ok(rows)
}
