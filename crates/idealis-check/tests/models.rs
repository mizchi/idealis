//! Several `model` blocks in one file (issue #248). A plain run checks every
//! model and names it in each question; `--model NAME` selects one. The
//! declarations before the first `model` are types shared by every model.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/models")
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

/// A copy of a fixture with one text replaced.
fn variant(fixture_name: &str, name: &str, from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(fixture(fixture_name)).unwrap();
    assert!(text.contains(from), "{from}");
    let path = std::env::temp_dir().join(format!(
        "idealis-models-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text.replace(from, to)).unwrap();
    path.to_string_lossy().into_owned()
}

/// `(model, config, question, checker, verdict)` from a JSON report.
fn verdicts(stdout: &str) -> Vec<[String; 5]> {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let field = |entry: &Value, name: &str| entry[name].as_str().unwrap_or("").to_owned();
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            out.push([
                field(entry, "model"),
                field(entry, "config"),
                field(entry, "question"),
                field(answer, "checker"),
                field(answer, "verdict"),
            ]);
        }
    }
    out
}

fn verdict(verdicts: &[[String; 5]], model: &str, config: &str, question: &str) -> String {
    verdicts
        .iter()
        .find(|[m, c, q, checker, _]| {
            m == model && c == config && q == question && checker == "reference"
        })
        .map(|row| row[4].clone())
        .unwrap_or_else(|| panic!("no {model}/{config}/{question} in {verdicts:?}"))
}

fn models_of(verdicts: &[[String; 5]]) -> std::collections::BTreeSet<String> {
    verdicts.iter().map(|row| row[0].clone()).collect()
}

