//! The `.ideal` versions of three TLA+ specifications (plan 0164 S5) give
//! the verdicts, counterexample length and reachable state count that rtlc
//! gives for the originals (`idealis tlc`, recorded in
//! evals/experiments/ideal-rewrite/tla/README.md).
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The rewrite `name`, read through the header upgrade into a temporary
/// file: the sources under evals/experiments are fixed inputs written
/// before `model NAME { … }` was required.
fn model(name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../evals/experiments/ideal-rewrite/tla")
        .join(name);
    let text = idealis_check::project::upgrade_headers(source.to_str().unwrap(), false).unwrap();
    let dir = std::env::temp_dir().join(format!("idealis-tla-rewrites-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn json(args: &[&str]) -> (Option<i32>, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!("{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    });
    (output.status.code(), value)
}

/// A question, its reference verdict and coverage, and the trace depth.
type Row = (String, String, String, Value);

/// Each question's reference answer, with the exit code.
fn answers(path: &Path) -> (Option<i32>, Vec<Row>) {
    let (code, reports) = json(&[path.to_str().unwrap()]);
    let answers = reports
        .as_array()
        .unwrap()
        .iter()
        .map(|report| {
            let answer = &report["answers"][0];
            (
                report["question"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["coverage"]["kind"].as_str().unwrap().to_owned(),
                answer["depth"].clone(),
            )
        })
        .collect();
    (code, answers)
}

fn states(path: &Path) -> usize {
    json(&["generate", path.to_str().unwrap(), "states"])
        .1
        .as_array()
        .unwrap()
        .len()
}

fn row(question: &str, verdict: &str, depth: Value) -> Row {
    (question.into(), verdict.into(), "complete".into(), depth)
}

#[test]
fn die_hard_reaches_four_gallons_in_six_steps() {
    let path = model("die-hard.ideal");
    let (code, answers) = answers(&path);
    assert_eq!(code, Some(0), "NotSolved expects violated: {answers:?}");
    assert_eq!(
        answers,
        [
            row("TypeOK", "holds", Value::Null),
            row("NotSolved", "violated", 6.into()),
            row("Declarations", "holds", Value::Null),
        ]
    );
    assert_eq!(states(&path), 16);
}

#[test]
fn tcommit_with_eight_managers_is_consistent() {
    let path = model("tcommit.ideal");
    let (code, answers) = answers(&path);
    assert_eq!(code, Some(0));
    assert_eq!(
        answers,
        [
            row("TCTypeOK", "holds", Value::Null),
            row("TCConsistent", "holds", Value::Null),
            row("Declarations", "holds", Value::Null),
        ]
    );
    assert_eq!(states(&path), 6816);
}

#[test]
fn channel_keeps_its_type() {
    let path = model("channel.ideal");
    let (code, answers) = answers(&path);
    assert_eq!(code, Some(0));
    assert_eq!(
        answers,
        [
            row("TypeInvariant", "holds", Value::Null),
            row("Declarations", "holds", Value::Null),
        ]
    );
    assert_eq!(states(&path), 8);
}
