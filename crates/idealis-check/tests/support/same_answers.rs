//! Two spellings of one model give the same answers: every checker's
//! verdict, coverage and depth, the unsupported checkers with their
//! reasons, and the generated IR and code.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/regular-syntax")
}

pub fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// `(question, checker, verdict, coverage, depth)` and the unsupported
/// checkers with their reasons.
pub type Verdicts = (
    Vec<(String, String, String, String, Option<u64>)>,
    Vec<String>,
);

pub fn verdicts(path: &Path) -> Verdicts {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            answers.push((
                answer["question"].as_str().unwrap().to_owned(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["coverage"]["kind"].as_str().unwrap_or("").to_owned(),
                answer["depth"].as_u64(),
            ));
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{}: {}: {}",
                entry["question"].as_str().unwrap(),
                skipped["checker"].as_str().unwrap(),
                skipped["reason"].as_str().unwrap()
            ));
        }
    }
    answers.sort();
    unsupported.sort();
    (answers, unsupported)
}

/// `(verdict, coverage, depth)` of one question under one checker.
pub fn answer(verdicts: &Verdicts, question: &str, checker: &str) -> (String, String, Option<u64>) {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, depth)| (verdict.clone(), coverage.clone(), *depth))
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

/// The generated code with the model source it embeds, as written or as a
/// JSON string, replaced by `<source>`: only the spelling differs there.
pub fn generated(path: &Path, target: &str) -> String {
    let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), target]);
    assert_eq!(code, Some(0), "{target}: {stderr}");
    let text = std::fs::read_to_string(path).unwrap();
    let source = text.trim_end();
    let quoted = serde_json::to_string(source).unwrap();
    stdout
        .replace(&quoted[1..quoted.len() - 1], "<source>")
        .replace(source, "<source>")
}

/// The generation targets compared between the spellings.
pub const TARGETS: [&str; 6] = ["ir", "rust", "typescript", "go", "moonbit", "schema"];

/// The new spelling `new` answers and generates as the old one `old`.
pub fn same_answers(new: &str, old: &str) -> Verdicts {
    let (new, old) = (fixtures().join(new), fixtures().join(old));
    let found = verdicts(&new);
    assert_eq!(found, verdicts(&old), "{}", new.display());
    for target in TARGETS {
        assert_eq!(
            generated(&new, target),
            generated(&old, target),
            "{target}: {}",
            new.display()
        );
    }
    found
}
