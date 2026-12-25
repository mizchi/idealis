//! One job of the agreement run, inside its own process: every checker on
//! every question of a model, one at a time, and a replay of each
//! counterexample through the external checker protocol's verifier.
use crate::rules::{self, Cover, Reply, Rule, Verdict, Violation};
use idealis_check::{Answer, Budget, Coverage, Kind, Selection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

/// Far below the CLI defaults (2,000,000 states, 500,000,000 work,
/// 50,000,000 SAT work) so the corpus fits a CI job. A budget stop is an
/// `unknown`, never a pass. The first run used 50,000,000 work; explicit
/// then ran past the per-model timeout on five corpus models, because the
/// state budget does not bound its time, so work was cut to 5,000,000.
pub const BUDGET: Budget = Budget {
    states: 50_000,
    work: 5_000_000,
    sat: 5_000_000,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replay {
    pub checker: String,
    pub outcome: ReplayOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "reason", rename_all = "lowercase")]
pub enum ReplayOutcome {
    /// The reference checker replayed the path or lasso.
    Verified,
    /// The verifier ran out of budget: not a pass.
    Unverified(String),
    /// The checker exposes no trace for this answer: not a pass.
    Unavailable(String),
    /// The trace does not replay, or contradicts the answer.
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuestionResult {
    pub key: String,
    pub kind: String,
    pub replies: Vec<Reply>,
    pub replays: Vec<Replay>,
    pub violations: Vec<Violation>,
    pub millis: u128,
}

thread_local! {
    static PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Keep panic messages for the report instead of printing them.
pub fn capture_panics() {
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic".into());
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        PANIC.with(|p| *p.borrow_mut() = Some(format!("{message}{at}")));
    }));
}

fn guarded<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|_| {
        PANIC
            .with(|p| p.borrow_mut().take())
            .unwrap_or_else(|| "panic".into())
    })
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Temporal => "temporal",
        Kind::Transition => "transition",
        Kind::Invariant => "invariant",
        Kind::Reachable => "reachable",
        Kind::Deadlock => "deadlock",
        Kind::AlwaysReachable => "always reachable",
    }
}

fn reply(answer: &Answer) -> Reply {
    use idealis_check::Verdict as V;
    Reply {
        checker: answer.checker.to_owned(),
        verdict: match answer.verdict {
            V::Holds => Verdict::Holds,
            V::Violated => Verdict::Violated,
            V::Reachable => Verdict::Reachable,
            V::Unreachable => Verdict::Unreachable,
            V::Empty => Verdict::Empty,
            V::Unknown => Verdict::Unknown,
            V::Error => Verdict::Error,
            V::Skipped => Verdict::Skipped,
        },
        coverage: match answer.coverage {
            Coverage::Complete => Cover::Complete,
            Coverage::Bounded { steps } => Cover::Bounded(steps),
            Coverage::None => Cover::None,
        },
        depth: answer.depth,
        detail: answer.detail.clone(),
        trace: answer
            .trace
            .as_ref()
            .map(|trace| serde_json::to_value(trace).expect("serializable trace")),
        lacking: (answer.lacking.iter())
            .map(|value| serde_json::to_value(value).expect("serializable values"))
            .collect(),
    }
}

fn non_answer(checker: &str, verdict: Verdict, detail: String) -> Reply {
    Reply {
        checker: checker.to_owned(),
        verdict,
        coverage: Cover::None,
        depth: None,
        detail: Some(detail),
        trace: None,
        lacking: Vec::new(),
    }
}

