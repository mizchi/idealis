//! Variants that are stored nowhere (#502). A value is held by its case and
//! its payload, so the payload may have more values than there are atoms.
mod support;
use idealis_model::reference::{self, Outcome};
use support::{STATES, agreed, invariants, outcome, parse};

/// A pile that is cut in one pass, where the cut is read at once.
fn deal(max: usize, payload: &str, cut: &str, rest: &str) -> String {
    format!(
        "enum Card = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
sequence Pile = Card, max = {max}
data Split = {{ low: Pile, high: Pile }}
variant Cut = Parts({payload}) | Whole
model Deal {{
  scope Int = 0..9
  var pile: one Pile
  init {{ pile = Pile[C1, C7, C2] }}
  derive cut(p: Pile) = if {{ len(p) = 3 }} then Parts({cut}) else Whole()
  behavior keep() {{
    guard {{ is(cut(pile), Parts) }}
    update {{ pile = {rest} }}
  }}
  invariant Some {{ len(pile) > 0 }}
  reachable Kept {{ pile = Pile[C7, C2] }}
}}"
    )
}

#[test]
fn a_payload_may_have_any_number_of_values() {
    for max in [2, 3, 5, 12, 20] {
        let split = "Split { low: take(p, 1), high: tail(p) }";
        let ways = [
            deal(max, "Split", split, "payload(cut(pile), Parts).high"),
            deal(max, "Pile", "tail(p)", "payload(cut(pile), Parts)"),
            deal(
                max,
                "Pile",
                "tail(p)",
                "match cut(pile) { Parts(rest) => rest Whole => pile }",
            ),
        ];
        for source in ways {
            let source = if max == 2 {
                source.replace("[C1, C7, C2]", "[C7, C2]")
            } else {
                source
            };
            let kept = outcome(&agreed(&source), "Kept");
            assert!(matches!(kept, Outcome::Reachable { .. }), "{source}");
        }
    }
}

/// Values of every kind around variants whose payloads are lists of up to
/// `max` cards, records and integers.
fn hold(scope: &str, max: usize, claims: &[&str]) -> String {
    let claims = invariants(claims);
    format!(
        "enum Card = A | B | C | D | E
sequence Pile = Card, max = 2
sequence Long = Card, max = {max}
data Table = {{ pile: Long, size: Int, near: Near }}
variant Cut = Parts(Table) | Loose(Long) | Sized(Int) | Whole
data Nest = {{ cut: Cut, size: Int }}
variant Deep = Under(Nest) | Beside(Cut) | Above
sequence Cuts = Cut, max = 3
model Hold {{
  entity Near = 0..2
  entity Step = 0..2
  scope Int = {scope}
  var n: one Step
  var top: one Card
  var pile: one Pile
  init {{ n = 0, top = A, pile = Pile[B] }}
  derive cut(c: Card) = match c {{
    A => Whole()
    B => Sized(n)
    C => Loose(append(Long[c], top))
    D | E => Parts(Table {{ pile: Long[top, c], size: n, near: 1 }})
  }}
  derive size(v: Cut) = match v {{
    Parts(t) => t.size + len(t.pile)
    Loose(l) => len(l)
    Sized(k) => k
    Whole => 0
  }}
  derive last = fold(i: Step, v = Whole() |
    match v {{ Whole => Sized(n) Sized(k) => Loose(Long[top]) Loose(l) => Loose(append(l, D)) Parts(_) => v }})
  derive all_cuts = append(Cuts[cut(A), cut(top)], cut(D))
  behavior put(c: Card) {{
    guard {{ n < 2, c in {{B, C, D}}, not is(cut(c), Whole) }}
    update {{
      let v = cut(c)
      n = n + 1
      top = match v {{ Parts(t) => at(t.pile, 1) Loose(l) => at(l, 0) Sized(_) => c Whole => c }}
      pile = if {{ is(v, Loose) }} then Pile[top, c] else append(tail(take(pile, 2)), c)
    }}
  }}
  {claims}
}}"
    )
}

/// The answers for long lists next to those of the reference evaluator for
/// short ones, as it does not visit the values of a type with so many.
fn agreed_for_any_length(claims: &[&str]) {
    for scope in ["0..5", "0..30", "0..90"] {
        let expected = reference::analyze_actions(&parse(&hold(scope, 3, claims)), STATES);
        assert_eq!(expected.scope, Outcome::Holds);
        assert_eq!(expected.declarations, Outcome::Holds);
        for max in [3, 30] {
            let model = parse(&hold(scope, max, claims));
            let found = rprob::analyze_safety(&model, STATES)
                .unwrap_or_else(|error| panic!("{scope}, {max}: {error}"))
                .report;
            assert_eq!(found.scope, expected.scope);
            assert_eq!(found.declarations, expected.declarations);
            assert_eq!(found.enabled, expected.enabled);
            for (found, expected) in found.verdicts.iter().zip(&expected.verdicts) {
                assert_ne!(expected.outcome, Outcome::Unknown, "{}", expected.check);
                assert_eq!(found.outcome, expected.outcome, "{}", expected.check);
            }
        }
    }
}

