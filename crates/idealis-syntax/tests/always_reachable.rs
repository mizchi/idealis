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
    let message = error("reachable always Winnable { won }");
    assert!(message.contains("always reachable"), "{message}");
}

/// `unless { … }` after the condition (#442) leaves out the states where it
/// holds, as it does for a deadlock property.
#[test]
fn unless_names_the_states_left_out() {
    let model = parse(
        "derive rich = gold > 1\n  always reachable Winnable expect violated { won } unless { gold = 0, not rich }\n  \
         always reachable Plain { won }",
    );
    assert_eq!(
        kinds(&model),
        [
            ("Winnable", CheckKind::AlwaysReachable),
            ("Plain", CheckKind::AlwaysReachable)
        ]
    );
    let left_out = model.checks[0].unless.as_ref().expect("a condition");
    // Checked like the condition itself: the derive is written out.
    let text = format!("{left_out:?}");
    assert!(text.contains("gold") && !text.contains("rich"), "{text}");
    assert_eq!(model.checks[0].formulas().count(), 2);
    assert!(model.checks[1].unless.is_none());
    assert_eq!(model.checks[1].formulas().count(), 1);
    // It may start the next line.
    let model = parse("always reachable Winnable { won }\n    unless { gold = 0 }");
    assert!(model.checks[0].unless.is_some());
}

/// `unless` before a name starts a temporal property (#323), also right
/// after a property that takes an `unless { … }` but has none.
#[test]
fn a_property_named_after_unless_is_not_a_clause() {
    for before in [
        "always reachable Winnable { won }",
        "always reachable Winnable { won } unless { gold = 0 }",
        "deadlock Stuck",
        "deadlock Stuck unless { won }",
    ] {
        let model = parse(&format!(
            "{before}\n  unless Rich {{ gold = 2 }} {{ gold > 0 }} {{ won }}"
        ));
        assert_eq!(model.checks.len(), 1, "{before}");
        assert_eq!(model.temporal[0].name, "Rich", "{before}");
    }
}

#[test]
fn a_misplaced_unless_says_where_it_goes() {
    let message = error("always reachable Winnable unless { gold = 0 } { won }");
    assert!(
        message.contains("always reachable Winnable { … } unless { … }"),
        "{message}"
    );
    for body in [
        "reachable Win { won } unless { gold = 0 }",
        "invariant Rich { gold > 0 } unless { won }",
        "always reachable Winnable { won } unless { gold = 0 } unless { gold = 1 }",
    ] {
        let message = error(body);
        assert!(
            message.contains("unless { … } follows") && message.contains("deadlock"),
            "{body}: {message}"
        );
    }
    let message = error("always reachable Winnable { won } unless { gld = 0 }");
    assert!(message.contains("gld"), "{message}");
    let message = error("always reachable Winnable { won } unless { gold' = 0 }");
    assert!(message.contains("a state expression"), "{message}");
}

/// `Name(x: Type)` asks for every value of the type (#443), as a temporal
/// property's parameters do.
#[test]
fn parameters_are_read_by_both_conditions() {
    let model = parse(
        "derive rich(s: Side) = (s = Left) and (gold > 1)\n  \
         always reachable Opens(s: Side, n: Nat) expect violated { won, n = gold, rich(s) } unless { s = Right }\n  \
         always reachable Plain() { won }",
    );
    let params = |index: usize| -> Vec<(&str, &str)> {
        let params = model.checks[index].params.iter();
        params
            .map(|(name, sort)| (name.as_str(), sort.as_str()))
            .collect()
    };
    assert_eq!(params(0), [("s", "Side"), ("n", "Nat")]);
    assert_eq!(params(1), []);
    assert_eq!(model.expected("Opens"), Some(Expectation::Violated));
    assert!(model.checks[0].unless.is_some());
    // The types that `all x: Type` takes.
    for sort in ["Side", "Bool", "Int", "Nat", "Slot", "Pos"] {
        parse(&format!(
            "entity Slot = 1..3\n  data Pos = {{ x: Slot, s: Side }}\n  \
             always reachable Q(p: {sort}) {{ p = p, won }}"
        ));
    }
}

#[test]
fn a_parameter_takes_a_type_with_a_fixed_set_of_values() {
    let with = |params: &str, body: &str| {
        error(&format!(
            "data Purse = {{ gold: Nat }}\n  var sides: set Side\n  \
             always reachable Q({params}) {{ {body} }}"
        ))
    };
    let message = with("s: sides", "won");
    assert!(
        message.contains("Q: parameter s needs a type")
            && message.contains("unless { s not in sides }"),
        "{message}"
    );
    // A name for a set, and a set written out, are no types either.
    let message = error("derive left = {Left}\n  always reachable Q(s: left) { won }");
    assert!(message.contains("Q: parameter s needs a type"), "{message}");
    let message = with("s: Side - sides", "won");
    assert!(message.contains("Q: parameter s needs a type"), "{message}");
    let message = with("p: Purse", "won");
    assert!(
        message.contains("Q: parameter p: the values of Purse are not a fixed set"),
        "{message}"
    );
    let message = with("s: Sied", "won");
    assert!(
        message.contains("Q: unknown type Sied for parameter s"),
        "{message}"
    );
    let message = with("s: Side, s: Side", "won");
    assert!(message.contains("s shadows another name"), "{message}");
    let message = with("gold: Nat", "won");
    assert!(message.contains("gold shadows another name"), "{message}");
    // It is in scope in its own property alone.
    let message = error("always reachable Q(s: Side) { won }\n  reachable R { s = Left }");
    assert!(message.contains('s'), "{message}");
    let source = "model M {\n  var on: one Bool\n  init { on }\n  \
                  behavior stay() { update { on = on } }\n  \
                  always reachable Q(n: Int) { on }\n}\n";
    let message = idealis_syntax::parse(source).err().unwrap().to_string();
    assert!(message.contains("scope Int"), "{message}");
}
