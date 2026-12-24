//! `r[k] = e` in different parts of a step (#416): the included behaviors,
//! the behavior's own update, that of an alternative, and the blocks of an
//! `if` change their own rows of one relation together, as the rows of one
//! block do (plan 0172).
use idealis_syntax::{Model, parse, parse_diagnostic, validate};

const HEAD: &str = "enum Place = Shelf | Cart | Bin
  enum Item = Bow | Orb
  variant Order = Take(Place) | Wait
  var count: Place -> one Nat
  var held: Place -> lone Item
  var seen: Place -> set Place
  var order: one Order
  var last: one Nat
  var open: one Bool
  init { count = Place -> 1, no held, no seen, order = Wait(), last = 0, open = true }
  behavior take(from: Place) -> left: Int {
    guard { from.count > 0 }
    update { count[from] = from.count - 1 }
    return from.(count')
  }
  behavior put(to: Place) {
    guard { to.count < 3 }
    update { count[to] = to.count + 1 }
  }
  behavior clear() { update { count = Place -> 0 } }
  behavior note(p: Place) { update { seen[p] = p } }
  behavior look() { guard { last < 3 } update { last = last + 1 } }
  behavior sell(from: Place) includes take(from) { update { last = from.(count') } }
  CONFIG
  scope Int = 0..4\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}  {body}\n}}\n")
}

/// The checked model, which a config, and a check without the source, keep.
fn model(body: &str) -> Model {
    let source = source(body);
    let read = |source: &str| parse(source).unwrap_or_else(|e| panic!("{e:?}\n{body}"));
    let plain = read(&source.replace("CONFIG", ""));
    let configs = read(&source.replace("CONFIG", "config small { }"));
    let shown = |model: &Model| format!("{:?}", model.actions);
    assert_eq!(shown(&configs), shown(&plain), "{body}");
    for model in [plain.clone(), configs.configured("small").unwrap()] {
        let again = validate(model).unwrap_or_else(|error| panic!("{error:?}\n{body}"));
        assert_eq!(shown(&again), shown(&plain), "{body}");
    }
    plain
}

/// What the step `name` of `body` requires and assigns.
fn step(body: &str, name: &str) -> String {
    let model = model(body);
    let action = (model.actions.iter().find(|action| action.name == name))
        .unwrap_or_else(|| panic!("no {name}: {body}"));
    let mut assignments = action.assignments.clone();
    assignments.sort_by(|a, b| a.0.cmp(&b.0));
    format!("{:?}\n{assignments:?}", action.guards)
}

/// `move`, as written in `body` and in one update.
fn same(body: &str, written: &str) {
    let written = format!("behavior move(from: Place, to: Place) {{ {written} }}");
    assert_eq!(step(body, "move"), step(&written, "move"), "{body}");
}

fn rejects(body: &str, message: &str) {
    let source = source(body).replace("CONFIG", "");
    match parse_diagnostic(&source) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => assert!(
            error.error.message.contains(message),
            "{}\n{body}",
            error.error.message
        ),
    }
}

const BOTH: &str = "guard { from.count > 0, to.count < 3, from != to }
    update { count[from] = from.count - 1  count[to] = to.count + 1 }";

#[test]
fn included_behaviors_change_a_row_each() {
    same(
        "behavior move(from: Place, to: Place) includes take(from), put(to) { guard { from != to } }",
        BOTH,
    );
    // Through a behavior that includes one of them, and one behavior twice.
    same(
        "behavior again(p: Place) includes put(p) { }
  behavior move(from: Place, to: Place) includes take(from), again(to) { guard { from != to } }",
        BOTH,
    );
    same(
        "behavior move(from: Place, to: Place) includes take(from), take(to) { }",
        "guard { from.count > 0, to.count > 0 }
    update { count[from] = from.count - 1  count[to] = to.count - 1 }",
    );
}

#[test]
fn the_update_changes_another_row_than_the_behaviors_included() {
    same(
        "behavior move(from: Place, to: Place) includes take(from) {
    guard { to.count < 3, from != to }
    update { count[to] = to.count + 1 }
  }",
        BOTH,
    );
    same(
        "behavior move(from: Place, to: Place) includes take(from), put(to) {
    update { count[Bin] = 0  count[Cart] = 1 }
  }",
        "guard { from.count > 0, to.count < 3 }
    update { count[from] = from.count - 1  count[to] = to.count + 1  count[Bin] = 0  count[Cart] = 1 }",
    );
}

