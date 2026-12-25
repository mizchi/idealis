//! `always reachable Name { … }` (#441): from every reachable state, some
//! path leads to a state where the condition holds.
use idealis_syntax::{CheckKind, Expectation};

const MODEL: &str = "model Quest {
  enum Side = Left | Right
  var gold: one Nat
  var won: one Bool
  init { gold = 2, won = false }
  behavior spend() { guard { gold > 0 } update { gold = gold - 1 } }
  behavior win() { guard { gold > 1 } update { won = true } }
  BODY
  scope Int = 0..2
}\n";

fn parse(body: &str) -> idealis_syntax::Model {
    let source = MODEL.replace("BODY", body);
    idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn error(body: &str) -> String {
    let source = MODEL.replace("BODY", body);
    idealis_syntax::parse(&source)
        .err()
        .unwrap_or_else(|| panic!("no error\n{source}"))
        .to_string()
}

fn kinds(model: &idealis_syntax::Model) -> Vec<(&str, CheckKind)> {
    model
        .checks
        .iter()
        .map(|check| (check.name.as_str(), check.kind))
        .collect()
}

#[test]
fn it_is_a_question_of_its_own_beside_reachable() {
    let model = parse("reachable Win { won }\n  always reachable Winnable { won }");
    assert_eq!(
        kinds(&model),
        [
            ("Win", CheckKind::Reachable),
            ("Winnable", CheckKind::AlwaysReachable)
        ]
    );
    assert_eq!(model.expected("Win"), Some(Expectation::Reachable));
    assert_eq!(model.expected("Winnable"), Some(Expectation::Holds));
}

#[test]
fn its_verdicts_are_those_of_an_invariant() {
    let model = parse("always reachable Winnable expect violated { won }");
    assert_eq!(model.expected("Winnable"), Some(Expectation::Violated));
    parse("always reachable Winnable expect holds { won }");
    let message = error("always reachable Winnable expect unreachable { won }");
    assert!(message.contains("holds or violated"), "{message}");
    parse("always reachable Winnable { won }\n  config a {} expect { Winnable violated }");
    let message =
        error("always reachable Winnable { won }\n  config a {} expect { Winnable reachable }");
    assert!(message.contains("holds or violated"), "{message}");
}

#[test]
fn it_can_be_unchecked_and_named_by_a_config() {
    let model = parse("unchecked always reachable Winnable { won }");
    assert!(model.unchecked.contains("Winnable"));
    assert_eq!(model.expected("Winnable"), None);
    assert_eq!(kinds(&model), [("Winnable", CheckKind::AlwaysReachable)]);
}

/// `always` stays a name: it starts a declaration only with `reachable`
/// right after it on the same line.
#[test]
fn always_is_still_a_name() {
    // The member of the enum above a `reachable` property.
    let model = parse("enum Mode = never | always\n  reachable Win { won }");
    assert_eq!(kinds(&model), [("Win", CheckKind::Reachable)]);
    assert_eq!(
        model
            .enums
            .iter()
            .find(|(name, _)| name == "Mode")
            .unwrap()
            .1,
        ["never", "always"]
    );
    let model = parse("enum Mode = never |\n  always reachable Win { won }");
    assert_eq!(kinds(&model), [("Win", CheckKind::AlwaysReachable)]);
    let model = parse("enum Mode = never | always\n  always reachable Win { won }");
    assert_eq!(kinds(&model), [("Win", CheckKind::AlwaysReachable)]);
    // After an expression that ends a declaration.
    let model = parse("derive rich = gold > 1\n  always reachable Win { rich }");
    assert_eq!(kinds(&model), [("Win", CheckKind::AlwaysReachable)]);
    // As the name of a property.
    let model = parse("always reachable always { won }");
    assert_eq!(kinds(&model), [("always", CheckKind::AlwaysReachable)]);
    let model = parse("eventually always { won }\n  always reachable Win { won }");
    assert_eq!(model.temporal[0].name, "always");
    assert_eq!(kinds(&model), [("Win", CheckKind::AlwaysReachable)]);
    // Below a member that is another word of the grammar.
    let model = parse("enum Part = head | rule\n  always reachable Win { won }");
    assert_eq!(kinds(&model), [("Win", CheckKind::AlwaysReachable)]);
}

/// A list may end with a comma before the declaration (#304, #326).
#[test]
fn it_ends_the_list_before_it() {
    let source = "model M {\n  var n: one Nat\n  init { n = 0 }\n  \
                  behavior stay() { update { n = n } }\n  scope Int = 0..1,\n  \
                  always reachable Zero { n = 0 }\n}\n";
    let model = idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(kinds(&model), [("Zero", CheckKind::AlwaysReachable)]);
    let source = source.replace("always reachable", "unchecked always reachable");
    let model = idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}"));
    assert!(model.unchecked.contains("Zero"));
}

#[test]
fn an_error_points_at_the_declaration() {
    let message = error("always reachable Winnable { wnn }");
    assert!(message.contains("wnn"), "{message}");
    let message = error("always invariant Winnable { won }");
    assert!(
        message.contains("always reachable") && message.contains("eventually always"),
        "{message}"
    );
    let message = error("always reachable Open(s: Side) { won }");
    assert!(message.contains("takes no parameters"), "{message}");
    let message = error("reachable always Winnable { won }");
    assert!(message.contains("always reachable"), "{message}");
}
