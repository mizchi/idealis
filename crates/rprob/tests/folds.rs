//! Folds of so many steps that they are computed one after another rather
//! than written out (#460), next to the reference evaluator's answers.
mod support;

use idealis_model::reference::Outcome;
use support::*;

fn bounce(steps: usize, body: &str) -> String {
    format!(
        "model Bounce {{
  scope Int = 0..9
  var level: one Nat
  init {{ level = 0 }}
  derive settled(n: Nat) = fold(i: 1..{steps}, x = n | {body})
  behavior step() {{ guard {{ level < 9 }} update {{ level = level + 1 }} }}
  behavior settle() {{ guard {{ settled(level) in 0..9 }} update {{ level = settled(level) }} }}
  invariant Near {{ settled(level) <= 7 }}
  invariant Far {{ settled(level) != 6 }}
  reachable Top {{ level = 9 }}
}}"
    )
}

/// A step that reads the accumulator three times, which doubles the size of
/// the fold at each step where it is written out.
#[test]
fn a_fold_takes_as_many_steps_as_its_limit() {
    for steps in [1, 9, 10, 32] {
        let body = "if { x > 5 } then x - 1 else x + 2";
        let answers = agreed(&bounce(steps, body));
        assert!(steps < 9 || outcome(&answers, "Near") == Outcome::Holds);
    }
}

#[test]
fn a_step_may_leave_the_scope_and_come_back() {
    for body in [
        "if { x > 40 } then x - 37 else x * 2 + 1",
        "if { x < -20 } then x + 25 else x - i",
        "if { x % 2 = 0 } then x / 2 else x * 3 + 1",
        "if { x > 5 } then x + 1 else x + x",
    ] {
        agreed(&bounce(12, body));
    }
}

/// The steps read the state, a parameter and what binds them around, and the
/// ends of the range are computed.
#[test]
fn a_fold_reads_what_is_around_it() {
    let claims = invariants(&[
        "all u: Unit | walked(u, 1) >= u.hp",
        "some u: Unit | walked(u, u.hp) = 3",
        "all n: 0..2 | fold(i: n..A.hp + 1, x = n | if { x > i } then x - i else x + x + i) != 4",
    ]);
    agreed(&format!(
        "model Walk {{
  enum Unit = A | B
  scope Int = 0..4
  var hp: Unit -> one Nat
  init {{ all u: Unit | u.hp = 1 }}
  derive walked(u: Unit, n: Int) =
    fold(i: n..n + 10, x = u.hp | if {{ x > A.hp }} then x - 1 else x + (x + i) % 3)
  behavior hit(u: Unit, by: Nat) {{
    guard {{ by in 1..2, walked(u, by) in 0..4 }}
    update {{ hp[u] = walked(u, by) }}
  }}
  transition Within {{ all u: Unit | after(walked(u, 2)) <= before(walked(u, 1)) + 1 }}
  {claims}
}}"
    ));
}

/// Rows are still written out, and a fold of them that grows too large is
/// refused aloud.
#[test]
fn a_fold_of_rows_is_written_out() {
    let source = |steps: usize| {
        format!(
            "model Rows {{
  enum Side = A | B
  scope Int = 0..4
  var hp: Side -> one Nat
  init {{ hp = Side -> 1 }}
  derive hit(n: Int) = fold(i: 1..{steps}, h: Side -> one Int = hp |
    h ++ A -> (if {{ A.h > n }} then A.h - 1 else A.h + B.h))
  behavior step(n: Nat) {{ guard {{ A.(hit(n)) in 0..4 }} update {{ hp[A] = A.(hit(n)) }} }}
  invariant Low {{ A.hp < 4 }}
}}"
        )
    };
    agreed(&source(3));
    let refusal = rprob::analyze_safety(&parse(&source(20)), STATES)
        .err()
        .expect("too large to write out")
        .to_string();
    assert!(
        refusal.contains("written out step by step exceeds")
            && refusal.contains("a larger --limit unroll"),
        "{refusal}"
    );
}

