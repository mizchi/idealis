//! A config chooses which checks run (#283): `config NAME { …, checks { A, B } }`.
//! The other checks report `skipped` with the reason `not selected by config
//! NAME`, which is never a pass, a failure or a definite answer.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/configs")
        .join(name)
        .to_string_lossy()
        .into_owned()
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

fn temp(name: &str, text: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "idealis-config-checks-{}-{name}",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

fn selected() -> String {
    fixture("selected-checks.ideal")
}

/// The fixture with one text replaced.
fn variant(name: &str, from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(selected()).unwrap();
    assert!(text.contains(from), "{from}");
    temp(&format!("{name}.ideal"), &text.replace(from, to))
}

/// `(config, question, checker) -> answer` from a JSON report.
fn answers(stdout: &str) -> Vec<(String, String, String, Value)> {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            out.push((
                entry["config"].as_str().unwrap_or("").to_owned(),
                entry["question"].as_str().unwrap().to_owned(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer.clone(),
            ));
        }
    }
    out
}

fn of<'a>(
    answers: &'a [(String, String, String, Value)],
    config: &str,
    question: &str,
) -> Vec<&'a Value> {
    answers
        .iter()
        .filter(|(c, q, ..)| c == config && q == question)
        .map(|(.., answer)| answer)
        .collect()
}

fn assert_skipped(answers: &[&Value], config: &str) {
    assert!(!answers.is_empty(), "no answers");
    for answer in answers {
        assert_eq!(answer["verdict"], "skipped", "{answer}");
        assert_eq!(
            answer["detail"],
            format!("not selected by config {config}"),
            "{answer}"
        );
        assert_eq!(answer["coverage"], json!({"kind": "none"}), "{answer}");
        assert!(answer.get("depth").is_none(), "{answer}");
    }
}

