//! Records and sequences that are stored nowhere (#462). They need no number
//! each, so they may have more values than a number tells apart.
mod support;
use idealis_model::reference::{self, Outcome};
use support::{STATES, agreed, invariants, outcome, parse};

/// A deal that splits a pile in one pass, so that both parts are carried.
fn deal(max: usize) -> String {
    format!(
        "enum Card = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
sequence Pile = Card, max = {max}
data Table = {{ low: Pile, high: Pile }}
model Deal {{
  var pile: one Pile
  var high: one Pile
  init {{ pile = Pile[C1, C7, C2, C8, C3, C6], high = Pile[] }}
  derive split(p: Pile) = fold(c: p, t = Table {{ low: Pile[], high: Pile[] }} |
    if {{ c in {{C5, C6, C7, C8}} }} then t with {{ high: append(t.high, c) }}
    else t with {{ low: append(t.low, c) }})
  behavior deal() {{
    guard {{ no elements(high) }}
    update {{ pile = split(pile).low, high = split(pile).high }}
  }}
  invariant Apart {{ no elements(pile) & elements(high) or no elements(high) }}
  reachable Dealt {{ high = Pile[C7, C8, C6] }}
}}"
    )
}

#[test]
fn a_record_that_is_stored_nowhere_may_have_any_number_of_values() {
    for max in [10, 12, 16, 20] {
        let outcomes = agreed(&deal(max));
        let dealt = outcome(&outcomes, "Dealt");
        assert!(matches!(dealt, Outcome::Reachable { .. }), "{max}");
    }
}

/// Values of every kind that hold a sequence of up to `max` cards, which no
/// state stores: the answers do not depend on how long it may be.
fn hold(scope: &str, max: usize, claims: &[&str]) -> String {
    let claims = invariants(claims);
    format!(
        "enum Card = A | B | C | D | E
sequence Pile = Card, max = 2
sequence Long = Card, max = {max}
data Table = {{ pile: Long, size: Int, top: Card, near: Near }}
data Nest = {{ table: Table, loud: Int }}
sequence Tables = Table, max = 3
sequence Longs = Long, max = 3
model Hold {{
  entity Near = 0..2
  entity Step = 0..2
  scope Int = {scope}
  var n: one Step
  var top: one Card
  var pile: one Pile
  init {{ n = 0, top = A, pile = Pile[B] }}
  derive long(c: Card) = fold(i: Step, l = Long[c] |
    if {{ i > n }} then l else append(l, top))
  derive table(c: Card) = Table {{ pile: long(c), size: n, top: c, near: 1 }}
  derive both = append(Tables[table(top)], table(B))
  behavior put(c: Card) {{
    guard {{ n < 2, c in {{B, C}} }}
    update {{
      let t = table(c) with {{ pile: append(append(long(c), C), D) }}
      n = n + 1
      top = at(t.pile, 1)
      pile = if {{ len(t.pile) > 4 }} then Pile[t.top] else append(tail(take(pile, 2)), c)
    }}
  }}
  {claims}
}}"
    )
}

/// The answers for a long sequence next to those of the reference evaluator
/// for a short one, as it does not visit the values of a type with so many.
fn agreed_for_any_length(claims: &[&str]) {
    for scope in ["0..5", "0..30", "0..90"] {
        let expected = reference::analyze_actions(&parse(&hold(scope, 2, claims)), STATES);
        assert_eq!(expected.scope, Outcome::Holds);
        assert_eq!(expected.declarations, Outcome::Holds);
        let long = parse(&hold(scope, 30, claims));
        let found = rprob::analyze_safety(&long, STATES)
            .unwrap_or_else(|error| panic!("{error}"))
            .report;
        assert_eq!(found.scope, expected.scope);
        assert_eq!(found.declarations, expected.declarations);
        for (found, expected) in found.verdicts.iter().zip(&expected.verdicts) {
            assert_ne!(expected.outcome, Outcome::Unknown, "{}", expected.check);
            assert_eq!(found.outcome, expected.outcome, "{}", expected.check);
        }
    }
}

#[test]
fn values_without_numbers_are_read_and_compared() {
    agreed_for_any_length(&[
        "long(A) = long(A)",
        "long(top) != Long[top, top]",
        "table(top) = Table { pile: long(top), size: n, top: top, near: 1 }",
        "table(top) != table(B)",
        "table(B).top = B and table(B).size = n and table(B).near = 1",
        "len(table(B).pile) = n + 2",
        "at(long(B), 0) = B",
        "top in elements(long(B))",
        "elements(removeAll(long(B), B)) = {top}",
        "(if { n = 0 } then table(A) else table(B)).top = A",
        "Nest { table: table(C), loud: 3 }.table = table(C)",
        "(Nest { table: table(C), loud: 3 } with { loud: 1 }) = Nest { table: table(C), loud: 1 }",
        "len(tail(take(removeAt(long(C), 0), 1))) = 0",
    ]);
}

