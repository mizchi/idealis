//! `x'` in an including update has the type `x` is declared with (#410),
//! also where the model is checked again with the included value known: in a
//! `config`, and in a model read back from the IR.
use idealis_syntax::{Expr, Model, Phase, parse, validate};

const HEAD: &str = "enum Item = Bow | Sword | Axe
  data Offer = { item: Item, price: Nat }
  variant Box = Empty | Full(Nat)
  var top: one Nat
  var next: one Nat
  var held: lone Item
  var owned: set Item
  var stock: Item -> one Nat
  var last: one Offer
  var box: one Box
  init { top = 0, next = 0, no held, no owned, stock = Item -> 0, last = Offer { item: Bow, price: 0 }, box = Empty() }
  behavior up(limit: Nat) { guard { next < 3 } update { UP } }
  behavior plan(limit: Nat) includes up(limit) { update { next = PLAN } }
  CONFIG
  scope Int = 0..3";

fn source(up: &str, plan: &str, config: &str) -> String {
    let body = HEAD
        .replace("UP", up)
        .replace("PLAN", plan)
        .replace("CONFIG", config);
    format!("model M {{\n  {body}\n}}\n")
}
fn read(source: &str) -> Model {
    parse(source).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}
/// The model has the same actions under a config, in it, and when it is
/// checked again without its source.
fn agrees(source: &str) -> Model {
    let plain = read(&source.replace("CONFIG", ""));
    let configs = read(&source.replace("CONFIG", "config small { }"));
    let shown = |model: &Model| format!("{:?}", model.actions);
    assert_eq!(shown(&configs), shown(&plain), "{source}");
    for model in [plain.clone(), configs.configured("small").unwrap()] {
        let again = validate(model).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
        assert_eq!(shown(&again), shown(&plain), "{source}");
    }
    plain
}
fn assigned<'m>(model: &'m Model, action: &str, var: &str) -> &'m Expr {
    let action = model.actions.iter().find(|a| a.name == action).unwrap();
    let (_, value) = (action.assignments.iter())
        .find(|(other, _)| other == var)
        .unwrap();
    value
}

/// The included value tells less than the declaration of the variable: it
/// may be empty, or its sort is unknown.
#[test]
fn a_config_and_a_checked_model_read_the_declared_type() {
    let most = "max(select(x: Nat | x in 0..3 and x <= limit))";
    let any = "choose(x: Item | x in owned)";
    for (up, plan) in [
        (
            format!("top = {most}"),
            "if { top' < 3 } then top' + 1 else 3",
        ),
        (format!("top = {most}"), "sum(x: owned | top')"),
        (format!("stock = Item -> {most}"), "Bow.stock' + 1"),
        (
            format!("top = {most}"),
            "(Offer { item: Bow, price: top' }).price + 1",
        ),
        (
            format!("top = {most}, box = Full(1)"),
            "match box' { Empty => top'  Full(n) => n + top' }",
        ),
        ("owned = none".into(), "sum(x: owned' | 1)"),
        (
            "owned = none".into(),
            "#owned' + #select(x: owned' | x = Bow)",
        ),
        (
            "owned = none".into(),
            "if { all x: owned' | x = Bow } then 1 else 0",
        ),
        (
            "held = none".into(),
            "if { some held' } then held'.stock + 1 else 0",
        ),
        (format!("held = {any}"), "sum(x: held' | x.stock)"),
    ] {
        agrees(&source(&up, plan, "CONFIG"));
    }
}

/// An included update may itself read what another one assigns, and a result
/// (#404) may read the state after the step.
#[test]
fn every_level_of_includes_reads_the_declared_type() {
    let most = "max(select(x: Nat | x in 0..3 and x <= limit))";
    let up = format!("top = {most}");
    let more = "CONFIG
  behavior look(k: Item) -> seen: Nat { guard { k = Bow } return top' }
  behavior both(m: Nat) includes plan(m) { update { last = Offer { item: Bow, price: next' + top' } } }
  behavior over(m: Nat) includes both(m), look(Bow) {
    update { stock = Item -> (last'.price + look.seen), held = none }
  }
  behavior split(m: Nat) {
    when { m > 0 } includes both(m) or when { m = 0 } includes up(m), look(Bow)
    update { stock = Item -> (top' + 1) }
  }";
    let model = agrees(&source(&up, "if { top' < 3 } then top' + 1 else 3", more));
    // The values are those that the includes put in place before (#312).
    let by_hand = read(&source(
        &up,
        "0",
        "behavior over(m: Nat) {
    guard { next < 3 and Bow = Bow }
    update {
      top = max(select(x: Nat | x in 0..3 and x <= m))
      stock = Item -> top
    }
  }",
    ));
    assert_eq!(
        format!("{:?}", assigned(&model, "over", "top")),
        format!("{:?}", assigned(&by_hand, "over", "top"))
    );
}

/// Every value that reads `x'` has the value of `x` in its place, so a
/// checker needs no `x'`.
#[test]
fn no_assigned_value_reads_the_state_after_the_step() {
    let model = agrees(&source("top = limit", "top' + 1", "CONFIG"));
    assert_eq!(
        format!("{:?}", assigned(&model, "plan", "next")),
        r#"Arith(Add, Name("limit"), Literal(1))"#
    );
    let plan = model.actions.iter().find(|a| a.name == "plan").unwrap();
    assert_eq!(plan.named.keys().collect::<Vec<_>>(), ["next"]);
    assert_eq!(
        format!("{:?}", plan.named["next"]),
        r#"Arith(Add, At(After, Name("top")), Literal(1))"#
    );
}

/// A model built outside the parser may name `x'` where nothing gives it a
/// value.
#[test]
fn a_named_value_reads_what_the_same_step_assigns() {
    let after = |var: &str| Expr::At(Phase::After, Box::new(Expr::Name(var.into())));
    let model = read(&source("top = limit", "top' + 1", ""));
    let plan = model.actions.iter().position(|a| a.name == "plan").unwrap();
    let rejects = |change: &dyn Fn(&mut idealis_syntax::Action), message: &str| {
        let mut model = model.clone();
        change(&mut model.actions[plan]);
        let error = validate(model).expect_err(message);
        assert!(error.message.contains(message), "{}", error.message);
    };
    rejects(
        &|action| action.assignments.retain(|(var, _)| var != "top"),
        "plan: next reads top', but plan does not assign top",
    );
    rejects(
        &|action| {
            action.named.insert("top".into(), after("next"));
        },
        "plan: next and top read each other's value after the step",
    );
    rejects(
        &|action| {
            action.named.insert("next".into(), after("next"));
        },
        "plan: next reads its own value after the step",
    );
    // Without the update of `top`, `next` keeps the value it had.
    let mut dropped = model.clone();
    dropped.actions[plan].drop_update("top");
    let dropped = validate(dropped).unwrap();
    assert_eq!(
        format!("{:?}", dropped.actions[plan].assignments),
        r#"[("next", Arith(Add, Name("limit"), Literal(1)))]"#
    );
    assert!(dropped.actions[plan].named.is_empty());
    rejects(
        &|action| {
            action.named.insert("last".into(), after("last"));
        },
        "plan: last has a named value, but plan does not assign last",
    );
}
