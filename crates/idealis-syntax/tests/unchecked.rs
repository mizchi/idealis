//! `unchecked` properties (#304): a property marked `unchecked` is checked
//! only by a config whose `checks { … }` names it, and skipped everywhere
//! else, as a property a config does not select is under #283.
use std::collections::BTreeSet;

const KINDS: &str = "model K {
  enum Bool2 = No | Yes
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n < 2 } update { n = n + 1 } }
  fairness weak up
  MARK0invariant Small { n <= 2 }
  MARK1reachable Two { n = 2 }
  MARK2transition Grows on up { after(n) = n + 1 }
  MARK3eventually Done { n = 2 }
  MARK4eventually always Stays { n = 2 }
  MARK5leads_to Next { n = 0 } { n = 1 }
  MARK6deadlock Stuck unless { n = 2 }
  scope Int = 0..3
}\n";

const NAMES: [&str; 7] = ["Small", "Two", "Grows", "Done", "Stays", "Next", "Stuck"];

fn kinds(marked: &[usize]) -> String {
    (0..NAMES.len()).fold(KINDS.to_owned(), |text, index| {
        let mark = if marked.contains(&index) {
            "unchecked "
        } else {
            ""
        };
        text.replace(&format!("MARK{index}"), mark)
    })
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn every_property_kind_can_be_unchecked() {
    let all: Vec<usize> = (0..NAMES.len()).collect();
    let marked = parse(&kinds(&all));
    assert_eq!(marked.unchecked, names(&NAMES));
    // The marker changes nothing else about the model.
    let mut cleared = marked.clone();
    cleared.unchecked.clear();
    assert_eq!(format!("{cleared:?}"), format!("{:?}", parse(&kinds(&[]))));
    for name in NAMES {
        assert_eq!(
            marked.skipped(name).as_deref(),
            Some("unchecked, and no config's checks names it"),
            "{name}"
        );
        assert_eq!(marked.expected(name), None, "{name}");
    }
    assert_eq!(marked.skipped(idealis_syntax::DECLARATIONS), None);
}

#[test]
fn unmarked_properties_are_checked() {
    let model = parse(&kinds(&[0]));
    assert_eq!(model.unchecked, names(&["Small"]));
    assert!(model.skipped("Small").is_some());
    for name in &NAMES[1..] {
        assert_eq!(model.skipped(name), None, "{name}");
        assert!(model.expected(name).is_some(), "{name}");
    }
}

#[test]
fn a_question_is_asked_without_the_unchecked_properties() {
    let model = parse(&kinds(&[0, 1, 2, 3]));
    let asked = model.asking("Next");
    let checks: Vec<&str> = asked.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(checks, ["Stuck"]);
    assert!(asked.transitions.is_empty());
    let temporal: Vec<&str> = asked.temporal.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(temporal, ["Stays", "Next"]);
    // The question itself stays, even when it is unchecked.
    let asked = model.asking("Small");
    let checks: Vec<&str> = asked.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(checks, ["Small", "Stuck"]);
}

const CONFIGS: &str = "model M {
  rel mode: one Bool
  var x: one Nat
  init { x = 0 }
  behavior inc() {
    guard { x < 2 }
    update { x = if { mode } then x + 1 else 2 }
  }
  invariant Small { x <= 2 }
  unchecked invariant Note { x = 0 }
  config plain { mode = true, scope Int = 0..2 }
  config others { mode = true, scope Int = 0..2, checks { Small } }
  config note { mode = true, scope Int = 0..2, checks { Note } } expect { Note violated }
}\n";

/// `CONFIGS` with `declaration` as its last declaration.
fn configs_with(declaration: &str) -> String {
    let body = CONFIGS
        .strip_suffix("}\n")
        .expect("CONFIGS ends with its brace");
    format!("{body}{declaration}\n}}\n")
}

#[test]
fn only_a_config_that_names_an_unchecked_property_checks_it() {
    let model = parse(CONFIGS);
    let plain = model.configured("plain").unwrap();
    assert_eq!(
        plain.skipped("Note").as_deref(),
        Some("unchecked, and no config's checks names it")
    );
    assert_eq!(plain.skipped("Small"), None);
    let others = model.configured("others").unwrap();
    assert_eq!(
        others.skipped("Note").as_deref(),
        Some("not selected by config others")
    );
    let note = model.configured("note").unwrap();
    assert_eq!(note.skipped("Note"), None);
    assert_eq!(
        note.expected("Note"),
        Some(idealis_syntax::Expectation::Violated)
    );
    assert!(note.skipped("Small").is_some());
}

