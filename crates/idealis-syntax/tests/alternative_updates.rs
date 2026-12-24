//! `when { … } includes pay(item) { update { … } }` (#413): an alternative
//! has an update of its own, which its steps do next to the shared one.
use idealis_syntax::{Action, Model, parse, parse_diagnostic, validate};

const HEAD: &str = "enum Item = Bow | Sword
  const rate: one Nat
  fact { rate = 2 }
  var gold: one Nat
  var owned: set Item
  var held: lone Item
  var refused: one Nat
  var turns: one Nat
  var stock: Item -> one Nat
  init { gold = 3, no owned, no held, refused = 0, turns = 0, stock = Item -> 1 }
  behavior pay(item: Item) -> ok: Bool {
    guard { item not in owned }
    update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2
  }
  // A Bool that stands as one value, as a result does.
  derive rich = gold >= 2
  behavior look(item: Item) { guard { item in owned } }
  behavior count() -> total: Int { return turns' + refused' }
  behavior skip() { }
  CONFIG
  scope Int = 0..9\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}  {body}\n}}\n")
}

/// The checked model, which a config, and a check without the source, keep.
fn model(body: &str) -> Model {
    let source = source(body);
    let read = |source: &str| parse(source).unwrap_or_else(|e| panic!("{e:?}\n{body}"));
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

/// The steps of `body` are those of the behaviors `written` by hand, in
/// their order, apart from the names.
fn steps(body: &str, written: &[&str]) {
    let of = |model: Model, names: &dyn Fn(&str) -> bool| -> Vec<String> {
        let own = |action: &Action| names(&action.name);
        (model.actions.into_iter().filter(own))
            .map(|mut action| {
                action.name.clear();
                action.behavior.clear();
                // How the source writes a value with `x'` (#410).
                action.named.clear();
                // What it assigns, whatever the order.
                action.assignments.sort_by(|a, b| a.0.cmp(&b.0));
                format!("{action:?}")
            })
            .collect()
    };
    let hand: String = (written.iter().enumerate())
        .map(|(place, step)| format!("behavior hand{place}{step}\n  "))
        .collect();
    let found = of(model(body), &|name| {
        name == "buy" || name.starts_with("buy_")
    });
    let expected = of(model(&hand), &|name| name.starts_with("hand"));
    assert_eq!(found, expected, "{body}");
}

fn rejects(body: &str, part: &str) {
    match parse(&source(body).replace("CONFIG", "")) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => assert!(error.message.contains(part), "{body}\n{}", error.message),
    }
}

/// `buy` with these braces after its two alternatives, and the rest.
fn buy(first: &str, second: &str, rest: &str) -> String {
    format!(
        "behavior buy(item: Item) {{
    when {{ refused < 3 }} includes pay(item) {first}
    or when {{ gold > 1 }} includes look(item) {second}
    {rest}
  }}"
    )
}

#[test]
fn an_update_belongs_to_the_steps_of_its_alternative() {
    let pay = |rest: &str| {
        format!(
            "(item: Item) {{ guard {{ refused < 3, item not in owned }} update {{ if {{ gold >= 2 }} then {{ gold = gold - 2, owned = owned + item }} {rest} }} }}"
        )
    };
    let look =
        |rest: &str| format!("(item: Item) {{ guard {{ gold > 1, item in owned }} {rest} }}");
    // In one alternative, in both, and next to the shared one.
    steps(
        &buy("{ update { refused = refused + 1 } }", "", ""),
        &[&pay("refused = refused + 1"), &look("")],
    );
    steps(
        &buy("", "{ update { gold = 0 } }", ""),
        &[&pay(""), &look("update { gold = 0 }")],
    );
    steps(
        &buy(
            "{ update { refused = refused + 1 } }",
            "{ update { refused = 0, gold = 0 } }",
            "update { turns = turns + 1 }",
        ),
        &[
            &pay("refused = refused + 1, turns = turns + 1"),
            &look("update { refused = 0, gold = 0, turns = turns + 1 }"),
        ],
    );
}