#[test]
fn variants_are_told_apart_read_and_compared() {
    agreed_for_any_length(&[
        "is(cut(A), Whole) and is(cut(B), Sized) and is(cut(C), Loose) and is(cut(E), Parts)",
        "is(cut(top), Whole)",
        "not is(cut(top), Parts)",
        "cut(top) = cut(top)",
        "cut(top) = Whole()",
        "cut(top) != cut(D)",
        "cut(B) = Sized(n)",
        "cut(B) = Sized(n + 1)",
        "cut(C) = Loose(Long[C, top])",
        "cut(C) = Loose(Long[C, B])",
        "cut(D) = Parts(Table { pile: Long[top, D], size: n, near: 1 })",
        "payload(cut(C), Loose) = Long[C, top]",
        "payload(cut(D), Parts).size = n",
        "payload(cut(D), Parts).near in 0..1",
        "payload(cut(B), Sized) in 0..1",
        "size(cut(top)) < 4",
        "size(cut(D)) = n + 2",
        "(if { n = 0 } then cut(A) else cut(top)) = cut(A)",
    ]);
}

#[test]
fn variants_are_carried_by_folds_and_other_values() {
    agreed_for_any_length(&[
        "is(last, Loose)",
        "last = Loose(Long[top, D])",
        "(fold(i: Step, k = 0 | if { is(cut(top), Loose) } then k + i else k)) < 3",
        "some c: elements(pile) | (fold(e: pile, v = Whole() | cut(e))) = cut(c)",
        "Nest { cut: cut(top), size: n }.cut = cut(top)",
        "Nest { cut: cut(top), size: n } = Nest { cut: Whole(), size: n }",
        "(Nest { cut: cut(top), size: 3 } with { cut: cut(D) }).cut = cut(D)",
        "payload(Under(Nest { cut: cut(C), size: n }), Under).cut = cut(C)",
        "Beside(cut(top)) = Beside(cut(A))",
        "payload(Beside(cut(C)), Beside) = Loose(Long[C, top])",
        "is(Above(), Above)",
        "at(all_cuts, 1) = cut(top)",
        "len(all_cuts) = 3",
        "at(tail(all_cuts), 0) = cut(top)",
    ]);
}

#[test]
fn sets_and_rows_hold_variants() {
    agreed_for_any_length(&[
        "#elements(all_cuts) = 2",
        "cut(top) in elements(all_cuts)",
        "elements(all_cuts) = {cut(A), cut(D)}",
        "no elements(all_cuts) & {cut(B)}",
        "some v: elements(all_cuts) | is(v, Parts) and payload(v, Parts).size = n",
        "all v: elements(all_cuts) | v != Loose(Long[])",
        "#select(v: elements(all_cuts) | is(v, Whole)) = 1",
        "#select(v: elements(all_cuts) | size(v) > 1) = 1",
        "C.(map(c: Card | cut(c))) = cut(C)",
        "(map(c: Card | cut(c))).{cut(top)} = {top}",
        "(map(c: Card | cut(c))).{cut(top)} = {top, A}",
        "#(Card.(map(c: Card | cut(c)))) = 5",
        "keys(Card -> cut(B)) = Card",
        "sum(c: Card | size(cut(c))) = 3 * n + 6",
    ]);
}

/// An integer in a payload may leave the scope while no state stores it.
#[test]
fn an_integer_outside_the_scope_matters_where_it_is_stored() {
    agreed_for_any_length(&[
        "payload(Sized(n + 100), Sized) = n + 100",
        "Sized(n + 100) != Sized(n)",
        "Sized(n + 100) = Sized(n + 101)",
        "is(Sized(n - 1), Sized)",
        "payload(Parts(Table { pile: Long[], size: n + 100, near: 1 }), Parts).size in 100..101",
        "payload(Parts(Table { pile: Long[], size: 1, near: n + 2 }), Parts).near = n + 2",
    ]);
}

/// An offer that is only made and read, in scopes with an atom for each
/// integer and without.
#[test]
fn an_integer_payload_needs_no_atoms() {
    for high in [9, 25, 40, 90, 300] {
        let source = |raise: &str| {
            format!(
                "enum Side = Left | Right
variant Offer = Bid(Int) | Pass
model Auction {{
  scope Int = 0..{high}
  var price: one Int
  var turn: one Side
  init {{ price = 1, turn = Left }}
  derive offer(s: Side) = if {{ s = turn & price < {high} / 2 }} then Bid(price * 2) else Pass()
  behavior raise(s: Side) {{
    guard {{ is(offer(s), Bid) }}
    update {{ price = payload(offer(s), Bid){raise}, turn = if {{ s = Left }} then Right else Left }}
  }}
  invariant Low {{ price < {high} }}
  invariant Turns {{ all s: Side | is(offer(s), Bid) implies s = turn }}
  invariant Doubled {{ offer(turn) in {{Pass(), Bid(price + price)}} }}
  reachable Four {{ offer(turn) = Bid(4) }}
}}"
            )
            .replace(" & price", " and price")
        };
        agreed(&source(""));
        let declared = outcome(&agreed(&source(" + 200")), idealis_model::SCOPE);
        assert_eq!(
            matches!(declared, Outcome::Violated { .. }),
            high < 300,
            "{high}"
        );
    }
}

