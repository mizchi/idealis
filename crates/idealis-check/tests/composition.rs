//! Composition written in `.ideal` itself: `import`, `export model`, ports,
//! `instance` and `connect` link to the same model as a hand-linked file
//! (plan 0164).
use idealis_check::project;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/composition/stores")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn verdicts(path: &str) -> Vec<(String, String)> {
    let (model, _) = project::load_model_source(path).unwrap_or_else(|error| panic!("{error}"));
    idealis_check::questions(&model)
        .into_iter()
        .map(|question| {
            let report = idealis_check::check(
                &model,
                &question.name,
                &idealis_check::Selection::Named("reference".into()),
                idealis_check::Budget::default(),
            )
            .unwrap();
            (question.name, format!("{:?}", report.answers[0].verdict))
        })
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect()
}

/// A copy of the fixture directory with one file replaced.
fn variant(file: &str, from: &str, to: &str) -> String {
    variants(&[(file, from, to)])
}

/// A copy of the fixture directory with each `(file, from, to)` applied, in
/// its own directory. A file that is not in the fixture is created with `to`.
fn variants(changes: &[(&str, &str, &str)]) -> String {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directory =
        std::env::temp_dir().join(format!("idealis-composition-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for entry in std::fs::read_dir(root().join("fixtures/composition/stores")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), directory.join(entry.file_name())).unwrap();
    }
    for (file, from, to) in changes {
        let path = directory.join(file);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => {
                assert!(text.contains(from), "{file}: {from}");
                text.replace(from, to)
            }
            Err(_) => (*to).to_owned(),
        };
        std::fs::write(path, text).unwrap();
    }
    directory
        .join("system.ideal")
        .to_string_lossy()
        .into_owned()
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn error(path: &str) -> String {
    match project::load_model_source(path) {
        Ok(_) => panic!("{path} loaded"),
        Err(error) => error,
    }
}

#[test]
fn a_composition_links_to_the_hand_linked_model() {
    let composed = verdicts(&fixture("system.ideal"));
    assert_eq!(composed, verdicts(&fixture("flat.ideal")));
    assert!(composed.iter().any(|(name, _)| name == "east_WithinHead"));
    assert!(
        composed
            .iter()
            .any(|(name, _)| name == "eastDelivery_SeenCommitted")
    );
}

#[test]
fn exported_behaviors_are_the_public_operations() {
    let (_, exports) = project::load_public_binding_source(&fixture("system.ideal")).unwrap();
    assert_eq!(exports.into_iter().collect::<Vec<_>>(), ["east_commit"]);
}

#[test]
fn component_contracts_are_checked_on_the_linked_model() {
    let report = project::check_contracts(
        &fixture("system.ideal"),
        idealis_model::reference::SearchBudget::for_states(100_000),
    )
    .unwrap();
    let east = &report["components"]["east"];
    assert_eq!(
        east["guarantees"][0]["check"], "east_WithinHead",
        "{report}"
    );
    assert_eq!(east["exercises"][0]["check"], "east_CanCommit", "{report}");
    assert_eq!(east["status"], "matched");
}

#[test]
fn a_read_port_cannot_be_written_and_the_error_points_at_the_component() {
    let path = variant(
        "delivery.ideal",
        "update { seen = seen + r }",
        "update {\n      seen = seen + r\n      receipt = none\n    }",
    );
    let message = error(&path);
    assert!(message.contains("delivery.ideal:9:"), "{message}");
    assert!(message.contains("cannot write eastReceipt"), "{message}");
}

#[test]
fn every_port_is_connected() {
    let path = variant(
        "system.ideal",
        "connect eastDelivery.receipt <- eastReceipt\n",
        "",
    );
    let message = error(&path);
    assert!(
        message.contains("eastDelivery is missing port receipt"),
        "{message}"
    );
}

#[test]
fn a_type_error_in_a_component_points_at_its_file() {
    let path = variant("storage.ideal", "head < 2 }", "head < R1 }");
    let message = error(&path);
    assert!(message.contains("storage.ideal:10:"), "{message}");
}

#[test]
fn a_read_port_can_follow_another_instance_state() {
    let path = variant(
        "system.ideal",
        "invariant HeadBounded",
        "instance audit = Audit\nconnect audit.head <- east.head\nimport { Audit } from \"./audit.ideal\"\ninvariant HeadBounded",
    );
    let directory = Path::new(&path).parent().unwrap();
    std::fs::write(
        directory.join("audit.ideal"),
        "export model Audit {\n  port read head: one Nat\n  var peak: one Nat\n  init { peak = 0 }\n  behavior note() {\n    guard { peak < head }\n    update { peak = head }\n  }\n  invariant PeakBelowHead { peak <= head }\n}\n",
    )
    .unwrap();
    let composed = verdicts(&path);
    assert!(
        composed.contains(&("audit_PeakBelowHead".into(), "Holds".into())),
        "{composed:?}"
    );
}

#[test]
fn an_eventually_always_property_in_a_component_takes_the_instance_name() {
    // `variant` names its directory by the lengths of the replacement, so
    // the comment keeps it apart from the other audit test's.
    let path = variant(
        "system.ideal",
        "invariant HeadBounded",
        "// eventually always\ninstance audit = Audit\nconnect audit.head <- east.head\nimport { Audit } from \"./audit.ideal\"\ninvariant HeadBounded",
    );
    let directory = Path::new(&path).parent().unwrap();
    std::fs::write(
        directory.join("audit.ideal"),
        "export model Audit {\n  port read head: one Nat\n  var peak: one Nat\n  init { peak = 0 }\n  behavior note() {\n    guard { peak < head }\n    update { peak = head }\n  }\n  eventually always Settles with {} { peak = head }\n}\n",
    )
    .unwrap();
    let (model, _) = project::load_model_source(&path).unwrap_or_else(|error| panic!("{error}"));
    let temporal: Vec<_> = model
        .temporal
        .iter()
        .map(|check| (check.name.as_str(), check.always))
        .collect();
    assert_eq!(temporal, [("audit_Settles", true)]);
}

#[test]
fn a_write_port_must_bind_a_variable_of_the_composition() {
    let path = variant(
        "system.ideal",
        "connect east.receipt <- eastReceipt",
        "connect east.receipt <- eastDelivery.seen",
    );
    let message = error(&path);
    assert!(message.contains("system.ideal:"), "{message}");
    assert!(
        message.contains("east.receipt is a write port"),
        "{message}"
    );
}

#[test]
fn an_unexported_name_cannot_be_imported() {
    let path = variant("types.ideal", "export enum Request", "enum Request");
    let message = error(&path);
    assert!(
        message.contains("types.ideal does not export Request"),
        "{message}"
    );
}

/// Models that only name something `connect`, `instance` or `export` are not
/// compositions, and load as they did before the composition syntax.
#[test]
fn names_that_match_composition_keywords_stay_plain_models() {
    let directory = std::env::temp_dir().join(format!("plain-keywords-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, source) in [
        (
            "behavior.ideal",
            "model Conn\nvar up: one Bool\ninit { up = false }\nbehavior connect() { guard { up = false } update { up = true } }\nbehavior export() { update { up = false } }\nreachable Up { up = true }\nscope steps = 2\n",
        ),
        (
            "member.ideal",
            "model Kinds\nenum Kind = instance | template | export | connect\nvar kind: one Kind\ninit { kind = instance }\nbehavior pick(k: Kind) { update { kind = k } }\nreachable Exported { kind = export }\nscope steps = 2\n",
        ),
    ] {
        let path = directory.join(name).to_string_lossy().into_owned();
        std::fs::write(&path, source).unwrap();
        assert!(!project::is_composition_file(&path), "{name}");
        project::load_model_source(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    for example in [
        "examples/model-patterns/subscriptions/delivery-race.ideal",
        "examples/model-patterns/stream-terminal/event-source.ideal",
    ] {
        let path = root().join(example).to_string_lossy().into_owned();
        project::load_model_source(&path).unwrap_or_else(|error| panic!("{example}: {error}"));
    }
}

/// `explain` points at the component's file and line and writes its names
/// as the composition does (issue #227).
#[test]
fn explain_on_a_composition_points_at_the_component_line() {
    let path = variant(
        "storage.ideal",
        "guard { no request.receipt, head < 2 }",
        "guard { head < 9 }",
    );
    let storage = Path::new(&path).with_file_name("storage.ideal");
    let (code, stdout, stderr) = run(&["explain", &path]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!("--> {}:10:", storage.display())),
        "{stdout}"
    );
    assert!(stdout.contains("10 |     guard { head < 9 }"), "{stdout}");
    assert!(
        stdout.contains("`east.commit(request = R1)` sets `eastReceipt`"),
        "{stdout}"
    );
    assert!(!stdout.contains("east_"), "{stdout}");
}

#[test]
fn explain_names_a_component_state_and_its_declaration_as_written() {
    let path = variant(
        "storage.ideal",
        "      head = next",
        "      head = {head, next}",
    );
    let (code, stdout, stderr) = run(&["explain", &path]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "`east.commit(request = R1)` leaves `east.head` = {0, 1}, breaking `var head: one Nat`"
        ),
        "{stdout}"
    );
    assert!(stdout.contains("storage.ideal:10:"), "{stdout}");
    assert!(!stdout.contains("east_"), "{stdout}");
}

/// A newtype has no braces of its own; the braces of a later declaration do
/// not give it fields (issue #227).
#[test]
fn a_newtype_does_not_take_the_fields_of_a_later_block() {
    let path = variant(
        "types.ideal",
        "export enum Request = R1 | R2\n",
        "export enum Request = R1 | R2\nexport data Level = Nat\nfact { all seen: Request | seen = seen }\n",
    );
    assert_eq!(verdicts(&path), verdicts(&fixture("system.ideal")));
    let path = variant(
        "types.ideal",
        "export enum Request = R1 | R2\n",
        "export enum Request = R1 | R2\nexport record Pair { seen: Request }\n",
    );
    let message = error(&path);
    assert!(
        message.contains("delivery.ideal:6:7: seen is both a record field and a name of Delivery"),
        "{message}"
    );
}

/// A component's quantifier variables and parameters are its own: a state of
/// the composition with the same name neither clashes with them nor is
/// captured by them (issue #227).
#[test]
fn a_bound_name_of_a_component_may_be_a_name_of_the_composition() {
    let system = std::fs::read_to_string(fixture("system.ideal")).unwrap();
    let path = variants(&[(
        "system.ideal",
        &system,
        &system.replace("eastReceipt", "r").replace(
            "var r:",
            "var request: Request -> lone Nat\ninit { no request }\nvar r:",
        ),
    )]);
    assert_eq!(verdicts(&path), verdicts(&fixture("flat.ideal")));
}

#[test]
fn connecting_an_unknown_state_points_at_the_connect_line() {
    let path = variant(
        "system.ideal",
        "connect eastDelivery.receipt <- eastReceipt",
        "connect eastDelivery.receipt <- nosuch",
    );
    let message = error(&path);
    assert!(
        message.contains("system.ideal:12:1: unknown state nosuch"),
        "{message}"
    );
}

/// An instance names a model that its file declares or imports (issue
/// #227), and models of the same name in other files do not clash.
#[test]
fn an_instance_names_a_model_its_file_imports() {
    let path = variants(&[
        (
            "system.ideal",
            "import { Delivery } from \"./delivery.ideal\"\n",
            "",
        ),
        (
            "storage.ideal",
            "import { Request }",
            "import { Delivery } from \"./delivery.ideal\"\nimport { Request }",
        ),
    ]);
    let message = error(&path);
    assert!(
        message.contains("system.ideal:9:1: unknown model Delivery"),
        "{message}"
    );
    let path = variants(&[
        (
            "other.ideal",
            "",
            "export model Storage {\n  var count: one Nat\n  init { count = 0 }\n}\n",
        ),
        (
            "delivery.ideal",
            "import { Request }",
            "import { Storage } from \"./other.ideal\"\nimport { Request }",
        ),
    ]);
    assert_eq!(verdicts(&path), verdicts(&fixture("system.ideal")));
    let path = variants(&[
        (
            "other.ideal",
            "",
            "export model Storage {\n  var count: one Nat\n  init { count = 0 }\n}\n",
        ),
        (
            "system.ideal",
            "import { Delivery }",
            "import { Storage } from \"./other.ideal\"\nimport { Delivery }",
        ),
    ]);
    let message = error(&path);
    assert!(
        message.contains("system.ideal:4:1: duplicate model Storage"),
        "{message}"
    );
}
