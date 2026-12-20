//! Several check configurations in one model (plan 0166): `config NAME { pins,
//! scope … } expect { P verdict }`. A plain run checks every property in
//! every config; `--config NAME` selects one.
use serde_json::Value;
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

/// A copy of the FrequencyCap fixture with one text replaced.
fn variant(name: &str, from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(fixture("frequency-cap.ideal")).unwrap();
    assert!(text.contains(from), "{from}");
    let path = std::env::temp_dir().join(format!(
        "idealis-configs-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text.replace(from, to)).unwrap();
    path.to_string_lossy().into_owned()
}

/// `(config, question, checker) -> (verdict, depth)` from a JSON report.
fn verdicts(stdout: &str) -> Vec<(String, String, String, String, Option<u64>)> {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            out.push((
                entry["config"].as_str().unwrap_or("").to_owned(),
                entry["question"].as_str().unwrap().to_owned(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["depth"].as_u64(),
            ));
        }
    }
    out
}

fn verdict_of(
    verdicts: &[(String, String, String, String, Option<u64>)],
    config: &str,
    question: &str,
    checker: &str,
) -> (String, Option<u64>) {
    verdicts
        .iter()
        .find(|(c, q, k, _, _)| c == config && q == question && k == checker)
        .map(|(_, _, _, verdict, depth)| (verdict.clone(), *depth))
        .unwrap_or_else(|| panic!("no {config}/{question}/{checker} in {verdicts:?}"))
}

#[test]
fn every_property_is_checked_in_every_config() {
    let (code, stdout, stderr) = run(&[&fixture("frequency-cap.ideal"), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    for checker in ["reference", "explicit"] {
        let at = |config, question| verdict_of(&verdicts, config, question, checker);
        assert_eq!(
            at("naive", "NoOverDelivery"),
            ("violated".into(), Some(4)),
            "{checker}"
        );
        assert_eq!(at("naive", "BoundedOverDelivery").0, "holds", "{checker}");
        assert_eq!(at("atomic", "NoOverDelivery").0, "holds", "{checker}");
        assert_eq!(at("atomic", "BoundedOverDelivery").0, "holds", "{checker}");
        assert_eq!(at("bound", "NoOverDelivery").0, "violated", "{checker}");
        assert_eq!(at("bound", "BoundedOverDelivery").0, "holds", "{checker}");
    }
    let configs: std::collections::BTreeSet<_> =
        verdicts.iter().map(|(config, ..)| config.clone()).collect();
    assert_eq!(
        configs.into_iter().collect::<Vec<_>>(),
        ["atomic", "bound", "naive"]
    );
}

#[test]
fn config_selects_one_configuration() {
    let (code, stdout, stderr) = run(&[&fixture("frequency-cap.ideal"), "--config", "atomic"]);
    assert_eq!(code, Some(0), "{stderr}");
    let verdicts = verdicts(&stdout);
    assert!(
        verdicts.iter().all(|(config, ..)| config == "atomic"),
        "{verdicts:?}"
    );
    assert_eq!(
        verdict_of(&verdicts, "atomic", "NoOverDelivery", "reference").0,
        "holds"
    );
}

#[test]
fn an_unknown_config_is_a_usage_error() {
    let (code, _, stderr) = run(&[&fixture("frequency-cap.ideal"), "--config", "eager"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("no config eager"), "{stderr}");
    assert!(stderr.contains("naive, atomic, bound"), "{stderr}");
}

#[test]
fn a_config_that_contradicts_its_expectation_fails_the_run() {
    let path = variant(
        "contradicted",
        "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 }",
        "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }",
    );
    let (code, _, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "atomic: NoOverDelivery: expected violated, checker reference returned holds"
        ),
        "{stderr}"
    );
    // The config's expectation is its own: naive still expects violated.
    assert!(!stderr.contains("naive:"), "{stderr}");
}

#[test]
fn a_config_without_an_override_expects_the_default() {
    let path = variant(
        "default",
        "config naive { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }",
        "config naive { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 }",
    );
    let (code, _, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("naive: NoOverDelivery: expected holds"),
        "{stderr}"
    );
}

#[test]
fn a_model_without_configs_keeps_its_output_shape() {
    let path = variant(
        "plain",
        "config naive { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }\n  config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 }\n  config bound { atomic = false, cap = 1, scope Handler = 3, Int = 0..4 } expect { NoOverDelivery violated }",
        "fact { atomic = true, cap = 1 }\n  scope Handler = 2, Int = 0..3",
    );
    let (code, stdout, stderr) = run(&[&path]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert!(
        report
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry.get("config").is_none()),
        "{stdout}"
    );
    let (code, _, stderr) = run(&[&path, "--config", "naive"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("no config naive"), "{stderr}");
}

/// Each malformed config is an error at its position.
#[test]
fn malformed_configs_are_errors_with_positions() {
    let atomic = "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 }";
    let cases = [
        (
            "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 }\nconfig atomic { cap = 2 }",
            ":38:1:",
            "duplicate config atomic",
        ),
        (
            "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoUnderDelivery holds }",
            ":37:84:",
            "config atomic: unknown property NoUnderDelivery",
        ),
        (
            "config atomic { atomic = true, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery reachable }",
            ":37:84:",
            "config atomic: NoOverDelivery expects holds or violated, got reachable",
        ),
        (
            "config atomic { atomic = true, served = 1, scope Handler = 2, Int = 0..3 }",
            ":37:34:",
            "config atomic: served is a var; a config pins rel values",
        ),
        (
            "config atomic { atomic = true, Handler = 1, scope Handler = 2, Int = 0..3 }",
            ":37:34:",
            "config atomic: Handler is not a rel",
        ),
        (
            "config atomic { atomic = true, cap > 0, scope Handler = 2, Int = 0..3 }",
            ":37:34:",
            "config atomic: a pin is `rel = value` or `Member.rel = value`",
        ),
        (
            "config atomic { atomic = true, atomic = false, cap = 1, scope Handler = 2, Int = 0..3 }",
            ":37:34:",
            "config atomic pins atomic twice",
        ),
        (
            "config atomic { atomic = true, cap = 1, scope Int = 0..3 }",
            ":37:3:",
            "config atomic: no scope for Handler",
        ),
        (
            "config atomic { atomic = true, cap = R1, scope Handler = 2, Int = 0..3 }",
            ":37:34:",
            "config atomic:",
        ),
    ];
    for (index, (replacement, position, message)) in cases.into_iter().enumerate() {
        let path = variant(&format!("bad{index}"), atomic, replacement);
        let (code, _, stderr) = run(&[&path]);
        assert_eq!(code, Some(2), "{replacement}: {stderr}");
        assert!(stderr.contains(position), "{replacement}: {stderr}");
        assert!(stderr.contains(message), "{replacement}: {stderr}");
    }
}

#[test]
fn per_member_pins_cover_every_member() {
    let source = "model Sequenced {
  enum Run = R1 | R2 | R3
  rel seq: Run -> one Nat
  var at: one Nat
  init { at = 0 }
  behavior step() { guard { at < 2 } update { at = at + 1 } }
  invariant Ordered { R1.seq < R2.seq }
  config partial { R1.seq = 1, R2.seq = 2, scope Int = 0..3 }
}\n";
    let path = std::env::temp_dir().join(format!(
        "idealis-configs-{}-partial.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains(":8:20:"), "{stderr}");
    assert!(
        stderr.contains("config partial: seq pins R1, R2 but not R3; pin every member of Run"),
        "{stderr}"
    );
}

#[test]
fn ir_is_generated_for_one_config_and_checks_the_same() {
    let path = fixture("frequency-cap.ideal");
    let (code, _, stderr) = run(&["generate", &path, "ir"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("--config"), "{stderr}");
    let (code, ir, stderr) = run(&["generate", &path, "ir", "--config", "bound"]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir_path =
        std::env::temp_dir().join(format!("idealis-configs-{}-bound.json", std::process::id()));
    std::fs::write(&ir_path, &ir).unwrap();
    let (_, from_ir, stderr) = run(&[ir_path.to_str().unwrap(), "--checker", "reference"]);
    assert!(!from_ir.is_empty(), "{stderr}");
    let (_, from_source, _) = run(&[&path, "--config", "bound", "--checker", "reference"]);
    let strip = |out: &str| {
        verdicts(out)
            .into_iter()
            .map(|(_, question, checker, verdict, depth)| (question, checker, verdict, depth))
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&from_ir), strip(&from_source));
}

#[test]
fn analysis_commands_take_a_config() {
    let path = fixture("frequency-cap.ideal");
    let (code, stdout, stderr) = run(&["witness", &path, "NoOverDelivery", "--config", "naive"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("\"read\""), "{stdout}");
    let (code, stdout, stderr) = run(&["dead-code", &path, "--config", "atomic"]);
    // The naive behaviors never run when atomic is pinned true.
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stdout.contains("\"unreachable\""), "{stdout}");
    let (code, _, stderr) = run(&["capabilities", &path, "--config", "bound"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, _, stderr) = run(&["capabilities", &path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("choose one with --config NAME"), "{stderr}");
}

#[test]
fn other_commands_refuse_a_model_with_configs() {
    let path = fixture("frequency-cap.ideal");
    let (code, _, stderr) = run(&["coverage", &path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("has configs naive, atomic, bound"),
        "{stderr}"
    );
    let (code, _, stderr) = run(&["coverage", &path, "--config", "naive"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("coverage does not take --config"),
        "{stderr}"
    );
}

#[test]
fn a_composition_pins_the_rels_behind_its_ports_and_restates_component_expectations() {
    let path = fixture("composition/system.ideal");
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    assert_eq!(
        verdict_of(&verdicts, "strict", "east_WithinCap", "reference").0,
        "holds"
    );
    assert_eq!(
        verdict_of(&verdicts, "loose", "east_WithinCap", "reference").0,
        "violated"
    );
}

// Review of #238.

fn source(name: &str, text: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "idealis-configs-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

const SHARED: &str = "model Shared {\n\
    enum A = Same | AOnly\n\
    enum B = Same | BOnly\n\
    var x: one Bool\n\
    init { x = false }\n\
    behavior go() { update { x = true } }\n";

/// `SHARED` with `rest` inside its braces.
fn shared(rest: &str) -> String {
    format!("{SHARED}{rest}}}\n")
}

#[test]
fn a_pin_resolves_a_member_shared_by_two_enums() {
    let path = source(
        "shared-pin",
        &shared(
            "rel b: one B\n\
             invariant IsSame { b = Same }\n\
             config same { b = Same }\n\
             config other { b = BOnly } expect { IsSame violated }\n",
        ),
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let verdicts = verdicts(&stdout);
    assert_eq!(
        verdict_of(&verdicts, "same", "IsSame", "reference").0,
        "holds"
    );
    assert_eq!(
        verdict_of(&verdicts, "other", "IsSame", "reference").0,
        "violated"
    );
}

#[test]
fn a_per_member_pin_takes_the_member_of_the_relation_source() {
    let path = source(
        "shared-member-pin",
        &shared(
            "rel r: B -> one Bool\n\
             invariant SameIsTrue { Same.r = true }\n\
             config c { Same.r = true, BOnly.r = false }\n",
        ),
    );
    let (code, stdout, stderr) = run(&[&path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert_eq!(
        verdict_of(&verdicts(&stdout), "c", "SameIsTrue", "reference").0,
        "holds"
    );
}

#[test]
fn a_pin_cannot_name_an_internal_member() {
    let path = source(
        "internal-pin",
        &shared("rel b: one B\ninvariant Ok { x = x }\nconfig c { b = B_Same }\n"),
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("unknown name B_Same"), "{stderr}");
}

#[test]
fn a_pin_that_cannot_be_a_fixed_value_is_an_error() {
    let path = source(
        "open-pin",
        "model Open {\n\
         entity S\n\
         rel r: S -> set S\n\
         var x: one Bool\n\
         init { x = false }\n\
         behavior go() { update { x = true } }\n\
         invariant Ok { x = x }\n\
         config c { r = if { true } then S -> S else none, scope S = 7 }\n}\n",
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config c") && stderr.contains("fixed value"),
        "{stderr}"
    );
    assert!(stderr.contains(":8:"), "{stderr}");
}

#[test]
fn generated_rust_conformance_checks_the_selected_config() {
    let (code, stdout, stderr) = run(&[
        "generate",
        &fixture("frequency-cap.ideal"),
        "rust",
        "--config",
        "atomic",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    // `conformance()` lowers the embedded model to the selected config
    // through `conformance_in` (#315).
    assert!(
        stdout.contains("conformance_in::<I>(\"atomic\", budget)")
            && stdout.contains(".configured(config)"),
        "conformance must lower the embedded model to the selected config"
    );
    let plain_model = source(
        "plain-rust",
        "model Plain {\n  var x: one Bool\n  init { x = false }\n  behavior go() { update { x = true } }\n  invariant Ok { x = x }\n}\n",
    );
    let (code, plain, stderr) = run(&["generate", &plain_model, "rust"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!plain.contains(".configured("), "{plain}");
}

// Issue #245: validate and observation-pair on a model with configs.

fn run_with_input(args: &[&str], input: &Value) -> (Option<i32>, String, String) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The command may exit before reading stdin (a refused --config), so a
    // broken pipe here is not a test failure; the exit status is checked below.
    let _ = child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes());
    let output = child.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The naive over-delivery: both handlers read 0, then both deliver, so the
/// last step reaches `served = 2 > cap`, the state that config naive expects
/// `NoOverDelivery` to be violated in.
fn over_delivery() -> Value {
    serde_json::json!({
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

fn served(stdout: &str) -> Value {
    let response: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    response["state"]["served"].clone()
}

#[test]
fn validate_takes_a_config_and_does_not_constrain_by_a_violated_invariant() {
    let path = fixture("frequency-cap.ideal");
    let (code, _, stderr) = run_with_input(&["validate", &path, "-"], &over_delivery());
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("choose one with --config NAME"), "{stderr}");

    let (code, stdout, stderr) = run_with_input(
        &["validate", &path, "-", "--config", "naive"],
        &over_delivery(),
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(served(&stdout), 2, "{stdout}");
}

#[test]
fn validate_on_the_ir_of_a_config_keeps_its_expectations() {
    let path = fixture("frequency-cap.ideal");
    let (code, ir, stderr) = run(&["generate", &path, "ir", "--config", "naive"]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir_json: Value = serde_json::from_str(&ir).unwrap();
    assert_eq!(
        ir_json["expectations"],
        serde_json::json!({"NoOverDelivery": "violated"})
    );
    let ir_path =
        std::env::temp_dir().join(format!("idealis-configs-{}-naive.json", std::process::id()));
    std::fs::write(&ir_path, &ir).unwrap();
    let ir_path = ir_path.to_str().unwrap();
    let (code, stdout, stderr) = run_with_input(&["validate", ir_path, "-"], &over_delivery());
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(served(&stdout), 2, "{stdout}");
    // The IR keeps the verdict, so checking it passes as the source does.
    let (code, _, stderr) = run(&[ir_path, "--checker", "reference"]);
    assert_eq!(code, Some(0), "{stderr}");
}

#[test]
fn an_ir_expectation_must_name_a_property_of_a_matching_kind() {
    let (code, ir, stderr) = run(&[
        "generate",
        &fixture("frequency-cap.ideal"),
        "ir",
        "--config",
        "naive",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir: Value = serde_json::from_str(&ir).unwrap();
    for (name, expectations, error) in [
        (
            "unknown",
            serde_json::json!({"Missing": "violated"}),
            "unknown property Missing",
        ),
        (
            "kind",
            serde_json::json!({"NoOverDelivery": "reachable"}),
            "NoOverDelivery expects holds or violated, got reachable",
        ),
    ] {
        let mut ir = ir.clone();
        ir["expectations"] = expectations;
        let ir_path = std::env::temp_dir().join(format!(
            "idealis-configs-{}-ir-{name}.json",
            std::process::id()
        ));
        std::fs::write(&ir_path, ir.to_string()).unwrap();
        let (code, _, stderr) = run(&[ir_path.to_str().unwrap(), "--checker", "reference"]);
        assert_eq!(code, Some(2), "{stderr}");
        assert!(stderr.contains(error), "{stderr}");
    }
}

#[test]
fn validate_still_constrains_by_invariants_and_transitions_expected_to_hold() {
    let strict = variant(
        "strict",
        "invariant BoundedOverDelivery",
        "invariant Strict { served <= cap }\ninvariant BoundedOverDelivery",
    );
    let (code, _, stderr) = run_with_input(
        &["validate", &strict, "-", "--config", "naive"],
        &over_delivery(),
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("outside the model: invariant Strict"),
        "{stderr}"
    );

    // A transition property constrains where it is expected to hold and is
    // ignored where it is expected to be violated.
    let transition = variant(
        "transition",
        "invariant BoundedOverDelivery",
        "transition WithinCap on deliver { after(served) <= cap }\ninvariant BoundedOverDelivery",
    );
    let (code, _, stderr) = run_with_input(
        &["validate", &transition, "-", "--config", "naive"],
        &over_delivery(),
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("outside the model: transition WithinCap"),
        "{stderr}"
    );
    let text = std::fs::read_to_string(&transition).unwrap().replace(
        "expect { NoOverDelivery violated }\n  config atomic",
        "expect { NoOverDelivery violated, WithinCap violated }\n  config atomic",
    );
    let ignored = source("transition-violated", &text);
    let (code, stdout, stderr) = run_with_input(
        &["validate", &ignored, "-", "--config", "naive"],
        &over_delivery(),
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(served(&stdout), 2, "{stdout}");
}

#[test]
fn observation_pair_takes_a_config() {
    let path = variant(
        "observation",
        "invariant NoOverDelivery",
        "reachable OverDelivered { served = 2 }\ninvariant NoOverDelivery",
    );
    let query =
        serde_json::json!({"at": "OverDelivered", "observe": ["served"], "distinguish": ["seen"]});
    let (code, _, stderr) = run_with_input(&["observation-pair", &path, "-"], &query);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("choose one with --config NAME"), "{stderr}");
    let (code, stdout, stderr) = run_with_input(
        &["observation-pair", &path, "-", "--config", "naive"],
        &query,
    );
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["complete"], true, "{stdout}");
    assert_ne!(report["verdict"], "unknown", "{stdout}");
    // Atomic never delivers past the cap, so the point is unreachable.
    let (code, stdout, stderr) = run_with_input(
        &["observation-pair", &path, "-", "--config", "atomic"],
        &query,
    );
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "unreachable", "{stdout}");
    assert_eq!(report["complete"], true, "{stdout}");
}
