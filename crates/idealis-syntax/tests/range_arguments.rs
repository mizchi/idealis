//! An integer known to be in a range sort is an argument where the sort is
//! the type of a parameter (#438), as it is a key of its rows.

const BASE: &str = "model Shelf {
  derive last = 3
  rel k: one Nat
  entity Slot = 1..last
  entity Wide = 1..5
  entity Far = 4..8
  entity Pin = 1..k
  config two { k = 2 }
  config four { k = 4 }
  enum Item = Tea | Rice
  data Cell = { x: Slot, y: Slot }
  var spare: Slot -> lone Item
  var count: Slot -> one Nat
  var tally: Wide -> one Nat
  var pin: Pin -> one Nat
  var board: Cell -> lone Item
  var n: one Nat
  init {
    no spare, count = Slot -> 0, tally = Wide -> 0, pin = Pin -> 0, no board, n = 0
  }
  behavior put(to: Slot) { guard { to.count < 2 } update { spare[to] = Rice } }
  behavior mark(w: Wide) { guard { w.tally < 2 } update { tally[w] = 1 } }
  derive low(w: Wide) = w.tally < 2
  derive both(w: Wide, v: Wide) = low(w) and v.tally < 2
  derive total(ws: set Wide) = sum(w: ws | w.tally)
  derive lowpin(p: Pin) = p.pin < 2
  REST
  scope Int = -4..9
}\n";

fn parse(rest: &str) -> Result<(), String> {
    match idealis_syntax::parse_diagnostic(&BASE.replace("REST", rest)) {
        Ok(_) => Ok(()),
        Err(diagnostic) => Err(diagnostic.error.message),
    }
}

fn accepted(rest: &str) {
    parse(rest).unwrap_or_else(|message| panic!("{rest}: {message}"));
}

fn refused(rest: &str, expected: &str) {
    let message = parse(rest).expect_err(rest);
    assert!(message.contains(expected), "{rest}: {message}");
}

#[test]
fn a_derive_takes_an_integer_known_to_be_in_the_range() {
    for formula in [
        "all s: Slot | low(s)",
        "all s: Slot | both(s, 5)",
        "low(2) and low(last) and low(last - 1) and low(last + 2)",
        "n in Wide implies low(n)",
        "n in Slot implies low(n)",
        "n in 2..4 implies low(n)",
        "all s: Slot | s + 1 in Wide implies low(s + 1)",
        "all f: Far | f in Wide implies low(f)",
        "all w: 1..3 | low(w)",
        "all w: {1, last + 1} | low(w)",
        "low(if { n > 1 } then 2 else 3) and low(max({1, 2}))",
        "total(Slot) < 9",
        "total({1, 2}) < 9 and total(1..last + 1) < 9",
        "total(keys(spare)) < 9 and total(keys(spare + 5 -> Tea)) < 9",
        "total(select(s: Slot | s.count < 1)) < 9",
        "total(Slot & Wide) < 9 and total(Far & Wide) < 9",
        "2 in Pin implies lowpin(2)",
    ] {
        accepted(&format!("invariant I {{ {formula} }}"));
    }
    for rest in [
        "derive f(s: Slot) = low(s) invariant I { f(2) and all s: Slot | f(s) }",
        "derive f(q: Int) = q in Wide implies low(q) invariant I { f(7) and f(n) and f(n + 1) }",
        "derive f(w: Wide) = if { w in Slot } then w.count else 0 invariant I { f(2) < 2 and f(5) < 2 }",
        "derive next(s: Slot) = s + 1 invariant I { all s: Slot | next(s) in Wide implies low(next(s)) }",
        "derive cell(s: Slot) = Cell { x: s, y: s } invariant I { no cell(2).board }",
        "transition T { all s: Slot | after(low(s)) and before(low(s)) }",
        "behavior b() { guard { n in Wide low(n) } update { n = 0 } }",
        "behavior b() { guard { let w = last - 1 low(w) } update { n = total({w}) } }",
    ] {
        accepted(rest);
    }
}

