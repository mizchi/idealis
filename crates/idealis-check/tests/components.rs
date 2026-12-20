use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/model-patterns/offline-merge/two-stores")
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap()
}

fn report(args: &[&str]) -> Value {
    let output = run(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn rejects(args: &[&str], message: &str) {
    let output = run(args);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(stderr.contains(message), "{stderr}");
}

/// A copy of the example's files, so a test can change one of them.
fn copy_example(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("rcheck-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for file in std::fs::read_dir(example()).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), directory.join(file.file_name())).unwrap();
    }
    directory
}

#[test]
fn two_instances_of_one_component_reach_independent_receipts() {
    let manifest = example().join("model.project.ideal");
    let result = report(&["witness", manifest.to_str().unwrap(), "IndependentReceipts"]);
    assert_eq!(result["complete"], true);
    assert_eq!(result["trace"]["commands"].as_array().unwrap().len(), 5);
}

#[test]
fn a_component_instance_is_checked_inside_its_host() {
    let directory = copy_example("component-host");
    std::fs::write(
        directory.join("host.ideal"),
        "model Host {\n  var inbox: Request -> lone Nat\n  scope Int = 0..2, steps = 4\n}",
    )
    .unwrap();
    let project = directory.join("host.project.ideal");
    std::fs::write(
        &project,
        "import \"./host.ideal\"\nimport \"./request-types.ideal\"\n\
         import { Delivery } from \"./delivery.component.ideal\"\n\
         instance subscriber = Delivery\nconnect subscriber.receipt <- inbox\n",
    )
    .unwrap();
    let try_project = [project.to_str().unwrap()];
    let result = report(&try_project);
    assert_eq!(result[0]["answers"][0]["verdict"], "holds");

    std::fs::write(
        directory.join("host.ideal"),
        "model Host {\n  var inbox: Request -> one Nat\n  scope Int = 0..2, steps = 4\n}",
    )
    .unwrap();
    rejects(
        &try_project,
        "subscriber.receipt requires Request -> lone Nat, but inbox has Request -> one Nat",
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_type_correct_receipt_writer_can_still_break_a_linked_contract() {
    let manifest = example().join("model.project.ideal");
    let good = report(&["contracts", manifest.to_str().unwrap()]);
    assert_eq!(good["status"], "matched");
    let subscriber = &good["components"]["westDelivery"];
    assert_eq!(
        subscriber["assumptions"][0]["check"],
        "westDelivery_StableInput"
    );
    assert_eq!(subscriber["assumptions"][0]["verdict"], "holds");
    assert_eq!(subscriber["guarantees"][0]["verdict"], "holds");
    assert_eq!(subscriber["exercises"][0]["verdict"], "reachable");

    let directory = copy_example("receipt-contract");
    let storage = directory.join("storage.component.ideal");
    let changed = std::fs::read_to_string(&storage).unwrap().replacen(
        "  guarantee ReceiptWithinHead",
        "  behavior forget(request: Request) {\n    guard { some request.receipt }\n    \
         update { receipt = receipt - request -> request.receipt }\n  }\n\n  guarantee ReceiptWithinHead",
        1,
    );
    std::fs::write(storage, changed).unwrap();
    let output = run(&[
        "contracts",
        directory.join("model.project.ideal").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let broken: Value = serde_json::from_slice(&output.stdout).unwrap();
    let subscriber = &broken["components"]["westDelivery"];
    let assumption = &subscriber["assumptions"][0];
    assert_eq!(assumption["verdict"], "violated");
    assert_eq!(
        assumption["evidence"]["trace"]["commands"][1]["kind"],
        "west_forget"
    );
    assert_eq!(subscriber["guarantees"][0]["verdict"], "violated");
    assert_eq!(subscriber["status"], "assumption_failed");
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_finite_harness_supplies_input_and_exposes_vacuous_delivery() {
    let harness = example().join("delivery-harness.project.ideal");
    let good = report(&["contracts", harness.to_str().unwrap()]);
    let exercise = &good["components"]["subscriber"]["exercises"][0];
    let commands = exercise["evidence"]["trace"]["commands"]
        .as_array()
        .unwrap();
    assert_eq!(commands[0]["kind"], "publish");
    assert_eq!(commands[1]["kind"], "subscriber_send");
    assert_eq!(commands[0]["request"], commands[1]["request"]);

    let limit = run(&["contracts", harness.to_str().unwrap(), "--max-states", "1"]);
    assert_eq!(limit.status.code(), Some(3), "{limit:?}");
    let limited: Value = serde_json::from_slice(&limit.stdout).unwrap();
    assert_eq!(
        limited["components"]["subscriber"]["status"],
        "inconclusive"
    );
    assert_eq!(limited["diagnostics"][0]["resource"], "states");

    let directory = copy_example("delivery-harness");
    std::fs::write(directory.join("delivery-harness.ideal"), "model NoDelivery {\n  var input: Request -> lone Nat\n  init { no input }\n  scope Int = 0..2, steps = 6\n}\n").unwrap();
    let manifest = directory.join("delivery-harness.project.ideal");
    let no_input = run(&["contracts", manifest.to_str().unwrap()]);
    assert_eq!(no_input.status.code(), Some(1), "{no_input:?}");
    let no_input: Value = serde_json::from_slice(&no_input.stdout).unwrap();
    assert_eq!(
        no_input["components"]["subscriber"]["assumptions"][0]["verdict"],
        "holds"
    );
    assert_eq!(
        no_input["components"]["subscriber"]["guarantees"][0]["verdict"],
        "holds"
    );
    assert_eq!(
        no_input["components"]["subscriber"]["status"],
        "exercise_unreachable"
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn contracts_point_at_the_component_file() {
    let model = example().join("model.project.ideal");
    let report = String::from_utf8(run(&["contracts", model.to_str().unwrap()]).stdout).unwrap();
    assert!(
        report.contains("two-stores/storage.component.ideal:"),
        "{report}"
    );
}
