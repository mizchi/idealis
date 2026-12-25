//! `always reachable Name { … }` (#441): whether, from every reachable
//! state, some path leads to a state where the condition holds.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn write(name: &str, extension: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "always-reachable-{name}-{}.{extension}",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    path
}

fn quest() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/always-reachable/quest.ideal")
}

/// The answer of one checker to a question of a model without configs.
fn answer(path: &Path, question: &str, checker: &str, extra: &[&str]) -> Value {
    let mut args = vec![
        path.to_str().unwrap(),
        "--checker",
        checker,
        "--question",
        question,
    ];
    args.extend(extra);
    let (_, stdout, stderr) = run(&args);
    let report: Value =
        serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}\n{stdout}"));
    report[0]["answers"][0].clone()
}

/// A model of one integer with the behaviors given; `goal` is asked for.
fn counter(name: &str, behaviors: &str, goal: &str) -> PathBuf {
    write(
        name,
        "ideal",
        &format!(
            "model Counter {{\n  var n: one Nat\n  var broken: one Bool\n  \
             init {{ n = 0, broken = false }}\n  {behaviors}\n  \
             always reachable Goal {{ {goal} }}\n  scope Int = 0..3\n}}\n"
        ),
    )
}

const BOTH: [&str; 2] = ["reference", "explicit"];

#[test]
fn both_graph_checkers_find_the_first_state_without_a_path_to_the_condition() {
    let path = quest();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let row = |config: &str, question: &str| {
        report
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["config"] == config && row["question"] == question)
            .unwrap_or_else(|| panic!("{config} {question}: {stdout}"))
    };
    for (config, verdict, depth, detail) in [
        (
            "broke",
            "violated",
            json!(1),
            json!("2 of the states found have no path to the condition"),
        ),
        ("earns", "holds", Value::Null, Value::Null),
    ] {
        let row = row(config, "Winnable");
        let answers = row["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 2, "{row}");
        for (answer, checker) in answers.iter().zip(BOTH) {
            assert_eq!(answer["checker"], checker, "{row}");
            assert_eq!(answer["verdict"], verdict, "{row}");
            assert_eq!(answer["depth"], depth, "{row}");
            assert_eq!(answer["detail"], detail, "{row}");
            assert_eq!(answer["coverage"], json!({"kind": "complete"}), "{row}");
        }
        for (checker, reason) in [
            (
                "sat",
                "the SAT lowering does not compile always reachable properties",
            ),
            ("rprob", "rprob does not answer always reachable properties"),
        ] {
            let refused = row["unsupported"]
                .as_array()
                .unwrap()
                .iter()
                .find(|refused| refused["checker"] == checker)
                .unwrap_or_else(|| panic!("{checker}: {row}"));
            assert_eq!(refused["reason"], reason);
        }
    }
    // Neither the property nor its refusals keep the other checkers from
    // the model's other questions, and those say nothing of the trap.
    for config in ["broke", "earns"] {
        let win = row(config, "Win");
        assert_eq!(win["answers"].as_array().unwrap().len(), 4, "{win}");
        assert_eq!(win["disagreement"], false, "{win}");
        for answer in win["answers"].as_array().unwrap() {
            assert_eq!(answer["verdict"], "reachable", "{win}");
        }
        for answer in row(config, "Stuck")["answers"].as_array().unwrap() {
            assert_eq!(answer["verdict"], "holds", "{config}");
        }
    }
}

#[test]
fn a_trap_that_contradicts_the_expectation_fails_the_run() {
    let source = std::fs::read_to_string(quest()).unwrap();
    let expected = source.replace(" expect { Winnable violated }", "");
    assert_ne!(expected, source);
    let path = write("expects", "ideal", &expected);
    let (code, _, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("broke: Winnable: expected holds, checker reference returned violated"),
        "{stderr}"
    );
    std::fs::remove_file(path).unwrap();
}

/// A path need not be taken: neither fairness nor a run that never leaves a
/// loop matters, and the condition must be reachable again after it held.
#[test]
fn only_the_existence_of_a_path_counts() {
    // A run may wait for ever, yet 2 is always one path away.
    let waits = "behavior wait() { update { n = n } }\n  \
                 behavior up() { guard { n < 2 } update { n = n + 1 } }";
    let path = counter("waits", waits, "n = 2");
    for checker in BOTH {
        assert_eq!(answer(&path, "Goal", checker, &[])["verdict"], "holds");
    }
    std::fs::remove_file(path).unwrap();
    // The condition held at first and never holds again.
    let once = counter("once", waits, "n = 0");
    for checker in BOTH {
        let answer = answer(&once, "Goal", checker, &[]);
        assert_eq!(
            (&answer["verdict"], &answer["depth"]),
            (&json!("violated"), &json!(1)),
            "{answer}"
        );
    }
    std::fs::remove_file(once).unwrap();
    // A way back through a longer cycle.
    let cycle = counter(
        "cycle",
        "behavior next() { update { n = if { n = 3 } then 0 else n + 1 } }",
        "n = 0",
    );
    for checker in BOTH {
        assert_eq!(answer(&cycle, "Goal", checker, &[])["verdict"], "holds");
    }
    std::fs::remove_file(cycle).unwrap();
    // No state meets the condition: the initial one is a counterexample.
    let never = counter("never", waits, "n = 3");
    for checker in BOTH {
        let answer = answer(&never, "Goal", checker, &[]);
        assert_eq!(
            (&answer["verdict"], &answer["depth"]),
            (&json!("violated"), &json!(0)),
            "{answer}"
        );
    }
    std::fs::remove_file(never).unwrap();
}