/// A stored type has the atoms that a variant next to it would take.
#[test]
fn an_unstored_variant_leaves_the_atoms_to_the_stored_ones() {
    for (first, second) in [(20, 20), (30, 16), (8, 27)] {
        let members = |name: &str, count: usize| {
            let members: Vec<_> = (0..count).map(|index| format!("{name}{index}")).collect();
            members.join(" | ")
        };
        agreed(&format!(
            "enum Card = {}
enum Side = {}
variant Drawn = Hit(Card) | Miss
variant Seen = Shown(Side) | Hidden
model Draw {{
  var seen: one Seen
  var card: one Card
  init {{ seen = Hidden(), card = C1 }}
  derive drawn = if {{ is(seen, Shown) }} then Hit(card) else Miss()
  behavior show(s: Side) {{
    guard {{ is(drawn, Miss), s in {{S1, S2}} }}
    update {{ seen = Shown(s), card = if {{ s = S1 }} then card else C2 }}
  }}
  invariant Both {{ drawn = Hit(card) or drawn = Miss() }}
  reachable Second {{ drawn = Hit(C2) }}
}}",
            members("C", first),
            members("S", second),
        ));
    }
}

/// The refusal names the variant, the case and the type of its payload.
#[test]
fn a_variant_is_refused_where_each_value_needs_an_atom() {
    let refusal = |payload: &str, var: &str, params: &str, claim: &str| {
        let source = format!(
            "enum Card = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
sequence Pile = Card, max = 3
sequence Long = Card, max = 30
variant Cut = Parts({payload}) | Whole
data Table = {{ cut: Cut, top: Card }}
model Deal {{
  scope Int = 0..90
  var n: one Card
  {var}
  init {{ n = C1 }}
  behavior turn({params}) {{ guard {{ n = C1 }} update {{ n = C2 }} }}
  invariant Claim {{ {claim} }}
}}"
        );
        let refusal = rprob::analyze_safety(&parse(&source), 100).err();
        refusal.unwrap_or_else(|| panic!("{source}")).to_string()
    };
    let atoms = "Cut: the payload of Parts needs an atom for each of the 585 values of Pile, and \
                 rprob has 64 atoms for all sorts";
    for (var, params, claim) in [
        ("var c: lone Cut", "", "true"),
        ("var c: set Cut", "", "true"),
        ("var c: Card -> lone Cut", "", "true"),
        ("var t: lone Table", "", "true"),
        ("", "c: Cut", "true"),
    ] {
        assert_eq!(refusal("Pile", var, params, claim), atoms, "{var} {params}");
    }
    assert_eq!(
        refusal("Long", "var c: lone Cut", "", "true"),
        "Cut: sequence Long exceeds the finite value limit: rprob stores the values of a type only \
         where they are fewer than 2^64"
    );
    assert_eq!(
        refusal("Int", "var c: lone Cut", "", "true"),
        "Parts: integers in a variant needs an atom for each integer of scope Int = 0..90, more \
         than the 64 atoms or pairs of atoms that rprob has"
    );
}

/// A call with a known case reads the payloads of the others in branches that
/// are not taken, whether or not a state stores the variant.
#[test]
fn a_known_case_is_matched() {
    let claims = invariants(&[
        "pick(Sized(B)) = pick(Whole())",
        "pick(Sized(B)) = pick(Face(top))",
        "pick(Whole()) in {pick(Sized(A)), pick(Face(A))}",
        "pair(Sized(B)) = pair(Face(A))",
        "pair(Whole()) != pair(Face(B))",
        "pair(Sized(top)) = pair(Face(A))",
        "pick(Face(top)) = pick(Sized(top))",
        "again(Sized(A)) = Face(A)",
        "again(Whole()) = Whole()",
    ]);
    for (var, init) in [("", ""), ("var cut: one Cut", "cut = Whole(), ")] {
        for max in [2, 5, 30] {
            let source = format!(
                "enum Card = A | B | C
sequence Pile = Card, max = {max}
data Pair = {{ x: Card, y: Card }}
variant Cut = Sized(Card) | Face(Card) | Whole
model Hold {{
  var top: one Card
  {var}
  init {{ {init}top = A }}
  derive pick(c: Cut) = match c {{ Sized(k) => Pile[top] Face(v) => Pile[v] Whole => Pile[] }}
  derive pair(c: Cut) = match c {{
    Sized(k) => Pair {{ x: top, y: A }}
    Face(v) => Pair {{ x: top, y: v }}
    Whole => Pair {{ x: A, y: A }}
  }}
  derive again(c: Cut) = match c {{ Sized(k) => Face(top) Face(v) => Face(v) Whole => c }}
  behavior turn(c: Card) {{ guard {{ top = A }} update {{ top = c }} }}
  {claims}
}}"
            );
            agreed(&source);
        }
    }
}
