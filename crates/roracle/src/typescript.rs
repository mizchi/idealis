use crate::wire::{Input, Request, Response};
use crate::wire_observation::WireObservation;
use crate::{
    BenchFailure, Case, CaseReport, CheckReport, CheckedOutput, Comparison, DeviceKind, Gpu,
    MeasuredCase, MeasuredConfig, MeasuredReport, MeasuredSample, MeasuredTarget, Observation,
    Provenance, Recorded, Span, Statistics, Status, TimingBasis, Versioned, Workload,
};
use serde_json::Value;
use ts_rs::{Config, TS};

pub fn definitions() -> String {
    let config = Config::default();
    let declarations = [
        Value::decl(&config),
        Status::decl(&config),
        Observation::<Value>::decl(&config),
        WireObservation::decl(&config),
        Case::<Value>::decl(&config),
        Comparison::<Value>::decl(&config),
        CaseReport::<Value, Value>::decl(&config),
        CheckReport::<Value, Value>::decl(&config),
        Input::decl(&config),
        Request::decl(&config),
        Response::decl(&config),
        Span::decl(&config),
        Workload::decl(&config),
        CheckedOutput::decl(&config),
        TimingBasis::decl(&config),
        Statistics::decl(&config),
        BenchFailure::<Value>::decl(&config),
        MeasuredConfig::decl(&config),
        MeasuredSample::decl(&config),
        MeasuredTarget::decl(&config),
        MeasuredCase::decl(&config),
        MeasuredReport::<Value, Value>::decl(&config),
        Versioned::decl(&config),
        DeviceKind::decl(&config),
        Gpu::decl(&config),
        Provenance::decl(&config),
        Recorded::<Value>::decl(&config),
    ];
    format!(
        "// Generated from roracle Rust contracts. Run just oracle-types.\n{}\n",
        declarations.map(|line| format!("export {line}")).join("\n")
    )
}
