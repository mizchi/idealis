use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn deadlock(model: &Path, args: &[&str], code: i32) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg("deadlock")
        .arg(model)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

fn locks(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/model-patterns/worker-locks")
        .join(format!("{name}.project.ideal"))
}

#[test]
fn lock_contention_is_distinct_from_orderly_completion() {
    let ordered = locks("ordered");
    let result = deadlock(&ordered, &["--unless", "BothFinished"], 0);
    assert_eq!(result["verdict"], "unreachable");
    assert_eq!(result["complete"], true);
    assert!(result["trace"].is_null());

    let terminal = deadlock(&ordered, &[], 1);
    assert_eq!(terminal["verdict"], "reachable");
    assert_eq!(terminal["trace"]["commands"].as_array().unwrap().len(), 6);
    assert_eq!(
        terminal["trace"]["finalState"]["finished"],
        serde_json::json!(["Left", "Right"])
    );

    let reversed = locks("reversed");
    let result = deadlock(&reversed, &["--unless", "BothFinished"], 1);
    assert_eq!(result["verdict"], "reachable");
    assert_eq!(result["complete"], true);
    let trace = &result["trace"];
    let acquisition = trace["commands"].as_array().unwrap();
    assert_eq!(acquisition.len(), 2);
    assert_eq!(acquisition[0]["kind"], "acquire");
    assert_eq!(acquisition[1]["kind"], "acquire");
    assert_ne!(acquisition[0]["worker"], acquisition[1]["worker"]);
    assert_eq!(trace["finalState"]["finished"], serde_json::json!([]));
    let result = deadlock(&reversed, &["--max-arguments", "1"], 3);
    assert_eq!(result["verdict"], "unknown");
    assert_eq!(result["diagnostics"][0]["resource"], "arguments");
    let result = deadlock(&reversed, &["--max-states", "1"], 3);
    assert_eq!(result["verdict"], "unknown");
    assert_eq!(result["diagnostics"][0]["resource"], "states");
}

