//! `behavior b(…) -> name: T { … return e }` (#395): the value a step gives
//! its caller, beside the next state.
use idealis_syntax::{BOOL, Expr, INT, Model, Mult, NAT, Phase, Shape, parse, parse_diagnostic};

const HEAD: &str = "enum Item = Bow | Sword
  data Offer = { item: Item, price: Nat }
  var gold: one Nat
  var owned: set Item
  var held: lone Item
  init { gold = 3, no owned, no held }
  scope Int = -9..9\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}{body}\n}}\n")
}
fn model(body: &str) -> Model {
    let source = source(body);
    parse(&source).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}
fn error(body: &str) -> String {
    match parse(&source(body)) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => error.message,
    }
}
fn rejects(body: &str, part: &str) {
    let message = error(body);
    assert!(message.contains(part), "{body}\n{message}");
}
fn result<'a>(model: &'a Model, action: &str) -> &'a idealis_syntax::ActionResult {
    let action = model.actions.iter().find(|a| a.name == action).unwrap();
    action.result.as_ref().expect("a result")
}
fn after(var: &str) -> Expr {
    Expr::At(Phase::After, Box::new(Expr::Name(var.into())))
}

#[test]
fn a_behavior_declares_and_returns_a_result() {
    let model = model(
        "behavior buy(item: Item) -> bought: Bool {
    guard { item not in owned }
    update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2
  }
  behavior wait() { update { gold = gold + 1 } }",
    );
    let bought = result(&model, "buy");
    assert_eq!(bought.name, "bought");
    assert_eq!(
        bought.shape,
        Shape::Unary {
            sig: BOOL.into(),
            mult: Mult::One
        }
    );
    assert!(model.actions[1].result.is_none());
}

#[test]
fn a_result_is_one_value_at_most_one_or_a_set() {
    let model = model(
        "behavior a(item: Item) -> given: Item { return item }
  behavior b() -> before: lone Item { return held }
  behavior c() -> every: set Item { return owned }
  behavior d(item: Item) -> offer: Offer { return Offer { item: item, price: gold } }",
    );
    for (action, sort, mult) in [
        ("a", "Item", Mult::One),
        ("b", "Item", Mult::Lone),
        ("c", "Item", Mult::Set),
        ("d", "Offer", Mult::One),
    ] {
        assert_eq!(
            result(&model, action).shape,
            Shape::Unary {
                sig: sort.into(),
                mult
            }
        );
    }
    rejects(
        "behavior b() -> before: Item { return held }",
        "b: before needs one value of Item; declare before: lone Item",
    );
    rejects(
        "behavior b() -> before: Item { return owned }",
        "b: before needs one value of Item; declare before: set Item",
    );
    rejects(
        "behavior b() -> before: lone Item { return owned }",
        "b: before needs at most one value of Item; declare before: set Item",
    );
}

/// The guards hold where the result is read, as in the update.
#[test]
fn a_guard_makes_a_result_one_value() {
    model(
        "behavior b() -> before: Item { guard { some held } update { held = none } return held }",
    );
}

#[test]
fn a_result_has_the_declared_type() {
    rejects("behavior b() -> n: Item { return gold }", "b: n is");
    // No checker looks at the value, so the type alone decides.
    rejects(
        "behavior b() -> n: Nat { return gold - 1 }",
        "declare n: Int to return any integer",
    );
    let model = model("behavior b() -> n: Int { return gold - 1 }");
    assert!(matches!(&result(&model, "b").shape, Shape::Unary { sig, .. } if sig == INT));
    rejects(
        "behavior b() -> n: Missing { return gold }",
        "b: unknown entity Missing",
    );
}

