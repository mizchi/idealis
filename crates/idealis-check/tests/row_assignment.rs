// `r[k] = e` (#318): replace key `k`'s whole row, also when `e` is empty.
// Every checker gives the same verdicts as for the spelled-out update, and
// `r ++ k -> e`, which keeps the old row when `e` is empty, is rejected.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/row-assignment")
        .join(name)
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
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

/// `(model, question, checker, verdict or "unsupported")`, sorted.
fn check_all(path: &Path) -> Vec<(String, String, String, String)> {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{}: {stderr}\n{stdout}", path.display());
    let report: Value =
        serde_json::from_str(&stdout).unwrap_or_else(|error| panic!("{error}: {stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        let model = entry["model"].as_str().unwrap_or_default().to_owned();
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().into_iter().flatten() {
            out.push((
                model.clone(),
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
            ));
        }
        for answer in entry["unsupported"].as_array().into_iter().flatten() {
            out.push((
                model.clone(),
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                "unsupported".to_owned(),
            ));
        }
    }
    out.sort();
    out
}

const CHECKERS: [&str; 4] = ["explicit", "reference", "rprob", "sat"];

/// Every checker answers each `(model, question)` with the verdict given.
fn expect(path: &Path, expected: &[(&str, &str, &str)]) {
    let all = check_all(path);
    for (model, question, verdict) in expected {
        let answers: Vec<_> = all
            .iter()
            .filter(|(m, q, _, _)| m == model && q == question)
            .map(|(_, _, checker, verdict)| (checker.as_str(), verdict.as_str()))
            .collect();
        let wanted: Vec<_> = CHECKERS
            .iter()
            .map(|checker| (*checker, *verdict))
            .collect();
        assert_eq!(answers, wanted, "{model} {question}: {all:?}");
    }
}

#[test]
fn a_row_assignment_copies_an_empty_set_where_override_keeps_the_old_row() {
    expect(
        &fixture("snapshot.ideal"),
        &[
            ("Row", "ReadCopiesCurrent", "holds"),
            ("Row", "ReadKeepsOtherRows", "holds"),
            ("Workaround", "ReadCopiesCurrent", "holds"),
            ("Workaround", "ReadKeepsOtherRows", "holds"),
            ("KeepWhenEmpty", "ReadCopiesCurrent", "violated"),
            ("KeepWhenEmpty", "ReadKeepsOtherRows", "holds"),
        ],
    );
}

#[test]
fn a_row_assignment_reaches_the_same_states_as_the_spelled_out_update() {
    expect(
        &fixture("same-state.ideal"),
        &[
            ("", "Same", "holds"),
            ("", "TwoRows", "reachable"),
            ("", "BusyMarked", "reachable"),
        ],
    );
}

#[test]
fn the_override_trap_is_rejected_with_the_row_assignment_to_use() {
    let (code, stdout, stderr) = run(&[fixture("trap.ideal").to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("trap.ideal:10:1: Type: snap ++ k -> e keeps k's old row when e is empty; write snap[k] = e"),
        "{stderr}"
    );
}

/// The `then` and `else` verdicts of each branch of `action`, in source order.
fn branch_verdicts(args: &[&str], action: &str) -> Vec<(String, String)> {
    let (code, stdout, stderr) = run(args);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    report["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == action)
        .unwrap_or_else(|| panic!("no {action}: {stdout}"))["branches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|branch| {
            (
                branch["then"]["verdict"].as_str().unwrap().to_owned(),
                branch["else"]["verdict"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_conditional_on_the_right_of_a_row_assignment_is_a_branch() {
    let source = fixture("branch.ideal");
    let source = source.to_str().unwrap();
    let reachable = || ("reachable".to_owned(), "reachable".to_owned());
    assert_eq!(
        branch_verdicts(&["coverage", source], "read"),
        vec![reachable()]
    );
    assert_eq!(
        branch_verdicts(&["coverage", source], "reset"),
        vec![reachable(), reachable()]
    );
    for action in ["bind", "guarded", "keyed", "keyedGuard"] {
        assert_eq!(
            branch_verdicts(&["coverage", source], action),
            vec![reachable()],
            "{action}"
        );
    }

    // The same branches resolve against the IR with its branch map.
    let directory = std::env::temp_dir().join(format!("row-assignment-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let ir = directory.join("branch.json");
    let map = directory.join("branch-map.json");
    for (kind, path) in [("ir", &ir), ("branch-map", &map)] {
        let (code, stdout, stderr) = run(&["generate", source, kind]);
        assert_eq!(code, Some(0), "{stderr}");
        std::fs::write(path, stdout).unwrap();
    }
    let args = [
        "coverage",
        ir.to_str().unwrap(),
        "--branch-map",
        map.to_str().unwrap(),
    ];
    assert_eq!(branch_verdicts(&args, "read"), vec![reachable()]);
    assert_eq!(
        branch_verdicts(&args, "reset"),
        vec![reachable(), reachable()]
    );
    for action in ["bind", "guarded", "keyed", "keyedGuard"] {
        assert_eq!(
            branch_verdicts(&args, action),
            vec![reachable()],
            "{action}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
