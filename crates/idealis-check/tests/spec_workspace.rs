use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn split_spec_indexes_links_and_a_broken_boundary_interaction_fails() {
    let root = std::env::temp_dir().join(format!("idealis-spec-workspace-{}", std::process::id()));
    fs::create_dir_all(root.join("spec")).unwrap();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    write(
        "main.spec.ideal",
        r#"
import { #sending, #receiving, grounding #transfer.integration-test } from "./spec/delivery.spec.ideal"
specification #transfer {
  name = "Transfer"
  model = "flow.project.ideal"
  facade = "flow.project.ideal"

}
"#,
    );
    let delivery_spec = r#"
import { #transfer.token } from "./terms.spec.ideal"
specification #transfer.delivery {
  name = "Delivery"
  model = "receiver-model.ideal"
  grounding #transfer.integration-test {
    model = "flow.project.ideal"
    implementation = { path: "runtime.ts", symbol: #deliver_item }
    test = { path: "runtime.test.ts", symbol: #replay }
  }
  grounding #transfer.unused-test {
    implementation = { path: "runtime.ts", symbol: "unused" }
    test = { path: "runtime.test.ts", symbol: "unused" }
  }
  domain #sending {
    name = "Sending"
    context #sending.outbox {
      name = "Outbox"
      models = [#sender]
    }
  }
  domain #receiving {
    name = "Receiving"
    context #receiving.inbox {
      name = "Inbox"
      models = [#receiver]
      rule #transfer.after-send {
        text = "A token can be delivered only after it has been sent."
        terms = [#transfer.token]
        claim "sender-model.ideal" #CanSend reachable
        claim #CanReceive reachable
        integration #DeliveryAfterSend holds
        integration #DeliveryPossible reachable
      }
    }
  }
}
"#;
    write(
        "spec/terms.spec.ideal",
        r#"
specification #transfer.terms {
  name = "Transfer vocabulary"
  model = "unused.project.ideal"
  term #transfer.token {
    kind = state
    model = [{ path: "flow.ideal", name: "sent" }]
    name = "Token"
    description = "Token being transferred."
  }
  term #transfer.unused {
    kind = state
    name = "Unused token"
    description = "A term used elsewhere."
  }
  rule #transfer.unused-check {
    text = "This check is outside the entry specification."
    terms = [#transfer.token, #transfer.unused]
    claim MissingCheck holds
  }
}
"#,
    );
    write(
        "sender-model.ideal",
        "model Sender {\n  enum Token = Item\n  var sent: set Token\n  init { no sent }\n  behavior send() { update { sent = Token } }\n  reachable CanSend { some sent }\n}\n",
    );
    write(
        "receiver-model.ideal",
        "model Receiver {\n  enum Token = Item\n  var delivered: set Token\n  init { no delivered }\n  behavior deliver() { update { delivered = Token } }\n  reachable CanReceive { some delivered }\n}\n",
    );
    write("spec/delivery.spec.ideal", delivery_spec);
    write(
        "flow.project.ideal",
        "import \"./flow.ideal\"\nimport { Sender } from \"./send.ideal\"\n\
         import { Receiver } from \"./receive.ideal\"\n\
         instance sender = Sender\ninstance receiver = Receiver\n\
         connect sender.sent <- sent\nconnect receiver.sent <- sent\n\
         connect receiver.delivered <- delivered\n",
    );
    write(
        "flow.ideal",
        "\n// Model header below the preamble.\nmodel #Flow {\n  enum #Token = #Item\n  var #sent: set #Token\n  var #delivered: set Token\n  init { no sent, no delivered }\n  invariant #DeliveryAfterSend { delivered in sent }\n  invariant #OneToken { #sent <= 1 }\n  reachable #DeliveryPossible { some delivered }\n  scope steps = 3\n}\n",
    );
    write(
        "send.ideal",
        "export model Sender {\n  port write sent: set Token\n  export action #send() { #sent' = Token }\n}\n",
    );
    let receive = "export model Receiver {\n  port read sent: set Token\n  port write delivered: set Token\n  export behavior #deliver() { guard { some sent } update { delivered = Token } }\n}\n";
    write("receive.ideal", receive);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let compile = run(&["spec-compile", "main.spec.ideal"]);
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let merged: Value = serde_json::from_slice(&compile.stdout).unwrap();
    assert_eq!(merged["spec"]["rules"][0]["context"], "receiving.inbox");
    assert_eq!(merged["spec"]["rules"].as_array().unwrap().len(), 1);
    assert_eq!(merged["spec"]["terms"].as_array().unwrap().len(), 1);
    let groundings = merged["spec"]["groundings"].as_array().unwrap();
    assert_eq!(groundings.len(), 1);
    assert_eq!(groundings[0]["id"], "transfer.integration-test");
    assert_eq!(groundings[0]["implementation"]["symbol"], "deliver_item");
    let grounding_index = run(&[
        "spec-index",
        "main.spec.ideal",
        "#transfer.integration-test",
    ]);
    assert!(grounding_index.status.success());
    let grounding_index: Value = serde_json::from_slice(&grounding_index.stdout).unwrap();
    assert_eq!(grounding_index["symbols"][0]["kind"], "grounding");
    assert_eq!(
        grounding_index["symbols"][0]["definitions"][0]["file"],
        "spec/delivery.spec.ideal"
    );
    assert_eq!(
        grounding_index["symbols"][0]["references"][0]["file"],
        "main.spec.ideal"
    );
    let indexed = run(&["spec-index", "main.spec.ideal", "#transfer.token"]);
    assert!(
        indexed.status.success(),
        "{}",
        String::from_utf8_lossy(&indexed.stderr)
    );
    let index: Value = serde_json::from_slice(&indexed.stdout).unwrap();
    assert!(
        index["symbols"][0]["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|site| site["file"] == "spec/delivery.spec.ideal")
    );
    // The term names the declaration; the model does not name the term.
    assert!(
        index["symbols"][0]["outgoing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["kind"] == "declaration" && link["id"] == "flow.ideal::sent"),
        "{index}"
    );

    assert_eq!(index["unresolvedModels"], json!([]));
    assert!(
        !index["symbols"][0]["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|site| site["file"] == "spec/terms.spec.ideal")
    );
    let model_index = run(&["spec-index", "main.spec.ideal", "#Flow"]);
    let model_index: Value = serde_json::from_slice(&model_index.stdout).unwrap();
    assert_eq!(model_index["symbols"][0]["definitions"][0]["line"], 3);

    let rule = run(&["spec-index", "main.spec.ideal", "#transfer.after-send"]);
    assert!(rule.status.success());
    let rule: Value = serde_json::from_slice(&rule.stdout).unwrap();
    assert!(
        rule["symbols"][0]["outgoing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["kind"] == "check"
                && link["id"] == "flow.project.ideal::DeliveryAfterSend")
    );
    let property = run(&["spec-index", "main.spec.ideal", "#DeliveryAfterSend"]);
    assert!(property.status.success());
    let property: Value = serde_json::from_slice(&property.stdout).unwrap();
    // The term's binding indexes flow.ideal too; the rule claims the facade's check.
    let facade = property["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .find(|symbol| symbol["id"] == "flow.project.ideal::DeliveryAfterSend")
        .unwrap_or_else(|| panic!("{property}"));
    assert!(!facade["definitions"].as_array().unwrap().is_empty());
    assert!(
        facade["incoming"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["kind"] == "rule" && link["id"] == "transfer.after-send")
    );
    assert!(
        facade["outgoing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["kind"] == "state" && link["id"] == "flow.project.ideal::sent")
    );
    assert!(
        grounding_index["symbols"][0]["outgoing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["kind"] == "test" && link["id"] == "runtime.test.ts::replay")
    );
    let checked = run(&["spec-check", "main.spec.ideal", "--require-integration"]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stdout)
    );
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(report["status"], "matched");
    assert_eq!(
        report["rules"][0]["claims"][2]["contexts"],
        json!(["receiving.inbox", "sending.outbox"])
    );

    let trace = &report["rules"][0]["claims"][3]["evidence"]["trace"]["commands"];
    assert!(
        trace
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["kind"] == "sender_send")
    );
    assert!(
        trace
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["kind"] == "receiver_deliver")
    );

    write(
        "receive.ideal",
        &receive.replace("guard { some sent } ", ""),
    );
    let broken = run(&["spec-check", "main.spec.ideal", "--require-integration"]);
    assert_eq!(
        broken.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&broken.stderr)
    );
    let report: Value = serde_json::from_slice(&broken.stdout).unwrap();
    assert_eq!(
        report["rules"][0]["claims"][2]["evidence"]["verdict"],
        "violated"
    );
    assert!(!report["rules"][0]["claims"][2]["evidence"]["trace"].is_null());
    assert_eq!(report["rules"][0]["claims"][0]["status"], "matched");
    assert_eq!(report["rules"][0]["claims"][1]["status"], "matched");

    let entry = fs::read_to_string(root.join("main.spec.ideal")).unwrap();
    let (body, _) = entry.trim_end().rsplit_once('}').unwrap();
    write(
        "main.spec.ideal",
        &format!(
            r#"{body}
  rule #transfer.leak {{
    text = "A transitive dependency does not introduce a name here."
    terms = [#transfer.token]
    unformalized = "Scope test"
  }}
}}
"#
        ),
    );
    let transitive = run(&["spec-compile", "main.spec.ideal"]);
    assert!(!transitive.status.success());
    assert!(String::from_utf8_lossy(&transitive.stderr).starts_with("main.spec.ideal:"));
    assert!(
        String::from_utf8_lossy(&transitive.stderr).contains("term transfer.token is not in scope")
    );
    write("main.spec.ideal", &entry);

    write(
        "spec/delivery.spec.ideal",
        &delivery_spec.replace(
            "terms = [#transfer.token]",
            "terms = [#transfer.token, #transfer.unused]",
        ),
    );
    let missing_import = run(&["spec-compile", "main.spec.ideal"]);
    assert!(!missing_import.status.success());
    assert!(
        String::from_utf8_lossy(&missing_import.stderr)
            .contains("term transfer.unused is not in scope")
    );
    write(
        "spec/delivery.spec.ideal",
        &delivery_spec.replace(
            "import { #transfer.token }",
            "import { #transfer.not-found }",
        ),
    );
    let invalid_import = run(&["spec-compile", "main.spec.ideal"]);
    assert!(!invalid_import.status.success());
    assert!(
        String::from_utf8_lossy(&invalid_import.stderr)
            .contains("does not define transfer.not-found")
    );

    write(
        "spec/delivery.spec.ideal",
        &format!("import {{ #transfer }} from \"../main.spec.ideal\"\n{delivery_spec}"),
    );
    let cycle = run(&["spec-compile", "main.spec.ideal"]);
    assert!(!cycle.status.success());
    assert!(String::from_utf8_lossy(&cycle.stderr).contains("import cycle"));
    fs::remove_dir_all(root).unwrap();
}