#[test]
fn the_expect_of_an_unchecked_property_applies_only_where_it_is_selected() {
    let source = CONFIGS.replace(
        "unchecked invariant Note { x = 0 }",
        "unchecked invariant Note expect violated { x = 0 }",
    );
    let model = parse(&source);
    assert_eq!(model.expected("Note"), None);
    let plain = model.configured("plain").unwrap();
    assert_eq!(plain.expected("Note"), None);
    assert!(!plain.expectations.contains_key("Note"));
}

/// The character offset of the last `needle` in `text`.
fn offset(text: &str, needle: &str) -> usize {
    let byte = text.rfind(needle).unwrap_or_else(|| panic!("{needle}"));
    text[..byte].chars().count()
}

#[test]
fn unchecked_on_anything_but_a_property_is_an_error_at_the_marker() {
    for (written, found) in [
        ("unchecked var y: one Nat", "var"),
        ("unchecked behavior dec() { update { x = x } }", "behavior"),
        ("unchecked fact { x = x }", "fact"),
        ("unchecked init { x = 0 }", "init"),
        ("unchecked config d { mode = true }", "config"),
        ("unchecked unchecked invariant N { x = 0 }", "unchecked"),
        ("unchecked enum E = A | B", "enum"),
        ("unchecked Small2 { x = 0 }", "Small2"),
        ("unchecked", ""),
    ] {
        let source = configs_with(written);
        let error = idealis_syntax::parse_diagnostic(&source)
            .err()
            .unwrap_or_else(|| panic!("{written}"));
        assert_eq!(
            error.offset,
            Some(offset(&source, written)),
            "{written}: {}",
            error.error
        );
        let message = error.error.to_string();
        assert!(
            message.contains(&format!(
                "unchecked marks a property (invariant, reachable, transition, eventually, leads_to or deadlock), not {found:?}"
            )),
            "{written}: {message}"
        );
    }
}

#[test]
fn a_config_cannot_expect_an_unchecked_property_it_does_not_select() {
    for (config, message) in [
        (
            "config d { mode = true, scope Int = 0..2 } expect { Note violated }",
            "config d: expect names Note, which is unchecked; only a config whose checks names it checks it",
        ),
        (
            "config d { mode = true, scope Int = 0..2, checks { Small } } expect { Note violated }",
            "config d: expect names Note, which checks does not select",
        ),
    ] {
        let source = configs_with(config);
        let error = idealis_syntax::parse_diagnostic(&source)
            .err()
            .unwrap_or_else(|| panic!("{config}"));
        assert_eq!(
            error.offset,
            Some(offset(&source, "Note violated }\n")),
            "{config}"
        );
        assert!(error.error.to_string().contains(message), "{}", error.error);
    }
}

#[test]
fn an_unchecked_property_may_sit_in_a_rule_and_after_an_enum() {
    let source = "model R {
  enum Mode = Up | Down
  unchecked invariant AfterEnum { 1 = 1 }
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n < 1 } update { n = n + 1 } }
  rule #counter.bounded {
    text = \"n stays small\"
    terms = [#n]
    unchecked invariant InRule { n <= 1 }
  }
  scope Int = 0..1
}\n";
    let model = parse(source);
    assert_eq!(model.unchecked, names(&["AfterEnum", "InRule"]));
    assert_eq!(
        model
            .enums
            .iter()
            .find(|(name, _)| name == "Mode")
            .unwrap()
            .1,
        ["Up", "Down"]
    );
    assert_eq!(model.rules[0].checks[0].name, "InRule");
}

#[test]
fn an_unchecked_name_on_the_model_boundary_is_a_property() {
    let mut model = parse(&kinds(&[]));
    model.unchecked = names(&["Missing"]);
    let message = idealis_syntax::validate(model).err().unwrap().to_string();
    assert!(
        message.contains("unchecked: unknown property Missing"),
        "{message}"
    );
}