/// Every registered checker's answer, each on its own so one checker's
/// panic or refusal does not hide the others'.
pub fn answers(model: &idealis_model::Model, question: &str) -> Vec<Reply> {
    idealis_check::checkers()
        .iter()
        .map(|checker| {
            let name = checker.name();
            let only = [checker.as_ref()];
            // The parent prints the last of these when the job times out.
            eprintln!("running {question} with {name}");
            match guarded(|| {
                idealis_check::check_with(model, question, &Selection::All, BUDGET, &only)
            }) {
                Ok(Ok(report)) => reply(&report.answers[0]),
                Ok(Err(idealis_check::Error::Unsupported(_, reasons))) => non_answer(
                    name,
                    Verdict::Unsupported,
                    reasons
                        .into_iter()
                        .map(|(_, r)| r)
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
                Ok(Err(error)) => non_answer(name, Verdict::Error, error.to_string()),
                Err(message) => non_answer(name, Verdict::Panic, message),
            }
        })
        .collect()
}

/// The trace a checker can give for its witness, from the existing
/// `witness` paths: the reference search and rprob for state questions,
/// explicit's lasso and rprob for temporal ones. SAT's answer carries its
/// own path (issue #300); one it could not decode fails the replay.
fn trace(
    model: &idealis_model::Model,
    question: &str,
    temporal: bool,
    answer: &Reply,
) -> Option<Result<Value, String>> {
    use idealis_check::conform;
    let budget = idealis_model::reference::SearchBudget::for_states(BUDGET.states);
    let checker = answer.checker.as_str();
    if checker == "sat" {
        let verdict = serde_json::to_value(answer.verdict).unwrap();
        return Some(Ok(json!({ "verdict": verdict, "trace": answer.trace })));
    }
    match (temporal, checker) {
        (false, "reference") => Some(conform::witness_with_budget(model, question, budget)),
        (false, "rprob") => Some(conform::rprob_witness_with_budget(model, question, budget)),
        (true, "explicit") => Some(conform::witness(model, question, BUDGET.states)),
        (true, "rprob") => Some(conform::rprob_witness(model, question, BUDGET.states)),
        _ => None,
    }
}

fn replay(
    model: &idealis_model::Model,
    question: &str,
    temporal: bool,
    answer: &Reply,
) -> Result<ReplayOutcome, String> {
    use ReplayOutcome::*;
    let Some(found) = guarded(|| trace(model, question, temporal, answer))? else {
        return Ok(Unavailable("the answer carries no trace".into()));
    };
    let payload = match found {
        Ok(payload) => payload,
        Err(error) => return Ok(Unavailable(format!("witness: {error}"))),
    };
    let said = payload["verdict"].as_str().unwrap_or_default();
    let expected = serde_json::to_value(answer.verdict).unwrap();
    if payload["verdict"] != expected {
        let contrary =
            matches!(said, "holds" | "unreachable" | "empty") && payload["complete"] == json!(true);
        return Ok(if contrary {
            Failed(format!("the witness search answers {said}"))
        } else {
            Unavailable(format!("the witness search answers {said}"))
        });
    }
    let trace = &payload["trace"];
    if answer.checker == "sat" {
        if let Some(reason) = trace.get("undecoded") {
            return Ok(Failed(format!("the SAT path is not decoded: {reason}")));
        }
        if trace.is_null() {
            return Ok(Failed("the SAT witness carries no path".into()));
        }
    }
    if trace.is_null() {
        return Ok(Unavailable("the witness has no trace".into()));
    }
    // The verifier takes these fields only; `events` is extra evidence.
    let mut witness = json!({});
    for field in ["config", "initial", "commands", "finalState", "loopStart"] {
        if let Some(value) = trace.get(field) {
            witness[field] = value.clone();
        }
    }
    let request = match idealis_check::conform::external::request(model, question, BUDGET) {
        Ok(request) => request,
        Err(error) => return Ok(Unavailable(format!("request: {error}"))),
    };
    let id = serde_json::to_value(&request).unwrap()["requestId"].clone();
    let coverage = match answer.coverage {
        Cover::Bounded(steps) => json!({"kind": "bounded", "steps": steps}),
        _ => json!({"kind": "complete"}),
    };
    let body = json!({
        "version": 1, "requestId": id, "verdict": expected,
        "coverage": coverage, "witness": witness,
    });
    let reply = serde_json::from_value(body).map_err(|e| format!("reply: {e}"))?;
    Ok(
        match guarded(|| idealis_check::conform::external::verify(request, reply))? {
            Ok(report) if report["status"] == "verified" => {
                match (answer.depth, report["depth"].as_u64()) {
                    (Some(depth), Some(length)) if !temporal && depth as u64 != length => Failed(
                        format!("the trace has {length} steps, the answer says depth {depth}"),
                    ),
                    _ => Verified,
                }
            }
            Ok(report) => Unverified(
                report["verificationReason"]
                    .as_str()
                    .unwrap_or("not verified")
                    .to_owned(),
            ),
            Err(error) => Failed(error),
        },
    )
}

/// A replay that breaks the `Replay` rule: one that fails, and for SAT,
/// whose answer carries its own path, any that is not verified (issue
/// #300). The other checkers' witnesses come from separate searches, which
/// may stop at their own budget.
fn replay_violation(checker: &str, outcome: &ReplayOutcome) -> Option<Violation> {
    let detail = match outcome {
        ReplayOutcome::Failed(reason) => reason.clone(),
        ReplayOutcome::Unverified(reason) if checker == "sat" => format!("unverified: {reason}"),
        ReplayOutcome::Unavailable(reason) if checker == "sat" => format!("unavailable: {reason}"),
        _ => return None,
    };
    Some(Violation {
        rule: Rule::Replay,
        checker: checker.to_owned(),
        other: None,
        detail,
    })
}

/// Every answer, replay and broken rule for one question.
pub fn question(
    model: &idealis_model::Model,
    key: String,
    question: &idealis_check::Question,
) -> QuestionResult {
    let started = Instant::now();
    let temporal = question.kind == Kind::Temporal;
    let replies = answers(model, &question.name);
    let mut violations = rules::violations(&replies, question.kind == Kind::Deadlock);
    let mut replays = Vec::new();
    for answer in replies
        .iter()
        .filter(|r| matches!(r.verdict, Verdict::Violated | Verdict::Reachable))
    {
        let outcome = replay(model, &question.name, temporal, answer);
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(message) => {
                violations.push(Violation {
                    rule: Rule::Panic,
                    checker: format!("{} witness", answer.checker),
                    other: None,
                    detail: message.clone(),
                });
                ReplayOutcome::Failed(format!("panic: {message}"))
            }
        };
        violations.extend(replay_violation(&answer.checker, &outcome));
        replays.push(Replay {
            checker: answer.checker.clone(),
            outcome,
        });
    }
    QuestionResult {
        key,
        kind: kind_name(question.kind).to_owned(),
        replies,
        replays,
        violations,
        millis: started.elapsed().as_millis(),
    }
}