#[test]
fn an_alternative_and_the_shared_update_change_a_row_each() {
    let body = "behavior refill(from: Place) {
    guard { Cart.count < 3 }
    when { Bin.count > 0 } includes look() { update { count[Bin] = Bin.count - 1 } }
    or when { Bin.count = 0 } includes take(from)
    update { count[Cart] = Cart.count + 1 }
  }";
    let written = |guards: &str, update: &str| {
        let body = format!(
            "behavior refill(from: Place) {{ guard {{ {guards} }} update {{ {update} }} }}"
        );
        step(&body, "refill")
    };
    assert_eq!(
        step(body, "refill_look"),
        written(
            "Cart.count < 3, Bin.count > 0, last < 3",
            "count[Bin] = Bin.count - 1  count[Cart] = Cart.count + 1  last = last + 1"
        )
    );
    assert_eq!(
        step(body, "refill_take"),
        written(
            "Cart.count < 3, Bin.count = 0, from.count > 0",
            "count[from] = from.count - 1  count[Cart] = Cart.count + 1"
        )
    );
}

/// A row under a condition: neither its key nor its value is there without it.
fn under(condition: &str, key: &str, value: &str) -> (String, String) {
    let only = |e: &str| format!("(if {{ {condition} }} then {e} else none)");
    (only(key), only(value))
}

#[test]
fn a_conditional_row_joins_the_rows_beside_it() {
    let (key, value) = under("from.count > 0", "from", "from.count - 1");
    let block = "if { from.count > 0 } then { count[from] = from.count - 1 }";
    same(
        &format!(
            "behavior move(from: Place, to: Place) {{ update {{ {block}  count[to] = to.count + 1 }} }}"
        ),
        &format!(
            "update {{ count = withoutKeys(count, {key} + to) + {key} -> {value} + to -> (to.count + 1) }}"
        ),
    );
    same(
        &format!(
            "behavior move(from: Place, to: Place) {{ update {{ count[to] = to.count + 1  {block}  count[Bin] = 0 }} }}"
        ),
        &format!(
            "update {{ count = withoutKeys(count, to + Bin + {key}) + to -> (to.count + 1) + Bin -> 0 + {key} -> {value} }}"
        ),
    );
    // In an included behavior.
    same(
        &format!(
            "behavior spill(p: Place) {{ update {{ {} }} }}
  behavior move(from: Place, to: Place) includes spill(from), put(to) {{ }}",
            block.replace("from", "p")
        ),
        &format!(
            "guard {{ to.count < 3 }}
    update {{ count = withoutKeys(count, {key} + to) + {key} -> {value} + to -> (to.count + 1) }}"
        ),
    );
}

#[test]
fn the_arms_of_a_conditional_change_their_own_rows() {
    let either = |a: &str, b: &str| format!("(if {{ open = true }} then {a} else {b})");
    same(
        "behavior move(from: Place, to: Place) { update {
    if { open = true } then { count[from] = 1  count[Bin] = 2 } else { count[to] = 3 }
    count[Cart] = 0
  } }",
        &format!(
            "update {{ count = withoutKeys(count, {k1} + {k2} + Cart) + {k1} -> {v1} + {k2} -> {v2} + Cart -> 0 }}",
            k1 = either("from", "to"),
            v1 = either("1", "3"),
            k2 = either("Bin", "none"),
            v2 = either("2", "none"),
        ),
    );
    // Conditionals inside conditionals, and the rows beside them there.
    let inner = |e: &str| either(&format!("(if {{ last = 0 }} then {e} else none)"), "none");
    same(
        "behavior move(from: Place, to: Place) { update {
    if { open = true } then {
      if { last = 0 } then { count[from] = 1 }
      count[to] = 2
      last = 1
    }
  } }",
        &format!(
            "update {{ count = withoutKeys(count, {k1} + {k2}) + {k1} -> {v1} + {k2} -> {v2}  last = if {{ open = true }} then 1 else last }}",
            k1 = inner("from"),
            v1 = inner("1"),
            k2 = either("to", "none"),
            v2 = either("2", "none"),
        ),
    );
}

#[test]
fn the_arms_of_a_match_change_their_own_rows() {
    let body =
        |arms: &str| format!("behavior move(from: Place, to: Place) {{ update {{ {arms} }} }}");
    assert_eq!(
        step(
            &body(
                "match order { Take(p) => { count[p] = p.count + 1 } Wait => { last = 1 } }
    held[to] = Bow  count[to] = 0"
            ),
            "move"
        ),
        step(
            &body(
                "count = withoutKeys(count, match order { Take(p) => p  Wait => none } + to)
      + match order { Take(p) => p  Wait => none } -> match order { Take(p) => p.count + 1  Wait => none }
      + to -> 0
    last = match order { Take(p) => last  Wait => 1 }
    held = withoutKeys(held, to) + to -> Bow"
            ),
            "move"
        )
    );
}

#[test]
fn a_conditional_row_alone_stays_as_it_was() {
    same(
        "behavior move(from: Place, to: Place) { update { if { open = true } then { count[from] = 1  count[to] = 2 } } }",
        "update { count = if { open = true } then withoutKeys(count, from + to) + from -> 1 + to -> 2 else count }",
    );
}

