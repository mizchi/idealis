//! Sequences that may be longer than their sort allows, inside an `if`, a set
//! or another value that no state stores (#504), next to the reference
//! evaluator's answers.
mod support;
use idealis_model::reference::Outcome;
use support::{agreed, invariants, outcome};

/// A hand that takes a card while there is room.
#[test]
fn a_guard_asks_whether_a_card_was_drawn() {
    for max in [3, 4, 6, 20] {
        let found = agreed(&format!(
            "enum Card = A | B | C
sequence Pile = Card, max = {max}
model Deal {{
  scope Int = 0..4
  var pile: one Pile
  init {{ pile = Pile[A] }}
  derive drawn(c: Card) = if {{ len(pile) < 3 }} then append(pile, c) else pile
  behavior draw(c: Card) {{ guard {{ drawn(c) != pile }} update {{ pile = drawn(c) }} }}
  invariant Small {{ len(pile) < 4 }}
  reachable Full {{ pile = Pile[A, B, C] }}
}}"
        ));
        assert_eq!(outcome(&found, "Small"), Outcome::Holds);
        assert_eq!(outcome(&found, "Full"), Outcome::Reachable { depth: 2 });
    }
}

/// Lists of cards, integers and records, which `more` and `maybe` make one
/// longer than each of them is, and so longer than `max` in the last state.
fn hold(max: usize, claims: &[&str]) -> String {
    let claims = invariants(claims);
    format!(
        "enum Card = A | B | C
sequence Pile = Card, max = {max}
sequence Nums = Int, max = {max}
data Pt = {{ at: Int, who: Card }}
sequence Pts = Pt, max = {max}
sequence Piles = Pile, max = 2
data Box = {{ pile: Pile, size: Int }}
variant Cut = Loose(Pile) | Whole
model Hold {{
  scope Int = 0..5
  var n: one Int
  var pile: one Pile
  var nums: one Nums
  var pts: one Pts
  var seen: Card -> lone Pile
  var used: set Int
  init {{ n = 0, pile = Pile[A], nums = Nums[1], pts = Pts[], seen = A -> Pile[A], used = {{}} }}
  derive more(c: Card) = append(pile, c)
  derive maybe(c: Card) = if {{ n > 0 }} then append(pile, c) else pile
  derive cut(c: Card) = if {{ n > 0 }} then Loose(maybe(c)) else Whole()
  derive box(c: Card) = Box {{ pile: maybe(c), size: n }}
  derive point = Pt {{ at: n, who: A }}
  behavior put(c: Card) {{
    guard {{ n < 2 }}
    update {{
      n = n + 1, pile = append(pile, c), nums = append(nums, n)
      pts = append(pts, Pt {{ at: n, who: c }}), seen = seen ++ (c -> pile)
    }}
  }}
  {claims}
}}"
    )
}

fn agreed_for_each_length(claims: &[&str]) {
    for max in [3, 4, 9] {
        let outcomes = agreed(&hold(max, claims));
        assert_eq!(outcome(&outcomes, "Declarations"), Outcome::Holds);
    }
}

#[test]
fn a_list_that_may_be_longer_is_compared() {
    agreed_for_each_length(&[
        "maybe(A) = pile",
        "maybe(A) != pile",
        "pile = maybe(A)",
        "maybe(A) = Pile[A]",
        "maybe(A) = more(A)",
        "more(A) = maybe(A)",
        "maybe(A) = maybe(B)",
        "n > 0 implies maybe(A) = more(A)",
        "(if { n = 0 } then maybe(A) else more(B)) = pile",
        "tail(maybe(A)) = take(maybe(B), 1)",
        "(if { n > 0 } then append(nums, 1) else nums) = nums",
        "(if { n > 0 } then append(nums, n + 4) else nums) = nums",
        "(if { n > 0 } then append(pts, point) else pts) = pts",
        "(if { maybe(A) = pile } then maybe(B) else pile) = pile",
        "fold(i: 1..2, m = 0 | if { maybe(A) = pile } then m + 1 else m) = 2",
        "all c: Card | maybe(c) = more(c)",
    ]);
}

#[test]
fn a_set_holds_lists_that_may_be_longer() {
    agreed_for_each_length(&[
        "maybe(A) in {pile}",
        "maybe(A) not in {pile, Pile[A, B]}",
        "more(A) in {pile, Pile[A]}",
        "maybe(A) in {pile} + {more(B)}",
        "maybe(A) in {pile, more(A)}",
        "{maybe(A), more(A)} = {pile}",
        "{maybe(A), more(A)} = {more(A)}",
        "{maybe(A)} & {pile} = {pile}",
        "#({maybe(A), more(A)}) = 1",
        "lone {maybe(A), more(A)}",
        "some ({maybe(A)} - {pile})",
        "#(select(v: {maybe(A), pile} | v = pile)) = 1",
        "#(select(c: Card | maybe(c) = pile)) = 0",
    ]);
}