#[test]
fn unchecked_is_still_a_name_after_the_start_of_a_statement() {
    let model = parse(
        "model U {
  var unchecked: one Nat
  init { unchecked = 0 }
  behavior bump() { guard { unchecked < 1 } update { unchecked = unchecked + 1 } }
  unchecked invariant Low { unchecked <= 1 }
  scope Int = 0..1
}\n",
    );
    assert!(model.relation("unchecked").is_some());
    assert_eq!(model.unchecked, names(&["Low"]));
}

/// `unchecked` stays a member name: as for any declaration keyword, a last
/// member followed by a declaration is a member (#304).
#[test]
fn unchecked_is_a_member_at_the_end_of_an_enum_or_variant() {
    for (list, members) in [
        ("enum Post = P1 | unchecked", vec!["P1", "unchecked"]),
        ("enum Post = | P1 | unchecked", vec!["P1", "unchecked"]),
        ("variant Post = P1 | unchecked", vec!["P1", "unchecked"]),
        (
            "variant Post = P1(Nat) | unchecked",
            vec!["P1", "unchecked"],
        ),
    ] {
        let source = format!(
            "model M {{\n  {list}\n  invariant A {{ 1 = 1 }}\n  var x: one Nat\n  init {{ x = 0 }}\n  scope Int = 0..2\n}}\n"
        );
        let model = parse(&source);
        assert!(model.unchecked.is_empty(), "{list}: {:?}", model.unchecked);
        let found: Vec<String> = if list.starts_with("enum") {
            model
                .enums
                .iter()
                .find(|(name, _)| name == "Post")
                .unwrap()
                .1
                .clone()
        } else {
            let variant = model.variants.iter().find(|v| v.name == "Post").unwrap();
            variant.cases.iter().map(|case| case.tag.clone()).collect()
        };
        assert_eq!(found, members, "{list}");
        // Without the member, the marker after the list marks the property.
        let marked = source
            .replace(" | unchecked\n", "\n")
            .replace("invariant A", "unchecked invariant A");
        let model = parse(&marked);
        assert_eq!(model.unchecked, names(&["A"]), "{marked}");
    }
}

#[test]
fn a_scope_with_a_trailing_comma_ends_before_an_unchecked_property() {
    let model = parse(
        "model M {\n  var x: one Nat\n  init { x = 0 }\n  scope Int = 0..2,\n  unchecked invariant A { x = 0 }\n}\n",
    );
    assert_eq!(model.unchecked, names(&["A"]));
}

/// After a list's trailing `|`, `unchecked` with a property on the same line
/// is the marker; a member named `unchecked` ends its line (#304).
#[test]
fn the_line_decides_between_a_member_and_the_marker() {
    let members = |model: &idealis_syntax::Model, list: &str| -> Vec<String> {
        if list.starts_with("enum") {
            let (_, members) = model.enums.iter().find(|(name, _)| name == "E").unwrap();
            members.clone()
        } else {
            let variant = model.variants.iter().find(|v| v.name == "E").unwrap();
            variant.cases.iter().map(|case| case.tag.clone()).collect()
        }
    };
    for kind in ["enum", "variant"] {
        for (written, expected, unchecked) in [
            (
                "= A | B |\nunchecked invariant X { 1 = 1 }",
                vec!["A", "B"],
                vec!["X"],
            ),
            (
                "= | A | B |\nunchecked reachable X { 1 = 1 }",
                vec!["A", "B"],
                vec!["X"],
            ),
            (
                "= A | unchecked\ninvariant X { 1 = 1 }",
                vec!["A", "unchecked"],
                vec![],
            ),
            (
                "= A | unchecked\nunchecked invariant X { 1 = 1 }",
                vec!["A", "unchecked"],
                vec!["X"],
            ),
            (
                "= A | unchecked |\nunchecked deadlock X",
                vec!["A", "unchecked"],
                vec!["X"],
            ),
        ] {
            let list = format!("{kind} E {written}");
            let source = format!(
                "model M {{\n  {list}\n  var x: one Nat\n  init {{ x = 0 }}\n  scope Int = 0..2\n}}\n"
            );
            let model = parse(&source);
            assert_eq!(members(&model, &list), expected, "{list}");
            assert_eq!(model.unchecked, names(&unchecked), "{list}");
        }
    }
}
