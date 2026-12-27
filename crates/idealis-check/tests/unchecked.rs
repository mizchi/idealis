//! `unchecked` properties (#304): `unchecked invariant Note { … }` is checked
//! only by a config whose `checks { … }` names it. Everywhere else it reports
//! `skipped`, as a property a config does not select does under #283, and
//! its `expect` is not enforced.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const UNSELECTED: &str = "unchecked, and no config's checks names it";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture() -> String {
    root()
        .join("fixtures/configs/unchecked.ideal")
        .to_string_lossy()
        .into_owned()
}

fn fixture_text() -> String {
    std::fs::read_to_string(fixture()).unwrap()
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
    let path =
        std::env::temp_dir().join(format!("idealis-unchecked-{}-{name}", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

/// `model` with `declaration` added inside its closing brace.
fn with_declaration(model: &str, declaration: &str) -> String {
    let close = model.rfind('}').unwrap();
    format!("{}{declaration}\n{}", &model[..close], &model[close..])
}

/// A text with each `(from, to)` replaced, checking that every one applies.
fn edited(text: &str, edits: &[(&str, &str)]) -> String {
    edits.iter().fold(text.to_owned(), |text, (from, to)| {
        assert!(text.contains(from), "{from}");
        text.replace(from, to)
    })
}

type Row = (String, String, String, Value);

/// `(config, question, checker, answer)` from a JSON report.
fn answers(stdout: &str) -> Vec<Row> {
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

fn of<'a>(answers: &'a [Row], config: &str, question: &str) -> Vec<&'a Value> {
    answers
        .iter()
        .filter(|(c, q, ..)| c == config && q == question)
        .map(|(.., answer)| answer)
        .collect()
}

fn assert_skipped(answers: &[&Value], reason: &str) {
    assert!(!answers.is_empty(), "no answers");
    for answer in answers {
        assert_eq!(answer["verdict"], "skipped", "{answer}");
        assert_eq!(answer["detail"], reason, "{answer}");
        assert_eq!(answer["coverage"], json!({"kind": "none"}), "{answer}");
    }
}

fn assert_verdict(answers: &[&Value], verdict: &str) {
    assert!(!answers.is_empty(), "no answers");
    for answer in answers {
        assert_eq!(answer["verdict"], verdict, "{answer}");
    }
}

/// Every answer of `with` that is not skipped equals the answer of the same
/// config, question and checker in `without`, and the skipped questions are
/// exactly `skipped`. Returns how many answers were compared.
fn same_answers(with: &[Row], without: &[Row], skipped: &[(&str, &str)]) -> usize {
    let mut compared = 0;
    for (config, question, checker, answer) in with {
        if answer["verdict"] == "skipped" {
            assert!(
                skipped.contains(&(config.as_str(), question.as_str())),
                "{config}/{question}/{checker}: {answer}"
            );
            continue;
        }
        let same = without
            .iter()
            .find(|(c, q, k, _)| c == config && q == question && k == checker)
            .unwrap_or_else(|| panic!("{config}/{question}/{checker}"));
        assert_eq!(*answer, same.3, "{config}/{question}/{checker}");
        compared += 1;
    }
    for (config, question) in skipped {
        assert!(
            with.iter().any(|(c, q, ..)| c == config && q == question),
            "{config}/{question} not reported"
        );
    }
    compared
}

#[test]
fn an_unchecked_property_runs_only_in_a_config_that_selects_it() {
    let (code, stdout, stderr) = run(&[&fixture(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let answers = answers(&stdout);
    for config in ["a", "b", "c"] {
        assert_skipped(&of(&answers, config, "Note"), UNSELECTED);
        for question in ["Small", "Typed", "Declarations"] {
            assert_verdict(&of(&answers, config, question), "holds");
        }
    }
    assert_verdict(&of(&answers, "note", "Note"), "violated");
    for question in ["Small", "Typed"] {
        assert_skipped(
            &of(&answers, "note", question),
            "not selected by config note",
        );
    }
}

#[test]
fn unselected_answers_equal_the_model_without_the_property() {
    let deleted = edited(
        &fixture_text(),
        &[
            ("unchecked invariant Note { x = 0 }\n", ""),
            (
                "config note { mode = true, scope Int = 0..2, checks { Note } } expect { Note violated }\n",
                "",
            ),
        ],
    );
    let deleted = temp("deleted.ideal", &deleted);
    let (_, with, stderr) = run(&[&fixture(), "--checker", "all"]);
    assert!(!with.is_empty(), "{stderr}");
    let (code, without, stderr) = run(&[&deleted, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let with: Vec<Row> = answers(&with)
        .into_iter()
        .filter(|(config, ..)| config != "note")
        .collect();
    let compared = same_answers(
        &with,
        &answers(&without),
        &[("a", "Note"), ("b", "Note"), ("c", "Note")],
    );
    assert!(compared >= 9, "{compared}");
}

#[test]
fn selected_answers_equal_the_unmarked_model() {
    let unmarked = edited(
        &fixture_text(),
        &[("unchecked invariant Note", "invariant Note")],
    );
    let unmarked = temp("unmarked.ideal", &unmarked);
    let (_, with, stderr) = run(&[&fixture(), "--config", "note", "--checker", "all"]);
    assert!(!with.is_empty(), "{stderr}");
    let (code, without, stderr) = run(&[&unmarked, "--config", "note", "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let compared = same_answers(
        &answers(&with),
        &answers(&without),
        &[("note", "Small"), ("note", "Typed")],
    );
    assert!(compared >= 2, "{compared}");
    assert_eq!(answers(&with), answers(&without));
}

/// One property of each kind `checks` can name, every one unchecked.
const KINDS: &str = "model K {
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n < 2 } update { n = n + 1 } }
  fairness weak up
  unchecked invariant Small { n <= 2 }
  unchecked reachable Two { n = 2 }
  unchecked transition Grows on up { after(n) = n + 1 }
  unchecked eventually Done { n = 2 }
  unchecked eventually always Stays { n = 2 }
  unchecked leads_to Next { n = 0 } { n = 1 }
  unchecked deadlock Stuck unless { n = 2 }\n";

const KIND_VERDICTS: [(&str, &str); 7] = [
    ("Small", "holds"),
    ("Two", "reachable"),
    ("Grows", "holds"),
    ("Done", "holds"),
    ("Stays", "holds"),
    ("Next", "holds"),
    ("Stuck", "holds"),
];

#[test]
fn every_property_kind_is_skipped_unless_a_config_selects_it() {
    // Without configs only Declarations is checked.
    let path = temp("kinds.ideal", &format!("{KINDS}scope Int = 0..3\n}}\n"));
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    for (name, _) in KIND_VERDICTS {
        assert_skipped(&of(&found, "", name), UNSELECTED);
    }
    assert_verdict(&of(&found, "", "Declarations"), "holds");

    let names = KIND_VERDICTS.map(|(name, _)| name).join(", ");
    let path = temp(
        "kinds-configs.ideal",
        &format!(
            "{KINDS}config plain {{ scope Int = 0..3 }}\n\
             config every {{ scope Int = 0..3, checks {{ {names} }} }}\n\
             config single {{ scope Int = 0..3, checks {{ Next }} }}\n}}\n"
        ),
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    for (name, verdict) in KIND_VERDICTS {
        assert_skipped(&of(&found, "plain", name), UNSELECTED);
        assert_verdict(&of(&found, "every", name), verdict);
        if name == "Next" {
            assert_verdict(&of(&found, "single", name), verdict);
        } else {
            assert_skipped(&of(&found, "single", name), "not selected by config single");
        }
    }

    // Selected, each kind answers as the same property without the marker.
    let unmarked = temp(
        "kinds-unmarked.ideal",
        &std::fs::read_to_string(&path)
            .unwrap()
            .replace("unchecked ", ""),
    );
    let (_, without, stderr) = run(&[&unmarked, "--checker", "all"]);
    assert!(!without.is_empty(), "{stderr}");
    let without: Vec<Row> = answers(&without)
        .into_iter()
        .filter(|(config, ..)| config != "plain")
        .collect();
    let selected: Vec<Row> = found
        .into_iter()
        .filter(|(config, ..)| config != "plain")
        .collect();
    let one_skipped: Vec<(&str, &str)> = KIND_VERDICTS
        .iter()
        .filter(|(name, _)| *name != "Next")
        .map(|(name, _)| ("single", *name))
        .collect();
    let compared = same_answers(&selected, &without, &one_skipped);
    assert!(compared >= 14, "{compared}");
}

#[test]
fn an_explicit_question_without_a_selecting_config_checks_nothing() {
    let unconfigured = temp(
        "unconfigured.ideal",
        &fixture_text()
            .lines()
            .filter(|line| !line.trim_start().starts_with("config "))
            .map(|line| format!("{line}\n"))
            .collect::<String>()
            .replace("invariant Typed", "scope Int = 0..2\ninvariant Typed"),
    );
    for args in [
        vec![unconfigured.as_str(), "--question", "Note"],
        vec![
            unconfigured.as_str(),
            "--question",
            "Note",
            "--expect",
            "holds",
        ],
        vec![
            unconfigured.as_str(),
            "--question",
            "Note",
            "--checker",
            "all",
        ],
    ] {
        let (code, stdout, stderr) = run(&args);
        assert_eq!(code, Some(3), "{args:?}: {stderr}\n{stdout}");
        assert!(
            stderr.contains(&format!("Note: not checked: {UNSELECTED}")),
            "{stderr}"
        );
        assert!(stderr.contains("nothing was checked"), "{stderr}");
        assert_skipped(&of(&answers(&stdout), "", "Note"), UNSELECTED);
    }
    // The whole model still checks the other properties.
    let (code, stdout, stderr) = run(&[&unconfigured]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");

    // With configs, only `note` answers, and it expects the violation.
    let (code, stdout, stderr) = run(&[&fixture(), "--question", "Note"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    assert_verdict(&of(&found, "note", "Note"), "violated");
    assert_skipped(&of(&found, "a", "Note"), UNSELECTED);
    let (code, _, stderr) = run(&[&fixture(), "--config", "a", "--question", "Note"]);
    assert_eq!(code, Some(3), "{stderr}");
    assert!(
        stderr.contains(&format!("a: Note: not checked: {UNSELECTED}")),
        "{stderr}"
    );
}

#[test]
fn the_expect_of_an_unchecked_property_is_enforced_only_where_selected() {
    // Note is violated; its `expect holds` fails only the config that checks it.
    let text = edited(
        &fixture_text(),
        &[
            (
                "unchecked invariant Note { x = 0 }",
                "unchecked invariant Note expect holds { x = 0 }",
            ),
            (" expect { Note violated }", ""),
        ],
    );
    let path = temp("expect.ideal", &text);
    for config in ["a", "b", "c"] {
        let (code, _, stderr) = run(&[&path, "--config", config]);
        assert_eq!(code, Some(0), "{config}: {stderr}");
    }
    let (code, _, stderr) = run(&[&path, "--config", "note"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("note: Note: expected holds"), "{stderr}");
}

#[test]
fn the_ir_carries_the_marker() {
    for (config, selection) in [
        ("a", Value::Null),
        ("note", json!({"config": "note", "checks": ["Note"]})),
    ] {
        let (code, ir, stderr) = run(&["generate", &fixture(), "ir", "--config", config]);
        assert_eq!(code, Some(0), "{stderr}");
        let ir_json: Value = serde_json::from_str(&ir).unwrap();
        assert_eq!(ir_json["unchecked"], json!(["Note"]), "{config}");
        assert_eq!(ir_json["selection"], selection, "{config}");
        let ir_path = temp(&format!("{config}.json"), &ir);
        let (code, from_ir, stderr) = run(&[&ir_path, "--checker", "all"]);
        assert_eq!(code, Some(0), "{config}: {stderr}");
        let (_, from_source, _) = run(&[&fixture(), "--config", config, "--checker", "all"]);
        let strip = |out: &str| {
            answers(out)
                .into_iter()
                .map(|(_, question, checker, answer)| (question, checker, answer))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&from_ir), strip(&from_source), "{config}");

        // Reading the IR back and writing it again keeps the marker.
        let (model, _) = idealis_check::ir::parse(&ir).unwrap();
        assert_eq!(model.unchecked, ["Note".to_owned()].into());
        let again = serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap();
        assert_eq!(again["unchecked"], json!(["Note"]), "{config}");
    }

    // An IR written before the marker checks every property.
    let (_, ir, _) = run(&["generate", &fixture(), "ir", "--config", "a"]);
    let mut old: Value = serde_json::from_str(&ir).unwrap();
    old.as_object_mut().unwrap().remove("unchecked");
    let path = temp("old.json", &old.to_string());
    let (code, stdout, stderr) = run(&[&path, "--question", "Note"]);
    assert_eq!(code, Some(1), "{stderr}\n{stdout}");
    assert_verdict(&of(&answers(&stdout), "", "Note"), "violated");

    let ir_json: Value = serde_json::from_str(&ir).unwrap();
    for (name, change, error) in [
        (
            "unknown",
            json!({"unchecked": ["Missing"]}),
            "unchecked: unknown property Missing",
        ),
        (
            "twice",
            json!({"unchecked": ["Note", "Note"]}),
            "unchecked: Note is marked twice",
        ),
        (
            "expect",
            json!({"expectations": {"Note": "violated"}}),
            &format!("expectations: Note is {UNSELECTED}"),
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
fn the_ir_of_a_model_without_configs_leaves_out_an_unenforced_expect() {
    let path = temp(
        "flip.ideal",
        "model Flip {\nvar on: one Bool\ninit { on = false }\nbehavior flip() { update { on = true } }\n\
         unchecked invariant Off expect violated { on = false }\ninvariant Any { on = on }\n}\n",
    );
    let (code, ir, stderr) = run(&["generate", &path, "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir_json: Value = serde_json::from_str(&ir).unwrap();
    assert_eq!(ir_json["unchecked"], json!(["Off"]));
    assert!(ir_json.get("expectations").is_none(), "{ir}");
    let ir_path = temp("flip.json", &ir);
    let (code, stdout, stderr) = run(&[&ir_path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_skipped(&of(&answers(&stdout), "", "Off"), UNSELECTED);
}

#[test]
fn lowerings_leave_out_unchecked_properties() {
    let path = temp(
        "lowered.ideal",
        "model Flip {\nvar on: one Bool\ninit { on = false }\nbehavior flip() { update { on = true } }\n\
         unchecked invariant Off { on = false }\ninvariant Any { on = on }\nreachable On { on }\n\
         unchecked eventually Lit with { weak flip } { on }\n}\n",
    );
    let (code, ir, stderr) = run(&["generate", &path, "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (model, _) = idealis_check::ir::parse(&ir).unwrap();
    let source = idealis_model::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for model in [model, source] {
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
                error.contains(&format!("{name} is not checked: {UNSELECTED}")),
                "{error}"
            );
        }
        assert!(idealis_model::to_tla(&model, "Any").is_ok());
    }
}

/// rprob cannot lower B; A is the only property checked.
const PAYLOAD: &str = "model M {
  variant Key = Imp(Nat)
  var items: set Key
  var n: one Nat
  init { no items, n = 0 }
  behavior bump() { guard { n < 2 } update { n = n + 1 } }
  invariant A { no items }
  unchecked invariant B { choose(k: 0..(n - 1)) >= 0 }
  scope Int = 0..2
}\n";

#[test]
fn an_unchecked_property_does_not_make_a_checked_one_unsupported() {
    let path = temp("payload.ideal", PAYLOAD);
    let (code, stdout, stderr) = run(&[&path, "--question", "A", "--checker", "rprob"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_verdict(&of(&answers(&stdout), "", "A"), "holds");
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    assert!(
        of(&found, "", "A")
            .iter()
            .any(|answer| answer["checker"] == "rprob"),
        "{stdout}"
    );
    assert_skipped(&of(&found, "", "B"), UNSELECTED);

    let (code, stdout, stderr) = run(&["capabilities", &path]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let row = |name: &str| {
        report["questions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["question"]["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(row("A")["rprobWitness"]["status"], "supported", "{stdout}");
    for checker in row("B")["checkers"].as_array().unwrap() {
        assert_eq!(checker["status"], "skipped", "{checker}");
        assert_eq!(checker["reason"], UNSELECTED, "{checker}");
    }

    let (code, stdout, stderr) = run(&["witness", &path, "B"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "skipped", "{stdout}");
    assert_eq!(report["reason"], UNSELECTED, "{stdout}");
}

#[test]
fn an_unchecked_component_property_is_selected_through_its_instance() {
    let dir = std::env::temp_dir().join(format!(
        "idealis-unchecked-{}-composition",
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
  unchecked invariant NeverDone { not done }
  export unchecked invariant Exported { done = done }
}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("system.ideal"),
        "model System {
  import { Worker } from \"./worker.ideal\"
  instance solo = Worker steps finish
  unchecked invariant Top { solo.done = solo.done }
  config plain { scope Int = 0..1 }
  config done { scope Int = 0..1, checks { solo.NeverDone } } expect { solo.NeverDone violated }
}\n",
    )
    .unwrap();
    let path = dir.join("system.ideal").to_string_lossy().into_owned();
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    assert_skipped(&of(&found, "plain", "solo_NeverDone"), UNSELECTED);
    assert_verdict(&of(&found, "plain", "solo_Sane"), "holds");
    // The marker ends the instance's steps list, and `export` may precede it.
    for question in ["solo_Exported", "Top"] {
        assert_skipped(&of(&found, "plain", question), UNSELECTED);
        assert_skipped(&of(&found, "done", question), "not selected by config done");
    }
    assert_verdict(&of(&found, "done", "solo_NeverDone"), "violated");
    assert_skipped(
        &of(&found, "done", "solo_Sane"),
        "not selected by config done",
    );
    // A config without checks cannot expect the component's unchecked property.
    let text = std::fs::read_to_string(&path).unwrap().replace(
        "config plain { scope Int = 0..1 }",
        "config plain { scope Int = 0..1 } expect { solo.NeverDone violated }",
    );
    std::fs::write(&path, text).unwrap();
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config plain: expect names solo.NeverDone, which is unchecked"),
        "{stderr}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unchecked_on_a_non_property_is_an_error_at_the_marker() {
    let text = edited(
        &fixture_text(),
        &[("var x: one Nat", "unchecked var x: one Nat")],
    );
    let path = temp("bad-marker.ideal", &text);
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(":8:3:"), "{stderr}");
    assert!(
        stderr.contains("unchecked marks a property (invariant, reachable, always reachable, transition, eventually, leads_to or deadlock), not \"var\""),
        "{stderr}"
    );
}

/// A model whose unchecked property no explorer can evaluate: 41^5
/// assignments of one quantifier.
const BIG: &str = "model M {
  var x: one Nat
  init { x = 0 }
  behavior inc() {
    guard { x < 2 }
    update { x = x + 1 }
  }
  invariant Small { x <= 2 }
  HUGE
  scope Int = 0..40
}\n";

const HUGE: &str = "invariant Huge { all a: Int, b: Int, c: Int, d: Int, e: Int | a + b + c + d + e >= 0 or x >= 0 }";

#[test]
fn whole_model_commands_ignore_a_property_that_is_not_checked() {
    let big: &str = temp(
        "big.ideal",
        &BIG.replace("HUGE", &format!("unchecked {HUGE}")),
    )
    .leak();
    let deleted: &str = temp("big-deleted.ideal", &BIG.replace("HUGE\n", "")).leak();
    // #283: a config that does not select the property skips it too.
    let configured = |name: &str, text: String| {
        temp(
            name,
            &with_declaration(&text, "config only { scope Int = 0..40, checks { Small } }"),
        )
    };
    let big283 = configured("big283.ideal", BIG.replace("HUGE", HUGE));
    let deleted283 = configured("big283-deleted.ideal", BIG.replace("HUGE\n", ""));
    for command in [
        &["coverage"][..],
        &["dead-code"],
        &["deadlock"],
        &["explain"],
        &["branches", "inc"],
    ] {
        let with = |path: &'static str| {
            let mut args = vec![command[0], path];
            args.extend_from_slice(&command[1..]);
            args
        };
        let (code, stdout, stderr) = run(&with(big));
        let expected = run(&with(deleted));
        assert_eq!(
            (code, stdout.clone()),
            (expected.0, expected.1),
            "{command:?}: {stderr}"
        );
        assert!(!stdout.contains("Huge"), "{command:?}: {stdout}");
    }
    for command in ["dead-code", "deadlock"] {
        let (code, stdout, stderr) = run(&[command, &big283, "--config", "only"]);
        let expected = run(&[command, &deleted283, "--config", "only"]);
        assert_eq!(
            (code, stdout.clone()),
            (expected.0, expected.1),
            "{command}: {stderr}"
        );
        assert!(!stdout.contains("Huge"), "{command}: {stdout}");
    }
}

#[test]
fn a_checker_that_cannot_answer_a_skipped_property_does_not_fail_the_run() {
    let big = temp(
        "big-checker.ideal",
        &BIG.replace("HUGE", &format!("unchecked {HUGE}")),
    );
    let big283 = temp(
        "big283-checker.ideal",
        &with_declaration(
            &BIG.replace("HUGE", HUGE),
            "config only { scope Int = 0..40, checks { Small } }",
        ),
    );
    for (args, config, reason) in [
        (vec![big.as_str()], "", UNSELECTED),
        (
            vec![big283.as_str(), "--config", "only"],
            "only",
            "not selected by config only",
        ),
    ] {
        let mut args = args;
        args.extend(["--checker", "reference"]);
        let (code, stdout, stderr) = run(&args);
        // The checked properties decide the run.
        assert_eq!(code, Some(0), "{args:?}: {stderr}\n{stdout}");
        let report: Value = serde_json::from_str(&stdout).unwrap();
        let entry = |name: &str| {
            report
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["question"] == name)
                .unwrap_or_else(|| panic!("{name}: {stdout}"))
                .clone()
        };
        assert_eq!(entry("Small")["answers"][0]["verdict"], "holds", "{stdout}");
        // Huge is not answered, and the checker that cannot answer it is listed.
        let huge = entry("Huge");
        assert_eq!(huge["answers"], json!([]), "{huge}");
        assert_eq!(huge["unsupported"][0]["checker"], "reference", "{huge}");
        let label = if config.is_empty() {
            "Huge".to_owned()
        } else {
            format!("{config}: Huge")
        };
        assert!(
            stderr.contains(&format!("{label}: not checked: {reason}")),
            "{stderr}"
        );
    }
    // An explicit question still says that no checker answers it.
    let (code, _, stderr) = run(&[&big, "--checker", "reference", "--question", "Huge"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("no checker answers Huge"), "{stderr}");
    let (code, _, stderr) = run(&[&big, "--question", "Huge"]);
    assert_eq!(code, Some(3), "{stderr}");
}

#[test]
fn every_checker_answers_a_selected_unchecked_property_alike() {
    let path = root()
        .join("fixtures/configs/unchecked-sat.ideal")
        .to_string_lossy()
        .into_owned();
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let found = answers(&stdout);
    for (question, verdict) in [("AllClosed", "violated"), ("BothOpen", "reachable")] {
        assert_skipped(&of(&found, "plain", question), UNSELECTED);
        let selected = of(&found, "doors", question);
        let checkers: Vec<&str> = selected
            .iter()
            .map(|answer| answer["checker"].as_str().unwrap())
            .collect();
        assert_eq!(
            checkers,
            ["reference", "explicit", "sat", "rprob"],
            "{question}"
        );
        assert_verdict(&selected, verdict);
    }
}