#[test]
fn a_barrier_stalls_when_only_wait_checks_remain() {
    let normal = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/model-patterns/worker-barrier/reuse.ideal");
    let directory =
        std::env::temp_dir().join(format!("rcheck-deadlock-barrier-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let missing_peer = directory.join("missing-peer.ideal");
    let source = std::fs::read_to_string(&normal).unwrap();
    let fault = source.replace(
        "generation != Done worker.rounds = generation",
        "(generation = R1 or worker = Fast) generation != Done worker.rounds = generation",
    );
    assert_ne!(fault, source);
    std::fs::write(&missing_peer, fault).unwrap();

    let result = deadlock(&missing_peer, &["--unless", "EveryonePassed"], 0);
    assert_eq!(result["verdict"], "unreachable");
    let progress = ["--unless", "EveryonePassed", "--ignore-stutter"];
    let result = deadlock(&normal, &progress, 0);
    assert_eq!(result["verdict"], "unreachable");
    let result = deadlock(&missing_peer, &progress, 1);
    assert_eq!(result["verdict"], "reachable");
    assert_eq!(result["complete"], true);
    assert_eq!(result["trace"]["commands"].as_array().unwrap().len(), 5);
    assert_eq!(
        result["trace"]["finalState"],
        serde_json::json!({
            "generation": "R2", "rounds": {"Fast": "R2", "Slow": "R2"},
            "arrived": ["Fast"], "waiting": ["Fast"]
        })
    );
    let result = deadlock(
        &missing_peer,
        &["--ignore-stutter", "--max-arguments", "1"],
        3,
    );
    assert_eq!(result["verdict"], "unknown");
    assert_eq!(result["diagnostics"][0]["resource"], "arguments");
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn deadlock_requires_a_reachable_state_and_a_full_guard_check() {
    let directory = std::env::temp_dir().join(format!("rcheck-deadlock-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let model = directory.join("test.ideal");
    for (body, status, verdict, diagnostic) in [
        ("behavior tick() {}", 0, "unreachable", None),
        ("behavior tick() { guard { false } }", 1, "reachable", None),
        (
            "var flag: one Bool init { not flag }\n\
             behavior flip() { update { flag = if { flag } then false else true } }",
            0,
            "unreachable",
            None,
        ),
        ("init { false }", 3, "empty", None),
        (
            "var n: one Nat init { n = 0 }\nbehavior tick() { update { n = n + 1 } }",
            3,
            "unknown",
            Some("scope_exit"),
        ),
        (
            "var flag: one Bool init { flag }\nbehavior tick() { update { flag = none } }",
            3,
            "unknown",
            Some("declaration_violation"),
        ),
        (
            "var flag: one Bool var n: one Nat init { not flag, n = 0 }\n\
             behavior finish() { guard { not flag } update { flag = true } }\n\
             behavior escape() { guard { not flag } update { n = n + 1 } }",
            1,
            "reachable",
            Some("scope_exit"),
        ),
    ] {
        std::fs::write(
            &model,
            format!("model State {{\n  {body}\n  scope Int = 0..0, steps = 2\n}}"),
        )
        .unwrap();
        let result = deadlock(&model, &[], status);
        assert_eq!(result["verdict"], verdict, "{body}");
        assert_eq!(
            result["diagnostics"][0]["kind"].as_str(),
            diagnostic,
            "{body}"
        );
        if verdict == "reachable" {
            if diagnostic.is_some() {
                assert_eq!(result["complete"], false);
                assert_eq!(
                    result["trace"]["commands"],
                    serde_json::json!([{"kind":"finish"}])
                );
            } else {
                assert_eq!(result["trace"]["commands"], serde_json::json!([]));
            }
        }
        if body == "behavior tick() {}" {
            let progress = deadlock(&model, &["--ignore-stutter"], 1);
            assert_eq!(progress["verdict"], "reachable");
            assert_eq!(progress["trace"]["commands"], serde_json::json!([]));
        } else {
            assert_eq!(deadlock(&model, &["--ignore-stutter"], status), result);
        }
    }

    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg("deadlock")
        .arg(&model)
        .args(["--unless", "Missing"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("no reachable completion condition named Missing")
    );
    std::fs::remove_dir_all(directory).unwrap();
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

/// `(config, question, checker) -> (verdict, depth)`, and the unsupported
/// `(config, question, checker, reason)` of a `--checker all` report.
type Answers = (
    Vec<(String, String, String, String, Option<u64>)>,
    Vec<(String, String, String, String)>,
);

fn answers(stdout: &str) -> Answers {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let entries = match report {
        Value::Array(entries) => entries,
        entry => vec![entry],
    };
    let (mut found, mut unsupported) = (Vec::new(), Vec::new());
    for entry in entries {
        let config = entry["config"].as_str().unwrap_or("").to_owned();
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().unwrap() {
            found.push((
                config.clone(),
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["depth"].as_u64(),
            ));
        }
        for checker in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push((
                config.clone(),
                question.clone(),
                checker["checker"].as_str().unwrap().to_owned(),
                checker["reason"].as_str().unwrap().to_owned(),
            ));
        }
    }
    (found, unsupported)
}

fn trace_replay() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/deadlock/trace-replay.ideal")
}

#[test]
fn a_declared_deadlock_is_checked_in_every_config_by_every_finite_checker() {
    let path = trace_replay();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let (found, unsupported) = answers(&stdout);
    let verdict = |config: &str, question: &str, checker: &str| {
        found
            .iter()
            .find(|row| row.0 == config && row.1 == question && row.2 == checker)
            .map(|row| (row.3.as_str(), row.4))
            .unwrap_or_else(|| panic!("{config} {question} {checker}: {stdout}"))
    };
    for checker in ["reference", "explicit", "rprob"] {
        // The trace replays: its end satisfies `unless`.
        assert_eq!(
            verdict("replays", "TraceStuck", checker),
            ("holds", None),
            "{checker}"
        );
        assert_eq!(
            verdict("reversed", "TraceStuck", checker),
            ("holds", None),
            "{checker}"
        );
        // The second read of A is refused after one step.
        assert_eq!(
            verdict("repeats", "TraceStuck", checker),
            ("violated", Some(1)),
            "{checker}"
        );
        // Without `unless`, the replayed trace's end is a deadlock as well.
        assert_eq!(
            verdict("replays", "Halts", checker),
            ("violated", Some(2)),
            "{checker}"
        );
        assert_eq!(
            verdict("repeats", "Halts", checker),
            ("violated", Some(1)),
            "{checker}"
        );
    }
    for config in ["replays", "repeats", "reversed"] {
        for question in ["TraceStuck", "Halts"] {
            let reason = unsupported
                .iter()
                .find(|row| row.0 == config && row.1 == question && row.2 == "sat")
                .map(|row| row.3.as_str());
            assert_eq!(
                reason,
                Some("the SAT lowering does not compile deadlock properties"),
                "{config} {question}"
            );
        }
    }
}

#[test]
fn a_deadlock_that_contradicts_its_expectation_fails_the_run() {
    let path = trace_replay();
    let text = std::fs::read_to_string(&path).unwrap();
    let directory =
        std::env::temp_dir().join(format!("idealis-deadlock-expect-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let changed = directory.join("trace-replay.ideal");
    let from = "expect { TraceDone unreachable, TraceStuck violated }";
    assert!(text.contains(from));
    std::fs::write(
        &changed,
        text.replace(from, "expect { TraceDone unreachable }"),
    )
    .unwrap();
    let (code, _, stderr) = run(&[changed.to_str().unwrap()]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("repeats: TraceStuck: expected holds"),
        "{stderr}"
    );

    for (from, to, message) in [
        (
            "deadlock Halts expect violated",
            "deadlock Halts expect reachable",
            "Halts: expect needs holds or violated",
        ),
        (
            "TraceStuck violated }",
            "TraceStuck reachable }",
            "TraceStuck",
        ),
        ("unless { ti = 2 }", "unless { ti = A }", ""),
    ] {
        assert!(text.contains(from), "{from}");
        std::fs::write(&changed, text.replace(from, to)).unwrap();
        let (code, _, stderr) = run(&[changed.to_str().unwrap()]);
        assert_eq!(code, Some(2), "{to}: {stderr}");
        assert!(stderr.contains(message), "{to}: {stderr}");
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_deadlock_command_and_the_declared_property_are_the_same_question() {
    let path = trace_replay();
    let path = path.to_str().unwrap();
    for (config, verdict, code) in [
        ("replays", "unreachable", 0),
        ("repeats", "reachable", 1),
        ("reversed", "unreachable", 0),
    ] {
        let (status, stdout, stderr) = run(&[
            "deadlock",
            path,
            "--config",
            config,
            "--unless",
            "TraceDone",
        ]);
        assert_eq!(status, Some(code), "{config}: {stderr}");
        let command: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(command["verdict"], verdict, "{config}");
        assert_eq!(command["complete"], true, "{config}");

        let (status, stdout, stderr) = run(&["witness", path, "TraceStuck", "--config", config]);
        assert_eq!(status, Some(0), "{config}: {stderr}");
        let property: Value = serde_json::from_str(&stdout).unwrap();
        let expected = if verdict == "reachable" {
            "violated"
        } else {
            "holds"
        };
        assert_eq!(property["verdict"], expected, "{config}");
        assert_eq!(property["trace"], command["trace"], "{config}");

        let (status, stdout, stderr) = run(&[
            "witness",
            path,
            "TraceStuck",
            "--config",
            config,
            "--checker",
            "rprob",
        ]);
        assert_eq!(status, Some(0), "{config}: {stderr}");
        let rprob: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(rprob["verdict"], expected, "{config}");
        assert_eq!(rprob["trace"], command["trace"], "{config}");
    }
    let (_, stdout, _) = run(&["witness", path, "TraceStuck", "--config", "repeats"]);
    let property: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        property["trace"]["commands"],
        serde_json::json!([{"kind": "read", "h": "A"}])
    );
    assert_eq!(property["trace"]["finalState"]["ti"], 1);
}

/// The table of `deadlock_requires_a_reachable_state_and_a_full_guard_check`,
/// asked as a declared property: the command's `unreachable` is the
/// property's `holds`, and `reachable` is `violated`.
#[test]
fn every_finite_checker_gives_the_deadlock_command_answer_for_the_property() {
    let directory =
        std::env::temp_dir().join(format!("idealis-deadlock-property-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let model = directory.join("test.ideal");
    for (body, scope) in [
        ("behavior tick() {}", "Int = 0..0"),
        ("behavior tick() { guard { false } }", "Int = 0..0"),
        (
            "var flag: one Bool init { not flag }\n\
             behavior flip() { update { flag = if { flag } then false else true } }",
            "Int = 0..0",
        ),
        ("init { false }", "Int = 0..0"),
        (
            "var n: one Nat init { n = 0 }\nbehavior tick() { update { n = n + 1 } }",
            "Int = 0..0",
        ),
        (
            "var flag: one Bool init { flag }\nbehavior tick() { update { flag = none } }",
            "Int = 0..0",
        ),
        (
            "var flag: one Bool var n: one Nat init { not flag, n = 0 }\n\
             behavior finish() { guard { not flag } update { flag = true } }\n\
             behavior escape() { guard { not flag } update { n = n + 1 } }",
            "Int = 0..0",
        ),
        (
            "entity Worker\nvar done: set Worker init { no done }\n\
             behavior finish(w: Worker) { guard { w not in done } update { done = done + w } }",
            "Worker = 2",
        ),
    ] {
        std::fs::write(
            &model,
            format!("model State {{\n  {body}\n  deadlock Stuck\n  scope {scope}\n}}"),
        )
        .unwrap();
        let path = model.to_str().unwrap();
        let (_, stdout, stderr) = run(&["deadlock", path]);
        let command: Value =
            serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{body}: {stderr}"));
        let expected = match command["verdict"].as_str().unwrap() {
            "reachable" => "violated",
            "unreachable" => "holds",
            other => other,
        };
        let (code, stdout, stderr) = run(&[path, "--checker", "all", "--question", "Stuck"]);
        assert!(matches!(code, Some(0 | 1 | 3)), "{body}: {stderr}");
        let (found, unsupported) = answers(&stdout);
        for checker in ["reference", "explicit", "rprob"] {
            let Some(answer) = found.iter().find(|row| row.2 == checker) else {
                let reason = unsupported.iter().find(|row| row.2 == checker);
                assert!(
                    checker == "rprob" && reason.is_some(),
                    "{body}: {checker} gave no answer: {stdout}"
                );
                continue;
            };
            assert_eq!(answer.3, expected, "{body}: {checker}: {stdout}");
            if expected == "violated" {
                assert_eq!(
                    answer.4,
                    Some(command["trace"]["commands"].as_array().unwrap().len() as u64),
                    "{body}: {checker}"
                );
            }
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_ir_keeps_a_deadlock_property_and_its_condition() {
    let path = trace_replay();
    let directory =
        std::env::temp_dir().join(format!("idealis-deadlock-ir-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for config in ["replays", "repeats"] {
        let (code, ir, stderr) =
            run(&["generate", path.to_str().unwrap(), "ir", "--config", config]);
        assert_eq!(code, Some(0), "{stderr}");
        let parsed: Value = serde_json::from_str(&ir).unwrap();
        let checks = parsed["checks"].as_array().unwrap();
        let stuck = checks
            .iter()
            .find(|check| check["name"] == "TraceStuck")
            .unwrap();
        assert_eq!(stuck["kind"], "deadlock");
        let file = directory.join(format!("{config}.json"));
        std::fs::write(&file, &ir).unwrap();
        // The IR's verdicts are the source's.
        let (_, source, _) = run(&[
            path.to_str().unwrap(),
            "--checker",
            "all",
            "--config",
            config,
        ]);
        let (_, lowered, stderr) = run(&[file.to_str().unwrap(), "--checker", "all"]);
        let strip = |(found, unsupported): Answers| {
            (
                found
                    .into_iter()
                    .map(|row| (row.1, row.2, row.3, row.4))
                    .collect::<Vec<_>>(),
                unsupported
                    .into_iter()
                    .map(|row| (row.1, row.2, row.3))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            strip(answers(&lowered)),
            strip(answers(&source)),
            "{config}: {stderr}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// A depth bound (issue #246) answers an invariant whose complete search
/// leaves the integer scope, but never a deadlock property: the last level's
/// steps are not examined, so a stuck state there would go unseen.
#[test]
fn a_steps_bound_never_answers_a_deadlock_property() {
    let directory =
        std::env::temp_dir().join(format!("idealis-deadlock-steps-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let model = directory.join("counter.ideal");
    std::fs::write(
        &model,
        "model Counter {\nvar n: one Nat\ninit { n = 0 }\n\
         behavior tick() { update { n = n + 1 } }\n\
         invariant NonNeg { n >= 0 }\ndeadlock Stuck\nscope Int = 0..2, steps = 2\n}\n",
    )
    .unwrap();
    let (_, stdout, stderr) = run(&[model.to_str().unwrap(), "--checker", "all"]);
    let (found, _) = answers(&stdout);
    let answer = |question: &str, checker: &str| {
        found
            .iter()
            .find(|row| row.1 == question && row.2 == checker)
            .map(|row| row.3.clone())
            .unwrap_or_else(|| panic!("{question} {checker}: {stderr}\n{stdout}"))
    };
    let report: Value = serde_json::from_str(&stdout).unwrap();
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(answer("NonNeg", checker), "holds", "{checker}");
        assert_eq!(answer("Stuck", checker), "unknown", "{checker}");
        for entry in report.as_array().unwrap() {
            for row in entry["answers"].as_array().unwrap() {
                let expected = if entry["question"] == "Stuck" {
                    serde_json::json!({"kind": "complete"})
                } else {
                    serde_json::json!({"kind": "bounded", "steps": 2})
                };
                if entry["question"] != "Declarations" && row["checker"] == checker {
                    assert_eq!(row["coverage"], expected, "{checker}: {entry}");
                }
            }
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

const WORKER: &str = "export model Worker {
  var done: one Bool
  init { not done }

  export behavior finish() {
    guard { not done }
    update { done = true }
  }

  deadlock Stuck expect violated
  deadlock Finished unless { done }
}\n";

/// A part's deadlock property is renamed into each instance's namespace,
/// like a part's invariant, and asks whether the whole composed model has a
/// state with no enabled step where `unless` is false.
#[test]
fn a_part_deadlock_is_checked_on_the_whole_composed_model() {
    let directory =
        std::env::temp_dir().join(format!("idealis-deadlock-part-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("worker.ideal"), WORKER).unwrap();
    for (name, instances, depth) in [("one", &["solo"][..], 1), ("two", &["left", "right"], 2)] {
        let mut source =
            String::from("model System {\n  import { Worker } from \"./worker.ideal\"\n}\n");
        for instance in instances {
            source.push_str(&format!("instance {instance} = Worker\n"));
        }
        source.push_str(&format!(
            "config base {{ scope Int = 0..1 }} expect {{ {}.Finished holds }}\n",
            instances[0]
        ));
        let path = directory.join(format!("{name}.ideal"));
        std::fs::write(&path, &source).unwrap();
        let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
        assert_eq!(code, Some(0), "{name}: {stderr}\n{stdout}");
        let (found, _) = answers(&stdout);
        for instance in instances {
            for checker in ["reference", "explicit", "rprob"] {
                let verdict = |question: String| {
                    found
                        .iter()
                        .find(|row| row.1 == question && row.2 == checker)
                        .map(|row| (row.3.clone(), row.4))
                        .unwrap_or_else(|| panic!("{name} {question} {checker}: {stdout}"))
                };
                // With two workers, one finished worker is not a deadlock:
                // the other can still step.
                assert_eq!(
                    verdict(format!("{instance}_Stuck")),
                    ("violated".to_owned(), Some(depth)),
                    "{name} {checker}"
                );
                assert_eq!(
                    verdict(format!("{instance}_Finished")),
                    ("holds".to_owned(), None),
                    "{name} {checker}"
                );
            }
        }
        // `instance.Name` in a config's expect names the renamed property.
        std::fs::write(
            &path,
            source.replace(".Finished holds", ".Finished violated"),
        )
        .unwrap();
        let (code, _, stderr) = run(&[path.to_str().unwrap()]);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!(
                "base: {}_Finished: expected violated",
                instances[0]
            )),
            "{name}: {stderr}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
