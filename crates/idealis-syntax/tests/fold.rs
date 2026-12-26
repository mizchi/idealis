//! `fold(x: S, acc = init | e)` (#386): what it visits, the types of its
//! binders and its result, and the limits the checked model promises.

fn model(property: &str) -> String {
    format!(
        "model Shop {{
  enum Name = Potion | Sword
  entity Slot = 1..3
  data Item = {{ name: Name, price: Nat }}
  data Purse = {{ gold: Int, last: Name }}
  sequence Offers = Item, max = 3
  derive pay(left: Int, item: Item) = if {{ left >= item.price }} then left - item.price else left
  var offers: one Offers
  var stored: set Offers
  var gold: one Nat
  init {{ offers = Offers[], no stored, gold = 0 }}
  invariant P {{ {property} }}
  scope Int = 0..4
}}\n"
    )
}

fn error(property: &str) -> String {
    match idealis_syntax::parse(&model(property)) {
        Ok(_) => panic!("accepted {property}"),
        Err(error) => error.message,
    }
}

#[test]
fn a_fold_visits_a_sequence_a_range_or_a_range_sort() {
    for property in [
        "fold(item: offers, left = gold | pay(left, item)) >= 0",
        "fold(item: append(offers, Item { name: Sword, price: 3 }), left = 4 | left - item.price) <= 1",
        "fold(i: 1..gold, total = 0 | total + i) >= 0",
        "fold(s: Slot, total = 0 | total + s) = 6",
        "fold(item: offers, last = Potion | item.name) in Name",
        "fold(item: offers, seen = Offers[] | append(seen, item)) = offers",
        "fold(item: offers, p = Purse { gold: gold, last: Potion } | p with { gold: pay(p.gold, item) }).gold >= 0",
        // The body may be a condition, for an accumulator of Bool.
        "fold(item: offers, cheap = true | cheap and item.price < 3) in {true, false}",
        "fold(item: offers, n = 0 | if { item.name = Potion } then n + 1 else n) <= 3",
        // A fold inside a fold.
        "fold(i: 1..2, n = 0 | fold(item: offers, m = n | m + item.price)) >= 0",
    ] {
        idealis_syntax::parse(&model(property))
            .unwrap_or_else(|error| panic!("{property}: {error}"));
    }
}

#[test]
fn the_sorts_of_the_element_and_the_accumulator_are_recorded() {
    let parsed =
        idealis_syntax::parse(&model("fold(item: offers, left = gold | left) >= 0")).unwrap();
    let text = format!("{:?}", parsed.checks[0].formula);
    // An integer accumulator is an Int even where it starts as a Nat: a
    // step may be negative before the last one.
    for part in [
        "element_sort: \"Item\"",
        "accumulator_sort: \"Int\"",
        "domain: Name(\"offers\")",
    ] {
        assert!(text.contains(part), "{text}");
    }
}

#[test]
fn a_set_has_no_order_to_visit() {
    for property in [
        "fold(n: Name, total = 0 | total + 1) = 2",
        "fold(n: {1, 2}, total = 0 | total + n) = 3",
        "fold(item: elements(offers), total = 0 | total + item.price) = 0",
    ] {
        let message = error(property);
        assert!(message.contains("which has no order"), "{message}");
    }
    let message = error("fold(item: stored, total = 0 | total) = 0");
    assert!(message.contains("fold visits one sequence"), "{message}");
}