#[test]
fn a_row_is_compared_with_a_list_that_may_be_longer() {
    agreed_for_each_length(&[
        "maybe(A) = A.seen",
        "maybe(A) in A.seen",
        "maybe(A) in Card.seen",
        "more(A) in Card.seen",
        "some c: Card | maybe(c) in c.seen",
        "all c: Card | maybe(c) not in Card.seen",
        "seen.{maybe(A)} = {A}",
        "some seen.{maybe(A), pile}",
        "(A -> maybe(A)) in seen",
        "(map(c: Card | maybe(c))) = seen",
        "A.(map(c: Card | maybe(c))) = pile",
    ]);
}

#[test]
fn a_value_holds_a_list_that_may_be_longer() {
    agreed_for_each_length(&[
        "box(A) = Box { pile: pile, size: n }",
        "box(A) = box(B)",
        "box(A).pile = pile",
        "box(A).size = n",
        "box(A).size + 1 < 3",
        "Box { pile: more(A), size: 1 }.size = n",
        "Box { pile: more(A), size: n } != Box { pile: pile, size: n }",
        "box(A) in {box(B), Box { pile: pile, size: n }}",
        "cut(A) = Whole()",
        "cut(A) = Loose(more(A))",
        "is(cut(A), Loose) implies payload(cut(A), Loose) = maybe(B)",
        "Piles[more(A)] = Piles[pile]",
        "append(Piles[pile], more(A)) = Piles[pile, pile]",
        "at(Piles[more(A), pile], 1) = pile",
        "at(Piles[more(A), pile], 0) = pile",
        "pile in elements(Piles[more(A), pile])",
        "maybe(A) in elements(Piles[pile])",
    ]);
}

/// The condition of an `if` is read the same way as its branches.
#[test]
fn a_condition_reads_the_integers_of_a_list() {
    agreed_for_each_length(&[
        "(if { at(append(Nums[2], n), 1) = n - 1 } then pile else append(pile, A)) = pile",
        "(if { at(append(nums, 2), 1) = 2 - n } then append(pile, A) else pile) = pile",
        "(if { at(append(nums, 2), 1) in {2 - 1, n} } then append(pile, A) else pile) = pile",
        "(if { 2 in elements(append(nums, n)) } then append(pile, A) else pile) = pile",
        "(if { elements(append(nums, n)) = {1, 0} } then append(pile, A) else pile) = pile",
        "(if { elements(append(pile, A)) = {A, B} } then append(pile, A) else pile) = pile",
        "(if { at(append(pts, point), 0) = point } then append(pile, A) else pile) = pile",
        "(if { some at(append(nums, 2), n + 1) } then append(pile, A) else pile) = pile",
        "sum(m: elements(append(nums, n)) | if { maybe(A) = pile } then m else 0) = 1",
        "max(elements(append(nums, n))) = len(if { n = 1 } then append(pile, A) else pile)",
    ]);
}

/// What an assignment reads on the way, besides the value that it stores.
#[test]
fn a_step_reads_lists_that_may_be_longer() {
    for max in [3, 4, 9] {
        for (value, guard) in [
            ("#({maybe(c), pile})", "true"),
            ("if { maybe(c) = pile } then n + 1 else n + 2", "true"),
            ("box(c).size + 1", "box(c) != Box { pile: pile, size: n }"),
            (
                "if { is(cut(c), Loose) } then len(payload(cut(c), Loose)) else 2",
                "n < 2",
            ),
            ("n + 1", "one {maybe(c), pile}"),
            (
                "sum(d: Card | if { maybe(d) = more(c) } then 1 else 0)",
                "true",
            ),
        ] {
            let source = hold(max, &["n < 3"])
                .replace("guard { n < 2 }", &format!("guard {{ n < 2, {guard} }}"))
                .replace("n = n + 1,", &format!("n = {value}\n      "));
            agreed(&source);
        }
    }
}

/// A step that stores a list that is too long still leaves the scope.
#[test]
fn a_list_that_is_too_long_is_not_stored() {
    for max in [3, 4, 9] {
        let source = hold(max, &["len(pile) > 0"])
            .replace("guard { n < 2 }", "guard { n < 4, maybe(c) != Pile[] }")
            .replace("pts = append(pts, Pt { at: n, who: c }), ", "")
            .replace(", nums = append(nums, n)", "");
        let found = outcome(&agreed(&source), idealis_model::SCOPE);
        match max {
            9 => assert_eq!(found, Outcome::Holds),
            max => assert_eq!(found, Outcome::Violated { depth: max }),
        }
    }
}
