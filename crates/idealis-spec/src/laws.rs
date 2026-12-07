//! Judging a law's examples (plan 0145). Each example is evaluated against
//! the claim's property alone, never through the model's transitions. A
//! rejecting example must be rejected by the named claim: a rejection by
//! another property alone is the wrong law.
use crate::{ExampleExpect, LawExample, Rule};
use idealis_semantics::reference::{
    ExampleError, ExampleInput, ExampleStep, ExampleTruth, evaluate_example,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExampleResult {
    Matched,
    Mismatch,
    /// A rejecting example the claim accepts while another property rejects it.
    WrongLaw,
    Invalid,
    Unsupported,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExampleReport {
    pub name: String,
    pub expect: ExampleExpect,
    pub result: ExampleResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Other properties of the same kind that are false on the example.
    pub co_rejected_by: Vec<String>,
    /// Properties of the same kind that read a relation the example omits.
    pub unevaluated: Vec<String>,
    /// Given relations the claim does not read.
    pub unread: Vec<String>,
}

/// Ordered by severity; the law takes the most severe of its examples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LawExamplesStatus {
    Matched,
    /// Every example matched, but none rejects anything.
    Uncalibrated,
    Unsupported,
    Mismatch,
    Invalid,
}

#[derive(Clone, Debug, Serialize)]
pub struct LawExamples {
    pub status: LawExamplesStatus,
    pub examples: Vec<ExampleReport>,
}

/// The examples of a law with a claim; `None` for a plain rule or an
/// unformalized law.
pub fn evaluate_law_examples(model: &idealis_syntax::Model, rule: &Rule) -> Option<LawExamples> {
    let law = rule.law.as_ref()?;
    let claim = rule.claims.first()?;
    let examples: Vec<_> = law
        .examples
        .iter()
        .map(|example| judge(model, &claim.check, example))
        .collect();
    let worst = examples
        .iter()
        .map(|example| match example.result {
            ExampleResult::Matched => LawExamplesStatus::Matched,
            ExampleResult::Unsupported => LawExamplesStatus::Unsupported,
            ExampleResult::Mismatch | ExampleResult::WrongLaw => LawExamplesStatus::Mismatch,
            ExampleResult::Invalid => LawExamplesStatus::Invalid,
        })
        .max()
        .unwrap_or(LawExamplesStatus::Matched);
    let calibrated = law
        .examples
        .iter()
        .any(|example| example.expect == ExampleExpect::Rejects);
    let status = if worst == LawExamplesStatus::Matched && !calibrated {
        LawExamplesStatus::Uncalibrated
    } else {
        worst
    };
    Some(LawExamples { status, examples })
}

fn judge(model: &idealis_syntax::Model, check: &str, example: &LawExample) -> ExampleReport {
    let mut report = ExampleReport {
        name: example.name.clone(),
        expect: example.expect,
        result: ExampleResult::Invalid,
        message: None,
        co_rejected_by: Vec::new(),
        unevaluated: Vec::new(),
        unread: Vec::new(),
    };
    let input = match (&example.state, &example.step) {
        (Some(state), None) => ExampleInput {
            before: state,
            step: None,
        },
        (None, Some(step)) => ExampleInput {
            before: &step.before,
            step: Some(ExampleStep {
                action: &step.action,
                args: &step.args,
                after: &step.after,
            }),
        },
        _ => {
            report.message = Some("an example is either a state or a step".into());
            return report;
        }
    };
    match evaluate_example(model, check, &input) {
        Err(ExampleError::Invalid(message)) => report.message = Some(message),
        Err(ExampleError::Unsupported(message)) => {
            report.result = ExampleResult::Unsupported;
            report.message = Some(message);
        }
        Ok(truth) => apply(&mut report, check, truth),
    }
    report
}

fn apply(report: &mut ExampleReport, check: &str, truth: ExampleTruth) {
    let holds = truth.truths[check];
    report.co_rejected_by = truth
        .truths
        .iter()
        .filter(|(name, value)| name.as_str() != check && !**value)
        .map(|(name, _)| name.clone())
        .collect();
    report.unevaluated = truth.unevaluated;
    report.unread = truth.unread;
    report.result = match (report.expect, holds) {
        (ExampleExpect::Rejects, false) | (ExampleExpect::Admits, true) => ExampleResult::Matched,
        (ExampleExpect::Rejects, true) if !report.co_rejected_by.is_empty() => {
            ExampleResult::WrongLaw
        }
        _ => ExampleResult::Mismatch,
    };
}
