//! `behavior b(params) includes a(args) { … }` (issue #247): the included
//! behavior's guard and update are conjoined with b's own, in one model and
//! through an instance of an imported component. Each model is compared with
//! the same behavior written out by hand: a trace that replays and a trace
//! that the included guard blocks (the TLA+ trace-validation deadlock).
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/includes")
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

/// `(question, checker, verdict, coverage, depth)` and the unsupported
/// checkers with their reasons.
type Verdicts = (
    Vec<(String, String, String, String, Option<u64>)>,
    Vec<String>,
);

fn verdicts(path: &Path) -> Verdicts {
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

fn deadlock(path: &Path) -> Value {
    let (code, stdout, stderr) =
        run(&["deadlock", path.to_str().unwrap(), "--unless", "TraceDone"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"))
}

/// Copies of the fixtures with one text replaced, in a fresh directory that
/// also holds the imported component.
fn variant(name: &str, files: &[&str], from: &str, to: &str) -> Vec<PathBuf> {
    let directory =
        std::env::temp_dir().join(format!("idealis-includes-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(
        fixtures().join("composition/cap.ideal"),
        directory.join("cap.ideal"),
    )
    .unwrap();
    files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
            assert!(text.contains(from), "{file}: {from}");
            let path = directory.join(Path::new(file).file_name().unwrap());
            std::fs::write(&path, text.replace(from, to)).unwrap();
            path
        })
        .collect()
}

const PAIRS: [(&str, &str); 2] = [
    ("trace.ideal", "trace-expanded.ideal"),
    (
        "composition/trace.ideal",
        "composition/trace-expanded.ideal",
    ),
];

fn verdict<'a>(verdicts: &'a Verdicts, question: &str, checker: &str) -> &'a str {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, _)| {
            assert_eq!(coverage, "complete", "{question}/{checker}");
            verdict.as_str()
        })
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

#[test]
fn a_trace_that_replays_matches_the_hand_expanded_behavior() {
    for (included, expanded) in PAIRS {
        let included = fixtures().join(included);
        let expanded = fixtures().join(expanded);
        let found = verdicts(&included);
        assert_eq!(found, verdicts(&expanded), "{}", included.display());
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(verdict(&found, "TraceDone", checker), "reachable");
        }
        let stuck = deadlock(&included);
        assert_eq!(stuck["verdict"], "unreachable", "{stuck}");
        assert_eq!(stuck["complete"], true);
        assert_eq!(stuck, deadlock(&expanded));
    }
}

#[test]
fn a_trace_that_the_included_guard_blocks_matches_the_hand_expanded_behavior() {
    // The trace reads A twice; read's own guard refuses the second read.
    for (index, (included, expanded)) in PAIRS.into_iter().enumerate() {
        let paths = variant(
            &format!("blocked-{index}"),
            &[included, expanded],
            "ti = 1 implies h = B",
            "ti = 1 implies h = A",
        );
        let found = verdicts(&paths[0]);
        assert_eq!(found, verdicts(&paths[1]), "{included}");
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(verdict(&found, "TraceDone", checker), "unreachable");
        }
        let stuck = deadlock(&paths[0]);
        assert_eq!(stuck["verdict"], "reachable", "{stuck}");
        assert_eq!(stuck["complete"], true);
        let commands = stuck["trace"]["commands"].as_array().unwrap();
        assert_eq!(commands.len(), 1, "{stuck}");
        assert_eq!(commands[0]["kind"], "traceRead");
        assert_eq!(stuck, deadlock(&paths[1]));
    }
}

#[test]
fn the_ir_of_an_include_is_the_hand_expanded_behavior() {
    let ir = |path: PathBuf| {
        let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    assert_eq!(
        ir(fixtures().join("trace.ideal")),
        ir(fixtures().join("trace-expanded.ideal"))
    );
}

#[test]
fn the_including_behavior_cannot_write_the_instance_state_itself() {
    // Only the included instance behavior may write fc's state.
    let paths = variant(
        "owner",
        &["composition/trace.ideal"],
        "update { ti = ti + 1 }",
        "update { ti = ti + 1  fc.count = fc.count + 1 }",
    );
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("fc_count assigned twice"),
        "an own update of a variable the include assigns: {stderr}"
    );
    let paths = variant(
        "owner-reads",
        &["composition/trace.ideal"],
        "includes fc.read(h) {",
        "{",
    );
    let text = std::fs::read_to_string(&paths[0]).unwrap();
    std::fs::write(
        &paths[0],
        text.replace(
            "update { ti = ti + 1 }",
            "update { ti = ti + 1  fc.count = 0 }",
        ),
    )
    .unwrap();
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("traceRead cannot write fc_count"),
        "{stderr}"
    );
}

#[test]
fn an_included_branch_is_covered_under_the_including_behavior() {
    let paths = variant(
        "branches",
        &["trace.ideal"],
        "    count = count + 1\n",
        "    if { h = A } then { count = count + 1 } else { count = count + 1 }\n",
    );
    let path = paths[0].to_str().unwrap();
    let (code, stdout, stderr) = run(&["branches", path, "traceRead"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let branches = report["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 1, "{report}");
    // The branch is located in read, the included behavior.
    assert!(
        branches[0]["source"].as_str().unwrap().ends_with(":15:5"),
        "{report}"
    );
    assert_eq!(branches[0]["then"]["verdict"], "reachable");
    assert_eq!(branches[0]["else"]["verdict"], "reachable");
    let (code, _, stderr) = run(&["branches", path, "read"]);
    assert_ne!(code, Some(0), "read is not a step: {stderr}");
}
