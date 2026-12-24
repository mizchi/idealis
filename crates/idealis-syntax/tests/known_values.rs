//! A value read in a step is known to be one value where a guard before it
//! shows that (#412): the guards of the behaviors included after the
//! parameters, the behavior's own, the `when` condition, and the guards of
//! the behaviors that the alternative includes, in this order.
use idealis_syntax::{Model, parse, validate};

const HEAD: &str = "enum Item = Bow | Sword
  entity Slot = 0..2
  variant Box = Empty | Full(Item)
  rel price: Item -> one Nat
  rel rate: Slot -> one Nat
  var held: lone Item
  var next: Item -> lone Item
  var box: one Box
  var gold: one Nat
  init { held = Bow, no next, box = Empty(), gold = 0 }
  behavior idle() { }
  behavior rest() { }
  behavior has() { guard { some held } }
  behavior holds() { guard { gold < 3, some held } }
  behavior look(item: Item) { }
  behavior follow(from: Item) { guard { some from.next } }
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

fn rejects(body: &str, part: &str) {
    let error = match parse(&source(body).replace("CONFIG", "")) {
        Ok(_) => panic!("accepted: {body}"),
        Err(error) => error.message,
    };
    assert!(error.contains(part), "{body}\n{error}");
}

const EMPTY: &str = "sell: sold needs one value of Item";
const MAY_BE_EMPTY: &str = "This value may be empty";

/// A behavior with one alternative, and with two, that reads `held` in each
/// place after the guards.
fn places(header: &str, guard: &str, one: &str, two: &str) -> Vec<String> {
    let sell = |result: &str, steps: &str, rest: &str| {
        format!("behavior sell() {header} {result} {{ {guard} {steps} {rest} }}")
    };
    let mut all = Vec::new();
    for steps in [one.to_owned(), format!("{one} or {two}")] {
        all.push(sell("-> sold: Item", &steps, "return held"));
        all.push(sell("", &steps, "update { gold = gold + held.price }"));
        all.push(format!(
            "{} transition T on sell {{ held.price > 0 }}",
            sell("", &steps, "")
        ));
    }
    let own = "{ return held }";
    all.push(sell("-> sold: Item", &format!("{one} {own}"), ""));
    all.push(sell(
        "-> sold: Item",
        &format!("{one} {own} or {two} {own}"),
        "",
    ));
    all
}

#[test]
fn a_guard_counts_in_every_place_after_it() {
    let idle = "when { gold < 3 } includes idle()";
    let rest = "when { gold > 1 } includes rest()";
    for (header, guard, one, two) in [
        ("includes has()", "", idle, rest),
        ("", "guard { some held }", idle, rest),
        (
            "",
            "",
            "when { some held } includes idle()",
            "when { gold > 1, some held } includes rest()",
        ),
        (
            "",
            "",
            "when { gold < 3 } includes has()",
            "when { gold > 1 } includes holds()",
        ),
        // The condition of one and the included guard of the other.
        (
            "",
            "",
            "when { some held } includes idle()",
            "when { gold > 1 } includes has()",
        ),
    ] {
        for body in places(header, guard, one, two) {
            model(&body);
        }
    }
    let none = places("", "", idle, rest);
    for body in &none {
        let part = if body.contains("return") {
            EMPTY
        } else {
            "one integer"
        };
        rejects(body, part);
    }
}

/// What holds in one alternative says nothing about a step of another.
#[test]
fn a_guard_of_one_alternative_counts_in_it_alone() {
    let shown = "when { some held } includes idle()";
    let other = "when { gold > 1 } includes rest()";
    let own = "{ return held }";
    for (one, two) in [(shown, other), (other, shown)] {
        let both = places("", "", one, two);
        // The last three places have a step of each.
        for body in both[3..6].iter().chain(&both[7..]) {
            let part = if body.contains("return") {
                EMPTY
            } else {
                "one integer"
            };
            rejects(body, part);
        }
    }
    model(&format!(
        "behavior sell() -> sold: Item {{ {shown} {own} or {other} {{ return Bow }} }}"
    ));
}

/// An argument stands before the guards of the behavior it goes to, and one
/// after the parameters before the behavior's own.
#[test]
fn an_argument_reads_the_guards_before_it() {
    model("behavior sell() includes has(), look(held) { }");
    model("behavior sell() { when { gold < 3 } includes has(), look(held) }");
    model("behavior sell() includes has() { when { gold < 3 } includes look(held) }");
    model("behavior sell() includes has() { guard { held.price > 1 } }");
    model("behavior sell() includes has() { when { held.price > 1 } includes idle() }");
    let empty = "sell: argument 1 of look needs one value of Item";
    rejects("behavior sell() includes look(held), has() { }", empty);
    rejects(
        "behavior sell() includes look(held) { guard { some held } }",
        empty,
    );
    rejects(
        "behavior sell() { when { gold < 3 } includes look(held), has() }",
        empty,
    );
    rejects(
        "behavior sell() { when { held.price > 1 } includes has() }",
        MAY_BE_EMPTY,
    );
}

