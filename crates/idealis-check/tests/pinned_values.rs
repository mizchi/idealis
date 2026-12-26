//! A value type beyond the materialization limit that the explicit checker
//! never enumerates (issue #262): a `rel` pinned to one value only needs
//! that value, while a parameter, an unpinned `rel` or a `var` of the type
//! still needs the whole domain.
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A replay of one recorded trace. `Trace` has 1 + 6 + 6^2 + 6^3 + 6^4 =
/// 1,555 values of 13 nodes each, beyond the 16,384-node limit.
const REPLAY: &str = "\
model Replay {
enum Handler = H1 | H2 | H3
enum Action = Read | Decide
data Event = { action: Action, handler: Handler }
sequence Trace = Event, max = 4
rel trace: one Trace
var ti: one Nat
var seen: set Handler
var decided: set Handler
init { ti = 0, no seen, no decided }

behavior read(h: Handler) {
  guard { ti < 4, at(trace, ti) = Event { action: Read, handler: h } }
  update {
    ti = ti + 1
    seen = seen + h
  }
}
behavior decide(h: Handler) {
  guard { ti < 4, at(trace, ti) = Event { action: Decide, handler: h } }
  update {
    ti = ti + 1
    decided = decided + h
  }
}

invariant DecideAfterRead { decided in seen }
reachable AllConsumed { ti = 4 }

config ordered { trace = Trace[Event { action: Read, handler: H1 }, Event { action: Decide, handler: H1 }, Event { action: Read, handler: H2 }, Event { action: Decide, handler: H2 }], scope Int = 0..4 }
config early { trace = Trace[Event { action: Read, handler: H1 }, Event { action: Decide, handler: H3 }, Event { action: Read, handler: H2 }, Event { action: Decide, handler: H2 }], scope Int = 0..4 } expect { DecideAfterRead violated }
}
";

const LIMIT: &str = "Trace exceeds the TLA+ value materialization limit";