#[test]
fn the_accumulator_is_one_value_of_one_type() {
    for (property, expected) in [
        (
            "some fold(i: 1..2, a = none | a)",
            "fold starts from one value, and this one is none",
        ),
        (
            "some fold(i: 1..2, a = {1, 2} | a)",
            "may be empty or hold several",
        ),
        (
            "some fold(i: 1..2, a = 0 | Potion)",
            "one value of the type it starts with (Set[Int]). This value is Set[Name]",
        ),
        (
            "some fold(i: 1..2, a = 0 | {a, i})",
            "This value may be empty or hold several values",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn the_binders_are_in_scope_in_the_body_only() {
    for (property, expected) in [
        ("fold(i: 1..2, a = i | a) = 0", "unknown name i"),
        ("fold(i: 1..a, a = 0 | a) = 0", "unknown name a"),
        ("fold(i: 1..2, i = 0 | i) = 0", "i shadows another name"),
        (
            "fold(i: 1..2, gold = 0 | i) = 0",
            "gold shadows another name",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn the_steps_and_the_integers_of_a_fold_are_bounded() {
    let wide = |property: &str| model(property);
    idealis_syntax::parse(&wide("fold(i: 1..32, a = 0 | a + i) = 528")).unwrap();
    let message = error("fold(i: 1..33, a = 0 | a + i) = 561");
    assert!(
        message.contains("fold may visit more than 32 elements"),
        "{message}"
    );
    // Each step multiplies what the step before it may give.
    idealis_syntax::parse(&wide("fold(i: 1..3, a = 1 | a * 1000000) > 0")).unwrap();
    let message = error("fold(i: 1..4, a = 1 | a * 1000000) > 0");
    assert!(
        message.contains("may exceed the supported integer range"),
        "{message}"
    );
}

/// An element that `append` adds is computed, so it may lie outside the
/// scope (#460).
#[test]
fn an_element_that_is_added_counts_with_its_own_range() {
    let row = |item: &str| {
        format!(
            "all n: 0..2 | fold(x: append(Row[n], {item}), a = 1 | fold(j: 1..x, b = a | b)) = 1"
        )
    };
    let declared = |property: &str| format!("sequence Row = Int, max = 3\n{}", model(property));
    idealis_syntax::parse(&declared(&row("n + 30"))).unwrap();
    for source in [
        row("n + 31"),
        row("n + 31").replace("append(Row[n], n + 31)", "tail(append(Row[n], n + 31))"),
        row("n + 31").replace("append(Row[n], n + 31)", "take(append(Row[n], n + 31), 2)"),
    ] {
        let error = idealis_syntax::parse(&declared(&source)).unwrap_err();
        assert!(
            (error.message).contains("fold may visit more than 32 elements"),
            "{source}: {}",
            error.message
        );
    }
}

#[test]
fn a_sequence_a_fold_makes_longer_counts_in_full() {
    // Each inner fold gives up to twice as many items as `offers` stores,
    // so a step that multiplies runs more often than a stored length says.
    for longer in [
        "fold(y: offers, s = offers | append(s, y))",
        "fold(y: offers, r = Bag { items: offers } | Bag { items: append(r.items, y) }).items",
    ] {
        let source = model(&format!("fold(x: {longer}, n = 1 | n * 10000) > 0")).replace(
            "  var offers",
            "  data Bag = { items: Offers }\n  var offers",
        );
        let error = idealis_syntax::parse(&source).unwrap_err();
        assert!(
            error
                .message
                .contains("may exceed the supported integer range"),
            "{longer}: {}",
            error.message
        );
    }
    idealis_syntax::parse(&model("fold(x: offers, n = 1 | n * 10000) > 0")).unwrap();
}

#[test]
fn fold_is_still_a_name_where_no_binding_follows() {
    let source = "model Paper {
  enum Side = Front | Back
  var fold: set Side
  init { no fold }
  invariant Small { #fold <= 2 }
}\n";
    idealis_syntax::parse(source).unwrap();
}

/// A model of a line where the creatures that leave put work on a pile.
fn leaving(steps: &str) -> String {
    format!(
        "model Line {{
  enum Name = A | B | C | D
  sequence Field = Name, max = 4
  sequence Pile = Name, max = 8
  data Table = {{ field: Field, waiting: Pile }}
  var field: one Field
  var pile: one Pile
  init {{ field = Field[], pile = Pile[] }}
  derive left(t: Table) = Table {{
    field: removeAll(t.field, A),
    waiting: fold(d: t.field, w = t.waiting | append(w, d))
  }}
  derive settled(f: Field) = fold(b: f, t = Table {{ field: f, waiting: Pile[] }} | left(t))
  behavior step() {{ update {{ {steps} }} }}
}}
"
    )
}

/// The lengths of the fields of an accumulator are bounded apart: `field`
/// grows no longer as `waiting` does. As one length, each step would square
/// it, and nothing would bound the steps of the fold inside.
#[test]
fn each_field_of_an_accumulator_has_a_length_of_its_own() {
    let source = leaving("let t = settled(field) field = t.field pile = t.waiting");
    idealis_syntax::parse(&source).unwrap();
    // `waiting` holds 4 items for each of the 4 steps.
    let over = |steps: &str| {
        let work = format!("pile = fold(w: {steps}, p = Pile[] | append(p, w))");
        idealis_syntax::parse(&leaving(&work))
    };
    over("settled(field).waiting").unwrap();
    over("settled(settled(field).field).waiting").unwrap();
    let error = over("settled(append(append(field, A), B)).waiting").unwrap_err();
    assert_eq!(
        error.message,
        "fold may visit more than 32 elements; --limit fold=36 allows it"
    );
}

/// The range, the length and the rows of a fold are read at every level, so
/// folds inside folds took twice as long for each level.
#[test]
fn folds_inside_folds_are_checked_once_each() {
    let nested = (0..12).fold("field".to_owned(), |inner, level| {
        format!("fold(x{level}: {inner}, a{level} = Field[] | append(a{level}, x{level}))")
    });
    idealis_syntax::parse(&leaving(&format!("field = {nested}"))).unwrap();
}

#[test]
fn a_refused_fold_names_the_place_it_is_in() {
    let long = (0..17).fold("settled(field).waiting".to_owned(), |line, _| {
        format!("append({line}, A)")
    });
    let source = leaving(&format!(
        "pile = fold(w: {long}, p = Pile[] | append(p, w))"
    ));
    let refused = idealis_syntax::parse_located_checked(&source)
        .err()
        .unwrap();
    assert!(refused.error.message.contains("--limit fold=33 allows it"));
    let offset = refused.offset.unwrap();
    assert!(
        source[offset..].starts_with("behavior step"),
        "{}",
        &source[offset..]
    );
}
