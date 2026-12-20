const SOURCE: &str = r#"
model Ledger {
  entity Account "残高を持つ口座。引用: \"口座\"。"
  var open: set Account
  init { no open }
  action add(a: Account) { open' = open + a }
  reachable Opened { some open }
  scope Account = 2, steps = 3
}
"#;

#[test]
fn entity_definition_generates_both_types_and_has_signature_semantics() {
    let model = idealis_model::parse(SOURCE).unwrap();
    let old = idealis_model::parse(&SOURCE.replace(
        r#"entity Account "残高を持つ口座。引用: \"口座\"。""#,
        "entity Account",
    ))
    .unwrap();
    let definition = "残高を持つ口座。引用: \"口座\"。";
    assert!(idealis_model::bindings::rust(&model, SOURCE).contains(&format!("/// {definition}\n")));
    assert!(
        idealis_model::bindings::typescript(&model).contains(&format!("/** {definition} */\n"))
    );
    assert_eq!(
        idealis_model::reference::evaluate(&model, 100),
        idealis_model::reference::evaluate(&old, 100)
    );
    assert_eq!(
        idealis_model::to_alloy(&model),
        idealis_model::to_alloy(&old)
    );
    assert_eq!(
        idealis_model::to_tla(&model, "Opened").unwrap(),
        idealis_model::to_tla(&old, "Opened").unwrap()
    );
}

#[test]
fn entity_names_are_checked_at_declarations_and_references() {
    for change in [
        SOURCE.replace("var open:", "entity Account\nvar open:"),
        SOURCE.replace("set Account", "set Acccount"),
        SOURCE.replace(
            r#"entity Account "残高を持つ口座。引用: \"口座\"。""#,
            "entity Account \"\"",
        ),
    ] {
        assert!(idealis_model::parse(&change).is_err(), "{change}");
    }
}

#[test]
fn definition_text_remains_text_in_generated_sources() {
    let source = SOURCE.replace("残高を持つ口座", "説明 */ 終わり") + "\n// \"####\n";
    let model = idealis_model::parse(&source).unwrap();
    let rust = idealis_model::bindings::rust(&model, &source);
    assert!(rust.contains(&format!("pub const MODEL: &str = {:?};", source.trim_end())));
    let typescript = idealis_model::bindings::typescript(&model);
    assert!(typescript.contains("/** 説明 *&#47; 終わり"));
}

#[test]
fn descriptions_preserve_languages_lines_and_literal_comment_markers() {
    let source = r#"model Ledger {
  // Type names are shared across languages.
  entity Account description = {
    default: "Account",
    ja: """残高を持つ口座。
// この行は説明の一部。 */""",
    "EN-US": "An account that holds a balance."
  }
  scope Account = 1, steps = 2 // one account is enough
}
"#;
    let model = idealis_model::parse(source).unwrap();
    assert_eq!(model.entity_definitions["Account"], "Account");
    let rust = idealis_model::bindings::rust(&model, source);
    assert!(rust.contains("/// [ja] 残高を持つ口座。\n/// // この行は説明の一部。 */\n"));
    assert!(rust.contains("/// [en-us] An account that holds a balance.\n"));
    let ts = idealis_model::bindings::typescript(&model);
    assert!(ts.contains("[ja] 残高を持つ口座。\n * // この行は説明の一部。 *&#47;"));
    let plain =
        idealis_model::parse("model Ledger { entity Account scope Account = 1, steps = 2 }")
            .unwrap();
    assert_eq!(
        idealis_model::to_alloy(&model),
        idealis_model::to_alloy(&plain)
    );
}

#[test]
fn triple_quoted_default_preserves_line_breaks_on_windows() {
    let source = "model Ledger {\r\nentity Account description = \"\"\"First\r\nSecond\"\"\"\r\nscope Account = 1, steps = 2\r\n}";
    let model = idealis_model::parse(source).unwrap();
    assert_eq!(model.entity_definitions["Account"], "First\nSecond");
}

#[test]
fn invalid_descriptions_are_rejected() {
    for description in [
        r#"{ en: "one", EN: "two" }"#,
        r#"{ "en__US": "bad tag" }"#,
        r#"{ ja: "  " }"#,
        r#"{}"#,
        r#""""unterminated"#,
    ] {
        let source = format!(
            "model Ledger {{ entity Account description = {description}\n  scope Account = 1, steps = 2 }}"
        );
        assert!(idealis_model::parse(&source).is_err(), "{description}");
    }
}

/// The older spellings `sig X` and `record X { … }` (#326) are rejected now
/// that the grammar is settled. The error names the current spelling and
/// the command that rewrites a file.
#[test]
fn the_older_spellings_are_rejected_with_their_replacement() {
    let sig = idealis_model::parse(&SOURCE.replace("entity Account", "sig Account")).unwrap_err();
    assert!(sig.message.contains("write entity NAME"), "{}", sig.message);
    assert!(
        sig.message.contains("idealis-check upgrade"),
        "{}",
        sig.message
    );
    let record = idealis_model::parse(
        "model M {\n  record R { n: Bool }\n  var r: lone R\n  init { no r }\n  scope steps = 1\n}",
    )
    .unwrap_err();
    assert!(
        record.message.contains("write data NAME = {"),
        "{}",
        record.message
    );
}

#[test]
fn an_entity_takes_a_description_in_every_form() {
    let translated = idealis_model::parse(
        r#"model Ledger {
  entity Account description = { default: "Account", ja: "口座" }
  scope Account = 1, steps = 2
}"#,
    )
    .unwrap();
    assert_eq!(translated.entity_definitions["Account"], "Account");
    assert_eq!(translated.entity_translations["Account"]["ja"], "口座");

    let members = idealis_model::parse(
        "model Ledger {\n  entity Handler \"処理系\" { H1, H2 }\n  var on: set Handler\n  init { on = H1 }\n  scope steps = 2\n}",
    )
    .unwrap();
    assert_eq!(members.entity_definitions["Handler"], "処理系");
    assert_eq!(members.sig_member("H2"), Some(("Handler", 1)));
}

#[test]
fn an_entity_can_be_a_range_sort() {
    let range = "model Months {\n  entity Month = 1..3\n  var now: one Month\n  init { now = 1 }\n  invariant ThreeMonths { #Month = 3 }\n  scope Int = 0..3, steps = 2\n}";
    let entity = idealis_model::parse(range).unwrap();
    let verdicts = idealis_model::reference::evaluate(&entity, 100);
    assert_eq!(verdicts.len(), 1);
    assert_eq!(
        verdicts[0].outcome,
        idealis_model::reference::Outcome::Holds
    );
    // A range sort generates no binding to carry a description.
    let described = idealis_model::parse(&range.replace("entity Month", "entity Month \"月\""));
    assert!(
        described
            .unwrap_err()
            .message
            .contains("a range sort takes no description"),
    );
}

/// A `description` on a later line than the sort's name is the model's
/// description, as it was after a `sig` before `sig` took descriptions.
#[test]
fn a_description_on_the_next_line_is_the_models() {
    let source = "model Ledger {\n  entity Account\n  description = { en: \"The ledger.\" }\n  var open: set Account\n  init { no open }\n  scope Account = 1, steps = 1\n}";
    let located = idealis_model::parse_located(source).unwrap();
    assert!(located.model.entity_definitions.is_empty());
    assert!(located.model.entity_translations.is_empty());
    assert_eq!(
        located.descriptions.values().next().unwrap()["en"],
        "The ledger."
    );
}