/// What lies past a step out of `scope Int`, or past an update that breaks a
/// declaration, is not searched. A state with such a step may reach the
/// condition; a state whose every path was searched cannot.
#[test]
fn a_search_that_is_not_complete_answers_only_what_it_saw() {
    let up = "behavior up() { guard { not broken } update { n = n + 1 } }";
    let fall = "behavior fall() { guard { n = 1 } update { broken = true } }";
    let breaks = "behavior lose() { guard { n = 1, not broken } update { n = none } }";
    for (name, behaviors, verdict, depth, diagnostic) in [
        // The condition may hold beyond the scope.
        ("exit", up.to_owned(), "unknown", None, Some("scope_exit")),
        // `broken` stops `up`, whatever the scope is.
        ("trap", format!("{up}\n  {fall}"), "violated", Some(2), None),
        (
            "breaks",
            format!("{breaks}\n  behavior first() {{ guard {{ n = 0 }} update {{ n = 1 }} }}"),
            "unknown",
            None,
            Some("declaration_violation"),
        ),
    ] {
        let path = counter(name, &behaviors, "n = 7");
        for checker in BOTH {
            let answer = answer(&path, "Goal", checker, &[]);
            assert_eq!(answer["verdict"], verdict, "{name}: {answer}");
            assert_eq!(answer["depth"].as_u64(), depth, "{name}: {answer}");
            assert_eq!(
                answer["diagnostics"][0]["kind"].as_str(),
                diagnostic,
                "{name}: {answer}"
            );
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn a_bound_never_answers_it() {
    let source = "model Counter {\n  var n: one Nat\n  init { n = 0 }\n  \
                  behavior tick() { update { n = n + 1 } }\n  \
                  invariant NonNeg { n >= 0 }\n  \
                  always reachable Two { n = 2 }\n  scope Int = 0..2, steps = 2\n}\n";
    let path = write("steps", "ideal", source);
    for checker in BOTH {
        let bounded = answer(&path, "NonNeg", checker, &[]);
        assert_eq!(bounded["verdict"], "holds", "{bounded}");
        let whole = answer(&path, "Two", checker, &[]);
        assert_eq!(whole["verdict"], "unknown", "{whole}");
        assert_eq!(whole["coverage"], json!({"kind": "complete"}), "{whole}");
    }
    std::fs::remove_file(path).unwrap();
    // A state left unsearched by the budget may lead anywhere.
    for checker in BOTH {
        let answer = answer(
            &quest(),
            "Winnable",
            checker,
            &["--config", "broke", "--max-states", "3"],
        );
        assert_eq!(answer["verdict"], "unknown", "{answer}");
        assert_eq!(answer["diagnostics"][0]["resource"], "states", "{answer}");
    }
}

#[test]
fn a_model_without_an_initial_state_is_empty() {
    let path = write(
        "empty",
        "ideal",
        "model Empty {\n  var n: one Nat\n  init { n = 0, n = 1 }\n  \
         behavior stay() { update { n = n } }\n  always reachable Zero { n = 0 }\n  \
         scope Int = 0..1\n}\n",
    );
    for checker in BOTH {
        assert_eq!(answer(&path, "Zero", checker, &[])["verdict"], "empty");
    }
    std::fs::remove_file(path).unwrap();
}

/// A condition that fails to evaluate in some state gives no verdict, but a
/// state that cannot reach it whatever its value there is still one (#320).
#[test]
fn a_condition_that_fails_to_evaluate_is_an_error() {
    let source = |behaviors: &str| {
        format!(
            "model Fails {{\n  enum Item = A | B\n  var n: one Nat\n  var items: set Item\n  \
             init {{ n = 0, items = Item }}\n  {behaviors}\n  \
             always reachable Goal {{ choose(i: items) = A, n = 3 }}\n  \
             scope Int = 0..3\n}}\n"
        )
    };
    let empties = "behavior take() { guard { n < 2 } update { n = 2, items = none } }";
    let path = write("fails", "ideal", &source(empties));
    for checker in BOTH {
        let answer = answer(&path, "Goal", checker, &[]);
        assert_eq!(answer["verdict"], "error", "{answer}");
        assert_eq!(
            answer["diagnostics"][0]["kind"], "evaluation_error",
            "{answer}"
        );
    }
    std::fs::write(
        &path,
        source(&format!(
            "{empties}\n  behavior first() {{ guard {{ n = 0 }} update {{ n = 1 }} }}\n  \
             behavior stop() {{ guard {{ n = 0 }} update {{ n = 3, items = B }} }}"
        )),
    )
    .unwrap();
    for checker in BOTH {
        let answer = answer(&path, "Goal", checker, &[]);
        assert_eq!(
            (&answer["verdict"], &answer["depth"]),
            (&json!("violated"), &json!(1)),
            "{answer}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_ir_keeps_the_property() {
    let quest = quest();
    for config in ["broke", "earns"] {
        let (code, ir, stderr) = run(&[
            "generate",
            quest.to_str().unwrap(),
            "ir",
            "--config",
            config,
        ]);
        assert_eq!(code, Some(0), "{stderr}");
        let parsed: Value = serde_json::from_str(&ir).unwrap();
        let check = parsed["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["name"] == "Winnable")
            .unwrap();
        assert_eq!(check["kind"], "always_reachable");
        let file = write(&format!("ir-{config}"), "json", &ir);
        for checker in BOTH {
            assert_eq!(
                answer(&file, "Winnable", checker, &[]),
                answer(&quest, "Winnable", checker, &["--config", config]),
                "{config}"
            );
        }
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn the_witness_is_the_path_into_the_trap() {
    let path = quest();
    let path = path.to_str().unwrap();
    let (code, stdout, stderr) =
        run(&["witness", path, "Winnable", "--config", "broke", "--states"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "violated");
    assert_eq!(report["trace"]["commands"], json!([{"kind": "spend"}]));
    assert_eq!(
        report["trace"]["finalState"],
        json!({"gold": 1, "won": false})
    );
    let (code, stdout, _) = run(&["witness", path, "Winnable", "--config", "earns"]);
    assert_eq!(code, Some(0), "{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "holds");
    assert!(report["trace"].is_null());
    let (code, _, stderr) = run(&[
        "witness",
        path,
        "Winnable",
        "--config",
        "broke",
        "--checker",
        "rprob",
    ]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("rprob does not answer always reachable properties"),
        "{stderr}"
    );
}

#[test]
fn the_checkers_that_answer_it_are_known_before_a_search() {
    let path = quest();
    let (code, stdout, stderr) =
        run(&["capabilities", path.to_str().unwrap(), "--config", "earns"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let row = report["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["question"]["name"] == "Winnable")
        .unwrap();
    assert_eq!(row["question"]["kind"], "always_reachable");
    let supported: Vec<_> = row["checkers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|checker| checker["status"] == "supported")
        .map(|checker| checker["checker"].as_str().unwrap())
        .collect();
    assert_eq!(supported, BOTH);
    assert_eq!(row["rprobWitness"]["status"], "unsupported");
}

/// Each instance of a part asks it of the whole composed model.
#[test]
fn a_part_exports_it() {
    let directory =
        std::env::temp_dir().join(format!("always-reachable-part-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("door.ideal"),
        "export model Door {\n  var open: one Bool\n  var jammed: one Bool\n  \
         init { not open, not jammed }\n\n  \
         export behavior swing() {\n    guard { not jammed }\n    \
         update { open = if { open } then false else true }\n  }\n\n  \
         export behavior jam() {\n    guard { not open }\n    \
         update { jammed = true }\n  }\n\n  \
         export always reachable CanOpen expect violated { open }\n  \
         export unchecked always reachable CanClose { not open }\n}\n",
    )
    .unwrap();
    let path = directory.join("house.ideal");
    std::fs::write(
        &path,
        "model House {\n  import { Door } from \"./door.ideal\"\n}\n\
         instance front = Door\ninstance back = Door\n\
         config both { scope Int = 0..1, checks { front.CanOpen, back.CanOpen, front.CanClose } }\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    for (question, verdict) in [
        ("front_CanOpen", "violated"),
        ("back_CanOpen", "violated"),
        ("front_CanClose", "holds"),
    ] {
        let row = report
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["question"] == question)
            .unwrap_or_else(|| panic!("{question}: {stdout}"));
        let answers = row["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 2, "{row}");
        for answer in answers {
            assert_eq!(answer["verdict"], verdict, "{row}");
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// The formatter starts a statement at it, also under a derive whose value
/// goes on over several lines.
#[test]
fn the_formatter_starts_a_line_with_it() {
    let source = "model M {\n  var n: one Nat\n  init { n = 0 }\n  \
                  derive near =\n    let a = n + 1\n    a < 2\n      always reachable Near { near }\n  \
                  scope Int = 0..1\n}\n";
    let path = write("format", "ideal", source);
    let (code, _, stderr) = run(&["fmt", path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}");
    let formatted = std::fs::read_to_string(&path).unwrap();
    assert!(
        formatted.contains("\n  always reachable Near { near }\n"),
        "{formatted}"
    );
    std::fs::remove_file(path).unwrap();
}

/// The states `unless { … }` holds in are not asked about (#442).
#[test]
fn a_state_left_out_is_no_trap() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/always-reachable/defeat.ideal");
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let without = |count: usize| {
        json!(format!(
            "{count} of the states found have no path to the condition"
        ))
    };
    for (config, question, verdict, depth, detail) in [
        (
            "trap",
            "Winnable",
            "violated",
            json!(1),
            json!(
                "2 of the states found have no path to the condition, not counting those `unless` leaves out"
            ),
        ),
        ("trap", "WinnableEvenLost", "violated", json!(1), without(5)),
        ("trap", "Ends", "holds", Value::Null, Value::Null),
        ("fixed", "Winnable", "holds", Value::Null, Value::Null),
        (
            "fixed",
            "WinnableEvenLost",
            "violated",
            json!(1),
            without(3),
        ),
        ("fixed", "Ends", "holds", Value::Null, Value::Null),
    ] {
        let row = report
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["config"] == config && row["question"] == question)
            .unwrap_or_else(|| panic!("{config} {question}: {stdout}"));
        let answers = row["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 2, "{row}");
        for answer in answers {
            assert_eq!(answer["verdict"], verdict, "{row}");
            assert_eq!(answer["depth"], depth, "{row}");
            assert_eq!(answer["detail"], detail, "{row}");
        }
    }
    let (code, stdout, stderr) = run(&[
        "witness",
        path.to_str().unwrap(),
        "Winnable",
        "--config",
        "trap",
    ]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["trace"]["commands"], json!([{"kind": "spend"}]));
}

/// Only which states are asked about changes: a path to the condition, and
/// the trace to a trap, may pass a state left out.
#[test]
fn a_state_left_out_can_still_be_passed() {
    let step = |from: i64, to: i64| {
        format!("behavior s{from}{to}() {{ guard {{ n = {from} }} update {{ n = {to} }} }}\n  ")
    };
    // 0 -> 1 -> 2: the way to 2 leads through 1. From 3 there is none.
    let through = step(0, 1) + &step(1, 2);
    let past = through.clone() + &step(1, 3);
    for (name, behaviors, goal, verdict, depth) in [
        ("through", &through, "n = 2 } unless { n = 1", "holds", None),
        // 0 and 1 reach 2, and 3 is asked about.
        ("past", &past, "n = 2 } unless { n = 1", "violated", Some(2)),
        ("left", &past, "n = 2 } unless { n = 3", "holds", None),
        // Every state is left out.
        ("all", &past, "n = 7 } unless { n >= 0", "holds", None),
        // The initial state is left out, the next one is not.
        (
            "first",
            &past,
            "n = 7 } unless { n = 0",
            "violated",
            Some(1),
        ),
    ] {
        let path = counter(name, behaviors, goal);
        for checker in BOTH {
            let answer = answer(&path, "Goal", checker, &[]);
            assert_eq!(answer["verdict"], verdict, "{name}: {answer}");
            assert_eq!(answer["depth"].as_u64(), depth, "{name}: {answer}");
        }
        std::fs::remove_file(path).unwrap();
    }
}

/// `unless` is read only in a state without a path to the condition, as a
/// deadlock's is only in a stuck one. Where it fails to evaluate, whether
/// the state is asked about is not known (#320).
#[test]
fn an_unless_condition_that_fails_to_evaluate_is_an_error_only_where_it_is_read() {
    let source = |behaviors: &str| {
        format!(
            "model Fails {{\n  enum Item = A | B\n  var n: one Nat\n  var items: set Item\n  \
             init {{ n = 0, items = Item }}\n  {behaviors}\n  \
             always reachable Goal {{ n = 3 }} unless {{ choose(i: items) = A }}\n  \
             scope Int = 0..3\n}}\n"
        )
    };
    let empties = "behavior take() { guard { n = 0 } update { n = 1, items = none } }";
    let path = write("unless-fails", "ideal", &source(empties));
    for checker in BOTH {
        let answer = answer(&path, "Goal", checker, &[]);
        assert_eq!(answer["verdict"], "error", "{answer}");
        assert_eq!(
            answer["diagnostics"][0]["kind"], "evaluation_error",
            "{answer}"
        );
    }
    // The state with no items has a path to the condition.
    let reaches = format!("{empties}\n  behavior end() {{ guard {{ n = 1 }} update {{ n = 3 }} }}");
    std::fs::write(&path, source(&reaches)).unwrap();
    for checker in BOTH {
        assert_eq!(answer(&path, "Goal", checker, &[])["verdict"], "holds");
    }
    // A trap where it is false is one, whatever it is elsewhere.
    let other = format!(
        "{empties}\n  behavior stop() {{ guard {{ n = 0 }} update {{ n = 2, items = B }} }}"
    );
    std::fs::write(&path, source(&other)).unwrap();
    for checker in BOTH {
        let answer = answer(&path, "Goal", checker, &[]);
        assert_eq!(
            (&answer["verdict"], &answer["depth"]),
            (&json!("violated"), &json!(1)),
            "{answer}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

/// A search that is not complete still answers only what it saw.
#[test]
fn a_state_left_out_does_not_complete_a_search() {
    let up = "behavior up() { update { n = n + 1 } }";
    let path = counter("unless-exit", up, "n = 7 } unless { n = 3");
    for checker in BOTH {
        let answer = answer(&path, "Goal", checker, &[]);
        assert_eq!(answer["verdict"], "unknown", "{answer}");
        assert_eq!(answer["diagnostics"][0]["kind"], "scope_exit", "{answer}");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_ir_keeps_the_states_left_out() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/always-reachable/defeat.ideal");
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir", "--config", "trap"]);
    assert_eq!(code, Some(0), "{stderr}");
    let mut parsed: Value = serde_json::from_str(&ir).unwrap();
    let has_unless = |name: &str| {
        let checks = parsed["checks"].as_array().unwrap();
        let check = checks.iter().find(|check| check["name"] == name).unwrap();
        check.get("unless").is_some()
    };
    assert!(has_unless("Winnable"));
    assert!(!has_unless("WinnableEvenLost"));
    let file = write("ir-unless", "json", &ir);
    for checker in BOTH {
        assert_eq!(
            answer(&file, "Winnable", checker, &[]),
            answer(&path, "Winnable", checker, &["--config", "trap"]),
        );
    }
    // No other kind of check has the field.
    for check in parsed["checks"].as_array_mut().unwrap() {
        if check["name"] == "Winnable" {
            check["kind"] = json!("invariant");
        }
    }
    std::fs::write(&file, parsed.to_string()).unwrap();
    let (code, _, stderr) = run(&[file.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Winnable: only an always reachable property has unless"),
        "{stderr}"
    );
    std::fs::remove_file(file).unwrap();
}

/// The names in `unless` are the instance's own.
#[test]
fn a_part_exports_it_with_the_states_left_out() {
    let directory =
        std::env::temp_dir().join(format!("always-reachable-unless-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("door.ideal"),
        "export model Door {\n  var open: one Bool\n  var jammed: one Bool\n  \
         init { not open, not jammed }\n\n  \
         export behavior swing() {\n    guard { not jammed }\n    \
         update { open = if { open } then false else true }\n  }\n\n  \
         export behavior jam() {\n    guard { not open }\n    \
         update { jammed = true }\n  }\n\n  \
         export always reachable CanOpen { open } unless { jammed }\n  \
         export always reachable Either { open }\n    unless { jammed }\n}\n",
    )
    .unwrap();
    let path = directory.join("house.ideal");
    std::fs::write(
        &path,
        "model House {\n  import { Door } from \"./door.ideal\"\n}\n\
         instance front = Door\ninstance back = Door\nscope Int = 0..1\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    for question in ["front_CanOpen", "back_CanOpen", "back_Either"] {
        let row = report
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["question"] == question)
            .unwrap_or_else(|| panic!("{question}: {stdout}"));
        for answer in row["answers"].as_array().unwrap() {
            assert_eq!(answer["verdict"], "holds", "{row}");
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_formatter_keeps_unless_with_its_property() {
    let source = "model M {\n  var n: one Nat\n  init { n = 0 }\n  \
                  behavior up() { guard { n < 1 } update { n = n + 1 } }\n  \
                  always reachable Near { n = 1 } unless { n = 0 }\n  \
                  always reachable Far { n = 1 }\n  unless { n = 0 }\n  \
                  deadlock Stuck expect violated\n  unless Low { n = 0 } { n < 1 } { n = 1 }\n  \
                  scope Int = 0..1\n}\n";
    let path = write("format-unless", "ideal", source);
    let (code, _, stderr) = run(&["fmt", path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}");
    let formatted = std::fs::read_to_string(&path).unwrap();
    assert!(
        formatted.contains("\n  always reachable Near { n = 1 } unless { n = 0 }\n"),
        "{formatted}"
    );
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    std::fs::remove_file(path).unwrap();
}

fn airlock() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/always-reachable/airlock.ideal")
}

/// The one answer both graph checkers give, but for its `checker`.
fn agreed(path: &Path, question: &str, extra: &[&str]) -> Value {
    let [mut first, mut second] = BOTH.map(|checker| answer(path, question, checker, extra));
    first["checker"].take();
    second["checker"].take();
    assert_eq!(first, second, "{question}");
    first
}

/// A property with parameters (#443) is asked of each of their values.
#[test]
fn each_value_of_a_parameter_needs_its_own_path() {
    let path = airlock();
    for config in ["works", "jams"] {
        for question in ["Opens", "OpensUnlessJammed", "SomeOpen"] {
            let answer = agreed(&path, question, &["--config", config]);
            if (config, question) == ("jams", "Opens") {
                assert_eq!(answer["verdict"], "violated", "{answer}");
                assert_eq!(answer["depth"], 2, "{answer}");
                assert_eq!(answer["args"], json!({"d": "Inner"}), "{answer}");
                assert_eq!(
                    answer["detail"],
                    "with d = Inner, 2 of the states found have no path to the condition; \
                     1 of the 2 values of d has such a state"
                );
            } else {
                assert_eq!(answer["verdict"], "holds", "{config}: {answer}");
                assert!(answer.get("args").is_none(), "{answer}");
            }
        }
        // A condition on all the values at once is another question.
        let all = agreed(&path, "AllOpen", &["--config", config]);
        assert_eq!(all["verdict"], "violated", "{all}");
        assert!(all.get("args").is_none(), "{all}");
    }
}

#[test]
fn the_witness_names_the_value_without_a_path() {
    let path = airlock();
    let path = path.to_str().unwrap();
    let (code, stdout, stderr) = run(&["witness", path, "Opens", "--config", "jams"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["args"], json!({"d": "Inner"}), "{report}");
    assert_eq!(
        report["trace"]["commands"],
        json!([{"kind": "openDoor", "d": "Inner"}, {"kind": "closeDoor", "d": "Inner"}])
    );
    let (code, stdout, stderr) = run(&["witness", path, "Opens", "--config", "works"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "holds");
    assert!(report.get("args").is_none(), "{report}");
}

/// The counterexample has the fewest steps over all values, and among these
/// the first value in the order of the parameters' types.
#[test]
fn the_nearest_state_and_then_the_first_value_is_shown() {
    let source = |property: &str| {
        format!(
            "model Lost {{\n  entity Item {{ A, B, C }}\n  enum Side = Left | Right\n  \
             var gone: set Item\n  var n: one Nat\n  init {{ gone = none, n = 0 }}\n  \
             behavior step() {{ guard {{ n < 2 }} update {{ n = n + 1 }} }}\n  \
             behavior loseA() {{ guard {{ n = 2 }} update {{ gone = gone + A }} }}\n  \
             behavior loseLater(i: Item) {{ guard {{ n = 1, i != A }} update {{ gone = gone + i }} }}\n  \
             {property}\n  scope Int = 0..2\n}}\n"
        )
    };
    let path = write(
        "nearest",
        "ideal",
        &source("always reachable Kept(i: Item) { i not in gone }"),
    );
    let answer = agreed(&path, "Kept", &[]);
    assert_eq!(answer["depth"], 2, "{answer}");
    assert_eq!(answer["args"], json!({"i": "B"}), "{answer}");
    assert!(
        (answer["detail"].as_str().unwrap())
            .ends_with("; 3 of the 3 values of i have such a state"),
        "{answer}"
    );
    // The last parameter varies fastest.
    let pairs = "always reachable Kept(s: Side, i: Item) { i not in gone or s = Left }";
    std::fs::write(&path, source(pairs)).unwrap();
    let answer = agreed(&path, "Kept", &[]);
    assert_eq!(answer["args"], json!({"s": "Right", "i": "B"}), "{answer}");
    let detail = answer["detail"].as_str().unwrap();
    assert!(detail.starts_with("with s = Right, i = B, "), "{answer}");
    assert!(
        detail.ends_with("; 3 of the 6 values of (s, i) have such a state"),
        "{answer}"
    );
    std::fs::remove_file(path).unwrap();
}

/// One question over the values gives the answer of a model that picks a
/// value at the start and asks about it, and the states of that value.
#[test]
fn it_asks_what_a_constant_for_the_value_would() {
    let source = |constant: &str, property: &str| {
        format!(
            "model Rooms {{\n  entity Room {{ A, B, C }}\n  rel door: Room -> set Room\n  {constant}\n  \
             var at: one Room\n  init {{ at = A }}\n  \
             behavior walk(to: Room) {{ guard {{ to in at.door }} update {{ at = to }} }}\n  \
             {property}\n}}\n"
        )
    };
    let asked = write(
        "asked",
        "ideal",
        &source("", "always reachable Visits(r: Room) { at = r }"),
    );
    let picked = write(
        "picked",
        "ideal",
        &source("rel r: one Room", "always reachable Visits { at = r }"),
    );
    let (asked_answer, picked_answer) = (
        agreed(&asked, "Visits", &[]),
        agreed(&picked, "Visits", &[]),
    );
    for field in ["verdict", "depth", "coverage"] {
        assert_eq!(asked_answer[field], picked_answer[field], "{field}");
    }
    assert_eq!(asked_answer["verdict"], "violated");
    assert_eq!(asked_answer["args"], json!({"r": "B"}));
    std::fs::remove_file(asked).unwrap();
    std::fs::remove_file(picked).unwrap();
}

#[test]
fn a_parameter_ranges_over_every_kind_of_value() {
    let source = |param: &str, condition: &str| {
        format!(
            "model Values {{\n  entity Item {{ A, B }}\n  entity Slot = 1..3\n  \
             data Cell = {{ item: Item, slot: Slot }}\n  \
             var n: one Nat\n  init {{ n = 0 }}\n  \
             behavior up() {{ guard {{ n < 2 }} update {{ n = n + 1 }} }}\n  \
             always reachable Goal(p: {param}) {{ {condition} }}\n  scope Int = -1..3\n}}\n"
        )
    };
    let path = write("values", "ideal", "");
    for (param, condition, args, shown) in [
        ("Slot", "n >= p", json!(3), "p = 3"),
        ("Int", "n = p", json!(-1), "p = -1"),
        ("Nat", "n >= p", json!(3), "p = 3"),
        ("Bool", "p", json!(false), "p = false"),
        (
            "Cell",
            "p.item = A or n >= p.slot",
            json!({"item": "B", "slot": 3}),
            "p = Cell { item: B, slot: 3 }",
        ),
    ] {
        std::fs::write(&path, source(param, condition)).unwrap();
        let answer = agreed(&path, "Goal", &[]);
        assert_eq!(answer["verdict"], "violated", "{param}: {answer}");
        assert_eq!(answer["args"], json!({"p": args}), "{param}: {answer}");
        let detail = answer["detail"].as_str().unwrap();
        assert!(
            detail.starts_with(&format!("with {shown}, ")),
            "{param}: {detail}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

/// Without a value there is nothing to ask.
#[test]
fn a_type_without_values_holds() {
    let path = write(
        "no-values",
        "ideal",
        "model Slots {\n  const last: one Nat\n  entity Slot = 1..last\n  var n: one Nat\n  \
         init { n = 0 }\n  \
         behavior up() { guard { n < 1 } update { n = n + 1 } }\n  \
         always reachable Never(k: Slot) { n = 9 }\n  scope Int = 0..2\n  \
         config empty { last = 0 }\n  config two { last = 2 }\n}\n",
    );
    for (config, verdict) in [("empty", "holds"), ("two", "violated")] {
        let answer = agreed(&path, "Never", &["--config", config]);
        assert_eq!(answer["verdict"], verdict, "{config}: {answer}");
    }
    std::fs::remove_file(path).unwrap();
}

/// A value whose condition fails says nothing of the others: a state
/// without a path for another value is a counterexample, and without one the
/// answer is an error (#320).
#[test]
fn a_condition_that_fails_for_one_value_leaves_the_others() {
    let source = |condition: &str| {
        format!(
            "model Fails {{\n  entity Item {{ A, B }}\n  var kept: Item -> set Item\n  var n: one Nat\n  \
             init {{ kept = A -> A, n = 0 }}\n  \
             behavior up() {{ guard {{ n < 1 }} update {{ n = n + 1 }} }}\n  \
             always reachable Goal(i: Item) {{ {condition} }}\n  scope Int = 0..1\n}}\n"
        )
    };
    let path = write("value-fails", "ideal", &source("choose(k: i.kept) = B"));
    let answer = agreed(&path, "Goal", &[]);
    assert_eq!(answer["verdict"], "violated", "{answer}");
    assert_eq!(answer["args"], json!({"i": "A"}), "{answer}");
    std::fs::write(&path, source("choose(k: i.kept) = A")).unwrap();
    for checker in BOTH {
        let answer = self::answer(&path, "Goal", checker, &[]);
        assert_eq!(answer["verdict"], "error", "{answer}");
        assert_eq!(
            answer["diagnostics"][0]["kind"], "evaluation_error",
            "{answer}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

/// Too many pairs of a state and a value leave this property without an
/// answer, and the model's other questions with theirs.
#[test]
fn too_many_values_stop_only_their_own_question() {
    let path = write(
        "many",
        "ideal",
        "model Many {\n  var n: one Nat\n  init { n = 0 }\n  \
         behavior next() { update { n = if { n < 9 } then n + 1 else 0 } }\n  \
         always reachable Comes(a: Nat, b: Nat) { n = a or n = b }\n  \
         reachable Nine { n = 9 }\n  scope Int = 0..9\n}\n",
    );
    let file = path.to_str().unwrap();
    // Ten states and a hundred values.
    for (limit, verdict) in [("1000", "holds"), ("999", "unknown")] {
        let (code, stdout, stderr) = run(&["witness", file, "Comes", "--max-arguments", limit]);
        let report: Value =
            serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{code:?} {stderr}"));
        assert_eq!(report["verdict"], verdict, "{limit}: {report}");
        assert_eq!(report["complete"], verdict == "holds", "{limit}: {report}");
    }
    assert_eq!(agreed(&path, "Comes", &[])["verdict"], "holds");
    // 4,096 values are the most the explicit checker asks about; the
    // reference one stops where it has judged two million pairs.
    let source = std::fs::read_to_string(&path).unwrap();
    let source = source.replace(
        "b: Nat) { n = a or n = b",
        "b: Nat, c: Nat, d: Nat) { n = a",
    );
    std::fs::write(&path, &source).unwrap();
    let (code, stdout, stderr) = run(&[file, "--checker", "all"]);
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}"));
    assert_eq!(code, Some(0), "{stderr}");
    let row = |question: &str| {
        let rows = report.as_array().unwrap();
        rows.iter().find(|row| row["question"] == question).unwrap()
    };
    let comes = row("Comes");
    assert_eq!(comes["answers"].as_array().unwrap().len(), 1, "{comes}");
    assert_eq!(comes["answers"][0]["verdict"], "holds", "{comes}");
    let refused = comes["unsupported"].as_array().unwrap();
    assert!(
        refused
            .iter()
            .any(|refused| refused["checker"] == "explicit"
                && refused["reason"]
                    == "Comes asks about 10000 values of its parameters; \
                    the TLA+ lowering takes at most 4096"),
        "{comes}"
    );
    assert_eq!(row("Nine")["answers"].as_array().unwrap().len(), 4);
    std::fs::write(&path, source.replace("d: Nat)", "d: Nat, e: Nat, f: Nat)")).unwrap();
    let (_, stdout, _) = run(&[file, "--checker", "reference"]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let answers: Vec<_> = (report.as_array().unwrap().iter())
        .map(|row| (&row["question"], &row["answers"][0]))
        .collect();
    let (_, comes) = answers.iter().find(|(name, _)| *name == "Comes").unwrap();
    assert_eq!(comes["verdict"], "unknown", "{comes}");
    assert_eq!(comes["diagnostics"][0]["kind"], "budget", "{comes}");
    assert_eq!(comes["diagnostics"][0]["resource"], "arguments", "{comes}");
    let (_, nine) = answers.iter().find(|(name, _)| *name == "Nine").unwrap();
    assert_eq!(nine["verdict"], "reachable", "{nine}");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_ir_keeps_the_parameters() {
    let path = airlock();
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir", "--config", "jams"]);
    assert_eq!(code, Some(0), "{stderr}");
    let mut parsed: Value = serde_json::from_str(&ir).unwrap();
    for check in parsed["checks"].as_array().unwrap() {
        let params = match check["name"].as_str().unwrap() {
            "Opens" | "OpensUnlessJammed" => Some(json!([{"name": "d", "sort": "Door"}])),
            _ => None,
        };
        assert_eq!(check.get("params"), params.as_ref(), "{check}");
    }
    let file = write("ir-params", "json", &ir);
    for question in ["Opens", "OpensUnlessJammed"] {
        assert_eq!(
            agreed(&file, question, &[]),
            agreed(&path, question, &["--config", "jams"])
        );
    }
    for check in parsed["checks"].as_array_mut().unwrap() {
        if check["name"] == "Opens" {
            check["kind"] = json!("invariant");
        }
    }
    std::fs::write(&file, parsed.to_string()).unwrap();
    let (code, _, stderr) = run(&[file.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Opens: only an always reachable property takes parameters"),
        "{stderr}"
    );
    std::fs::remove_file(file).unwrap();
}

/// A parameter of a part keeps its written name in every answer. Here the
/// composition renames it: the street has a `c` too.
#[test]
fn a_part_exports_it_with_its_parameters() {
    let directory =
        std::env::temp_dir().join(format!("always-reachable-params-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("lamp.ideal"),
        "export enum Color = Red | Green\n\
         export model Lamp {\n  var light: one Color\n  init { light = Red }\n\n  \
         export behavior turn(to: Color) { guard { light = Red } update { light = to } }\n\n  \
         export always reachable Shows(c: Color) expect violated { light = c }\n}\n",
    )
    .unwrap();
    let path = directory.join("street.ideal");
    std::fs::write(
        &path,
        "model Street {\n  import { Lamp } from \"./lamp.ideal\"\n  \
         var c: one Bool\n  init { not c }\n}\n\
         instance east = Lamp\ninstance west = Lamp\n",
    )
    .unwrap();
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let parsed: Value = serde_json::from_str(&ir).unwrap();
    let ir_path = directory.join("street.ir.json");
    std::fs::write(&ir_path, ir).unwrap();
    for (question, renamed) in [("east_Shows", "east_c"), ("west_Shows", "west_c")] {
        let answer = agreed(&path, question, &[]);
        assert_eq!(answer["verdict"], "violated", "{answer}");
        assert_eq!(answer["depth"], 1, "{answer}");
        assert_eq!(answer["args"], json!({"c": "Red"}), "{answer}");
        let detail = answer["detail"].as_str().unwrap();
        assert!(detail.starts_with("with c = Red, "), "{answer}");
        let checks = parsed["checks"].as_array().unwrap();
        assert_eq!(
            checks
                .iter()
                .find(|check| check["name"] == question)
                .unwrap()["params"],
            json!([{"name": renamed, "sort": "Color", "written": "c"}])
        );
        assert_eq!(agreed(&ir_path, question, &[]), answer);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_formatter_keeps_the_parameters_with_the_name() {
    let source = "model M {\n  enum S = A | B\n  var s: one S\n  init { s = A }\n  \
                  behavior turn(to: S) { update { s = to } }\n      \
                  always reachable Turns(a: S, b: S) { s = a or s = b } unless { a = b }\n}\n";
    let path = write("format-params", "ideal", source);
    let (code, _, stderr) = run(&["fmt", path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stderr}");
    let formatted = std::fs::read_to_string(&path).unwrap();
    assert!(
        formatted.contains(
            "\n  always reachable Turns(a: S, b: S) { s = a or s = b } unless { a = b }\n"
        ),
        "{formatted}"
    );
    assert_eq!(agreed(&path, "Turns", &[])["verdict"], "holds");
    std::fs::remove_file(path).unwrap();
}