/// The guard of an included behavior is about the arguments it gets.
#[test]
fn an_included_guard_is_read_with_its_arguments() {
    let read = |include: &str, value: &str| {
        format!("behavior t(item: Item) includes {include} -> to: Item {{ return {value} }}")
    };
    let empty = "t: to needs one value of Item";
    model(&read("follow(item)", "item.next"));
    model(&read("follow(Sword)", "Sword.next"));
    rejects(&read("follow(Sword)", "item.next"), empty);
    rejects(&read("follow(item)", "Sword.next"), empty);
    // Through another behavior, declared after the one that includes it.
    model(&format!(
        "{} behavior via(from: Item) {{ when {{ gold < 3 }} includes follow(from) }}",
        read("via(item)", "item.next")
    ));
    // The argument is itself known by the guard before it.
    model("behavior t() -> to: Item { when { some held } includes follow(held) return held.next }");
    // What the guard shows holds before the step only.
    rejects(
        "behavior drop() { guard { some held } update { held = none } }
  behavior t() includes drop() -> to: Item { return held' }",
        empty,
    );
}

/// The guard of an included behavior shows more after one that shows what
/// it reads, as if both were written in one guard.
#[test]
fn an_included_guard_is_read_after_those_before_it() {
    let after = "behavior after() { guard { some held.next } }";
    for steps in [
        "includes has(), after() -> to: Item { return held.next }",
        "-> to: Item { guard { some held } when { gold < 3 } includes after() return held.next }",
        "-> to: Item { when { some held } includes after() return held.next }",
        "-> to: Item { when { gold < 3 } includes has(), after() return held.next }",
        "-> to: Item { guard { some held, some held.next } return held.next }",
    ] {
        model(&format!("{after} behavior t() {steps}"));
    }
    // A set that `choose` reads is known to hold a value as well.
    let first = source(
        "var bag: set Item init { no bag }
  behavior full() { guard { some bag } }
  behavior first() { guard { some choose(i: bag).next } }
  behavior t() includes full(), first() -> to: Item { return choose(i: bag).next }",
    );
    parse(&first.replace("CONFIG", "")).unwrap_or_else(|error| panic!("{error:?}"));
    // Alone it shows that some value is there, but not that it is one.
    rejects(
        &format!("{after} behavior t() includes after() -> to: Item {{ return held.next }}"),
        "t: to needs one value of Item",
    );
}

/// The expansion gives a binder another name where two would meet. The value
/// is still the one that the guard shows, also when a config or the IR checks
/// the expanded model again.
#[test]
fn a_shown_value_is_the_same_under_other_binder_names() {
    let top = "behavior top() -> most: Int {
    guard { some select(n: Nat | n < gold) }
    return max(select(n: Nat | n < gold))
  }
  behavior t()";
    for steps in [
        "includes top() -> r: Int { return #select(n: Nat | n < top.most) }",
        "includes top() { update { gold = #select(n: Nat | n < top.most) } }",
        "-> r: Int { when { some held } includes top() { return #select(n: Nat | n < top.most) } }",
        "includes top() -> r: Int { return top.most }
  transition T on t { all n: Nat | n < gold implies n <= r }",
        "includes top() -> r: Int { return max(select(m: Nat | m < gold)) }",
        "-> r: Int { when { some select(m: Nat | m < gold) } includes idle()
    or when { gold > 1 } includes top()
    return max(select(p: Nat | p < gold)) }",
    ] {
        model(&format!("{top} {steps}"));
    }
    let empty = "t: r needs one value of Int";
    for other in ["m > gold", "m < gold - 1", "some m.rate"] {
        let steps = format!("includes top() -> r: Int {{ return max(select(m: Nat | {other})) }}");
        rejects(&format!("{top} {steps}"), empty);
    }
    // The two binders of the guard are not those of the value.
    let pairs = |left: &str, right: &str| {
        format!("some select({left}: Slot | some select({right}: Slot | n < m))")
    };
    let value = pairs("n", "m").replace("some select(n", "max(select(n") + ")";
    model(&format!(
        "behavior t() -> r: Slot {{ guard {{ {} }} return {value} }}",
        pairs("n", "m")
    ));
    rejects(
        &format!(
            "behavior t() -> r: Slot {{ guard {{ {} }} return {value} }}",
            pairs("m", "n")
        ),
        "t: r needs one value of Slot",
    );
}

/// Every kind of guard that shows a value: a case, a key and a set.
#[test]
fn an_included_guard_shows_a_case_and_a_key() {
    let includes = |guard: &str, value: &str, sort: &str| {
        for (guard, header, when) in [
            (guard, "includes sure(n)", "gold < 3"),
            ("gold < 9", "", guard),
        ] {
            model(&format!(
                "behavior sure(n: Int) {{ guard {{ {guard} }} }}
  behavior t(n: Int) {header} -> to: {sort} {{ when {{ {when} }} includes idle() return {value} }}"
            ));
        }
    };
    includes("is(box, Full)", "payload(box, Full)", "Item");
    includes("n in Slot", "n.rate", "Int");
    includes(
        "some select(m: Nat | m < n)",
        "max(select(m: Nat | m < n))",
        "Int",
    );
}

/// A binding of the guard stands for its value there as well.
#[test]
fn a_condition_on_a_binding_counts() {
    model(
        "behavior t(item: Item) -> to: Item {
    guard { let after = item.next }
    when { some after } includes idle()
    or when { gold > 1 } includes follow(item)
    update { gold = gold + after.price }
    return after
  }",
    );
}

/// Arguments and guards that double at each level are bounded.
#[test]
fn guards_that_double_at_each_include_level_hit_the_size_limit() {
    for include in [
        "PREV(k + k)",
        "PREV(k + 1), PREV(k + 2)",
        "PREV(k), PREV(k)",
    ] {
        let mut chain =
            String::from("behavior b0(k: Int) { guard { some select(n: Nat | n = k) } }\n");
        for level in 1..30 {
            let include = include.replace("PREV", &format!("b{}", level - 1));
            chain.push_str(&format!(
                "behavior b{level}(k: Int) includes {include} {{ }}\n"
            ));
        }
        rejects(&chain, "size limit");
    }
}
