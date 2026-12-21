//! `instance fc = Log steps none` / `steps atomicStep` (issue #270): a
//! component behavior that the instance does not list is not a step of the
//! composed model; it runs only through `includes`. Each composition is
//! compared with a hand-written model that never had the behavior as a step.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/includes/steps")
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

/// The verdict and depth of one complete answer.
fn answer(verdicts: &Verdicts, question: &str, checker: &str) -> (String, Option<u64>) {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, depth)| {
            assert_eq!(coverage, "complete", "{question}/{checker}");
            (verdict.clone(), *depth)
        })
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn deadlock(path: &Path) -> Value {
    let (code, stdout, stderr) =
        run(&["deadlock", path.to_str().unwrap(), "--unless", "TraceDone"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"))
}

/// A copy of a fixture with one text replaced, next to the component.
fn variant(name: &str, file: &str, from: &str, to: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("idealis-steps-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(fixtures().join("log.ideal"), directory.join("log.ideal")).unwrap();
    let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
    assert!(text.contains(from), "{file}: {from}");
    let path = directory.join(file);
    std::fs::write(&path, text.replace(from, to)).unwrap();
    path
}

fn rejected(path: &Path) -> String {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "accepted: {stdout}{stderr}");
    stderr
}

#[test]
fn steps_none_matches_a_model_without_the_behavior() {
    let found = verdicts(&fixtures().join("trace.ideal"));
    assert_eq!(found, verdicts(&fixtures().join("trace-expanded.ideal")));
    for checker in CHECKERS {
        // Nothing opens A, so neither the trace nor fc.atomicStep moves.
        assert_eq!(answer(&found, "TraceDone", checker).0, "unreachable");
        assert_eq!(answer(&found, "Opened", checker).0, "unreachable");
    }
    // The deadlock TLC reports: the initial state, with no command.
    let stuck = deadlock(&fixtures().join("trace.ideal"));
    assert_eq!(stuck["verdict"], "reachable", "{stuck}");
    assert_eq!(stuck["complete"], true);
    assert_eq!(stuck["trace"]["commands"], serde_json::json!([]), "{stuck}");
    assert_eq!(stuck, deadlock(&fixtures().join("trace-expanded.ideal")));
}

#[test]
fn listed_steps_stay_steps_and_the_others_run_only_through_includes() {
    let found = verdicts(&fixtures().join("listed.ideal"));
    assert_eq!(found, verdicts(&fixtures().join("listed-expanded.ideal")));
    for checker in CHECKERS {
        assert_eq!(
            answer(&found, "Opened", checker),
            ("reachable".into(), Some(1))
        );
        assert_eq!(
            answer(&found, "TraceDone", checker),
            ("reachable".into(), Some(2))
        );
    }
    let stuck = deadlock(&fixtures().join("listed.ideal"));
    assert_eq!(stuck, deadlock(&fixtures().join("listed-expanded.ideal")));
}

#[test]
fn without_steps_every_component_behavior_is_a_step() {
    let path = variant("all", "trace.ideal", " steps none", "");
    let found = verdicts(&path);
    for checker in CHECKERS {
        assert_eq!(
            answer(&found, "Opened", checker),
            ("reachable".into(), Some(1))
        );
    }
    assert_eq!(deadlock(&path)["verdict"], "unreachable");
}

#[test]
fn the_ir_has_no_action_for_a_behavior_that_is_not_a_step() {
    let ir = |path: PathBuf| {
        let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    for (composed, expanded) in [
        ("trace.ideal", "trace-expanded.ideal"),
        ("listed.ideal", "listed-expanded.ideal"),
    ] {
        assert_eq!(
            ir(fixtures().join(composed)),
            ir(fixtures().join(expanded)),
            "{composed}"
        );
    }
}

#[test]
fn a_behavior_that_is_not_a_step_leaves_the_public_exports() {
    let public = |path: &Path| {
        let (code, stdout, stderr) = run(&[
            "generate",
            path.to_str().unwrap(),
            "typescript-types",
            "--public",
        ]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    assert!(!public(&fixtures().join("trace.ideal")).contains("fc_atomicStep"));
    assert!(public(&fixtures().join("listed.ideal")).contains("fc_atomicStep"));
}

#[test]
fn a_behavior_that_is_not_a_step_cannot_be_named_as_one() {
    let fairness = variant(
        "fairness",
        "trace.ideal",
        "scope Int",
        "fairness weak fc.atomicStep\nscope Int",
    );
    let stderr = rejected(&fairness);
    assert!(
        stderr.contains("fairness refers to fc.atomicStep, which is not a step"),
        "{stderr}"
    );
    let transition = variant(
        "transition",
        "trace.ideal",
        "scope Int",
        "transition Opens on fc.atomicStep { some after(fc.opened) }\nscope Int",
    );
    let stderr = rejected(&transition);
    assert!(
        stderr.contains("transition Opens refers to fc.atomicStep, which is not a step"),
        "{stderr}"
    );
    let path = fixtures().join("trace.ideal");
    let (code, _, stderr) = run(&["branches", path.to_str().unwrap(), "fc_atomicStep"]);
    assert_ne!(code, Some(0), "fc_atomicStep is not a step: {stderr}");
}

#[test]
fn a_steps_clause_names_each_behavior_of_the_component_once() {
    for (name, steps, message) in [
        ("unknown", "steps nope", "Log has no behavior nope"),
        (
            "duplicate",
            "steps atomicStep, atomicStep",
            "steps names atomicStep twice",
        ),
        (
            "none-and-names",
            "steps none, atomicStep",
            "steps none cannot be combined with behavior names",
        ),
        (
            "names-and-none",
            "steps atomicStep, none",
            "steps none cannot be combined with behavior names",
        ),
        ("empty", "steps\n", "expected steps none or behavior names"),
    ] {
        let path = variant(
            name,
            "trace.ideal",
            "Log steps none",
            &format!("Log {steps}"),
        );
        let stderr = rejected(&path);
        assert!(stderr.contains(message), "{name}: {stderr}");
        assert!(stderr.contains("trace.ideal:7:"), "{name}: {stderr}");
    }
}

#[test]
fn the_root_names_an_instance_member_with_a_dot_not_an_underscore() {
    let underscore = variant(
        "underscore",
        "trace.ideal",
        "reachable Opened expect unreachable { some fc.opened }",
        "reachable Opened expect unreachable { some fc_opened }",
    );
    let stderr = rejected(&underscore);
    assert!(
        stderr.contains("write fc.opened in the source; fc_opened is its name in results"),
        "{stderr}"
    );
}