#[test]
fn a_row_and_the_whole_relation_are_two_assignments() {
    let twice = "move: count assigned twice";
    let own = |head: &str, update: &str| {
        format!("behavior move(from: Place, to: Place){head} {{ update {{ {update} }} }}")
    };
    for (head, update) in [
        (" includes clear()", "count[to] = 1"),
        (" includes take(from)", "count = Place -> 0"),
        (" includes take(from), clear()", "last = 1"),
        (" includes clear(), take(from)", "last = 1"),
        ("", "count = Place -> 0  count[to] = 1"),
        ("", "count[to] = 1  count = Place -> 0"),
        (
            "",
            "if { open = true } then { count[to] = 1 }  count = Place -> 0",
        ),
        (
            "",
            "if { open = true } then { count[to] = 1 } else { count = count }  count[from] = 0",
        ),
        (
            "",
            "if { open = true } then { count = count }  count[from] = 0",
        ),
        (
            "",
            "count = if { open = true } then count else Place -> 0  count[from] = 0",
        ),
    ] {
        rejects(&own(head, update), twice);
    }
    rejects(
        "behavior move(from: Place) {
    when { open = true } includes look() { update { count = Place -> 0 } }
    or when { open = false } includes take(from)
    update { count[Cart] = 1 }
  }",
        "move: count assigned twice, in an alternative and in the update after the alternatives",
    );
    // The value written like the rows is the whole relation too.
    rejects(
        "behavior by() { update { count = withoutKeys(count, Bin) + Bin -> 0 } }
  behavior move(from: Place) includes by(), take(from) { }",
        twice,
    );
    rejects(
        &own(
            "",
            "if { open = true } then { count[to] = 1  count = Place -> 0 }",
        ),
        "duplicate update of count",
    );
}

#[test]
fn the_rows_of_a_set_relation_stay_two_assignments() {
    let twice = "seen assigned twice";
    for body in [
        "behavior move(a: Place, b: Place) includes note(a), note(b) { }",
        "behavior move(a: Place, b: Place) includes note(a) { update { seen[b] = a } }",
        "behavior move(a: Place, b: Place) { update { seen[a] = b  seen[b] = a } }",
        "behavior move(a: Place, b: Place) { update { if { open = true } then { seen[a] = b }  seen[b] = a } }",
        // Inside a block as outside.
        "behavior move(a: Place, b: Place) { update { if { open = true } then { seen[a] = b  seen[b] = a } } }",
        "behavior move(a: Place, b: Place) { update { match a { Shelf => { last = 1 } Cart | Bin => { seen[a] = b  seen[b] = a } } } }",
        "behavior move(a: Place, b: Place) { when { open = true } includes look() { update { seen[a] = b } } update { seen[b] = a } }",
    ] {
        rejects(body, twice);
    }
    rejects(
        "behavior move(a: Place, b: Place) includes note(a), note(b) { }",
        "rows that meet would merge",
    );
}

#[test]
fn a_primed_name_reads_the_rows_of_the_whole_step() {
    let after = "withoutKeys(count, from + to) + from -> (from.count - 1) + to -> (to.count + 1)";
    let reads = |head: &str, update: &str, assign: &str| {
        let model = model(&format!(
            "behavior move(from: Place, to: Place) includes {head} {{ guard {{ from != to }} update {{ {update} }} }}"
        ));
        let action = model.actions.iter().find(|one| one.name == "move").unwrap();
        let whole = (action.assignments.iter())
            .find(|(var, _)| var == "count")
            .unwrap();
        let last = (action.assignments.iter())
            .find(|(var, _)| var == "last")
            .unwrap();
        let shown = format!("{:?}", last.1);
        assert!(
            shown.contains(&format!("{:?}", whole.1)),
            "{assign}: {shown}"
        );
        whole.1.clone()
    };
    let written = reads("take(from), put(to)", "last = to.(count')", after);
    for (head, update) in [
        ("take(from)", "count[to] = to.count + 1  last = to.(count')"),
        (
            "take(from)",
            "let now = to.(count')  last = now  count[to] = to.count + 1",
        ),
        ("take(from)", "last = take.left  count[to] = to.count + 1"),
        // `sell` reads what `take` leaves, and `put` changes another row.
        ("sell(from), put(to)", "open = false"),
    ] {
        assert_eq!(reads(head, update, after), written, "{head} {update}");
    }
}

#[test]
fn a_row_does_not_read_its_relation_after_the_step() {
    for update in [
        "count[to] = to.(count') + 1",
        "count[to] = to.count + take.left",
        "let now = from.(count')  count[to] = now",
    ] {
        rejects(
            &format!(
                "behavior move(from: Place, to: Place) includes take(from) {{ update {{ {update} }} }}"
            ),
            "move: count reads its own value after the step; count without ' is the value before it",
        );
    }
}
