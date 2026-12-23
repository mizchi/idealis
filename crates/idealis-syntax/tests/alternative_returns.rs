//! `when { … } includes pay(item) { return pay.ok }` (#409): each
//! alternative returns a value of its own, which its action then has as the
//! result.
use idealis_syntax::{Action, Formula, Model, parse, parse_diagnostic, validate};

const HEAD: &str = "enum Item = Bow | Sword
  variant Box = Empty | Full(Nat)
  const rate: one Nat
  fact { rate = 2 }
  var gold: one Nat
  var owned: set Item
  var held: lone Item
  var refused: one Nat
  var box: one Box
  init { gold = 3, no owned, no held, refused = 0, box = Empty() }
  // A Bool that stands as one value, as a result does.
  derive rich = gold >= 2
  derive many = refused + 1 > 3
  behavior pay(item: Item) -> ok: Bool {
    guard { item not in owned }
    update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2
  }
  behavior refuse(item: Item) -> why: Int {
    guard { item in owned }
    return refused + 1
  }
  behavior skip() { guard { gold = 0 } }
  CONFIG
  scope Int = 0..9\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}  {body}\n}}\n")
}
/// The checked model, which a config, and a check without the source, keep.
fn model(body: &str) -> Model {
    let source = source(body);
    let read = |source: &str| parse(source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    let plain = read(&source.replace("CONFIG", ""));
    let configs = read(&source.replace("CONFIG", "config small { }"));
    let shown = |model: &Model| format!("{:?}\n{:?}", model.actions, model.transitions);
    assert_eq!(shown(&configs), shown(&plain), "{body}");
    for model in [plain.clone(), configs.configured("small").unwrap()] {
        let again = validate(model).unwrap_or_else(|error| panic!("{error:?}\n{body}"));
        assert_eq!(shown(&again), shown(&plain), "{body}");
    }
    plain
}
fn action<'m>(model: &'m Model, name: &str) -> &'m Action {
    let named = model.actions.iter().find(|action| action.name == name);
    named.unwrap_or_else(|| panic!("no action {name}"))
}
/// The action returns what the behavior of `repeated` returns, which has the
/// same steps and repeats the expression.
fn returns(body: &str, name: &str, repeated: &str) {
    let written = model(body);
    let model = model(&format!("{repeated}\n  {body}"));
    let mut expected = action(&model, "same").result.clone().unwrap();
    let found = action(&written, name).result.clone().unwrap();
    expected.name.clone_from(&found.name);
    assert_eq!(found, expected, "{body}");
}
fn rejects(body: &str, part: &str) {
    match parse(&source(body).replace("CONFIG", "")) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => assert!(error.message.contains(part), "{body}\n{}", error.message),
    }
}
/// `buy` with these returns after its two alternatives.
fn buy(paid: &str, refused: &str) -> String {
    format!(
        "behavior buy(item: Item) -> bought: Bool {{
    when {{ item not in owned }} includes pay(item) {{ return {paid} }}
    or when {{ item in owned }} includes refuse(item) {{ return {refused} }}
  }}"
    )
}

#[test]
fn each_alternative_returns_its_own_value() {
    let body = buy("pay.ok", "refuse.why > 3");
    returns(
        &body,
        "buy_pay",
        "behavior same(item: Item) -> r: Bool { guard { item not in owned } return gold >= 2 }",
    );
    returns(
        &body,
        "buy_refuse",
        "behavior same(item: Item) -> r: Bool { return refused + 1 > 3 }",
    );
    // The value is the only difference to a behavior with one return.
    let mut own = model(&body).actions;
    let mut shared = model(
        "behavior buy(item: Item) -> bought: Bool {
    when { item not in owned } includes pay(item)
    or when { item in owned } includes refuse(item)
    return false
  }",
    )
    .actions;
    for action in own.iter_mut().chain(&mut shared) {
        action.result = None;
    }
    assert_eq!(format!("{own:?}"), format!("{shared:?}"));
}

