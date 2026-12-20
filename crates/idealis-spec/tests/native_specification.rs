use idealis_spec::{compile_specification, from_json};

const SOURCE: &str = r#"
specification "delivery-test" {
  name = { ja: "配送", en: "Delivery" }
  model = "examples/delivery.project.ideal"

  domain "delivery" {
    name = { ja: "配送", en: "Delivery" }
    context "consumer" {
      name = { ja: "受信", en: "Consumer" }
      models = [worker]
    }
  }

  term "ack" {
    kind = state
    name = { ja: "確認", en: "Acknowledgement" }
    description = """A durable record
of an acknowledged message."""
    aliases = ["ACK"]
    model = [{ path: "examples/delivery.project.ideal", name: "acked" }]
  }

  rule #ACK-AFTER-WRITE {
    context = "consumer"
    text = { ja: "反映後に確認する。", en: "Acknowledge after writing." }
    terms = ["ack"]
    claim DurableAck holds
    clause "initial" {
      text = "The initial attempt writes first."
      claim "examples/initial.ideal" InitialAck holds
      reviewed = "recorded-revision"
    }
  }

  grounding #delivery.replay {
    context = "consumer"
    implementation = { path: "worker.ts", symbol: "consume" }
    test = { path: "worker.test.ts", symbol: "replayDelivery" }
  }
}
"#;

#[test]
fn native_spec_lowers_to_the_same_contract_as_pkl() {
    let value = compile_specification(SOURCE).unwrap();
    let spec = from_json(&value.to_string()).unwrap();
    assert_eq!(value["domains"][0]["contexts"][0]["models"][0], "worker");
    assert_eq!(spec.terms[0].aliases, ["ACK"]);
    assert_eq!(spec.terms[0].model[0].name, "acked");
    assert_eq!(
        spec.rules[0].claims[0].model,
        "examples/delivery.project.ideal"
    );
    assert_eq!(spec.rules[0].context.as_deref(), Some("consumer"));
    assert_eq!(
        spec.rules[0].clauses[0].reviewed.as_deref(),
        Some("recorded-revision")
    );
    assert_eq!(spec.rules[0].id, "ACK-AFTER-WRITE");
    assert_eq!(spec.groundings[0].id.as_deref(), Some("delivery.replay"));
    assert_eq!(spec.groundings[0].test.symbol, "replayDelivery");
}

#[test]
fn native_spec_rejects_unknown_contexts_and_terms() {
    for (before, after) in [
        ("terms = [\"ack\"]", "terms = [\"other\"]"),
        ("context = \"consumer\"", "context = \"other\""),
    ] {
        let error = compile_specification(&SOURCE.replace(before, after)).unwrap_err();
        assert!(error.contains("unknown"), "{error}");
    }
}

#[test]
fn line_text_preserves_layout_in_rules_and_language_maps() {
    let source = SOURCE
        .replace(
            r#"name = { ja: "配送", en: "Delivery" }"#,
            r#"name = {
              ja:
                #| 配送
                #|
                #| 追跡
              en: "Delivery"
            }"#,
        )
        .replace(
            r#"text = "The initial attempt writes first.""#,
            "text =\n        #| First line\n        #|   Indented // text",
        );
    let compiled = compile_specification(&source).unwrap();
    assert_eq!(compiled["spec"]["name"]["ja"], "配送\n\n追跡");
    assert_eq!(
        compiled["spec"]["rules"][0]["clauses"][0]["text"]["default"],
        "First line\n  Indented // text"
    );
}

#[test]
fn line_warning_points_to_prose_and_skips_urls() {
    let url = format!("https://example.com/{}", "a".repeat(180));
    let source = format!(
        "description =\r\n  #| {}\r\n  #| URL: {url}\r\n  #| {} {url}\r\n",
        "あ".repeat(140),
        "語".repeat(141)
    );
    let warnings = idealis_syntax::text_width_warnings(&source).unwrap();
    let expected = source.split_once('語').unwrap().0.chars().count();
    assert_eq!(warnings, [(expected, 142)]);
}

#[test]
fn duplicate_grounding_ids_are_rejected() {
    let duplicate = SOURCE.replace(
        "  grounding #delivery.replay {",
        r#"  grounding #delivery.replay {
    implementation = { path: "other.ts", symbol: "consume" }
    test = { path: "other.test.ts", symbol: "replay" }
  }
  grounding #delivery.replay {"#,
    );
    let error = compile_specification(&duplicate).unwrap_err();
    assert!(
        error.contains("duplicate grounding delivery.replay"),
        "{error}"
    );
}