/// A fold inside another one reads its accumulator, and visits it.
#[test]
fn a_fold_visits_what_another_one_carries() {
    let answers = agreed(
        "sequence Row = Nat, max = 3
model Piles {
  scope Int = 0..4
  var row: one Row
  init { row = Row[1, 1, 1] }
  derive low(r: Row) = fold(x: r, m = 4 | if { x < m } then x else m)
  derive settled(r: Row) = fold(n: 1..3, a = r | fold(x: a, out = Row[] |
    append(out, if { x > low(a) } then x - 1 else x)))
  behavior add(k: Nat) { guard { k <= 4 } update { row = settled(append(tail(row), k)) } }
  invariant Level { all i: 0..2 | some at(row, i) and at(row, i) <= 4 }
  invariant Even { all x: elements(row) | x = low(row) }
  reachable Uneven { some x: elements(row) | x > low(row) }
}",
    );
    assert_eq!(outcome(&answers, "Level"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Uneven"), Outcome::Reachable { depth: 2 });
}

/// What a step gives may have no code: an integer outside the scope in a
/// record, a sequence or a variant, or a sequence that is too long.
#[test]
fn a_step_may_give_a_value_that_cannot_be_stored() {
    let claims = invariants(&[
        "fold(i: 1..12, r = Row[n, 1] | append(tail(r), fold(x: r, k = i | k + x))) != Row[2, 3]",
        "len(fold(i: 1..12, r = Row[] | if { len(r) < 9 } then append(r, len(r)) else Row[i])) <= 2",
        "9 in elements(fold(i: 1..12, r = Row[] | take(append(r, i - n), i)))",
        "fold(i: 1..12, r = Row[n] | append(tail(r), fold(x: r, k = 1 | x + x))) = Row[3]",
        "fold(i: 1..12, p = pot | p with { gold: p.gold + p.gold, last: b.last }).gold > 4000",
        "fold(i: 1..12, p = pot | p with { gold: p.gold + i }) = pot",
        "fold(i: 1..12, d = last | match d { Win(k) => Win(k + n) Draw => Win(0) }) = Win(3)",
        "fold(p: fold(i: 1..12, r = Pots[] | append(r, pot with { gold: i })), k = 0 | k + p.gold) = 78",
        "some x: elements(row) | fold(i: 1..12, m = x | if { m > n } then m - 1 else m + i) = 3",
        // The integer in place of `i` decides whether the inner one leaves.
        "fold(i: 0..12, r = Row[1, 2, 0] | removeAll(r, fold(j: 1..i, k = i | if { k > 9 } then k else k - 1))) = Row[1, 2]",
    ])
    .replace("b.last", "A");
    agreed(&format!(
        "sequence Row = Int, max = 3
sequence Pots = Pot, max = 1
data Pot = {{ gold: Int, last: Side }}
enum Side = A | B
variant Deal = Win(Int) | Draw
model Store {{
  scope Int = 0..4
  var n: one Nat
  var row: one Row
  var pot: one Pot
  var last: one Deal
  init {{ n = 0, row = Row[], pot = Pot {{ gold: 1, last: B }}, last = Draw() }}
  behavior step() {{
    guard {{ n < 4 }}
    update {{
      n = n + 1
      row = fold(i: 1..10, r = row | if {{ len(r) < 5 }} then append(r, i % 3) else tail(tail(tail(r))))
      pot = fold(i: 1..11, p = pot | p with {{ gold: if {{ p.gold > 3 }} then p.gold - n else p.gold * 3 }})
      last = fold(i: 1..11, d = last | match d {{ Win(k) => if {{ k > 9 }} then Draw() else Win(k + i) Draw => Win(n) }})
    }}
  }}
  {claims}
}}"
    ));
}

/// A record whose fields all have atoms holds integers where one is of a range
/// sort, which a computed record may leave (#461).
#[test]
fn a_step_reads_a_field_that_leaves_its_range() {
    let answers = agreed(
        "data Card = { power: Digit }
sequence Hand = Card, max = 3
model Deck {
  scope Int = 0..5
  entity Digit = 0..3
  var hand: one Hand
  init { hand = Hand[] }
  derive drawn = append(hand, Card { power: len(hand) * 4 + 2 })
  derive most(k: Int) = fold(c: drawn, m = k | if { c.power > m } then c.power else if { c.power = m } then m else if { c.power + m > 9 } then m else m)
  behavior draw() { guard { len(hand) < 1 } update { hand = drawn } }
  invariant Far { fold(i: 1..20, n = 0 | if { n > 3 } then n - most(n) else if { n = 1 } then n + most(n) else n + 1) <= 9 }
  invariant Near { fold(i: 1..20, n = 0 | if { most(n) > 3 } then 0 else if { n > 2 } then n - 2 else n + 1) <= 2 }
}",
    );
    assert_eq!(outcome(&answers, "Near"), Outcome::Holds);
}

/// A step that leaves the scope or the range of a sort is refused where it
/// is stored, as elsewhere.
#[test]
fn a_fold_that_ends_outside_its_sort_breaks_the_step() {
    for (sort, last) in [("Int", 9), ("Nat", 9), ("Digit", 4)] {
        for most in [last - 1, last, last + 1, last + 9] {
            agreed(&format!(
                "model Ends {{
  entity Digit = 0..4
  scope Int = -2..9
  var x: one {sort}
  init {{ x = 0 }}
  behavior step() {{
    update {{ x = fold(i: 1..20, a = x | if {{ a > {most} }} then a - 3 else if {{ a > 2 }} then a + 1 else a + a + 1) }}
  }}
  invariant Low {{ x < {last} }}
}}"
            ));
        }
    }
}