#[test]
fn sets_and_rows_hold_values_without_numbers() {
    agreed_for_any_length(&[
        "#elements(both) = 2",
        "table(top) in elements(both)",
        "elements(both) = {table(B), table(top)}",
        "no elements(both) & {table(C)}",
        "some t: elements(both) | t.top = A",
        "all t: elements(both) | t.pile != Long[]",
        "elements(both).size = {n}",
        "#select(t: elements(both) | len(t.pile) = n + 2) = 1",
        "elements(both).top = {B, top}",
        "long(B) in elements(both).pile",
        "#(Card.(map(c: Card | table(c)))) = 5",
        "C.(map(c: Card | table(c))) = table(C)",
        "(map(c: Card | long(c))).{long(B)} = {B}",
        "keys(Card -> long(B)) = Card",
        "elements(append(Longs[long(A)], long(B))) = {long(A), long(B)}",
    ]);
}

/// A field of a range sort may hold an integer outside it while no state
/// stores the value.
#[test]
fn a_field_outside_its_range_matters_where_it_is_stored() {
    agreed_for_any_length(&[
        "Table { pile: Long[], size: 1, top: A, near: n + 2 }.near = n + 2",
        "(table(A) with { near: n + 4 }) != table(A)",
        "(table(A) with { size: n + 100 }).size > 99",
    ]);
}

/// The valid values of a refined type are listed where it is stored, so one
/// that is stored nowhere may have too many of them.
#[test]
fn a_refined_part_is_no_limit_for_a_value_that_is_stored_nowhere() {
    for max in [2, 3, 4, 30] {
        let outcomes = agreed(&format!(
            "data Slot = {{ low: Int, high: Int }} where {{ low < high }}
sequence Slots = Slot, max = {max}
model Plan {{
  scope Int = 0..19
  var slot: one Slot
  var n: one Int
  init {{ slot = Slot {{ low: 0, high: 1 }}, n = 0 }}
  derive filled = fold(i: 0..1, s = Slots[slot] | append(s, Slot {{ low: i, high: n }}))
  behavior next() {{
    guard {{ n < 2 }}
    update {{ n = n + 1, slot = at(filled, n + 1) }}
  }}
  invariant First {{ len(filled) = 3 }}
  invariant Kept {{ slot in elements(filled) }}
}}"
        ));
        let declared = outcome(&outcomes, idealis_model::DECLARATIONS);
        assert!(matches!(declared, Outcome::Violated { .. }), "{max}");
    }
}

/// The refusal names the type, and what stores it.
#[test]
fn a_type_with_too_many_values_is_refused_where_it_is_stored() {
    let model = |types: &str, var: &str, params: &str| {
        format!(
            "enum Card = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
sequence Pile = Card, max = 12
sequence Long = Card, max = 30
data Table = {{ low: Pile, high: Pile }}
data Nest = {{ table: Table, top: Card }}
{types}
model Deal {{
  var n: one Card
  {var}
  init {{ n = C1 }}
  behavior turn({params}) {{ guard {{ n = C1 }} update {{ n = C2 }} }}
}}"
        )
    };
    let limit = "exceeds the finite value limit: rprob stores the values of a type only where \
                 they are fewer than 2^64";
    let cases = [
        ("", "var t: lone Table", "", "t: data Table"),
        ("", "var t: one Nest", "", "t: data Nest"),
        ("", "var t: set Table", "", "t: data Table"),
        ("", "var t: Card -> lone Table", "", "t: data Table"),
        ("", "var t: one Long", "", "t: sequence Long"),
        ("", "", "t: Table", "turn: t: data Table"),
        ("", "", "c: Card, l: Long", "turn: l: sequence Long"),
        (
            "variant Move = Put(Table) | Pass",
            "var m: lone Move",
            "",
            "Move: data Table",
        ),
    ];
    for (types, var, params, place) in cases {
        let source = model(types, var, params);
        let refusal = rprob::analyze_safety(&parse(&source), 100).err();
        let refusal = refusal.unwrap_or_else(|| panic!("{source}")).to_string();
        assert_eq!(refusal, format!("{place} {limit}"), "{source}");
    }
    let source = model("variant Move = Put(Pile) | Pass", "var m: lone Move", "");
    let refusal = rprob::analyze_safety(&parse(&source), 100).err().unwrap();
    assert_eq!(
        refusal.to_string(),
        "Move: the payload of Put needs an atom for each of the 78536544841 values of Pile, and \
         rprob has 64 atoms for all sorts"
    );
}
