//! `m.phase'` in an including behavior's update reads the value that the
//! included update gives `m.phase` in the same step (issue #312). The model
//! is compared with the same model that repeats the component's condition.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/includes/primed")
        .join(name)
}

fn run(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "{stderr}\n{stdout}"
    );
    (output.status.code(), stdout)
}

/// `question checker verdict coverage depth`, and the unsupported checkers.
fn verdicts(path: &Path) -> (Vec<String>, Vec<String>) {
    let (code, stdout) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap();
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
fn a_primed_name_records_the_included_change_in_the_same_step() {
    let primed = verdicts(&fixture("root.ideal"));
    assert_eq!(primed, verdicts(&fixture("by-hand.ideal")));
    for checker in ["reference", "explicit", "rprob"] {
        // The record and the phase change in the same step.
        assert!(
            primed
                .0
                .contains(&format!(r#"Reached "{checker}" "reachable" "complete" 2"#)),
            "{primed:?}"
        );
        assert!(
            primed.0.contains(&format!(
                r#"RecordsPhaseTwo "{checker}" "holds" "complete" null"#
            )),
            "{primed:?}"
        );
    }
}

#[test]
fn coverage_reports_each_branch_once_with_the_primed_value_in_place() {
    let (_, stdout) = run(&["coverage", fixture("root.ideal").to_str().unwrap()]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut sources: Vec<&str> = report["actions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|action| action["branches"].as_array().unwrap())
        .map(|branch| branch["source"].as_str().unwrap())
        .map(|source| source.rsplit_once("primed/").unwrap().1)
        .collect();
    sources.sort();
    assert_eq!(
        sources,
        ["root.ideal:12:9", "root.ideal:23:24", "root.ideal:9:7"]
    );
}