fn write(name: &str, source: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("pinned-values-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

/// Runs the binary, killing it after `limit`.
fn run_within(args: &[&str], limit: Duration) -> (Option<i32>, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > limit {
            child.kill().unwrap();
            panic!("{args:?} did not finish within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

struct Entry {
    config: String,
    question: String,
    /// `(checker, verdict, coverage kind)`.
    answers: Vec<(String, String, String)>,
    /// `(checker, reason)`.
    unsupported: Vec<(String, String)>,
}

fn report(stdout: &str) -> Vec<Entry> {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| Entry {
            config: text(&entry["config"]),
            question: text(&entry["question"]),
            answers: entry["answers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|answer| {
                    (
                        text(&answer["checker"]),
                        text(&answer["verdict"]),
                        text(&answer["coverage"]["kind"]),
                    )
                })
                .collect(),
            unsupported: entry["unsupported"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| (text(&item["checker"]), text(&item["reason"])))
                .collect(),
        })
        .collect()
}

/// Why explicit declines each question of `config`, from `capabilities`.
fn explicit_reasons(path: &std::path::Path, config: &str) -> Vec<String> {
    let (code, stdout, stderr) = run_within(
        &["capabilities", path.to_str().unwrap(), "--config", config],
        Duration::from_secs(60),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let questions = report["questions"].as_array().unwrap();
    assert!(!questions.is_empty(), "{stdout}");
    questions
        .iter()
        .map(|question| {
            let explicit = question["checkers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|checker| checker["checker"] == "explicit")
                .unwrap();
            assert_eq!(explicit["status"], "unsupported", "{question}");
            explicit["reason"].as_str().unwrap().to_owned()
        })
        .collect()
}

/// Explicit and reference give the same complete verdicts on every config.
fn assert_explicit_agrees(stdout: &str, expected: &[(&str, &str, &str)]) {
    let entries = report(stdout);
    assert_eq!(entries.len(), expected.len(), "{stdout}");
    for (config, question, verdict) in expected {
        let entry = entries
            .iter()
            .find(|entry| entry.config == *config && entry.question == *question)
            .unwrap_or_else(|| panic!("no {config}/{question} in {stdout}"));
        assert!(
            entry
                .unsupported
                .iter()
                .all(|(checker, _)| checker != "explicit"),
            "{config}/{question}: {:?}",
            entry.unsupported
        );
        for checker in ["reference", "explicit"] {
            let answer = entry
                .answers
                .iter()
                .find(|(name, ..)| name == checker)
                .unwrap_or_else(|| panic!("{config}/{question}: no {checker} answer"));
            assert_eq!(
                (answer.1.as_str(), answer.2.as_str()),
                (*verdict, "complete"),
                "{config}/{question}/{checker}"
            );
        }
    }
}

#[test]
fn explicit_checks_a_pinned_value_beyond_the_limit() {
    let path = write("replay", REPLAY);
    let (code, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "all"],
        Duration::from_secs(120),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_explicit_agrees(
        &stdout,
        &[
            ("ordered", "DecideAfterRead", "holds"),
            ("ordered", "AllConsumed", "reachable"),
            ("ordered", "Declarations", "holds"),
            ("early", "DecideAfterRead", "violated"),
            ("early", "AllConsumed", "reachable"),
            ("early", "Declarations", "holds"),
        ],
    );
}

/// `Trace` here has 36^0 + … + 36^4 = 1,727,605 values. Testing the pinned
/// value against the whole domain would list every one of them.
#[test]
fn explicit_tests_a_pinned_value_without_listing_its_type() {
    let source = REPLAY
        .replace(
            "enum Handler = H1 | H2 | H3",
            "enum Handler = H1 | H2 | H3 | H4 | H5 | H6 | H7 | H8 | H9",
        )
        .replace(
            "enum Action = Read | Decide",
            "enum Action = Read | Decide | Retry | Drop",
        );
    let path = write("large-replay", &source);
    let (code, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "explicit"],
        Duration::from_secs(10),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts: Vec<_> = report(&stdout)
        .into_iter()
        .map(|entry| {
            assert!(entry.unsupported.is_empty(), "{:?}", entry.unsupported);
            let (_, verdict, coverage) = entry.answers.into_iter().next().unwrap();
            (entry.config, entry.question, verdict, coverage)
        })
        .collect();
    let complete = |config: &str, question: &str, verdict: &str| {
        (
            config.to_owned(),
            question.to_owned(),
            verdict.to_owned(),
            "complete".to_owned(),
        )
    };
    assert_eq!(
        verdicts,
        [
            complete("ordered", "DecideAfterRead", "holds"),
            complete("ordered", "AllConsumed", "reachable"),
            complete("ordered", "Declarations", "holds"),
            complete("early", "DecideAfterRead", "violated"),
            complete("early", "AllConsumed", "reachable"),
            complete("early", "Declarations", "holds"),
        ]
    );
}

/// A pinned value outside the type's scope breaks the declarations, as it
/// does with the whole domain listed.
#[test]
fn explicit_rejects_a_pinned_value_outside_the_scope() {
    let source = REPLAY
        .replace(
            "data Event = { action: Action, handler: Handler }",
            "data Event = { action: Action, handler: Handler, at: Nat }",
        )
        .replace("handler: H1 }", "handler: H1, at: 0 }")
        .replace("handler: H2 }", "handler: H2, at: 0 }")
        .replace("handler: H3 }", "handler: H3, at: 0 }")
        .replace("handler: h }", "handler: h, at: 0 }")
        .replace(
            "Event { action: Decide, handler: H2, at: 0 }], scope Int = 0..4 }\nconfig early",
            "Event { action: Decide, handler: H2, at: 9 }], scope Int = 0..4 }\nconfig early",
        );
    let path = write("outside", &source);
    let (_, stdout, stderr) = run_within(
        &[
            path.to_str().unwrap(),
            "--checker",
            "all",
            "--config",
            "ordered",
            "--question",
            "Declarations",
        ],
        Duration::from_secs(120),
    );
    let entries = report(&stdout);
    let [entry] = entries.as_slice() else {
        panic!("{stderr}\n{stdout}");
    };
    assert!(
        entry
            .unsupported
            .iter()
            .all(|(checker, _)| checker != "explicit")
    );
    let verdict = |checker: &str| {
        entry
            .answers
            .iter()
            .find(|(name, ..)| name == checker)
            .map(|(_, verdict, _)| verdict.clone())
            .unwrap_or_else(|| panic!("no {checker} answer in {stdout}"))
    };
    assert_eq!(verdict("reference"), "empty", "{stdout}");
    assert_eq!(verdict("explicit"), "empty", "{stdout}");
}

/// `Step` has 1 + 30 values, so `Trace` has 31^0 + … + 31^4 values. A
/// variant value is tested case by case, and its payload by its own type.
#[test]
fn explicit_checks_a_pinned_sequence_of_variants() {
    let source = "\
model Steps {
enum Handler = H1 | H2 | H3
enum Action = Read | Decide
data Event = { action: Action, handler: Handler, at: Nat }
variant Step = Idle | Act(Event)
sequence Trace = Step, max = 4
rel trace: one Trace
var ti: one Nat
var seen: set Handler
init { ti = 0, no seen }

behavior idle() {
  guard { ti < 4, at(trace, ti) = Idle() }
  update { ti = ti + 1 }
}
behavior act(h: Handler) {
  guard { ti < 4, at(trace, ti) = Act(Event { action: Read, handler: h, at: 0 }) }
  update {
    ti = ti + 1
    seen = seen + h
  }
}

reachable AllConsumed { ti = 4 }
invariant NotH3 { H3 not in seen }

config inside { trace = Trace[Idle(), Act(Event { action: Read, handler: H1, at: 0 }), Act(Event { action: Read, handler: H3, at: 0 }), Idle()], scope Int = 0..4 } expect { NotH3 violated }
config outside { trace = Trace[Idle(), Act(Event { action: Read, handler: H1, at: 7 }), Idle(), Idle()], scope Int = 0..4 } expect { AllConsumed unreachable }
}
";
    let path = write("variants", source);
    let (_, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "all"],
        Duration::from_secs(120),
    );
    assert!(!stdout.is_empty(), "{stderr}");
    assert_explicit_agrees(
        &stdout,
        &[
            ("inside", "AllConsumed", "reachable"),
            ("inside", "NotH3", "violated"),
            ("inside", "Declarations", "holds"),
            ("outside", "AllConsumed", "empty"),
            ("outside", "NotH3", "empty"),
            ("outside", "Declarations", "empty"),
        ],
    );
}

/// A binary rel pins one large value per key.
#[test]
fn explicit_checks_a_pinned_binary_rel_of_a_large_type() {
    let source = "\
model PerHandler {
enum Handler = H1 | H2 | H3
enum Action = Read | Decide
data Event = { action: Action, handler: Handler }
sequence Trace = Event, max = 4
rel plan: Handler -> one Trace
var done: set Handler
init { no done }

behavior finish(h: Handler) {
  guard { h not in done, at(h.plan, 0) = Event { action: Read, handler: h } }
  update { done = done + h }
}

reachable AllDone { done = Handler }
reachable SomeDone { some done }

config c { H1.plan = Trace[Event { action: Read, handler: H1 }, Event { action: Decide, handler: H1 }], H2.plan = Trace[Event { action: Read, handler: H2 }], H3.plan = Trace[], scope Int = 0..4 } expect { AllDone unreachable }
}
";
    let path = write("binary", source);
    let (code, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "all"],
        Duration::from_secs(120),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_explicit_agrees(
        &stdout,
        &[
            ("c", "AllDone", "unreachable"),
            ("c", "SomeDone", "reachable"),
            ("c", "Declarations", "holds"),
        ],
    );
}

#[test]
fn explicit_declines_a_parameter_of_a_type_beyond_the_limit() {
    let source = REPLAY.replace(
        "invariant DecideAfterRead",
        "behavior load(t: Trace) {\n  guard { ti = 4 }\n  update { ti = 0 }\n}\n\ninvariant DecideAfterRead",
    );
    let path = write("parameter", &source);
    let reasons = explicit_reasons(&path, "ordered");
    assert!(
        reasons.iter().all(|reason| reason.starts_with(LIMIT)),
        "{reasons:?}"
    );
}

#[test]
fn explicit_declines_an_unpinned_rel_of_a_type_beyond_the_limit() {
    let source = REPLAY
        .replace(
            "config ordered",
            "config unpinned { scope Int = 0..4 }\nconfig ordered",
        )
        .replace(" expect { DecideAfterRead violated }", "");
    let path = write("unpinned", &source);
    let reasons = explicit_reasons(&path, "unpinned");
    assert!(
        reasons.iter().all(|reason| reason.starts_with(LIMIT)),
        "{reasons:?}"
    );
}

/// A `var` is tested against its domain in every state, even when `init`
/// fixes its first value.
#[test]
fn explicit_declines_a_var_of_a_type_beyond_the_limit() {
    let source = REPLAY
        .replace("var ti: one Nat", "var ti: one Nat\nvar log: one Trace")
        .replace("init { ti = 0,", "init { log = Trace[], ti = 0,");
    let path = write("var", &source);
    let reasons = explicit_reasons(&path, "ordered");
    assert!(
        reasons.iter().all(|reason| reason.starts_with(LIMIT)),
        "{reasons:?}"
    );
}

/// A record holding the large type is as large: binding it enumerates
/// `Trace` through its field.
#[test]
fn explicit_declines_a_parameter_whose_type_holds_one_beyond_the_limit() {
    let source = REPLAY
        .replace(
            "sequence Trace = Event, max = 4",
            "sequence Trace = Event, max = 4\ndata Recording = { trace: Trace }",
        )
        .replace(
            "invariant DecideAfterRead",
            "behavior load(r: Recording) {\n  guard { ti = 4 }\n  update { ti = 0 }\n}\n\ninvariant DecideAfterRead",
        );
    let path = write("nested", &source);
    let reasons = explicit_reasons(&path, "ordered");
    assert!(
        reasons
            .iter()
            .all(|reason| reason.contains("exceeds the TLA+ value materialization limit")),
        "{reasons:?}"
    );
}
