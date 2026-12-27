//! `all`, `some` and `sum` over the elements of a sequence that is computed,
//! whose integers may be outside the scope (#461), next to the reference
//! evaluator's answers.
mod support;

use idealis_model::reference::Outcome;
use support::*;

const TASKS: &str = "enum Job = Wash | Dry
data Task = { job: Job, left: Int }
sequence Queue = Task, max = 3
sequence Row = Int, max = 3
";

fn line(claims: &str) -> String {
    format!(
        "{TASKS}model Line {{
  scope Int = 0..3
  var queue: one Queue
  var row: one Row
  var open: set Job
  init {{ queue = Queue[], row = Row[], open = {{Wash}} }}
  derive worked(q: Queue) = fold(t: q, out = Queue[] | append(out, t with {{ left: t.left - 1 }}))
  derive longer(j: Job) = append(queue, Task {{ job: j, left: len(queue) + 2 }})
  behavior add(j: Job) {{
    guard {{ all t: elements(longer(j)) | t.left <= 3 }}
    update {{ queue = longer(j), row = append(row, len(queue)) }}
  }}
  behavior work() {{
    guard {{ all t: elements(worked(queue)) | t.left >= 0 }}
    update {{ queue = worked(queue), open = Job - open }}
  }}
  {claims}
}}"
    )
}

/// A guard reads a list whose integers may leave the scope before it is
/// stored.
#[test]
fn a_guard_asks_about_every_element_of_a_computed_list() {
    let answers = agreed(&line(
        "invariant Started { all t: elements(queue) | t.left >= 0 }
  invariant Few { len(queue) <= 2 }
  reachable Done { some t: elements(queue) | t.left = 0 }
  reachable Late { some t: elements(worked(queue)) | t.left < 0 }",
    ));
    assert_eq!(outcome(&answers, "Started"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Few"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Done"), Outcome::Reachable { depth: 3 });
    assert_eq!(outcome(&answers, "Late"), Outcome::Reachable { depth: 3 });
}

/// `sum` ranges over a set, so equal elements count once.
#[test]
fn a_sum_counts_equal_elements_once() {
    let claims = invariants(&[
        "sum(t: elements(append(append(queue, Task { job: Wash, left: 7 }), Task { job: Wash, left: 7 })) | t.left) >= 7",
        "sum(t: elements(append(append(Queue[], Task { job: Wash, left: 7 }), Task { job: Wash, left: 7 })) | t.left) = 7",
        "sum(t: elements(append(append(Queue[], Task { job: Wash, left: 7 }), Task { job: Dry, left: 7 })) | t.left) = 14",
        "sum(t: elements(worked(queue)) | t.left) < 3",
        "sum(x: elements(append(append(row, 9), 9)) | x) >= 9",
        "sum(x: elements(append(append(row, 1), 9)) | x) = 10",
        "sum(t: elements(worked(queue)) | sum(u: elements(worked(queue)) | t.left + u.left)) < 9",
    ]);
    agreed(&line(&claims));
}

/// A body reads what is around the quantifier, another one over a computed
/// list, and a value of its own element's type.
#[test]
fn bodies_read_what_is_around_them() {
    let claims = invariants(&[
        "all t: elements(worked(queue)) | some u: elements(longer(Dry)) | u.left > t.left",
        "all j: Job | some t: elements(longer(j)) | t.job = j and t.left > len(queue) + 1",
        "all t: elements(worked(queue)) | t.job in open implies t.left < 2",
        "some t: elements(longer(Wash)) | t = Task { job: Wash, left: len(queue) + 2 }",
        "not some t: elements(worked(worked(queue))) | t.left < 0 - 2",
        "all x: elements(append(row, 9)) | x in 0..3 or x = 9",
        "some x: elements(append(row, 9)) | x > 9",
        "all x: elements(append(row, 0 - 1)) | all y: elements(append(row, 9)) | x < y or x = y",
        "all n: 0..1 | some x: elements(append(row, n + 4)) | x - n = 4",
        "sum(x: elements(append(row, 5)) | fold(i: x..x, k = 0 | i)) >= 5",
        "all x: elements(append(row, len(row) + 3)) | fold(i: x..x + 1, k = 9 | k + i) = 2 * x + 10",
        "fold(i: 1..12, k = 0 | if { some x: elements(append(row, k + i)) | x > 20 } then k else k + i) < 21",
        "fold(i: 0..12, k = 0 | k + sum(x: elements(append(row, i)) | x)) < 100",
        "not (all t: elements(worked(queue)) | t.left > 0) or len(queue) = 0",
    ]);
    agreed(&line(&claims));
}

