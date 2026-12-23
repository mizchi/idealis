//! `behavior b(…) -> name: T { … return e }` (#395): the value a step gives
//! its caller, beside the next state.
use idealis_syntax::{BOOL, Expr, INT, Model, Mult, NAT, Shape, parse, parse_diagnostic};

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
fn assigned<'a>(model: &'a Model, action: &str, var: &str) -> &'a Expr {
    let action = model.actions.iter().find(|a| a.name == action).unwrap();
    &action.assignments.iter().find(|(v, _)| v == var).unwrap().1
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
    assert_eq!(
        &result(&model, "spend").value,
        assigned(&model, "spend", "gold")
    );
    assert_eq!(result(&model, "keep").value, Expr::Name("gold".into()));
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
/// assigns.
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
        assert_eq!(&result(&model, name).value, assigned(&model, name, "gold"));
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
