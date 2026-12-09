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
    let directory = std::env::temp_dir().join(format!(
        "idealis-composition-{}-{}",
        std::process::id(),
        from.len() * 31 + to.len()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    for entry in std::fs::read_dir(root().join("fixtures/composition/stores")).unwrap() {
        let entry = entry.unwrap();
        let mut text = std::fs::read_to_string(entry.path()).unwrap();
        if entry.file_name() == file {
            assert!(text.contains(from), "{from}");
            text = text.replace(from, to);
        }
        std::fs::write(directory.join(entry.file_name()), text).unwrap();
    }
    directory
        .join("system.ideal")
        .to_string_lossy()
        .into_owned()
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