/// Writing out a short fold puts one binder inside another of the same name,
/// where only the outer one may visit integers outside the scope.
#[test]
fn copies_of_a_binder_keep_their_own_elements() {
    let claims = invariants(&[
        "fold(i: 0..1, k = n | sum(x: elements(Row[k]) | k)) = n",
        "fold(i: 1..30, k = n | sum(x: elements(append(Row[], k)) | 1)) = 1",
        "fold(i: 0..2, k = n | sum(x: elements(Row[k, 1]) | x + k)) < 30",
        "fold(i: 0..1, k = n | if { some x: elements(Row[k, 2]) | x > k } then k + 1 else k) <= 3",
        "fold(i: 0..1, k = n | if { all x: elements(Row[k, k + 1]) | x >= k } then k + 2 else k) = n + 4",
        "fold(i: 0..1, r = Row[n] | append(r, sum(x: elements(r) | x))) != Row[2, 2, 4]",
    ]);
    agreed(&format!(
        "sequence Row = Int, max = 3
model Steps {{
  scope Int = 0..3
  var n: one Nat
  init {{ n = 0 }}
  behavior step() {{ guard {{ n < 3 }} update {{ n = n + 1 }} }}
  {claims}
}}"
    ));
}

/// A field may be of a range sort, which its integers leave before the scope.
#[test]
fn fields_of_range_sorts_may_leave_them() {
    let answers = agreed(
        "data Card = { power: Digit }
sequence Hand = Card, max = 3
model Deck {
  scope Int = 0..5
  entity Digit = 0..3
  var hand: one Hand
  init { hand = Hand[] }
  derive drawn = append(hand, Card { power: len(hand) + 2 })
  behavior draw() { guard { all c: elements(drawn) | c.power <= 3 } update { hand = drawn } }
  invariant Few { len(hand) <= 2 }
  invariant Once { sum(c: elements(append(drawn, Card { power: 2 })) | c.power) <= 9 }
  reachable Four { some c: elements(drawn) | c.power = 4 }
}",
    );
    assert_eq!(outcome(&answers, "Few"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Once"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Four"), Outcome::Reachable { depth: 2 });
}

/// An integer of the scope may still be outside the range of its field.
#[test]
fn fields_of_range_sorts_do_not_hold_every_integer_of_the_scope() {
    let claims = invariants(&[
        "all c: elements(append(take(hand, 2), Card { power: 4, suit: A })) | c.power != 4 or c.suit = A",
        "all c: elements(append(take(hand, 2), Card { power: n, suit: B })) | c.power <= n + 2",
        "sum(c: elements(append(take(hand, 2), Card { power: n + 1, suit: B })) | c.power) >= n",
        "fold(c: append(take(hand, 2), Card { power: 4, suit: A }), s = B | fold(i: n..n + 2, t = s | c.suit)) = A",
        "fold(c: append(take(hand, 2), Card { power: n, suit: A }), s = B | fold(i: n..n + 2, t = s | c.suit)) = A",
        "all k: Int | fold(c: append(take(hand, 2), Card { power: k, suit: A }), s = B | fold(i: n..n + 2, t = s | c.suit)) = A",
        "all k: Digit | some c: elements(append(take(hand, 2), Card { power: k, suit: A })) | c.power = k",
        "some b: elements(append(Bids[], Bid(Card { power: 4, suit: A }))) | match b { Bid(c) => c.power = 4 Pass => false }",
    ]);
    agreed(&format!(
        "enum Suit = A | B
data Card = {{ power: Digit, suit: Suit }}
variant Offer = Bid(Card) | Pass
sequence Hand = Card, max = 3
sequence Bids = Offer, max = 2
model Deck {{
  scope Int = 0..4
  entity Digit = 0..2
  var hand: one Hand
  var n: one Int
  init {{ hand = Hand[], n = 0 }}
  behavior draw(s: Suit) {{
    guard {{ len(hand) < 3, n < 3 }}
    update {{ hand = append(hand, Card {{ power: n, suit: s }}), n = n + 1 }}
  }}
  behavior skip() {{ guard {{ n < 4 }} update {{ n = n + 1 }} }}
  {claims}
}}"
    ));
}
