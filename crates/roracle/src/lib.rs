//! Differential tests and comparative benchmarks against an explicit oracle.
mod bench;
mod comparator;
mod counterexample;
mod diagnose;
mod group;
mod measured;
mod provenance;
mod regression;
mod report;
mod spans;
mod statistics;
mod stream;
#[cfg(feature = "typescript")]
pub mod typescript;
#[cfg(target_arch = "wasm32")]
mod wasm;
mod wire;
mod wire_observation;
mod workload;

pub use bench::{BenchCase, BenchConfig, BenchFailure, BenchReport, Measurement, Statistics};
pub use comparator::{
    Comparator, ComparatorSpec, FloatTolerance, ImageTolerance, Region, RgbaImage,
};
pub use counterexample::{
    Counterexample, FailureSignature, Origin, Reproduction, ShrinkState, Shrinking,
};
pub use diagnose::{Difference, Failure, Locate};
pub use group::OracleGroup;
pub use measured::{
    CheckedOutput, Measured, MeasuredCase, MeasuredConfig, MeasuredReport, MeasuredSample,
    MeasuredTarget, TimingBasis,
};
pub use provenance::{
    ConditionDifference, ConditionState, DeviceKind, Gpu, Provenance, Purpose, Recorded, Versioned,
};
pub use regression::{
    RegressionConfig, RegressionReport, RegressionRow, RegressionStatus, Verdict,
    compare_performance,
};
pub use report::{Case, CaseReport, CheckReport, Comparison, Error, Observation, Status};
pub use spans::{Span, covered_ns};
pub use statistics::{
    ExcludedRound, Interval, Pair, PairedConfig, PairedSummary, TimedCase, TimedTarget, Timings,
    paired,
};
pub use stream::{Retention, StatusCounts, StreamConfig, StreamReport};

/// The comparison rules, for tests that ground them against models (plans
/// 0093, 0094). Not a stable API.
#[doc(hidden)]
pub mod grounding {
    use crate::{Observation, Status};
    pub fn aggregate(statuses: impl Iterator<Item = Status>) -> Status {
        Status::aggregate(statuses)
    }
    pub fn compare<T: PartialEq>(reference: &Observation<T>, actual: &Observation<T>) -> Status {
        crate::report::compare(reference, actual)
    }
}
pub use wire::{
    dispatch, dispatch_json, dispatch_json_diagnosed, dispatch_value, dispatch_value_to_json,
};
pub use workload::{Growth, ScalingRow, Workload, scaling};