/// The models of a corpus file: each root model, in each config.
pub fn corpus_models(path: &str) -> Result<Vec<(String, idealis_model::Model)>, String> {
    let names = idealis_check::project::model_names(path)?;
    let several = names.len() > 1;
    let selected: Vec<Option<String>> = if several {
        names.into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    let mut models = Vec::new();
    for name in selected {
        idealis_check::project::select_model(name.as_deref());
        let (model, _) = idealis_check::project::load_configurable_model_source(path)?;
        let label = name.unwrap_or_else(|| "-".into());
        if model.configs.is_empty() {
            models.push((format!("{label}|-"), model.into_model()));
        } else {
            for config in model.config_names() {
                let configured = model.configured(config).expect("declared config");
                models.push((format!("{label}|{config}"), configured.into_model()));
            }
        }
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sat_witness_that_is_not_verified_is_a_replay_violation() {
        // SUPPORT.md: SAT's own path must replay (issue #300).
        for outcome in [
            ReplayOutcome::Unverified("work".into()),
            ReplayOutcome::Unavailable("request: no question".into()),
            ReplayOutcome::Failed("guard is false".into()),
        ] {
            let found = replay_violation("sat", &outcome);
            assert_eq!(found.map(|v| v.rule), Some(Rule::Replay), "{outcome:?}");
        }
        assert!(replay_violation("sat", &ReplayOutcome::Verified).is_none());
        // The other checkers' witness searches may stop at their budget.
        assert!(replay_violation("rprob", &ReplayOutcome::Unverified("work".into())).is_none());
        assert!(
            replay_violation("explicit", &ReplayOutcome::Unavailable("no trace".into())).is_none()
        );
    }
}