#[test]
fn a_return_reads_what_its_steps_include_and_know() {
    // Every form that a return after the body takes.
    let body = "behavior buy(item: Item) includes pay(item) -> left: Int {
    guard { let more = refused + 1, gold > 0 }
    when { gold > 5 } includes refuse(item), skip() { return refuse.why + more }
    or when { gold > 6 } includes skip() { return if { pay.ok } then gold' else more }
    update { refused = if { pay.ok } then 0 else more }
  }";
    returns(
        body,
        "buy_refuse_skip",
        "behavior same(item: Item) -> r: Int { return refused + 1 + (refused + 1) }",
    );
    returns(
        body,
        "buy_skip",
        "behavior same(item: Item) -> r: Int {
    return if { rich } then gold' else refused + 1
  }",
    );
    // The condition shows that a value is there.
    let body = "behavior drop() -> item: Item {
    when { some held } includes skip() { return held }
    or when { no held } includes skip() { return Bow }
  }";
    assert_eq!(model(body).actions.len(), 4);
    rejects(
        &body.replace("some held", "gold > 0"),
        "drop: item needs one value of Item; declare item: lone Item to return none too",
    );
    // So do the guards of what the alternative includes.
    model(
        "behavior take() -> it: Item { guard { some held } return held }
  behavior drop() -> item: Item {
    when { gold > 0 } includes take() { return take.it }
    or when { no held } includes skip() { return Bow }
  }
  transition Kept on drop { item in Item }",
    );
}

#[test]
fn one_alternative_is_one_step_of_the_behavior() {
    let own = "behavior buy(item: Item) -> bought: Bool {
    when { gold > 0 } includes pay(item) { return pay.ok }
  }";
    let shared = "behavior buy(item: Item) -> bought: Bool {
    when { gold > 0 } includes pay(item)
    return pay.ok
  }";
    let again =
        "\n  behavior again(item: Item) includes buy(item) -> twice: Bool { return buy.bought }
  transition Paid on again { twice implies after(gold) < gold }
  transition Bought on buy { bought implies item in after(owned) }";
    let checked = |body: &str| {
        let model = model(&format!("{body}{again}"));
        format!("{:?}\n{:?}", model.actions, model.transitions)
    };
    assert_eq!(checked(own), checked(shared));
}

#[test]
fn a_transition_judges_each_alternative_by_its_own_value() {
    let judged = |formula: &str, returns: &str| -> Vec<Formula> {
        let model = model(&format!("{returns}\n  transition T on buy {{ {formula} }}"));
        let check = model.transitions.into_iter().next().unwrap();
        for (action, formula) in check.actions.iter().zip(&check.formulas) {
            assert_eq!(check.formula_on(action), Some(formula));
        }
        assert_eq!(check.formula_on("skip"), None);
        assert_eq!(check.actions, ["buy_pay", "buy_refuse"]);
        check.formulas
    };
    let own = buy("pay.ok", "refuse.why > 3");
    // The formula with the value in the place of the name.
    let one = |formula: &str| judged(formula, &own).remove(0);
    let formula = "bought implies item in after(owned)";
    let found = judged(formula, &own);
    let expected = [
        one("rich implies item in after(owned)"),
        one("many implies item in after(owned)"),
    ];
    assert_eq!(found, expected);
    // One formula where the property does not read the result, or where the
    // alternatives share it.
    assert_eq!(judged("after(gold) <= gold", &own).len(), 1);
    let shared = "behavior buy(item: Item) -> bought: Bool {
    when { item not in owned } includes pay(item)
    or when { item in owned } includes refuse(item)
    return gold >= 2
  }";
    assert_eq!(judged(formula, shared).len(), 1);
    assert_eq!(judged(formula, &buy("gold > 1", "gold > 1")).len(), 1);
    // Through a binding of the transition too.
    let bound = "let paid = bought\n    paid implies item in after(owned)";
    assert_eq!(judged(bound, &own), found);
}

