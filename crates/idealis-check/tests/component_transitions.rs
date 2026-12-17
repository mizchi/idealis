//! A component's `transition P on add` judges every root step that includes
//! `c.add` (issue #311). The composition is compared with the same model
//! whose properties are written on the including step by hand.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/includes/transition")
}

/// `(question, checker, verdict, coverage, depth)` and the unsupported
/// checkers with their reasons, with the instance prefix `c_` removed.
fn verdicts(path: &Path) -> (Vec<String>, Vec<String>) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", "all"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap();
        let question = question.strip_prefix("c_").unwrap_or(question);
        for answer in entry["answers"].as_array().unwrap() {
            answers.push(format!(
                "{question} {} {} {} {}",
                answer["checker"], answer["verdict"], answer["coverage"]["kind"], answer["depth"]
            ));
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{question} {} {}",
                skipped["checker"], skipped["reason"]
            ));
        }
    }
    answers.sort();
    unsupported.sort();
    (answers, unsupported)
}

#[test]
fn a_component_transition_judges_the_root_steps_that_include_its_behavior() {
    let composed = verdicts(&fixtures().join("component.ideal"));
    assert_eq!(composed, verdicts(&fixtures().join("by-hand.ideal")));
    assert!(
        composed
            .0
            .contains(&r#"Doubles "reference" "violated" "complete" 1"#.to_owned()),
        "{composed:?}"
    );
    assert!(
        composed
            .0
            .contains(&r#"Adds "explicit" "holds" "complete" null"#.to_owned()),
        "{composed:?}"
    );
}