#[test]
fn a_derive_refuses_an_integer_that_may_be_outside_the_range() {
    for (formula, found) in [
        ("low(n)", "Nat"),
        ("n < 4 implies low(n)", "Nat"),
        ("all s: Slot | low(s + 3)", "Int"),
        ("all f: Far | low(f)", "Far"),
        ("some n.spare implies low(n + 1)", "Int"),
        ("low(max({1, n}))", "Nat"),
    ] {
        refused(
            &format!("invariant I {{ {formula} }}"),
            &format!(
                "low: argument 1 is Set[{found}], but w is Set[Wide]; \
                 check that it is in Wide first, or declare w: Int to pass any integer"
            ),
        );
    }
    refused(
        "invariant I { total({1, n}) < 9 }",
        "total: argument 1 is Set[Nat], but ws is Set[Wide]; \
         check that it is in Wide first, or declare ws: set Int to pass any integer",
    );
    refused(
        "derive f(q: Int) = low(q) invariant I { f(2) }",
        "low: argument 1 is Set[Int], but w is Set[Wide]; check that it is in Wide first",
    );
    // Only a config fixes the ends of Pin.
    for formula in ["lowpin(2)", "all s: Slot | lowpin(s)"] {
        refused(
            &format!("invariant I {{ {formula} }}"),
            "but p is Set[Pin]; check that it is in Pin first",
        );
    }
    // A number outside is no use whatever is checked.
    for (formula, number) in [
        ("low(7)", "low: argument 1 has 7"),
        ("low(last + 3)", "low: argument 1 has 6"),
        ("low(last - 3)", "low: argument 1 has 0"),
        ("both(1, 0)", "both: argument 2 has 0"),
        ("total({1, 7}) < 9", "total: argument 1 has 7"),
        ("total(3..8) < 9", "total: argument 1 has 6"),
        ("total(0..8) < 9", "total: argument 1 has 0"),
        ("7 in Wide implies low(7)", "low: argument 1 has 7"),
        (
            "{last, last + 3} in Wide implies total({last, last + 3}) < 9",
            "total: argument 1 has 6",
        ),
    ] {
        refused(
            &format!("invariant I {{ {formula} }}"),
            &format!("{number}, which is outside entity Wide = 1..5"),
        );
    }
    // Not an integer, or not one value.
    refused(
        "invariant I { low(Tea) }",
        "low: argument 1 is Set[Item], but w is Set[Wide]",
    );
    refused(
        "invariant I { low({1, 2}) }",
        "low: argument 1 needs one value of Wide",
    );
    refused(
        "derive f(m: Nat) = m + 1 invariant I { all s: Slot | f(s - 1) > 0 }",
        "f: argument 1 is Set[Int], but m is Set[Nat]; \
         only storage checks an integer against Nat, so declare m: Int to pass any integer",
    );
}

#[test]
fn an_included_behavior_takes_an_integer_known_to_be_in_the_range() {
    for rest in [
        "behavior b(s: Slot) includes mark(s) { }",
        "behavior b(s: Slot) includes put(s), mark(s) { }",
        "behavior b() includes mark(2) { }",
        "behavior b() includes mark(last + 2) { }",
        "behavior b() { when { n in Wide } includes mark(n) }",
        "behavior b(w: Wide) { when { w in Slot } includes put(w) }",
        "behavior b(s: Slot) { when { s.count < 1 } includes mark(s) }",
        "behavior b(s: Slot) { when { s.count < 1 } includes mark(2) }",
        "behavior b(s: Slot) { guard { s + 1 in Wide } when { s.count < 1 } includes mark(s + 1) }",
    ] {
        accepted(rest);
    }
    let own = "check that it is in Wide in `when { … } includes mark(…)`";
    let guard = "check that it is in Wide in the guard or the `when` condition";
    for (rest, found, advice) in [
        ("behavior b() includes mark(n) { }", "Nat", own),
        (
            "behavior b(s: Slot) includes mark(s + 1) { guard { s + 1 in Wide } }",
            "Int",
            own,
        ),
        (
            "behavior b(s: Slot) { when { s.count < 1 } includes mark(s + 1) }",
            "Int",
            guard,
        ),
        ("behavior b(f: Far) includes mark(f) { }", "Far", own),
    ] {
        refused(
            rest,
            &format!("b: argument 1 of mark is Set[{found}], but w is Set[Wide]; {advice}"),
        );
    }
    refused(
        "behavior b(w: Wide) includes put(w) { }",
        "b: argument 1 of put is Set[Wide], but to is Set[Slot]; check that it is in Slot in `when",
    );
    for (argument, number) in [("7", 7), ("last + 3", 6)] {
        refused(
            &format!("behavior b() includes mark({argument}) {{ }}"),
            &format!("b: argument 1 of mark has {number}, which is outside entity Wide = 1..5"),
        );
    }
    refused(
        "behavior b() { when { 7 in Wide } includes mark(7) }",
        "b: argument 1 of mark has 7, which is outside entity Wide = 1..5",
    );
    // The number is that of the behavior that includes b.
    accepted(
        "behavior b(q: Nat) { when { q in Wide } includes mark(q) } behavior c() includes b(7) { }",
    );
    refused(
        "behavior b(i: Item) includes mark(i) { }",
        "b: argument 1 of mark is Set[Item], but w is Set[Wide]",
    );
}
