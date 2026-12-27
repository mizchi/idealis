//! `all`, `some`, `sum` and `select` over values that are computed, those of a
//! sequence (#461) or of a set (#463, #464), whose integers may be outside the
//! scope, next to the reference evaluator's answers.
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

/// A set of computed records is visited like the elements of a sequence.
#[test]
fn sets_of_computed_records_are_visited() {
    let claims = invariants(&[
        "all o: cheaper | o.price >= 0 - 3 and o.stock = 1",
        "all o: cheaper + open | o.price < 4",
        "some o: {Offer { price: price + 4, stock: 0 }, Offer { price: 1, stock: 2 }} | o.price > 3",
        "sum(o: {Offer { price: price + 4, stock: 0 }, Offer { price: price + 4, stock: 0 }} | o.price) = price + 4",
        "sum(o: {Offer { price: price + 4, stock: 0 }, Offer { price: price + 4, stock: 1 }} | o.price) = 2 * price + 8",
        "all o: if { price > 2 } then cheaper else {Offer { price: 9, stock: 1 }} | o.price = 9 or o.price = price - 3",
        "all o: (cheaper + {Offer { price: 9, stock: 1 }}) - cheaper | o.price = 9",
        "all o: cheaper & open | o.price >= 0",
        "sum(o: cheaper | fold(i: o.price..o.price, m = 9 | i)) = price - 3",
        "all o: cheaper | all p: {o, Offer { price: o.price - 1, stock: 0 }} | p.price <= o.price",
        "sum(o: open + {Offer { price: price - 3, stock: 1 }} | o.stock) >= 1",
        "sum(o: {fold(i: 1..12, best = Offer { price: price, stock: 0 } | best with { price: best.price + i })} | o.price) = price + 78",
        "fold(i: 0..2, k = price | sum(o: {Offer { price: k, stock: 1 }} | o.price)) = price",
        "fold(i: 0..2, k = price | sum(o: {Offer { price: k, stock: 1 }} | o.price + 3)) = price + 9",
        "all o: elements(Offers[Offer { price: price + 4, stock: 0 }]) + cheaper | o.price != price",
    ]);
    let answers = agreed(&format!(
        "data Offer = {{ price: Int, stock: Int }}
sequence Offers = Offer, max = 1
model Shop {{
  scope Int = 0..4
  var price: one Nat
  var open: set Offer
  init {{ price = 2, open = {{}} }}
  derive cheaper = {{Offer {{ price: price - 3, stock: 1 }}}}
  behavior raise() {{ guard {{ price < 4 }} update {{ price = price + 1 }} }}
  behavior sell() {{ guard {{ all o: cheaper | o.price >= 0 }} update {{ open = open + cheaper }} }}
  invariant Paid {{ all o: open | o.price >= 0 }}
  reachable Free {{ some o: open | o.price = 0 }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Paid"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Free"), Outcome::Reachable { depth: 2 });
}

/// Integers that have an atom each, and those that are numbered.
#[test]
fn sets_of_computed_integers_are_visited() {
    for last in [4, 90] {
        let claims = invariants(&[
            "all k: {n - 1, n + 1} | k >= 0 - 1 and k != n",
            "sum(k: {n - 1, n + 1} | k) = 2 * n",
            "sum(k: {n + 5, 5 + n} | k) = n + 5",
            "some k: {n + 100} | k > 99",
            "all k: difference({n + 100, 1}, {n + 100}) | k = 1",
            "sum(k: union(seen, {n + 100}) | k) >= 100",
            "all k: if { n > 1 } then {n + 100} else {0 - n} | k > 99 or k <= 0",
            "all k: {n - 1} | some m: {k + 1, k - 1} | m = n",
            "all k: {n + 100} & seen | k = 0",
            "fold(i: 0..2, k = n | sum(m: {k, k + 1} | m)) = 8 * n + 7",
            "sum(k: {n + 100} | fold(i: 1..12, m = k | m - i)) = n + 22",
        ]);
        agreed(&format!(
            "model Dice {{
  scope Int = 0..{last}
  var n: one Nat
  var seen: set Digit
  entity Digit = 0..4
  init {{ n = 0, seen = {{}} }}
  behavior step() {{ guard {{ n < 4, all k: {{n * 30}} | k < 100 }} update {{ n = n + 1, seen = union(seen, {{n}}) }} }}
  {claims}
}}"
        ));
    }
}

/// A sequence longer than its sort allows has no code, though its elements do.
#[test]
fn sequences_that_are_too_long_are_visited() {
    let answers = agreed(&format!(
        "enum Side = L | R
data Plan = {{ steps: Path, cost: Int }}
sequence Path = Side, max = 2
model Walk {{
  scope Int = 0..5
  var path: one Path
  var last: one Path
  var plan: one Plan
  init {{ path = Path[], last = Path[R], plan = Plan {{ steps: Path[], cost: 0 }} }}
  behavior turn(s: Side) {{ guard {{ len(path) < 2 }} update {{ path = append(path, s) }} }}
  invariant Short {{ all p: {{append(path, L)}} | len(p) <= 2 }}
  {}
}}",
        invariants(&[
            "all p: {append(path, L)} | len(p) = len(path) + 1",
            "some p: {append(path, L)} | len(p) > 0",
            "some p: {append(path, L), path} | len(p) = len(path) + 1",
            "sum(p: {append(path, L), path} | len(p)) = 2 * len(path) + 1",
            "all p: if { len(path) > 1 } then {append(path, R)} else {path} | len(p) != 2",
            "all p: {take(append(path, L), 2)} | len(p) <= 2",
            "some p: {plan with { steps: append(path, L) }} | len(p.steps) = len(path) + 1",
            "sum(p: {fold(i: 1..12, q = path | if { len(q) < 5 } then append(q, L) else q)} | len(p)) = 5",
            "all s: Side | some p: {append(path, s)} | at(p, len(path)) = s",
            // A binder's sequence inside other expressions.
            "all p: {append(path, L)} | (if { len(path) > 1 } then p else path) = path",
            "all p: {append(path, L)} | fold(x: last, a = p | path) = path",
            "all p: {append(path, L)} | fold(x: last, a = p | a) = p",
            "all p: {append(path, L)} | fold(x: last, a = path | p) != path",
            "all p: {append(path, L)} | fold(i: 1..12, a = p | if { len(a) < 5 } then append(a, R) else a) != p",
            "all p: {append(path, L)} | p in {path, Path[L]}",
            "all p: {append(path, L)} | #({p} + {path}) = 2",
            "all p: {append(path, L)} | {p, path} != {path}",
            "all p: {append(path, L)} | plan with { steps: p } != plan",
            "all p: {append(path, L)} | (plan with { steps: p }).steps = p",
            "all p: {append(path, L)} | some s: elements(p) | s = L",
            "all p: {append(path, L)} | all s: elements(p) | s in elements(append(path, L))",
        ])
    ));
    assert_eq!(outcome(&answers, "Short"), Outcome::Violated { depth: 2 });
}

/// `select` gives the values themselves, which may have no code (#464).
#[test]
fn computed_records_are_selected() {
    let claims = invariants(&[
        "#select(o: cheaper | o.price >= 0 - 9) = 1",
        "#select(o: cheaper + open | o.price < 0) < 2",
        "some select(o: cheaper | o.price < 0)",
        "no select(o: cheaper | o.price < 0)",
        "select(o: cheaper | o.price < 0) = cheaper",
        "select(o: cheaper | o.price >= 0) != cheaper",
        "select(o: cheaper | o.price < 0) + {Offer { price: 9, stock: 0 }} != {}",
        "all o: select(p: cheaper + open | p.stock = 1) | o.price < 0",
        "some o: select(p: elements(listed) | p.price > 4) | o.stock = 1",
        "sum(o: select(p: elements(listed) | p.price > 2) | o.price) < 9",
        "all o: cheaper | o in select(p: cheaper | p.price < 1)",
        "Offer { price: price - 3, stock: 1 } in select(p: cheaper | p.price < 0)",
        "#(elements(listed) - select(p: elements(listed) | p.price > 3)) = 0",
        "all o: open | #select(p: {o, Offer { price: o.price - 1, stock: 0 }} | p.price < o.price) = 1",
        "#select(o: select(p: elements(listed) | p.stock = 1) | o.price = 5) = 0",
        "#(if { price > 2 } then select(p: cheaper | p.price = 0) else {}) < 1",
    ]);
    let answers = agreed(&format!(
        "data Offer = {{ price: Int, stock: Int }}
sequence Offers = Offer, max = 3
model Shop {{
  scope Int = 0..4
  var price: one Nat
  var offers: one Offers
  var open: set Offer
  init {{ price = 2, offers = Offers[], open = {{}} }}
  derive cheaper = {{Offer {{ price: price - 3, stock: 1 }}}}
  derive listed = append(offers, Offer {{ price: len(offers) + 3, stock: 1 }})
  behavior raise() {{ guard {{ price < 4 }} update {{ price = price + 1 }} }}
  behavior list() {{ guard {{ len(offers) < 2, all o: elements(listed) | o.price <= 4 }} update {{ offers = listed }} }}
  behavior sell() {{ update {{ open = select(o: elements(listed) | o.price <= 4) }} }}
  behavior cut() {{ update {{ open = select(o: open + cheaper | o.price >= 0) }} }}
  invariant Affordable {{ all o: open | o.price <= 4 }}
  reachable Two {{ #open = 2 }}
  reachable Free {{ some o: open | o.price = 0 }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Affordable"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Two"), Outcome::Reachable { depth: 2 });
    assert_eq!(outcome(&answers, "Free"), Outcome::Reachable { depth: 2 });
}

/// A selected value that leaves the scope is still found when it is stored.
#[test]
fn a_selected_record_outside_the_scope_is_not_stored() {
    let answers = agreed(
        "data Offer = { price: Int, stock: Int }
model Shop {
  scope Int = 0..4
  var price: one Nat
  var open: set Offer
  init { price = 4, open = {} }
  behavior lower() { guard { price > 1 } update { price = price - 1 } }
  behavior sell() { update { open = select(o: {Offer { price: price - 3, stock: 1 }} | o.price != 0) } }
  invariant Paid { all o: open | o.price >= 0 }
}",
    );
    assert_eq!(
        outcome(&answers, idealis_model::SCOPE),
        Outcome::Violated { depth: 3 }
    );
}

/// Integers that have an atom each, and those that are numbered.
#[test]
fn computed_integers_are_selected() {
    for last in [4, 90] {
        let claims = invariants(&[
            "#select(k: {n - 1, n + 1} | k >= 0) = 2",
            "#select(k: {n - 1, n + 1} | k > 99) = 0",
            "some select(k: {n + 100} | k > 101)",
            "all k: select(m: {n - 1, n + 100} | m > n) | k > 99",
            "sum(k: select(m: {n - 1, n + 100} | m > n) | k) = n + 100",
            "select(k: {n - 1, n + 1} | k < n) = {n - 1}",
            "n + 100 in select(k: {n + 100} | k > 101)",
            "union(select(k: {n + 100} | k > 101), {n}) = {n}",
            "all k: seen | #select(m: {k, k + 100} | m > 99) = 1",
        ]);
        let answers = agreed(&format!(
            "model Dice {{
  scope Int = 0..{last}
  var n: one Nat
  var seen: set Digit
  entity Digit = 0..4
  init {{ n = 0, seen = {{}} }}
  behavior step() {{ guard {{ n < 4 }} update {{ n = n + 1, seen = select(k: {{n - 1, n, n + 1, n + 100}} | k in 1..3) }} }}
  reachable Three {{ #seen = 3 }}
  {claims}
}}"
        ));
        assert_eq!(outcome(&answers, "Three"), Outcome::Reachable { depth: 3 });
    }
}

/// Sequences longer than their sort allows are selected as well.
#[test]
fn sequences_that_are_too_long_are_selected() {
    let claims = invariants(&[
        "#select(p: {append(path, L)} | len(p) > 0) = 1",
        "#select(p: {append(path, L), path} | len(p) > 2) = 0",
        "some select(p: {append(path, L)} | true)",
        "all p: select(q: {append(path, L)} | true) | len(p) <= 2",
        "select(p: {append(path, L), path} | len(p) < 3) = {path}",
        "sum(p: select(q: {append(path, L), path} | len(q) > 1) | len(p)) < 5",
    ]);
    let answers = agreed(&format!(
        "enum Side = L | R
sequence Path = Side, max = 2
model Walk {{
  scope Int = 0..5
  var path: one Path
  var seen: set Path
  init {{ path = Path[], seen = {{}} }}
  behavior turn(s: Side) {{
    guard {{ len(path) < 2 }}
    update {{ path = append(path, s), seen = select(p: {{append(path, s)}} | at(p, 0) = L) }}
  }}
  behavior keep(s: Side) {{ update {{ seen = select(p: {{append(path, s)}} + seen | len(p) < 3) }} }}
  invariant Left {{ all p: seen | at(p, 0) = L }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Left"), Outcome::Violated { depth: 1 });
}

/// The rows that `map` gives may have a key that is too long to be stored
/// (#467). Without a guard the state holds one too, which ends the search.
#[test]
fn a_map_over_sequences_that_are_too_long_is_read() {
    for (guard, found) in [
        ("", Outcome::Unknown),
        ("guard { len(path) < 2 }", Outcome::Holds),
    ] {
        let answers = agreed(&format!(
            "enum Side = L | R
sequence Path = Side, max = 2
model Walk {{
  scope Int = 0..5
  var path: one Path
  init {{ path = Path[] }}
  behavior turn(s: Side) {{ {guard} update {{ path = append(path, s) }} }}
  invariant One {{ some map(p: {{append(path, L)}} | p) }}
  invariant Longer {{ all p: keys(map(p: {{append(path, L)}} | R)) | len(p) = len(path) + 1 }}
}}"
        ));
        assert_eq!(outcome(&answers, "One"), found);
        assert_eq!(outcome(&answers, "Longer"), found);
    }
}

/// A selection is stored in a slot that holds one value by its number, and
/// breaks the declaration where it has more.
#[test]
fn a_selection_is_stored_as_a_numbered_value() {
    let two = "{Hit { a: n, b: n + 1, c: 0 }, Hit { a: n, b: n + 1, c: n }}";
    for last in [3, 40] {
        for (kind, start, chosen, declarations, scope) in [
            // One value, or none of them.
            (
                "lone",
                "none",
                "select(h: {Hit { a: n, b: n + 9, c: 0 }, Hit { a: n, b: 1, c: 1 }} | h.b < 9 and n > 0)",
                Outcome::Holds,
                Outcome::Holds,
            ),
            // The values are equal at first, and then they are two.
            (
                "lone",
                "none",
                &format!("select(h: {two} | h.b < 3)"),
                Outcome::Violated { depth: 2 },
                Outcome::Holds,
            ),
            (
                "one",
                "Hit { a: 0, b: 0, c: 0 }",
                &format!("select(h: {two} | h.c = n)"),
                Outcome::Holds,
                Outcome::Holds,
            ),
            // An empty selection leaves nothing to store.
            (
                "one",
                "Hit { a: 0, b: 0, c: 0 }",
                &format!("select(h: {two} | h.a = 0)"),
                Outcome::Violated { depth: 2 },
                Outcome::Holds,
            ),
            // The chosen value leaves the scope.
            (
                "lone",
                "none",
                "if { n > 0 } then select(h: {Hit { a: n, b: n + 40, c: 0 }} | h.b > 3) else none",
                Outcome::Unknown,
                Outcome::Violated { depth: 2 },
            ),
        ] {
            let answers = agreed(&format!(
                "data Hit = {{ a: Int, b: Int, c: Int }}
model Fight {{
  scope Int = 0..{last}
  var n: one Nat
  var got: {kind} Hit
  init {{ n = 0, got = {start} }}
  behavior step() {{ guard {{ n < 3 }} update {{ n = n + 1, got = {chosen} }} }}
  reachable Has {{ got.a = 1 }}
}}"
            ));
            assert_eq!(outcome(&answers, idealis_model::DECLARATIONS), declarations);
            assert_eq!(outcome(&answers, idealis_model::SCOPE), scope);
        }
    }
}

/// A selection is the value of a key, whose rows are atoms in a small scope
/// and numbered in a wide one.
#[test]
fn a_selection_is_stored_as_the_row_of_a_key() {
    for last in [3, 40] {
        agreed(&format!(
            "enum Side = L | R
enum Seat = East | West
data Small = {{ a: Int }}
sequence Path = Side, max = 2
model Rows {{
  scope Int = 0..{last}
  var n: one Nat
  var path: one Path
  var small: Seat -> lone Small
  var walked: Seat -> lone Path
  var count: Seat -> lone Int
  init {{ n = 0, path = Path[], small = {{}}, walked = {{}}, count = {{}} }}
  behavior step(s: Side, q: Seat) {{
    guard {{ n < 3 }}
    update {{
      n = n + 1
      path = take(append(path, s), 2)
      small[q] = select(p: {{Small {{ a: n + 1 }}}} | p.a > 1)
      walked[q] = select(p: {{append(path, s)}} | len(p) < 3)
      count[q] = select(k: {{n - 1}} | k >= 0)
    }}
  }}
  reachable Two {{ East.small.a = 2 }}
  invariant Grown {{ all q: Seat | #q.small = #q.count }}
}}"
        ));
    }
}