/// A plain name is the value before the step, `x'` the one after it.
#[test]
fn a_result_reads_the_state_before_and_after_the_step() {
    let model = model(
        "behavior spend() -> left: Nat { guard { gold > 0 } update { gold = gold - 1 } return gold' }
  behavior keep() -> left: Nat { update { held = none } return gold' }
  behavior was() -> left: Nat { update { gold = 0 } return gold }",
    );
    for name in ["spend", "keep"] {
        assert_eq!(result(&model, name).value, after("gold"));
    }
    assert_eq!(result(&model, "was").value, Expr::Name("gold".into()));
    assert!(matches!(&result(&model, "spend").shape, Shape::Unary { sig, .. } if sig == NAT));
}

#[test]
fn a_result_reads_guard_bindings_only() {
    let model = model(
        "behavior b() -> rest: Int { guard { let rest1 = gold - 1  rest1 > 0 } update { gold = rest1 } return rest1 + 1 }",
    );
    assert!(matches!(result(&model, "b").value, Expr::Arith(..)));
    rejects(
        "behavior b() -> rest: Int { update { let next = gold + 1  gold = next } return next }",
        "b: return reads next, a binding of b's update; bind it in guard",
    );
}

#[test]
fn a_result_expands_derives_and_matches() {
    let model = model(
        "derive price(i: Item) = match i { Bow => 1 Sword => 2 }
  behavior b(item: Item) -> paid: Int { return price(item) }
  behavior c(item: Item) -> paid: Int { return if { item = Bow } then 1 else 2 }",
    );
    assert_eq!(result(&model, "b").value, result(&model, "c").value);
}

#[test]
fn includes_keep_the_including_result() {
    let model = model(
        "behavior spend(n: Item) -> left: Nat { guard { gold > 0 } update { gold = gold - 1 } return gold' }
  behavior take(item: Item) includes spend(item) -> had: Bool { update { held = item } return item in owned and gold' < 9 }
  behavior plain(item: Item) includes spend(item) { update { held = none } }",
    );
    assert_eq!(result(&model, "take").name, "had");
    let plain = model.actions.iter().find(|a| a.name == "plain").unwrap();
    assert!(plain.result.is_none());
}

/// The result belongs to every alternative; `x'` is what the chosen one
/// leaves in `x`.
#[test]
fn alternatives_share_the_result() {
    let model = model(
        "behavior spend() { guard { gold > 0 } update { gold = gold - 1 } }
  behavior earn() { update { gold = gold + 1 } }
  behavior act(up: Bool) -> left: Nat {
    when { up } includes earn()
    or when { not up } includes spend()
    return gold'
  }",
    );
    for name in ["act_earn", "act_spend"] {
        assert_eq!(result(&model, name).value, after("gold"));
        let action = model.actions.iter().find(|a| a.name == name).unwrap();
        assert_eq!(action.behavior, "act");
    }
}

#[test]
fn the_header_and_the_body_agree() {
    rejects(
        "behavior b() -> n: Nat { update { gold = 0 } }",
        "b declares the result n but returns nothing; end its body with return",
    );
    rejects(
        "behavior b() { update { gold = 0 } return gold }",
        "b returns a value; declare it after the parameters: behavior b(…) -> name: Type",
    );
    rejects(
        "behavior b() -> n: Nat { return gold update { gold = 0 } }",
        "return comes last in a behavior",
    );
    rejects(
        "behavior b() -> n: Nat { return gold return gold }",
        "return comes last in a behavior",
    );
    rejects(
        "behavior b(n: Item) -> n: Nat { return gold }",
        "n shadows another name",
    );
    rejects(
        "behavior b() -> gold: Nat { return gold }",
        "gold shadows another name",
    );
    rejects(
        "behavior b() -> n: some Item { return Bow }",
        "a result is n: T, n: lone T or n: set T",
    );
}

#[test]
fn an_error_points_at_the_return() {
    let source =
        source("behavior b() -> n: Nat {\n    update { gold = 0 }\n    return gold - 1\n  }");
    let diagnostic = parse_diagnostic(&source).unwrap_err();
    assert_eq!(diagnostic.offset, Some(source.find("return").unwrap()));
}

/// `return` is no reserved word.
#[test]
fn return_stays_a_name() {
    model("var return: one Nat\n  init { return = 0 }\n  behavior b() { update { return = 1 } }");
}

/// The formula of the first transition, printed for comparison.
fn judged(body: &str) -> String {
    format!("{:?}", model(body).transitions[0].formulas)
}

const BUY: &str = "behavior buy(item: Item) -> bought: Bool {
    guard { item not in owned }
    update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2
  }
  behavior sell(item: Item) -> sold: Offer {
    guard { item in owned }
    update { gold = gold + 1, owned = owned - item }
    return Offer { item: item, price: gold' }
  }
";

/// A result is read by its name in a transition on its behavior (#400): the
/// value read before the step, with `after(x)` for `x'`.
#[test]
fn a_transition_reads_the_result_of_its_behavior() {
    for (named, written) in [
        (
            "on buy { bought implies item in after(owned) }",
            "on buy { bool { gold >= 2 } implies item in after(owned) }",
        ),
        (
            "on sell { sold.price > gold, sold.item = item }",
            "on sell { Offer { item: item, price: after(gold) }.price > gold, Offer { item: item, price: after(gold) }.item = item }",
        ),
        (
            "on buy { let paid = gold - after(gold)  bought iff paid = 2 }",
            "on buy { bool { gold >= 2 } iff gold - after(gold) = 2 }",
        ),
    ] {
        assert_eq!(
            judged(&format!("{BUY}transition T {named}")),
            judged(&format!("{BUY}transition T {written}")),
            "{named}"
        );
    }
    // The transition may come before the behavior.
    model(&format!(
        "transition T on buy {{ bought or not bought }}\n{BUY}"
    ));
}

#[test]
fn a_result_is_read_only_on_its_behavior() {
    let hint = "it is the result of buy, which a transition on buy reads";
    for body in [
        "transition T { bought }",
        "transition T on sell { bought }",
        "invariant I { bought }",
        "behavior other() -> x: Bool { return bought }",
    ] {
        rejects(&format!("{BUY}{body}"), hint);
    }
    // It is one value of the step, with no value before or after it.
    rejects(
        &format!("{BUY}transition T on sell {{ before(sold).price = 1 }}"),
        "must be used outside before/after",
    );
    for body in [
        "transition T on buy { let bought = gold  bought = 1 }",
        "transition T on buy { all bought: Item | bought in owned }",
    ] {
        rejects(&format!("{BUY}{body}"), "bought shadows another name");
    }
}

/// What the guard shows is one value stays one in the transition, which is
/// judged only where the guard holds.
#[test]
fn a_guard_makes_a_result_one_value_in_a_transition() {
    let read = "behavior use() -> was: Item {
    guard { some held }
    update { held = none }
    return held
  }
  transition T on use { ";
    judged(&format!(
        "{read}Offer {{ item: was, price: 1 }}.item = was }}"
    ));
    judged(&format!(
        "{read}Offer {{ item: held, price: 1 }}.item = held }}"
    ));
    rejects(
        &format!("{read}Offer {{ item: after(held), price: 1 }}.item = was }}"),
        "needs one value",
    );
    rejects(
        "behavior use() { guard { some held } update { held = none } }
  transition T { Offer { item: held, price: 1 }.item = held }",
        "needs one value",
    );
}

/// Included behaviors and alternatives: the result reads the state after
/// the whole step.
#[test]
fn a_result_is_read_through_includes_and_alternatives() {
    let include = model(&format!(
        "{BUY}behavior wrap(item: Item) includes sell(item) {{ update {{ held = item }} }}
  transition T on sell {{ sold.price = after(gold) }}"
    ));
    assert_eq!(include.transitions[0].actions, ["wrap"]);
    rejects(
        &format!(
            "{BUY}behavior wrap(other: Item) includes sell(other) {{ }}
  transition T on sell {{ sold.price = after(gold) }}"
        ),
        "transition T reads item, a parameter of sell",
    );
    let either = model(
        "behavior up() { update { gold = gold + 1 } }
  behavior keep() { update { gold = gold } }
  behavior step() -> now: Int { when { gold < 2 } includes up() or when { gold > 0 } includes keep() return gold' }
  transition T on step { now >= gold }",
    );
    assert_eq!(either.transitions[0].actions, ["step_up", "step_keep"]);
}

/// A result with a binder of its own, and with a member several enums share.
#[test]
fn a_result_keeps_its_own_names_in_a_transition() {
    judged(
        "enum P = Same | Pa
  enum Q = Same | Qa
  behavior pick() -> p: P { return Same }
  behavior rest() -> left: set Item { return select(q: Item | q not in owned) }
  transition T on pick { p = Same and p != Pa }
  transition R on rest { all q: Item | q in left iff q not in owned }",
    );
    judged(
        "behavior rest() -> left: set Item { return select(q: Item | q not in owned) }
  transition R on rest { all q: Item | q in left iff q not in owned }",
    );
}

#[test]
fn an_observation_predicate_reads_the_result() {
    let model = model(BUY);
    let sell = model.actions.iter().find(|a| a.name == "sell").unwrap();
    let read = |source| idealis_syntax::transition_predicate(&model, sell, source);
    read("sold.price = 4").unwrap();
    assert!(
        read("bought")
            .unwrap_err()
            .message
            .contains("result of buy")
    );
}

/// The checked transition keeps its formula with the result by name (#402),
/// and a model checked again judges the value the behavior then returns.
#[test]
fn a_changed_result_changes_the_transition_that_reads_it() {
    for body in [
        "on buy { bought implies item in after(owned) }",
        "on buy { let paid = gold - after(gold)  bought iff paid = 2 }",
        "on sell { sold.price > gold, sold.item = item, after(sold) = sold }",
        "on sell { all i: Item | i = sold.item implies i in owned }",
        "on rest { all q: Item | q in left iff q not in owned }",
        "on rest { some left, #left < 3, left - Bow in Item }",
        "on rest { all q: left | q not in owned }",
        "on size { n = #owned }",
        "on size { let m = n  m < 3, 1 <= m }",
        "on fixed { coin = gold }",
    ] {
        let model = model(&format!(
            "{BUY}behavior rest() -> left: set Item {{ return select(q: Item | q not in owned) }}
  behavior size() -> n: Int {{ return #owned }}
  behavior fixed() -> coin: Int {{ return 1 }}
  transition T {body}"
        ));
        let check = &model.transitions[0];
        let named = check.named.clone().unwrap_or_else(|| panic!("{body}"));
        assert_ne!(named, check.formulas[0], "{body}");
        let again = idealis_syntax::validate(model.clone()).unwrap();
        assert_eq!(again.transitions[0].formulas, check.formulas, "{body}");
        assert_eq!(again.transitions[0].named.as_ref(), Some(&named));

        // Only the result of the behavior the transition names is judged.
        let (on, formula) = (check.actions[0].clone(), check.formulas.clone());
        for (name, other) in [
            ("buy", Expr::Name("false".into())),
            (
                "sell",
                Expr::Record(
                    "Offer".into(),
                    vec![Expr::Name("Bow".into()), Expr::Literal(0)],
                ),
            ),
            ("rest", Expr::Name("Item".into())),
            ("size", Expr::Literal(0)),
            ("fixed", Expr::Name("gold".into())),
        ] {
            let mut changed = model.clone();
            let action = changed.actions.iter_mut().find(|a| a.name == name);
            action.unwrap().result.as_mut().unwrap().value = other;
            let changed = idealis_syntax::validate(changed).unwrap();
            assert_eq!(
                changed.transitions[0].formulas != formula,
                name == on,
                "{name}: {body}"
            );
        }
    }
    // A transition that does not read the result keeps no second formula,
    // nor does one on an included behavior, which is no step.
    let plain = model(&format!(
        "{BUY}behavior wrap(item: Item) includes sell(item) {{ }}
  transition T on buy {{ gold >= after(gold) }}
  transition U on sell {{ sold.price = after(gold) }}"
    ));
    assert!(plain.transitions.iter().all(|check| check.named.is_none()));
}

/// `none`, and a conditional whose branches hold at most one value each, is
/// a `lone` result.
#[test]
fn a_lone_result_may_be_none() {
    for value in [
        "none",
        "if { gold > 0 } then held else none",
        "if { gold > 0 } then Bow else none",
        "match i { Bow => held  Sword => none }",
    ] {
        let source = format!("behavior b(i: Item) -> r: lone Item {{ return {value} }}");
        assert!(model(&source).actions[0].result.is_some(), "{value}");
    }
    rejects(
        "behavior b() -> r: lone Item { return if { gold > 0 } then owned else none }",
        "b: r needs at most one value of Item; declare r: set Item to return a set",
    );
    rejects(
        "behavior b() -> r: Item { return if { gold > 0 } then Bow else none }",
        "b: r needs one value of Item; declare r: lone Item to return none too",
    );
}

/// What is known about a value differs between the alternatives' guards,
/// but the value is one (#402).
#[test]
fn alternatives_with_other_guards_share_the_result() {
    let model = model(
        "behavior keep() { guard { gold < 9 } }
  behavior spend() { guard { gold > 0 } update { gold = gold - 1 } }
  behavior act() -> first: Item {
    when { some held } includes keep()
    or when { gold > 1 } includes spend()
    return choose(i: held)
  }
  transition First on act { first = held }",
    );
    // Checked again, each alternative has its own guards.
    let again = idealis_syntax::validate(model.clone()).unwrap();
    assert_ne!(
        result(&again, "act_keep").value,
        result(&again, "act_spend").value
    );
    assert_eq!(again.transitions[0].formulas, model.transitions[0].formulas);
    assert!(again.transitions[0].named.is_some());
}

/// A config checks the model again; the result stays by name.
#[test]
fn a_config_keeps_the_name_of_a_result() {
    let source = "model M {
  const limit: one Int
  var gold: one Nat
  init { gold = 1 }
  behavior spend() -> left: Int { guard { gold > limit } update { gold = gold - 1 } return gold - limit }
  transition Left on spend { left > 0 }
  config small { limit = 0, scope Int = 0..2 }
}";
    let model = parse(source).unwrap().configured("small").unwrap();
    let check = &model.transitions[0];
    assert!(format!("{:?}", check.named).contains("\"left\""));
    assert!(!format!("{:?}", check.formulas).contains("\"left\""));
}