#[test]
fn an_update_reads_what_its_steps_include_and_know() {
    // The result of the behavior that only this alternative includes.
    steps(
        "behavior buy(item: Item) -> bought: Bool {
    when { refused < 3 } includes pay(item) {
      update { if { not pay.ok } then { refused = refused + 1 } }
      return pay.ok
    }
    or when { gold > 1 } includes look(item) { return true }
  }",
        &[
            "(item: Item) -> bought: Bool {
    guard { refused < 3, item not in owned }
    update {
      if { gold >= 2 } then { gold = gold - 2, owned = owned + item }
      refused = if { not rich } then refused + 1 else refused
    }
    return gold >= 2 }",
            "(item: Item) -> bought: Bool { guard { gold > 1, item in owned } return true }",
        ],
    );
    // `x'` is what the included update assigns, a binding of the guard and
    // one of its own, and a value that the condition shows to be there.
    steps(
        "behavior buy(item: Item) includes pay(item) {
    guard { let more = refused + 1 }
    when { some held } includes skip() {
      update { let next = more + 1  refused = next + gold', stock[held] = more }
    }
    or when { gold > 1 } includes look(item) { update { let next = more  turns = next } }
  }",
        &[
            "(item: Item) {
    guard { item not in owned, some held }
    update {
      if { gold >= 2 } then { gold = gold - 2, owned = owned + item }
      refused = refused + 1 + 1 + (if { gold >= 2 } then gold - 2 else gold)
      stock[held] = refused + 1
    } }",
            "(item: Item) {
    guard { item not in owned, gold > 1, item in owned }
    update {
      if { gold >= 2 } then { gold = gold - 2, owned = owned + item }
      turns = refused + 1
    } }",
        ],
    );
}

#[test]
fn a_return_reads_the_state_after_both_updates() {
    let model = model(
        "behavior buy(item: Item) -> sum: Int {
    when { refused < 3 } includes pay(item) { update { refused = refused + 1 } return refused' + turns' }
    or when { gold > 1 } includes look(item) { return refused' + turns' }
    update { turns = turns + 1 }
  }
  behavior again(item: Item) -> sum: Int {
    when { gold > 0 } includes look(item) { update { turns = turns + 1 } return turns' + 1 }
  }
  behavior outer(item: Item) includes again(item) -> twice: Int {
    update { refused = turns' }
    return again.sum + refused'
  }
  transition Both on buy { sum = after(refused) + after(turns) }",
    );
    // A behavior with one alternative can be included, with its update.
    let outer = (model.actions.iter())
        .find(|action| action.name == "outer")
        .unwrap();
    let assigned: Vec<&str> = (outer.assignments.iter())
        .map(|(var, _)| var.as_str())
        .collect();
    assert_eq!(assigned, ["turns", "refused"]);
    assert_eq!(outer.assignments[0].1, outer.assignments[1].1);
}

#[test]
fn one_variable_has_one_assignment_in_a_step() {
    let own = "{ update { refused = 0 } }";
    rejects(
        &buy(own, "", "update { refused = 1 }"),
        "buy: refused assigned twice, in an alternative and in the update after the alternatives",
    );
    rejects(
        &buy("", own, "update { refused = 1 }"),
        "buy: refused assigned twice, in an alternative and in the update after the alternatives",
    );
    rejects(
        &buy("{ update { gold = 0 } }", "", ""),
        "buy: gold assigned twice",
    );
    rejects(
        &buy("{ update { refused = 0, refused = 1 } }", "", ""),
        "buy: refused assigned twice",
    );
}

#[test]
fn an_update_reads_only_what_its_own_steps_include() {
    let set = |value: &str| format!("{{ update {{ refused = {value} }} }}");
    rejects(
        &buy("", &set("if { pay.ok } then 0 else 1"), ""),
        "pay.ok: another alternative includes pay, not this one",
    );
    rejects(
        &buy("", &set("gold'"), ""),
        "buy: gold' reads gold after the step, but no included behavior assigns it",
    );
    // Neither its own assignments nor the shared ones.
    rejects(
        &buy(&set("turns'"), "", "update { turns = 0 }"),
        "buy: turns' reads turns after the step, but no included behavior assigns it",
    );
    rejects(
        &buy(&set("0"), &set("0"), "update { turns = refused' }"),
        "buy: refused' reads refused after the step, but no included behavior assigns it",
    );
    // A result that reads what either of them assigns.
    let count = |own: &str, shared: &str| {
        format!(
            "behavior buy() includes count() {{
    when {{ gold > 1 }} includes skip() {{ update {{ {own} }} }}
    update {{ {shared} }}
  }}"
        )
    };
    let twice = "reads count.total, which reads turns after the step, but buy assigns turns in the same step";
    rejects(&count("gold = count.total", "turns = 0"), twice);
    rejects(&count("turns = 0", "gold = count.total"), twice);
    model(&count("gold = count.total", "owned = none"));
    // One alternative does not show what another needs.
    rejects(
        "behavior buy() {
    when { some held } includes skip()
    or when { gold > 1 } includes skip() { update { stock[held] = 0 } }
  }",
        "one value",
    );
    // The value has the type of the variable.
    rejects(
        &buy(&set("item"), "", ""),
        "buy: refused assigned a value of another sort",
    );
    rejects(
        &buy("{ update { rate = 1 } }", "", ""),
        "buy: rate is not a var",
    );
}