/// Counts are integers without a scope for them, and values of an enum have
/// no integer at all.
#[test]
fn a_fold_needs_no_scope_for_integers() {
    let claims = invariants(&[
        "fold(s: line, n = #lit | if { n > #lit + #lit } then n - #lit else n + n) >= #lit",
        "fold(s: line, n = #elements(line) | if { s in lit } then n - #lit else n + n) != #lit",
        "turned(A, line) = A",
        "turned(B, line) in lit",
    ]);
    agreed(&format!(
        "enum Side = A | B | C
sequence Line = Side, max = 4
model Turns {{
  var line: one Line
  var lit: set Side
  init {{ line = Line[], no lit }}
  derive next(s: Side) = match s {{ A => B B => C C => A }}
  derive turned(from: Side, by: Line) =
    fold(x: by, s = from | if {{ s = x or s in lit }} then next(s) else if {{ x in lit }} then x else next(next(s)))
  behavior push(s: Side) {{
    guard {{ s not in lit }}
    update {{ line = append(line, turned(s, line)), lit = lit + s }}
  }}
  {claims}
}}"
    ));
}

/// The elements of a list inside what a fold gives are read as members, as
/// keys and as what a binder visits.
#[test]
fn a_list_inside_what_a_fold_gives_is_read() {
    let claims = invariants(&[
        "all j: elements(done(queue).queue) | j in elements(queue)",
        "#elements(done(queue).queue) <= 2",
        "some done(queue).queue implies A in elements(done(queue).queue)",
        "no elements(done(queue).queue) & keys(owner)",
        "at(done(queue).queue, 0) in elements(queue)",
        "len(done(queue).queue) = done(queue).left",
        "sum(j: elements(done(queue).queue) | 1) <= done(queue).left",
        "all s: Side | #s.held(done(queue)) <= 1",
    ])
    .replace("some done(queue).queue implies", "len(queue) > 1 implies")
    .replace("#s.held(done(queue))", "#(held(done(queue))).s");
    agreed(&format!(
        "enum Job = A | B | C
enum Side = Left | Right
sequence Queue = Job, max = 3
data Desk = {{ queue: Queue, left: Int }}
model Work {{
  scope Int = 0..4
  var queue: one Queue
  var owner: Job -> lone Side
  init {{ queue = Queue[], no owner }}
  derive done(q: Queue) = fold(i: 1..8, d = Desk {{ queue: append(q, A), left: len(q) + 1 }} |
    if {{ d.left > 2 or i > 7 and d.left > 1 }} then Desk {{ queue: tail(d.queue), left: d.left - 1 }}
    else if {{ B in elements(d.queue) }} then d with {{ queue: append(removeAll(d.queue, B), C) }}
    else d)
  derive held(d: Desk) = map(j: keys(owner) & elements(d.queue) | j.owner)
  behavior add(j: Job, s: Side) {{
    guard {{ len(queue) < 3 }}
    update {{ queue = append(queue, j), owner[j] = s }}
  }}
  behavior work() {{ update {{ queue = done(queue).queue, owner = held(done(queue)) }} }}
  {claims}
}}"
    ));
}

/// Questions about whole runs read folds as those about states do: more
/// steps that change nothing leave the answers as they are.
#[test]
fn questions_about_runs_read_folds() {
    let source = |steps: usize| {
        format!(
            "model Runs {{
  scope Int = 0..9
  entity Goal = 7..9
  var n: one Nat
  var on: one Bool
  init {{ n = 0, on = true }}
  derive next(k: Int) = fold(i: 1..{steps}, x = k |
    if {{ i > 3 }} then x else if {{ x > 5 }} then x - 5 else x + 3)
  behavior step() {{ guard {{ on }} update {{ n = next(n) }} }}
  behavior stop() {{ guard {{ next(n) > 6 }} update {{ on = false }} }}
  eventually Passes with {{ strong step }} {{ next(n) = 7 }}
  eventually Stops with {{ strong stop weak step }} {{ not on }}
  leads_to Falls with {{ weak step }} {{ next(n) > n }} {{ next(n) < n }}
  always reachable Back {{ next(n) = 4 }}
  always reachable High(k: Goal) {{ next(n) = k }}
}}"
        )
    };
    let run = |steps: usize| {
        let model = parse(&source(steps));
        let runs = ["Passes", "Stops", "Falls"].map(|name| {
            match rprob::temporal_witness(&model, name, STATES).unwrap() {
                rprob::TemporalOutcome::Holds => None,
                rprob::TemporalOutcome::Violated(found) => {
                    Some((steps_of(found.witness), found.stutters, found.loop_start))
                }
                _ => panic!("{name} has an answer"),
            }
        });
        let back = ["Back", "High"].map(|name| {
            rprob::always_reachable(&model, name, STATES)
                .unwrap()
                .verdicts[0]
                .outcome
        });
        (runs, back)
    };
    let written_out = run(3);
    assert!(written_out.0.iter().any(Option::is_some));
    for steps in [12, 32] {
        assert_eq!(run(steps), written_out, "{steps}");
    }
}

fn steps_of(witness: idealis_model::reference::Witness) -> impl PartialEq + std::fmt::Debug {
    steps(Some(witness))
}