#[test]
fn all_alternatives_return_or_none_does() {
    let buy = |first: &str, second: &str, rest: &str| {
        format!(
            "behavior buy(item: Item) -> bought: Bool {{
    when {{ item not in owned }} includes pay(item) {first}
    or when {{ item in owned }} includes refuse(item) {second}
    {rest}
  }}"
        )
    };
    let mixed = "buy: one alternative returns a value and another does not; end each with { return … }, or write one return after them all";
    rejects(&buy("{ return pay.ok }", "", ""), mixed);
    rejects(&buy("", "{ return false }", ""), mixed);
    rejects(&buy("{ return pay.ok }", "", "return false"), mixed);
    rejects(
        &buy("{ return pay.ok }", "{ return false }", "return false"),
        "buy: each alternative returns its own value; remove the return after them",
    );
    rejects(
        &buy("{ return pay.ok }", "{ return false }", "").replace(" -> bought: Bool", ""),
        "buy returns a value; declare it after the parameters: behavior buy(…) -> name: Type",
    );
    rejects(
        &buy("{ }", "{ }", ""),
        "buy: an alternative with { … } returns a value; write return in it",
    );
    rejects(
        &buy("{ guard { gold > 0 } return pay.ok }", "", ""),
        "buy: an alternative has only a return of its own; write its conditions in when { … }",
    );
    rejects(
        &buy("{ update { refused = 0 } return pay.ok }", "", ""),
        "buy: an alternative has only a return of its own; write one update after the alternatives, or include a behavior with this update",
    );
}

#[test]
fn a_return_reads_only_what_its_own_steps_include() {
    rejects(
        &buy("pay.ok", "pay.ok"),
        "pay.ok: another alternative includes pay, not this one",
    );
    rejects(
        &buy("pay.ok", "false").replace(
            "return false }\n",
            "return false }\n    update { refused = if { pay.ok } then 0 else 1 }\n",
        ),
        "pay.ok: an alternative includes pay, and all alternatives share the update and the return after them; return it in the alternative: includes pay(…) { return pay.ok }",
    );
    rejects(
        &buy("later", "false")
            .replace("return false }\n", "return false }\n    update { let later = gold > 1 refused = if { later } then 0 else 1 }\n"),
        "buy: return reads later, a binding of buy's update; bind it in guard",
    );
    rejects(
        &buy("pay.ok", "refuse.why"),
        "buy: bought is Set[Bool], but the value is Set[Int]",
    );
}

#[test]
fn an_error_points_at_the_return_of_its_alternative() {
    let body = source(&buy("pay.ok", "refuse.why")).replace("CONFIG", "");
    let error = parse_diagnostic(&body).unwrap_err();
    assert_eq!(error.offset, body.find("return refuse.why"));
}

/// An alternative was no part of the model when the divisors were checked.
#[test]
fn an_alternative_divides_by_a_positive_const() {
    let zero = |body: &str| {
        let source = source(body)
            .replace("CONFIG", "")
            .replace("rate = 2", "rate = 0");
        let error = parse_diagnostic(&source).unwrap_err();
        assert!(
            (error.error.message).contains("the divisor rate is 0"),
            "{body}\n{error:?}"
        );
        assert_eq!(error.offset, source.find("const rate"));
    };
    zero(&buy("gold / rate > 1", "false"));
    zero(
        "behavior buy(item: Item) {
    when { gold / rate > 1 } includes pay(item)
    or when { gold > 1 } includes refuse(item)
  }",
    );
}

/// The scope and the consts may be known in a config only.
#[test]
fn a_config_bounds_what_an_alternative_computes() {
    let source = |config: &str| {
        format!(
            "model M {{
  const rate: one Nat
  var n: one Nat
  init {{ n = 0 }}
  behavior up() -> to: Int {{ update {{ n = n + 1 }} return n' }}
  behavior stay() {{ guard {{ n > 0 }} }}
  behavior step() -> to: Int {{
    when {{ n / rate < 2 }} includes up() {{ return up.to * rate }}
    or when {{ n + 1 > 1 }} includes stay() {{ return n + 1 }}
  }}
  transition T on step {{ to > 0 }}
  config small {{ {config} }}
}}"
        )
    };
    let model = parse(&source("rate = 2, scope Int = 0..3")).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(model.transitions[0].formulas.len(), 2);
    let error = parse(&source("rate = 0, scope Int = 0..3")).unwrap_err();
    assert!(error.message.contains("the divisor rate is 0"), "{error:?}");
}
