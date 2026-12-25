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