#[test]
fn a_config_runs_only_the_checks_it_selects() {
    let (code, stdout, stderr) = run(&[&selected(), "--checker", "all"]);
    // naive no longer expects NoOverDelivery to fail: it does not check it.
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    let checkers = |config, question| {
        of(&answers, config, question)
            .iter()
            .map(|answer| answer["checker"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for question in ["NoOverDelivery", "AllServed"] {
        assert_skipped(&of(&answers, "naive", question), "naive");
        // Every checker that answers the question elsewhere reports it skipped.
        assert_eq!(
            checkers("naive", question),
            checkers("atomic", question),
            "{question}"
        );
    }
    for question in ["BoundedOverDelivery", "Delivered", "CountsOne"] {
        assert_skipped(&of(&answers, "bound", question), "bound");
    }
    for (config, question, verdict) in [
        ("naive", "BoundedOverDelivery", "holds"),
        ("naive", "Delivered", "reachable"),
        ("naive", "CountsOne", "holds"),
        ("naive", "Declarations", "holds"),
        ("atomic", "NoOverDelivery", "holds"),
        ("atomic", "AllServed", "holds"),
        ("bound", "NoOverDelivery", "violated"),
        ("bound", "AllServed", "violated"),
        ("bound", "Declarations", "holds"),
    ] {
        let found = of(&answers, config, question);
        assert!(!found.is_empty(), "{config}/{question}");
        for answer in found {
            assert_eq!(answer["verdict"], verdict, "{config}/{question}: {answer}");
        }
    }
}

#[test]
fn auto_reports_one_skipped_answer() {
    let (code, stdout, stderr) = run(&[&selected()]);
    assert_eq!(code, Some(0), "{stderr}");
    let answers = answers(&stdout);
    let skipped = of(&answers, "naive", "NoOverDelivery");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert_skipped(&skipped, "naive");
}

#[test]
fn selected_checks_answer_as_the_model_without_checks() {
    let text = std::fs::read_to_string(selected()).unwrap();
    let plain: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("checks {"))
        .map(|line| format!("{line}\n"))
        .collect();
    let plain = temp("plain.ideal", &plain);
    let (_, with_checks, stderr) = run(&[&selected(), "--checker", "all"]);
    assert!(!with_checks.is_empty(), "{stderr}");
    let (_, without, stderr) = run(&[&plain, "--checker", "all"]);
    assert!(!without.is_empty(), "{stderr}");
    let without = answers(&without);
    let mut compared = 0;
    for (config, question, checker, answer) in answers(&with_checks) {
        if answer["verdict"] == "skipped" {
            continue;
        }
        let same = without
            .iter()
            .find(|(c, q, k, _)| *c == config && *q == question && *k == checker)
            .unwrap_or_else(|| panic!("{config}/{question}/{checker}"));
        assert_eq!(answer, same.3, "{config}/{question}/{checker}");
        compared += 1;
    }
    assert!(compared >= 30, "{compared}");
}

#[test]
fn a_selected_check_still_fails_against_its_expectation() {
    let path = variant(
        "selected-violated",
        "checks { BoundedOverDelivery, Delivered, CountsOne }",
        "checks { NoOverDelivery }",
    );
    let (code, _, stderr) = run(&[&path, "--checker", "explicit"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr
            .contains("naive: NoOverDelivery: expected holds, checker explicit returned violated"),
        "{stderr}"
    );
}

#[test]
fn an_explicit_question_that_a_config_skips_reports_skipped() {
    // Only naive answers, and it does not check the question: nothing was
    // checked, which is not a pass.
    let (code, stdout, stderr) = run(&[
        &selected(),
        "--config",
        "naive",
        "--question",
        "NoOverDelivery",
    ]);
    assert_eq!(code, Some(3), "{stderr}\n{stdout}");
    assert_skipped(&of(&answers(&stdout), "naive", "NoOverDelivery"), "naive");
    assert!(
        stderr.contains("naive: NoOverDelivery: not checked: not selected by config naive"),
        "{stderr}"
    );
    assert!(stderr.contains("nothing was checked"), "{stderr}");

    // The other configs still answer it.
    let (code, stdout, stderr) = run(&[&selected(), "--question", "NoOverDelivery"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    assert_skipped(&of(&answers, "naive", "NoOverDelivery"), "naive");
    assert_eq!(
        of(&answers, "atomic", "NoOverDelivery")[0]["verdict"],
        "holds"
    );
    assert_eq!(
        of(&answers, "bound", "NoOverDelivery")[0]["verdict"],
        "violated"
    );
}

#[test]
fn an_expected_verdict_for_a_skipped_question_is_not_met() {
    for verdict in ["holds", "violated"] {
        let (code, _, stderr) = run(&[
            &selected(),
            "--config",
            "naive",
            "--question",
            "NoOverDelivery",
            "--expect",
            verdict,
        ]);
        assert_eq!(code, Some(3), "{verdict}: {stderr}");
        assert!(
            stderr.contains("not selected by config naive"),
            "{verdict}: {stderr}"
        );
    }
}

/// Each malformed selection is an error at its position.
#[test]
fn malformed_selections_are_errors_with_positions() {
    let naive = "checks { BoundedOverDelivery, Delivered, CountsOne }\n  }";
    let cases = [
        (
            "checks { BoundedOverDelivery, Delivered, CountsOne }\n  } expect { NoOverDelivery violated }",
            ":43:14:",
            "config naive: expect names NoOverDelivery, which checks does not select",
        ),
        (
            "checks { BoundedOverDelivery, Missing }\n  }",
            ":42:35:",
            "config naive: checks names unknown property Missing",
        ),
        (
            "checks { Delivered, Delivered }\n  }",
            ":42:25:",
            "config naive: checks names Delivered twice",
        ),
        (
            "checks { }\n  }",
            ":42:5:",
            "config naive: checks names no property",
        ),
        (
            "checks { Declarations }\n  }",
            ":42:14:",
            "config naive: Declarations is always checked; checks names properties",
        ),
        (
            "checks { Delivered },\n    checks { CountsOne }\n  }",
            ":43:5:",
            "config naive has two checks lists",
        ),
    ];
    for (index, (replacement, position, message)) in cases.into_iter().enumerate() {
        let path = variant(&format!("bad{index}"), naive, replacement);
        let (code, _, stderr) = run(&[&path]);
        assert_eq!(code, Some(2), "{replacement}: {stderr}");
        assert!(stderr.contains(position), "{replacement}: {stderr}");
        assert!(stderr.contains(message), "{replacement}: {stderr}");
    }
}

#[test]
fn checks_may_come_before_the_pins_or_after_the_scope() {
    // `bound` lists its checks first and `naive` after its scope; a model
    // with one check written either way parses to the same selection.
    let (code, stdout, stderr) = run(&[&selected(), "--config", "bound"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    assert_skipped(&of(&answers, "bound", "Delivered"), "bound");
    let pinned_after = variant(
        "after-pins",
        "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 }",
        "config atomic { atomic = true, cap = 1, checks { Delivered }, scope Handler = 2, Int = 0..3 }",
    );
    let (code, stdout, stderr) = run(&[&pinned_after, "--config", "atomic"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = self::answers(&stdout);
    assert_eq!(
        of(&answers, "atomic", "Delivered")[0]["verdict"],
        "reachable"
    );
    assert_skipped(&of(&answers, "atomic", "NoOverDelivery"), "atomic");
}

#[test]
fn a_component_check_is_selected_through_its_instance() {
    let dir = std::env::temp_dir().join(format!(
        "idealis-config-checks-{}-composition",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let source = root().join("fixtures/configs/composition");
    std::fs::copy(source.join("counter.ideal"), dir.join("counter.ideal")).unwrap();
    let system = std::fs::read_to_string(source.join("system.ideal")).unwrap();
    let write = |name: &str, loose: &str| {
        let text = system
            .replace(
                "connect east.strict <- strict\n",
                "connect east.strict <- strict\n\ninvariant CapIsOne { cap = 1 }\n",
            )
            .replace(
                "config strict { cap = 1, strict = true, scope Int = 0..3 }",
                "config strict { cap = 1, strict = true, scope Int = 0..3, checks { east.WithinCap } }",
            )
            .replace(
                "config loose { cap = 1, strict = false, scope Int = 0..3 } expect { east.WithinCap violated }",
                loose,
            );
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    };
    let path = write(
        "system.ideal",
        "config loose { cap = 1, strict = false, scope Int = 0..3, checks { CapIsOne } }",
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    assert_eq!(
        of(&answers, "strict", "east_WithinCap")[0]["verdict"],
        "holds"
    );
    assert_skipped(&of(&answers, "strict", "CapIsOne"), "strict");
    assert_skipped(&of(&answers, "loose", "east_WithinCap"), "loose");
    assert_eq!(of(&answers, "loose", "CapIsOne")[0]["verdict"], "holds");

    let path = write(
        "expect.ideal",
        "config loose { cap = 1, strict = false, scope Int = 0..3, checks { CapIsOne } } expect { east.WithinCap violated }",
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("expect names east.WithinCap, which checks does not select"),
        "{stderr}"
    );
}

#[test]
fn the_ir_of_a_config_keeps_its_selection() {
    let (code, ir, stderr) = run(&["generate", &selected(), "ir", "--config", "naive"]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir_json: Value = serde_json::from_str(&ir).unwrap();
    assert_eq!(
        ir_json["selection"],
        json!({"config": "naive", "checks": ["BoundedOverDelivery", "CountsOne", "Delivered"]})
    );
    let ir_path = temp("naive.json", &ir);
    let (code, from_ir, stderr) = run(&[&ir_path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (_, from_source, _) = run(&[&selected(), "--config", "naive", "--checker", "all"]);
    let strip = |out: &str| {
        answers(out)
            .into_iter()
            .map(|(_, question, checker, answer)| (question, checker, answer))
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&from_ir), strip(&from_source));
    assert_skipped(&of(&answers(&from_ir), "", "NoOverDelivery"), "naive");

    for (name, change, error) in [
        (
            "expect-skipped",
            json!({"expectations": {"NoOverDelivery": "violated"}}),
            "expectations: NoOverDelivery is not selected by config naive",
        ),
        (
            "unknown",
            json!({"selection": {"config": "naive", "checks": ["Missing"]}}),
            "selection: unknown property Missing",
        ),
    ] {
        let mut ir = ir_json.clone();
        for (key, value) in change.as_object().unwrap() {
            ir[key] = value.clone();
        }
        let path = temp(&format!("ir-{name}.json"), &ir.to_string());
        let (code, _, stderr) = run(&[&path, "--checker", "reference"]);
        assert_eq!(code, Some(2), "{name}: {stderr}");
        assert!(stderr.contains(error), "{name}: {stderr}");
    }
}

#[test]
fn capabilities_show_skipped_questions() {
    let (code, stdout, stderr) = run(&["capabilities", &selected(), "--config", "naive"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let question = |name: &str| {
        report["questions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["question"]["name"] == name)
            .unwrap_or_else(|| panic!("{name}: {stdout}"))
            .clone()
    };
    let skipped = question("NoOverDelivery");
    for checker in skipped["checkers"].as_array().unwrap() {
        assert_eq!(checker["status"], "skipped", "{checker}");
        assert_eq!(
            checker["reason"], "not selected by config naive",
            "{checker}"
        );
    }
    assert_eq!(skipped["rprobWitness"]["status"], "skipped", "{skipped}");
    let checked = question("Delivered");
    assert!(
        checked["checkers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|checker| checker["status"] == "supported"),
        "{checked}"
    );
}

#[test]
fn a_witness_for_a_skipped_question_reports_skipped() {
    let (code, stdout, stderr) = run(&[
        "witness",
        &selected(),
        "NoOverDelivery",
        "--config",
        "naive",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "skipped", "{stdout}");
    assert_eq!(report["reason"], "not selected by config naive", "{stdout}");
}

#[test]
fn checker_request_refuses_a_skipped_question() {
    let (_, ir, _) = run(&["generate", &selected(), "ir", "--config", "naive"]);
    let ir_path = temp("request.json", &ir);
    let (code, _, stderr) = run(&["checker-request", &ir_path, "NoOverDelivery"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("NoOverDelivery is not checked: not selected by config naive"),
        "{stderr}"
    );
}

/// The naive over-delivery: the last step reaches `served = 2 > cap`.
fn over_delivery() -> Value {
    json!({
        "config": {"atomic": false, "cap": 1},
        "initial": {"served": 0, "seen": {"Handler0": null, "Handler1": null}, "done": []},
        "prefix": [
            {"kind": "read", "h": "Handler0"},
            {"kind": "read", "h": "Handler1"},
            {"kind": "deliver", "h": "Handler0"}
        ],
        "command": {"kind": "deliver", "h": "Handler1"}
    })
}

#[test]
fn validate_does_not_constrain_by_a_skipped_invariant() {
    let request = temp("over-delivery.json", &over_delivery().to_string());
    let (code, stdout, stderr) = run(&["validate", &selected(), &request, "--config", "naive"]);
    assert_eq!(code, Some(0), "{stderr}");
    let response: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(response["state"]["served"], 2, "{stdout}");
    // Selected, NoOverDelivery expects holds and rejects the observation.
    let path = variant(
        "validate-selected",
        "checks { BoundedOverDelivery, Delivered, CountsOne }",
        "checks { NoOverDelivery }",
    );
    let (code, _, stderr) = run(&["validate", &path, &request, "--config", "naive"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("outside the model: invariant NoOverDelivery"),
        "{stderr}"
    );
}

// Merged with #272 (deadlock properties) and #275 (includes alternatives).

const STEPPER: &str = "model Stepper {
  enum Kind = Up | Down
  var n: one Nat
  var last: lone Kind
  init { n = 0, no last }
  behavior up() { update { n = n + 1 } }
  behavior down() { update { n = n - 1 } }
  behavior step(k: Kind) {
    guard { n < 2 }
    when { k = Up } includes up()
    or when { k = Down, n > 0 } includes down()
    update { last = k }
  }
  invariant Small { n <= 2 }
  deadlock Stuck expect violated
  deadlock Done unless { n = 2 }
  transition Moves on step { after(n) != n }\n";

/// `STEPPER` with `configs` inside its braces.
fn stepper(configs: &str) -> String {
    format!("{STEPPER}{configs}}}\n")
}

#[test]
fn a_config_selects_and_skips_deadlock_properties() {
    let path = temp(
        "deadlock.ideal",
        &stepper(
            "config deadlocks { scope Int = 0..3, checks { Stuck, Done } }\n\
             config safety { scope Int = 0..3, checks { Small, Moves } }\n",
        ),
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    for (config, question, verdict) in [
        ("deadlocks", "Stuck", "violated"),
        ("deadlocks", "Done", "holds"),
        ("safety", "Small", "holds"),
        ("safety", "Moves", "holds"),
    ] {
        let found = of(&answers, config, question);
        assert!(!found.is_empty(), "{config}/{question}");
        for answer in found {
            assert_eq!(answer["verdict"], verdict, "{config}/{question}: {answer}");
        }
    }
    for question in ["Small", "Moves"] {
        assert_skipped(&of(&answers, "deadlocks", question), "deadlocks");
    }
    for question in ["Stuck", "Done"] {
        assert_skipped(&of(&answers, "safety", question), "safety");
    }
    // A skipped deadlock property expects nothing, so its `expect violated`
    // does not fail the safety config; the deadlock command reports it.
    let (code, stdout, stderr) = run(&[&path, "--config", "safety", "--question", "Stuck"]);
    assert_eq!(code, Some(3), "{stderr}\n{stdout}");
    assert!(
        stderr.contains("safety: Stuck: not checked: not selected by config safety"),
        "{stderr}"
    );
}

#[test]
fn an_alternative_behavior_is_not_a_property() {
    // `step` with alternatives declares the actions step_up and step_down;
    // checks names properties only.
    for name in ["step_up", "step"] {
        let path = temp(
            &format!("alternative-{name}.ideal"),
            &stepper(&format!(
                "config c {{ scope Int = 0..3, checks {{ Small, {name} }} }}\n"
            )),
        );
        let (code, _, stderr) = run(&[&path]);
        assert_eq!(code, Some(2), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!("config c: checks names unknown property {name}")),
            "{name}: {stderr}"
        );
    }
}

#[test]
fn a_component_deadlock_is_selected_through_its_instance() {
    let dir = std::env::temp_dir().join(format!(
        "idealis-config-checks-{}-deadlock-part",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("worker.ideal"),
        "export model Worker {
  var done: one Bool
  init { not done }
  export behavior finish() {
    guard { not done }
    update { done = true }
  }
  invariant Sane { done = done }
  deadlock Finished unless { done }
}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("system.ideal"),
        "model System {
  import { Worker } from \"./worker.ideal\"
  instance solo = Worker
  config ends { scope Int = 0..1, checks { solo.Finished } }
  config sane { scope Int = 0..1, checks { solo.Sane } }
}\n",
    )
    .unwrap();
    let path = dir.join("system.ideal").to_string_lossy().into_owned();
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    assert_eq!(of(&answers, "ends", "solo_Finished")[0]["verdict"], "holds");
    assert_skipped(&of(&answers, "ends", "solo_Sane"), "ends");
    assert_eq!(of(&answers, "sane", "solo_Sane")[0]["verdict"], "holds");
    assert_skipped(&of(&answers, "sane", "solo_Finished"), "sane");
    std::fs::remove_dir_all(dir).unwrap();
}

// Review of #288.

#[test]
fn a_checker_that_cannot_answer_a_skipped_question_is_unsupported() {
    // The reference checker answers no temporal property, with or without
    // checks: naming it is the same error, noting that naive skips it too.
    let (code, _, stderr) = run(&[
        &selected(),
        "--config",
        "naive",
        "--question",
        "AllServed",
        "--checker",
        "reference",
    ]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("no checker answers AllServed"), "{stderr}");
    assert!(
        stderr.contains("AllServed is also not selected by config naive"),
        "{stderr}"
    );
    // With all checkers, those that answer report skipped and the others stay
    // in the unsupported list, as in a config that checks it.
    let (code, stdout, stderr) = run(&[
        &selected(),
        "--config",
        "naive",
        "--question",
        "AllServed",
        "--checker",
        "all",
    ]);
    assert_eq!(code, Some(3), "{stderr}");
    let (_, checked, _) = run(&[
        &selected(),
        "--config",
        "atomic",
        "--question",
        "AllServed",
        "--checker",
        "all",
    ]);
    let unsupported = |out: &str| {
        let report: Value = serde_json::from_str(out).unwrap();
        report[0]["unsupported"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["checker"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(unsupported(&stdout), unsupported(&checked));
    assert!(unsupported(&stdout).contains(&"reference".to_owned()));
    let skipped = answers(&stdout);
    assert_skipped(&of(&skipped, "naive", "AllServed"), "naive");
    let names = |answers: &[(String, String, String, Value)]| {
        answers
            .iter()
            .map(|(.., k, _)| k.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&skipped), names(&answers(&checked)));
}

#[test]
fn checks_is_separated_from_the_other_items_by_a_comma() {
    for (index, (from, to, position)) in [
        (
            "Int = 0..3,\n    checks { BoundedOverDelivery",
            "Int = 0..3\n    checks { BoundedOverDelivery",
            ":42:5:",
        ),
        (
            "checks { NoOverDelivery, AllServed },",
            "checks { NoOverDelivery, AllServed }",
            ":47:5:",
        ),
        (
            "atomic = true, cap = 1, scope",
            "atomic = true, cap = 1 checks { Delivered }, scope",
            ":44:42:",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let path = variant(&format!("comma{index}"), from, to);
        let (code, _, stderr) = run(&[&path]);
        assert_eq!(code, Some(2), "{to}: {stderr}");
        assert!(stderr.contains(position), "{to}: {stderr}");
        assert!(
            stderr.contains("separate checks { … } from the other items with a comma"),
            "{to}: {stderr}"
        );
    }
}

#[test]
fn an_ir_selection_cannot_name_declarations() {
    let (_, ir, _) = run(&["generate", &selected(), "ir", "--config", "naive"]);
    let mut ir: Value = serde_json::from_str(&ir).unwrap();
    ir["selection"]["checks"] = json!(["Delivered", "Declarations"]);
    let path = temp("ir-declarations.json", &ir.to_string());
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("selection: Declarations is always checked; checks names properties"),
        "{stderr}"
    );
}

#[test]
fn lowerings_of_a_model_with_a_selection_leave_out_skipped_properties() {
    let path = temp(
        "flip.ideal",
        "model Flip {\nvar on: one Bool\ninit { on = false }\nbehavior flip() { update { on = true } }\n\
         invariant Off { on = false }\ninvariant Any { on = on }\nreachable On { on }\n\
         eventually Lit with { weak flip } { on }\nconfig quiet { checks { Any, On } }\n}\n",
    );
    let (code, ir, stderr) = run(&["generate", &path, "ir", "--config", "quiet"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (model, _) = idealis_check::ir::parse(&ir).unwrap();
    idealis_model::alloy_supports(&model).unwrap();
    let alloy = idealis_model::to_alloy(&model);
    let label = |name: &str| format!("{}:", idealis_model::alloy_label(name));
    assert!(!alloy.contains(&label("Off")), "{alloy}");
    for name in ["Any", "On", "Declarations"] {
        assert!(alloy.contains(&label(name)), "{name}: {alloy}");
    }
    for name in ["Off", "Lit"] {
        let error = idealis_model::to_tla(&model, name).unwrap_err().to_string();
        assert!(
            error.contains(&format!(
                "{name} is not checked: not selected by config quiet"
            )),
            "{error}"
        );
    }
    assert!(idealis_model::to_tla(&model, "Any").is_ok());
    let error = idealis_model::to_tla_temporal_witness(&model, "Lit")
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("not selected by config quiet"), "{error}");
}

// CodeRabbit review of #288: a property the config skips must not decide
// whether a checker answers a selected one.

const PAYLOAD: &str = "model M {
  variant Key = Imp(Nat)
  var items: set Key
  var n: one Nat
  init { no items, n = 0 }
  behavior bump() { guard { n < 2 } update { n = n + 1 } }
  invariant A { no items }
  invariant B { some select(k: Imp(n + 1) | k in items) }
  scope Int = 0..2
  config c { checks { A } }
}\n";

#[test]
fn a_skipped_property_does_not_make_a_selected_one_unsupported() {
    // rprob cannot lower B; in config c only A is checked, so rprob answers A.
    let path = temp("payload.ideal", PAYLOAD);
    let (code, stdout, stderr) = run(&[
        &path,
        "--config",
        "c",
        "--question",
        "A",
        "--checker",
        "rprob",
    ]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_eq!(of(&answers(&stdout), "c", "A")[0]["verdict"], "holds");
    let (code, stdout, stderr) = run(&[&path, "--config", "c", "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    let a = of(&answers, "c", "A");
    assert!(
        a.iter().any(|answer| answer["checker"] == "rprob"),
        "{stdout}"
    );
    assert!(
        a.iter().all(|answer| answer["verdict"] == "holds"),
        "{stdout}"
    );
    // rprob cannot answer B, so only the checkers that could report it skipped.
    let b = of(&answers, "c", "B");
    assert_skipped(&b, "c");
    assert!(
        b.iter().all(|answer| answer["checker"] != "rprob"),
        "{stdout}"
    );

    let (code, stdout, stderr) = run(&["capabilities", &path, "--config", "c"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let a = report["questions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["question"]["name"] == "A")
        .unwrap();
    assert!(
        a["checkers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["checker"] == "rprob" && row["status"] == "supported"),
        "{a}"
    );
    assert_eq!(a["rprobWitness"]["status"], "supported", "{a}");

    let (code, stdout, stderr) =
        run(&["witness", &path, "A", "--checker", "rprob", "--config", "c"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
}

#[test]
fn a_selection_is_validated_at_the_model_boundary() {
    let source = "model M {\n  var on: one Bool\n  init { on = false }\n  behavior flip() { update { on = true } }\n  invariant Off { on = false }\n}\n";
    for (checks, error) in [
        (vec!["Missing"], "selection: unknown property Missing"),
        (vec![], "selection: checks names no property"),
        (
            vec!["Declarations"],
            "selection: Declarations is always checked; checks names properties",
        ),
    ] {
        let mut model = idealis_model::parse(source).unwrap();
        model.selection = Some(idealis_model::CheckSelection {
            config: "c".into(),
            checks: checks.iter().map(|name| name.to_string()).collect(),
        });
        let message = idealis_model::validate_checked(model)
            .err()
            .unwrap()
            .to_string();
        assert!(message.contains(error), "{checks:?}: {message}");
    }
    let mut model = idealis_model::parse(source).unwrap();
    model.selection = Some(idealis_model::CheckSelection {
        config: "c".into(),
        checks: ["Off".to_owned()].into(),
    });
    let checked = idealis_model::validate_checked(model).unwrap().into_model();
    assert!(checked.skipped("Off").is_none());
}
