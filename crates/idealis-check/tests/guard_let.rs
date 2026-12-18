//! `let` at the start of `guard` (issue #282): the binding is read in the
//! state before the step, by the rest of the guard, every `when` condition
//! and its include arguments, and the update. Each model is compared with
//! the same model with every binding substituted by hand, in one model and
//! through an instance of a component whose behaviors bind names too.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/guard-let")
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

/// `(verdict, coverage, depth)` of one question under one checker.
fn answer(verdicts: &Verdicts, question: &str, checker: &str) -> (String, String, Option<u64>) {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, depth)| (verdict.clone(), coverage.clone(), *depth))
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

fn deadlock(path: &Path) -> Value {
    let (code, stdout, stderr) =
        run(&["deadlock", path.to_str().unwrap(), "--unless", "TraceDone"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"))
}

fn ir(path: &Path) -> String {
    let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    stdout
}

const PAIRS: [(&str, &str); 2] = [
    ("trace.ideal", "trace-expanded.ideal"),
    (
        "composition/trace.ideal",
        "composition/trace-expanded.ideal",
    ),
];

/// Copies of the fixtures in a fresh directory, with the components, and
/// one text replaced in each copy of the files named.
fn variant(name: &str, files: &[&str], from: &str, to: &str) -> Vec<PathBuf> {
    let directory =
        std::env::temp_dir().join(format!("idealis-guard-let-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for component in ["cap.ideal", "cap-expanded.ideal"] {
        std::fs::copy(
            fixtures().join("composition").join(component),
            directory.join(component),
        )
        .unwrap();
    }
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

#[test]
fn guard_bindings_answer_as_the_hand_substituted_model() {
    for (bound, substituted) in PAIRS {
        let bound = fixtures().join(bound);
        let substituted = fixtures().join(substituted);
        let found = verdicts(&bound);
        assert_eq!(found, verdicts(&substituted), "{}", bound.display());
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(
                answer(&found, "TraceDone", checker),
                ("reachable".into(), "complete".into(), Some(3)),
                "{}",
                bound.display()
            );
        }
        let stuck = deadlock(&bound);
        assert_eq!(stuck["verdict"], "unreachable", "{stuck}");
        assert_eq!(stuck["complete"], true);
        assert_eq!(stuck, deadlock(&substituted));
        assert_eq!(ir(&bound), ir(&substituted), "{}", bound.display());
    }
    let single = verdicts(&fixtures().join("trace.ideal"));
    for checker in ["reference", "explicit", "rprob"] {
        for question in ["SeenWereRead", "DecidedWereRead", "Advances"] {
            assert_eq!(answer(&single, question, checker).0, "holds");
        }
    }
}

#[test]
fn a_trace_that_a_binding_blocks_stops_where_the_hand_substituted_one_does() {
    // Deciding B before reading it: the included guard, which reads the
    // bound handler, stops the trace after its first step.
    let blocked = "Event { kind: Decide, handler: A }";
    for (bound, substituted) in PAIRS {
        let paths = variant(
            &format!("blocked-{}", bound.replace('/', "-")),
            &[bound, substituted],
            blocked,
            "Event { kind: Decide, handler: B }",
        );
        let found = verdicts(&paths[0]);
        assert_eq!(found, verdicts(&paths[1]), "{bound}");
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(answer(&found, "TraceDone", checker).0, "unreachable");
        }
        let stuck = deadlock(&paths[0]);
        assert_eq!(stuck["verdict"], "reachable", "{stuck}");
        assert_eq!(stuck, deadlock(&paths[1]));
    }
}

#[test]
fn a_header_include_cannot_read_a_guard_binding() {
    let paths = variant(
        "header",
        &["trace.ideal"],
        "behavior traceStep() {",
        "behavior traceStep() includes decide(e.handler) {",
    );
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains(
            "traceStep: argument 1 of decide reads e, a binding of traceStep's guard; includes after the parameters are checked before the guard, so include decide in `when { … } includes decide(…)`"
        ),
        "{stderr}"
    );
}

fn branches(path: &Path, action: &str) -> Value {
    let (code, stdout, stderr) = run(&["branches", path.to_str().unwrap(), action]);
    assert_eq!(code, Some(0), "{stderr}");
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"))
}

#[test]
fn a_conditional_in_a_guard_binding_is_a_branch_of_the_update_that_reads_it() {
    let bound = variant(
        "branch",
        &["trace.ideal"],
        "      let h = e.handler\n",
        "      let h = e.handler\n      let step = if { e.kind = Read } then 1 else 1\n",
    );
    let text = std::fs::read_to_string(&bound[0])
        .unwrap()
        .replace("ti = ti + 1\n    }\n  }", "ti = ti + step\n    }\n  }");
    std::fs::write(&bound[0], text).unwrap();
    let substituted = variant(
        "branch-substituted",
        &["trace-expanded.ideal"],
        "      ti = ti + 1\n    }\n  }",
        "      ti = ti + (if { at(trace, ti - 1).kind = Read } then 1 else 1)\n    }\n  }",
    );
    for action in ["traceStep_read", "traceStep_decide"] {
        let mut found = branches(&bound[0], action);
        let mut expected = branches(&substituted[0], action);
        // The branch is located in the binding and names it, as one in an
        // update binding does.
        let branch = found["branches"][0].as_object_mut().unwrap();
        let source = branch.remove("source").unwrap();
        assert!(source.as_str().unwrap().ends_with(":37:18"), "{source}");
        assert_eq!(branch.remove("binding").unwrap(), "step");
        expected["branches"][0]
            .as_object_mut()
            .unwrap()
            .remove("source");
        assert_eq!(found, expected);
    }
}

#[test]
fn a_bound_count_is_checked_by_sat_as_the_count_written_out() {
    let bound = fixtures().join("counts/bound.ideal");
    let found = verdicts(&bound);
    assert_eq!(
        found,
        verdicts(&fixtures().join("counts/substituted.ideal"))
    );
    assert_eq!(answer(&found, "Safe", "sat").0, "holds");
}

#[test]
fn a_derive_of_a_count_is_checked_as_the_count_written_out() {
    // A parameterless derive is not a guard binding, but its count reached
    // the Alloy lowering as a value and the comparison with a literal was
    // refused for lacking an Int scope (#282 review).
    let found = verdicts(&fixtures().join("counts/derive.ideal"));
    assert_eq!(
        found,
        verdicts(&fixtures().join("counts/derive-substituted.ideal"))
    );
    assert_eq!(answer(&found, "Bound", "sat").0, "holds");
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(answer(&found, "Full", checker).0, "reachable");
    }
}