#[test]
fn a_binding_belongs_to_its_update() {
    rejects(
        "behavior buy() -> sum: Int {
    when { gold > 1 } includes skip() { update { let next = gold + 1  refused = next } return next }
  }",
        "buy: return reads next, a binding of buy's update; bind it in guard",
    );
    rejects(
        "behavior buy() {
    guard { let next = gold }
    when { gold > 1 } includes skip() { update { let next = gold + 1  refused = next } }
  }",
        "buy: update binding next shadows a binding of buy's guard; rename one",
    );
    // Two updates may use one name.
    model(
        "behavior buy() {
    when { gold > 1 } includes skip() { update { let next = gold + 1  refused = next } }
    or when { gold > 0 } includes skip() { update { let next = 1  refused = next } }
    update { let next = 0  turns = next }
  }",
    );
    rejects(
        "behavior buy() {
    when { gold > 1 } includes skip() { update { let next = gold + 1  refused = next } }
    update { turns = next }
  }",
        "next",
    );
}

#[test]
fn the_braces_of_an_alternative_have_an_update_and_a_return() {
    rejects(
        &buy("{ }", "", ""),
        "buy: an alternative with { … } has an update, a return or both; write one in it, or leave the braces out",
    );
    rejects(
        &buy("{ guard { gold > 0 } update { refused = 0 } }", "", ""),
        "buy: an alternative has no guard of its own; write its conditions in when { … }",
    );
    rejects(
        &buy("{ update { refused = 0 } update { turns = 0 } }", "", ""),
        "expected",
    );
    let returned = buy(
        "{ return true update { refused = 0 } }",
        "{ return true }",
        "",
    )
    .replace("(item: Item) {\n", "(item: Item) -> r: Bool {\n");
    rejects(&returned, "buy: return comes last in an alternative");
    // An alternative without one of its own says nothing about `return`.
    rejects(
        &returned.replace(
            "return true update { refused = 0 }",
            "update { refused = 0 }",
        ),
        "buy: one alternative returns a value and another does not",
    );
    rejects(
        "behavior buy() { when { gold > 0 } { update { refused = 0 } } }",
        "buy: an alternative includes a behavior, which gives its step a name; declare a behavior with this update and include it",
    );
}

#[test]
fn an_error_points_at_the_update_of_its_alternative() {
    let at = |body: &str, place: &str| {
        let body = source(body).replace("CONFIG", "");
        let error = parse_diagnostic(&body).unwrap_err();
        let line = |offset: usize| body[..offset].matches('\n').count();
        let (found, wanted) = (error.offset.unwrap(), body.find(place).unwrap());
        assert_eq!(line(found), line(wanted), "{}", error.error.message);
    };
    let body = "behavior buy(item: Item) {
    when { refused < 3 } includes pay(item) {
      update { refused = WRONG }
    }
    or when { gold > 1 } includes look(item) {
      update { gold = 0 }
    }
    update { turns = turns + 1 }
  }";
    for wrong in ["item", "turns'", "look.ok", "true"] {
        at(&body.replace("WRONG", wrong), "update { refused");
    }
    at(
        &body
            .replace("WRONG", "0")
            .replace("{ gold = 0 }", "{ turns = 0 }"),
        "update { turns = 0",
    );
}