#[test]
fn every_model_is_checked_and_named() {
    let (code, stdout, stderr) = run(&[&fixture("two-lights.ideal"), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    assert_eq!(verdict(&verdicts, "Switch", "", "StaysRed"), "violated");
    assert_eq!(verdict(&verdicts, "Switch", "", "TurnsGreen"), "reachable");
    assert_eq!(verdict(&verdicts, "Steady", "red", "Unchanged"), "holds");
    assert_eq!(verdict(&verdicts, "Steady", "green", "Unchanged"), "holds");
    // Each model is checked with its own declarations only.
    assert!(
        !verdicts
            .iter()
            .any(|[m, _, q, ..]| m == "Switch" && q == "Unchanged"),
        "{verdicts:?}"
    );
    for checker in ["reference", "explicit"] {
        for [model, config, question, _, verdict] in verdicts.iter().filter(|row| row[3] == checker)
        {
            let expected = match question.as_str() {
                "StaysRed" => "violated",
                "TurnsGreen" => "reachable",
                _ => "holds",
            };
            assert_eq!(verdict, expected, "{checker} {model} {config} {question}");
        }
    }
    assert_eq!(
        models_of(&verdicts).into_iter().collect::<Vec<_>>(),
        ["Steady", "Switch"]
    );
}

#[test]
fn a_model_that_contradicts_its_expectation_fails_the_run_with_its_name() {
    let path = variant(
        "two-lights.ideal",
        "contradicted",
        "invariant Unchanged { light = start }",
        "invariant Unchanged expect violated { light = start }",
    );
    let (code, _, stderr) = run(&[&path, "--checker", "reference"]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "Steady: red: Unchanged: expected violated, checker reference returned holds"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("Switch:"), "{stderr}");
}

#[test]
fn model_selects_one_and_still_names_it() {
    let (code, stdout, stderr) = run(&[&fixture("two-lights.ideal"), "--model", "Steady"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        models_of(&verdicts(&stdout))
            .into_iter()
            .collect::<Vec<_>>(),
        ["Steady"]
    );
    let (code, stdout, stderr) = run(&[
        &fixture("two-lights.ideal"),
        "--model",
        "Steady",
        "--config",
        "green",
        "--question",
        "Unchanged",
        "--expect",
        "holds",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let selected = verdicts(&stdout);
    assert!(
        selected
            .iter()
            .all(|[m, c, q, ..]| m == "Steady" && c == "green" && q == "Unchanged"),
        "{selected:?}"
    );
    assert_eq!(verdict(&selected, "Steady", "green", "Unchanged"), "holds");
}

#[test]
fn an_unknown_model_is_a_usage_error() {
    let (code, _, stderr) = run(&[&fixture("two-lights.ideal"), "--model", "Blink"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("no model Blink; the file has models Switch, Steady"),
        "{stderr}"
    );
}

#[test]
fn config_and_question_need_a_model_when_there_are_several() {
    for flags in [["--config", "red"], ["--question", "Unchanged"]] {
        let (code, _, stderr) = run(&[&fixture("two-lights.ideal"), flags[0], flags[1]]);
        assert_eq!(code, Some(2), "{flags:?}: {stderr}");
        assert!(
            stderr.contains(&format!(
                "has models Switch, Steady; {} needs --model NAME",
                flags[0]
            )),
            "{stderr}"
        );
    }
}

#[test]
fn other_subcommands_need_a_model_when_there_are_several() {
    let path = fixture("two-lights.ideal");
    for args in [
        vec!["capabilities", path.as_str()],
        vec!["coverage", path.as_str()],
        vec!["witness", path.as_str(), "StaysRed"],
        vec!["generate", path.as_str(), "ir"],
    ] {
        let (code, _, stderr) = run(&args);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert!(
            stderr.contains("the file has models Switch, Steady; choose one with --model NAME"),
            "{args:?}: {stderr}"
        );
    }
    let (code, stdout, stderr) = run(&["witness", &path, "StaysRed", "--model", "Switch"]);
    assert_eq!(code, Some(0), "{stderr}");
    let witness: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(witness["verdict"], "violated", "{stdout}");
    let (code, stdout, stderr) = run(&["coverage", &path, "--model", "Switch"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let coverage: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(coverage["status"], "clear", "{stdout}");
    let (code, stdout, stderr) = run(&[
        "generate", &path, "ir", "--model", "Steady", "--config", "green",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(ir["name"], "Steady", "{stdout}");
    // The IR of the selected model has no declarations of the other one.
    assert!(!stdout.contains("lamp"), "{stdout}");
    assert!(stdout.contains("\"Light\""), "{stdout}");
}

#[test]
fn commands_without_a_model_refuse_the_flag() {
    let (code, _, stderr) = run(&[
        "text-lint",
        &fixture("two-lights.ideal"),
        "--model",
        "Switch",
    ]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("text-lint does not take --model"),
        "{stderr}"
    );
}

#[test]
fn a_file_with_one_model_keeps_its_output_shape() {
    let path = root()
        .join("fixtures/configs/frequency-cap.ideal")
        .to_string_lossy()
        .into_owned();
    let (code, plain, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&plain).unwrap();
    assert!(
        report
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry.get("model").is_none()),
        "{plain}"
    );
    let (code, named, stderr) = run(&[&path, "--checker", "reference", "--model", "FrequencyCap"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(named, plain);
    let (code, _, stderr) = run(&[&path, "--model", "Counter"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("no model Counter; the file has model FrequencyCap"),
        "{stderr}"
    );
}

#[test]
fn declarations_before_the_first_model_must_be_types() {
    let path = variant(
        "two-lights.ideal",
        "shared-state",
        "enum Light = Red | Green\n",
        "enum Light = Red | Green\nvar shared: one Light\n",
    );
    let (code, _, stderr) = run(&[&path, "--model", "Switch"]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(":4:1:"), "{stderr}");
    assert!(stderr.contains("var before the first model"), "{stderr}");
}

#[test]
fn a_model_does_not_see_another_models_declarations() {
    let path = variant(
        "two-lights.ideal",
        "foreign",
        "invariant Unchanged { light = start }",
        "invariant Unchanged { light = lamp }",
    );
    let (code, _, stderr) = run(&[&path, "--model", "Steady"]);
    assert_eq!(code, Some(2), "{stderr}");
    // The position is the line in the original file.
    assert!(stderr.contains(":24:"), "{stderr}");
    assert!(stderr.contains("lamp"), "{stderr}");
    // The other model is unaffected.
    let (code, _, stderr) = run(&[&path, "--model", "Switch"]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, Some(0), "{stderr}");
}

/// A variant of `composed.ideal` beside it, so that its import resolves.
fn composed_variant(name: &str, from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(fixture("composed.ideal")).unwrap();
    assert!(text.contains(from), "{from}");
    let path = root()
        .join("fixtures/models")
        .join(format!(".composed-{}-{name}.ideal", std::process::id()));
    std::fs::write(&path, text.replace(from, to)).unwrap();
    path.to_string_lossy().into_owned()
}

const IMPORT: &str = "import { Counter } from \"../configs/composition/counter.ideal\"\n";

#[test]
fn an_import_before_the_first_model_is_shared() {
    let path = composed_variant(
        "shared-import",
        &format!("model Counters {{\n  {IMPORT}"),
        &format!("{IMPORT}model Counters {{\n"),
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    assert_eq!(
        verdict(&verdicts, "Counters", "loose", "east_WithinCap"),
        "violated"
    );
    assert_eq!(verdict(&verdicts, "Plain", "", "Done"), "reachable");
}

#[test]
fn an_instance_before_the_first_model_is_an_error() {
    let path = composed_variant(
        "shared-instance",
        &format!("model Counters {{\n  {IMPORT}"),
        &format!("{IMPORT}instance west = Counter\nmodel Counters {{\n"),
    );
    let (code, _, stderr) = run(&[&path, "--model", "Plain"]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(":4:1:"), "{stderr}");
    assert!(
        stderr.contains("instance before the first model"),
        "{stderr}"
    );
}

#[test]
fn a_composition_model_keeps_its_imports_to_itself() {
    let path = fixture("composed.ideal");
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    assert_eq!(
        verdict(&verdicts, "Counters", "strict", "east_WithinCap"),
        "holds"
    );
    assert_eq!(
        verdict(&verdicts, "Counters", "loose", "east_WithinCap"),
        "violated"
    );
    assert_eq!(verdict(&verdicts, "Plain", "", "Done"), "reachable");
    assert!(
        !verdicts
            .iter()
            .any(|[m, _, q, ..]| m == "Plain" && q.starts_with("east")),
        "{verdicts:?}"
    );
}

#[test]
fn an_import_reads_the_part_before_the_root_models() {
    let (code, stdout, stderr) = run(&[&fixture("extends/trace.ideal"), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let trace = verdicts(&stdout);
    assert_eq!(verdict(&trace, "", "wide", "TraceDone"), "reachable");
    assert_eq!(verdict(&trace, "", "narrow", "TraceDone"), "unreachable");
    assert_eq!(verdict(&trace, "", "narrow", "fc_WithinCap"), "holds");
    // The imported file is still checked on its own.
    let (code, stdout, stderr) = run(&[&fixture("extends/cap.ideal")]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_eq!(
        verdict(&verdicts(&stdout), "", "single", "Full"),
        "reachable"
    );
}

#[test]
fn a_name_declared_in_an_imported_root_model_is_not_exported() {
    let path = root()
        .join("fixtures/models/extends")
        .join(format!(".local-{}.ideal", std::process::id()));
    let text = std::fs::read_to_string(fixture("extends/trace.ideal"))
        .unwrap()
        .replace("import { Cap, Handler }", "import { Cap, Handler, Local }");
    std::fs::write(&path, text).unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(code, Some(2), "{stderr}\n{stdout}");
    assert!(stderr.contains("does not export Local"), "{stderr}");
}

#[test]
fn a_bare_import_adds_the_whole_file_whatever_the_import_order() {
    for entry in ["named-then-bare", "bare-then-named"] {
        let (code, stdout, stderr) = run(&[&fixture(&format!("extends/mixed/{entry}.ideal"))]);
        assert_eq!(code, Some(0), "{entry}: {stderr}\n{stdout}");
        assert_eq!(
            verdict(&verdicts(&stdout), "", "", "Safe"),
            "holds",
            "{entry}"
        );
    }
}
