//! A relation declared `one` or `some` has a value only for the keys of its
//! domain, so a read with a key that may lie outside it may be empty (#390).
use idealis_syntax::parse;

fn model(body: &str) -> String {
    format!(
        "enum Person = Ann | Bob
enum Org = Acme
type Party = Person + Org
model Keys {{
  entity Slot = 1..3
  data Cell = {{ x: Slot, y: Slot }}
  var next: Slot -> one Nat
  var age: Person -> one Nat
  var cost: Cell -> one Nat
  var p: one Party
  var n: one Nat
  var s: one Slot
  init {{ next = Slot -> 1, age = Person -> 1, cost = Cell -> 1, p = Ann, n = 0, s = 1 }}
  {body}
  scope Int = 0..4
}}
"
    )
}

fn accepted(body: &str) {
    if let Err(error) = parse(&model(body)) {
        panic!("{body}: {error}");
    }
}

fn refused(body: &str, because: &str) {
    let error = parse(&model(body)).expect_err(body).to_string();
    assert!(error.contains(because), "{body}: {error}");
}

#[test]
fn a_key_that_may_lie_outside_the_domain_is_refused() {
    let slot = "This value may be empty, because the key may be outside Slot. \
                Check presence with `some` before using it";
    let person = "because the key may be outside Person";
    for (body, because) in [
        ("behavior a() { update { n = n.next + 1 } }", slot),
        ("behavior a(q: Nat) { update { n = q.next + 1 } }", slot),
        ("behavior a(q: 0..3) { update { n = q.next + 1 } }", slot),
        ("behavior a() { update { n = (s + 1).next + 1 } }", slot),
        (
            "behavior a() { update { n = (3 + 1).next + 1 } }",
            "4 is outside entity Slot = 1..3, so no row has this key",
        ),
        (
            "behavior a() { guard { n in 1..4 } update { n = n.next + 1 } }",
            slot,
        ),
        (
            "behavior a() { update { n = sum(q: 0..3 | q.next) } }",
            slot,
        ),
        ("invariant I { all q: {1, 4} | q.next < 3 }", slot),
        ("transition T { n in 1..3 implies after(n).next < 3 }", slot),
        ("behavior a() { update { n = p.age + 1 } }", person),
        ("behavior a(q: Party) { update { n = q.age + 1 } }", person),
        ("invariant I { all q: Party | q.age < 3 }", person),
        ("invariant I { p in Org implies p.age < 3 }", person),
        (
            "behavior a() { update { n = (Cell { x: s + 1, y: s }).cost + 1 } }",
            "because the key may be outside Cell",
        ),
        (
            "behavior a() { update { n = (if { n > 1 } then Cell { x: n, y: s } else Cell { x: 1, y: 1 }).cost + 1 } }",
            "because the key may be outside Cell",
        ),
    ] {
        refused(body, because);
    }
}

#[test]
fn a_key_known_to_lie_in_the_domain_is_read_as_one_value() {
    for body in [
        "behavior a() { update { n = s.next + 1 } }",
        "behavior a() { update { n = 3.next + 1 } }",
        "behavior a() { update { n = Ann.age + 1 } }",
        "behavior a(q: 1..3) { update { n = q.next + 1 } }",
        "behavior a(q: Person) { update { n = q.age + 1 } }",
        "behavior a() { guard { n in 2..3 } update { n = n.next + 1 } }",
        "behavior a() { guard { n in Slot } update { n = n.next + 1 } }",
        "behavior a() { guard { s + 1 in Slot } update { n = (s + 1).next + 1 } }",
        "behavior a() { guard { some n.next } update { n = n.next + 1 } }",
        "behavior a() { guard { p in Person } update { n = p.age + 1 } }",
        "behavior a() { update { n = if { some p.age } then p.age + 1 else 0 } }",
        "behavior a() { update { n = sum(q: 1..3 | q.next) } }",
        "behavior a() { update { n = fold(q: 1..3, acc = 0 | acc + q.next) } }",
        "behavior a() { update { n = max({1, 3}).next + 1 } }",
        "behavior a() { update { n = (Cell { x: 2, y: s }).cost + 1 } }",
        "invariant I { all q: {1, 3} | q.next < 3 }",
        "invariant I { all q: Party | q in Person implies q.age < 3 }",
        "transition T { after(n) in 1..3 implies after(n).next < 3 }",
        // A value stored without arithmetic needs no proof: `one` checks it.
        "behavior a() { update { n = p.age } }",
    ] {
        accepted(body);
    }
}
