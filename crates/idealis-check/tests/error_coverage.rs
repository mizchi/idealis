//! An `error` answer covers nothing (#330). The checker failed before it
//! could establish anything, so its coverage is `none`, as for a skipped
//! question, and never `complete` or `bounded`: a consumer that reads only
//! `coverage` must not see a search that did not happen.
use idealis_check::{
    Answer, Budget, Checker, Coverage, Question, Selection, Support, Verdict, check_with,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `(question, checker, verdict, coverage)` of every answer of
/// `idealis-check MODEL --checker all`.
fn answers(model: &Path) -> Vec<(String, String, String, Value)> {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(model)
        .args(["--checker", "all"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| {
        panic!(
            "{}: {stdout}{}",
            model.display(),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    report
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|entry| {
            entry["answers"].as_array().unwrap().iter().map(|answer| {
                (
                    entry["question"].as_str().unwrap().to_owned(),
                    answer["checker"].as_str().unwrap().to_owned(),
                    answer["verdict"].as_str().unwrap().to_owned(),
                    answer["coverage"].clone(),
                )
            })
        })
        .collect()
}

/// Every error answer has no coverage, every other answer keeps one, and
/// each of `failing` fails at least once, so the check is not vacuous.
fn assert_errors_cover_nothing(model: &Path, failing: &[&str]) {
    let all = answers(model);
    for checker in failing {
        assert!(
            all.iter()
                .any(|(_, c, verdict, _)| c == checker && verdict == "error"),
            "{}: {checker} does not fail: {all:?}",
            model.display()
        );
    }
    for (question, checker, verdict, coverage) in &all {
        if verdict == "error" {
            assert_eq!(
                coverage,
                &json!({"kind": "none"}),
                "{} {question} {checker}",
                model.display()
            );
        } else {
            assert_ne!(
                coverage,
                &json!({"kind": "none"}),
                "{} {question} {checker} {verdict}",
                model.display()
            );
        }
    }
}

/// The repro of #330: a union of 41 terms exceeds rtla's nesting limit of
/// 40, so explicit fails on the lowering, while the reference checker holds.
#[test]
fn a_lowering_the_explicit_checker_cannot_parse_covers_nothing() {
    let nodes = 42;
    let source = format!(
        "model DeepUnion {{\n\
         enum Node = {}\n\
         var r: Node -> lone Node\n\
         init {{ r = {} }}\n\
         invariant Small {{ no N1.r & N3 }}\n\
         scope steps = 1\n}}\n",
        (1..=nodes)
            .map(|node| format!("N{node}"))
            .collect::<Vec<_>>()
            .join(" | "),
        (1..nodes)
            .map(|node| format!("(N{node} -> N{})", node + 1))
            .collect::<Vec<_>>()
            .join(" + ")
    );
    let path = std::env::temp_dir().join(format!(
        "idealis-error-coverage-{}-deep-union.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    assert_errors_cover_nothing(&path, &["explicit"]);
    let all = answers(&path);
    assert!(
        all.iter()
            .any(|(_, checker, verdict, coverage)| checker == "reference"
                && verdict == "holds"
                && coverage == &json!({"kind": "complete"})),
        "{all:?}"
    );
}

/// An evaluation error of a step (#320) leaves reference and explicit with
/// no verdict.
#[test]
fn an_evaluation_error_covers_nothing() {
    assert_errors_cover_nothing(
        &root().join("fixtures/choose/empty-update.ideal"),
        &["reference", "explicit"],
    );
}

/// SAT declares bounded coverage; an expression nested past ralloy's limit
/// is an error that covers no trace at all.
#[test]
fn a_sat_resource_error_covers_no_bound() {
    let nested = (0..20).fold("some held".to_owned(), |inner, _| format!("not ({inner})"));
    let source = format!(
        "model DeepNot {{\n\
         enum Member = A | B\n\
         var held: set Member\n\
         init {{ no held }}\n\
         behavior take(m: Member) {{ update {{ held = m }} }}\n\
         invariant Nested {{ {nested} or no held }}\n\
         scope steps = 1\n}}\n"
    );
    let path = std::env::temp_dir().join(format!(
        "idealis-error-coverage-{}-deep-not.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    assert_errors_cover_nothing(&path, &["sat"]);
}

struct Adapter {
    support: Support,
    result: (Coverage, Verdict),
}

impl Checker for Adapter {
    fn name(&self) -> &'static str {
        "custom"
    }
    fn supports(&self, _: &idealis_model::Model, _: &Question) -> Support {
        self.support.clone()
    }
    fn answer(&self, _: &idealis_model::Model, question: &Question, _: Budget) -> Answer {
        Answer {
            question: question.name.clone(),
            checker: "custom",
            verdict: self.result.1.clone(),
            coverage: self.result.0,
            depth: None,
            args: serde_json::Map::new(),
            lacking: Vec::new(),
            detail: Some("custom failure".into()),
            diagnostics: Vec::new(),
            lasso: None,
            trace: None,
        }
    }
}

fn bank() -> idealis_model::Model {
    let legacy = include_str!("../../../fixtures/rcheck/ir-compat/pkl-bank-v1.json");
    idealis_check::ir::parse(legacy).unwrap().0
}

fn custom(support: Coverage, result: (Coverage, Verdict)) -> Answer {
    let adapter = Adapter {
        support: Support::Yes(support),
        result,
    };
    let report = check_with(
        &bank(),
        "Rich",
        &Selection::Named("custom".into()),
        Budget::default(),
        &[&adapter],
    )
    .unwrap();
    report.answers[0].clone()
}

#[test]
fn an_adapter_error_covers_nothing_whatever_coverage_it_declares() {
    for declared in [Coverage::Complete, Coverage::Bounded { steps: 2 }] {
        // An adapter that fails may say so with the coverage it declared, or
        // with none; either way the answer covers nothing.
        for given in [declared, Coverage::None] {
            let answer = custom(declared, (given, Verdict::Error));
            assert_eq!(answer.verdict, Verdict::Error, "{declared:?} {given:?}");
            assert_eq!(answer.coverage, Coverage::None, "{declared:?} {given:?}");
            assert_eq!(answer.detail.as_deref(), Some("custom failure"));
            assert!(!answer.definite());
        }
    }
}

#[test]
fn an_answer_rejected_for_its_metadata_covers_nothing() {
    for (declared, result) in [
        // Complete coverage where only a bound was declared.
        (
            Coverage::Bounded { steps: 2 },
            (Coverage::Complete, Verdict::Unreachable),
        ),
        // A verdict of the wrong kind of question.
        (Coverage::Complete, (Coverage::Complete, Verdict::Holds)),
        // A definite verdict that claims to cover nothing.
        (Coverage::Complete, (Coverage::None, Verdict::Reachable)),
    ] {
        let answer = custom(declared, result.clone());
        assert_eq!(answer.verdict, Verdict::Error, "{declared:?} {result:?}");
        assert_eq!(answer.coverage, Coverage::None, "{declared:?} {result:?}");
        assert_ne!(answer.detail.as_deref(), Some("custom failure"));
    }
}
