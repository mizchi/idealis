//! Relations of sets whose pairs of a key and a value outnumber the bits of
//! a word, alone or together (#457), next to the reference evaluator's
//! answers.
mod support;

use idealis_model::reference::Outcome;
use support::*;

/// Two relations of 36 pairs each, which need 72 bits.
#[test]
fn relations_that_exceed_a_word_together_are_read() {
    let claims = invariants(&[
        "all c: Card | lone hand.c and (no hand.c or no pile.c)",
        "all p: Player | #p.hand < 2",
        "#withoutKeys(hand, Ann) < 2",
        "(Ann -> 1 + Ben -> 12) not in hand",
        "no Red.pile or no Ann.hand",
        "keys(pile) = {} or keys(hand) = {} or keys(pile) = Blue",
    ]);
    let table = agreed(&format!(
        "model Table {{
  enum Player = Ann | Ben | Cat
  enum Pile = Red | Blue | Green
  entity Card = 1..12
  var hand: Player -> set Card
  var pile: Pile -> set Card
  init {{ no hand, no pile }}
  behavior draw(p: Player, c: Card) {{
    guard {{ c in {{1, 7, 12}}, no hand.c, no pile.c, #hand < 2 }}
    update {{ hand = union(hand, {{p -> c}}) }}
  }}
  behavior play(p: Player, to: Pile, c: Card) {{
    guard {{ c in p.hand, to != Green, #pile < 2 }}
    update {{ hand = difference(hand, {{p -> c}}), pile = union(pile, {{to -> c}}) }}
  }}
  {claims}
  reachable Two {{ #Red.pile = 2 }}
  scope Int = 0..12
}}"
    ));
    assert_eq!(outcome(&table, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&table, "Two"), Outcome::Reachable { depth: 4 });
}

/// A relation of 81 pairs, which takes two words.
fn roads(declared: &str, update: &str, claims: &[&str]) -> String {
    format!(
        "model Roads {{
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  {declared}
  behavior build(a: City, b: City) {{
    guard {{ a in {{C1, C8, C9}}, b in {{C2, C8, C9}}, a != b, b not in a.road, #road < 5 }}
    update {{ {update} }}
  }}
  {}
  reachable Hub {{ C2 + C8 in C9.road }}
}}",
        invariants(claims)
    )
}

const ROADS: &str = "var road: City -> set City
  init { road = C1 -> C2 + C2 -> C8 }";

#[test]
fn a_relation_that_exceeds_a_word_is_written_in_every_form() {
    for update in [
        "road = union(road, {a -> b})",
        "road = road + {a -> b}",
        "road = difference(road, {b -> a}) + (a -> b)",
        "road = withoutKeys(road, C2) + (a -> b)",
        "road = road ++ (a -> union(a.road, b))",
        "road = road ++ map(c: City | if { c = a } then union(c.road, b) else c.road)",
        "road = road + map(c: {a, b} | {a, b} - c)",
        "road = (if { some C9.road } then withoutKeys(road, a) else road) + (a -> b)",
        "road = (road & (City -> {C2, C9})) + (a -> b) - (C8 -> City)",
        "road = closure(road) + (a -> b)",
        "road = road.road + road + (a -> b)",
        "road = (a -> b).road + road + (a -> b)",
        "road[a] = union(a.road, b)",
    ] {
        agreed(&roads(
            ROADS,
            update,
            &["C8 not in C1.road", "#road < 4", "C9 in City.road"],
        ));
    }
}

#[test]
fn a_relation_that_exceeds_a_word_is_read_in_every_form() {
    let claims = [
        "all c: City | c not in c.road",
        "all c: City | c not in c.closure(road)",
        "all c: City | #c.road < 3",
        "all a: City, b: City | b in a.road implies a not in b.road",
        "all c: City | lone road.c",
        "no road.C8 or C2 in road.C8",
        "keys(road) = {C1, C2} or some C8.road or some C9.road",
        "road.City = keys(road)",
        "(C9 -> C2) not in road or (C9 -> C8) not in road",
        "road != (C1 -> C2 + C2 -> C8 + C9 -> C8)",
        "road in (City -> {C2, C8})",
        "#(road & (City -> C2)) < 3",
        "#(road - (C1 -> City)) < 3",
        "C9 not in reachableFrom(C1, road)",
        "no road.road.road",
        "#closure(road) < 7",
        "withoutKeys(road, {C1, C9}) = C2 -> C8",
        "lone withoutKeys(road, {C1, C9})",
        "#City.road < 3",
        "all n: C1.road.road | n = C8",
    ];
    let roads = agreed(&roads(ROADS, "road = union(road, {a -> b})", &claims));
    assert_eq!(outcome(&roads, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&roads, "Hub"), Outcome::Reachable { depth: 2 });
}

/// Words are laid out by the keys and the values, which differ here.
#[test]
fn relations_of_different_sorts_are_combined() {
    let source = |update: &str| {
        format!(
            "model Mixed {{
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  enum Kind = K1 | K2 | K3
  var road: City -> set City
  var back: City -> set City
  var kind: Kind -> set City
  var home: City -> lone City
  init {{ road = C1 -> C9, no back, kind = K1 -> {{C1, C2}} + K3 -> C9, home = C9 -> C1 }}
  behavior step(a: City, k: Kind) {{
    guard {{ a in {{C1, C9}}, #back < 3 }}
    update {{ {update} }}
  }}
  invariant Same {{ back in road }}
  invariant Home {{ home in back or no back }}
  invariant Kinds {{ K1.kind.road in back.City or K3.kind.road = {{}} }}
  invariant Kept {{ K1.kind = C1 + C2 }}
  invariant Meet {{ #(road + back) < 4 and road & home = {{}} }}
}}"
        )
    };
    for update in [
        "back = road + (a -> k.kind)",
        "back = back + home, road = back + road",
        "kind = kind + (k -> a), back = home + (k.kind -> a)",
        "kind = kind.(C1 -> C2 + C2 -> C9 + C9 -> a), back = back + (a -> C5)",
        "kind = kind.road + (k -> a), back = road ++ home",
        "home = road & (a -> k.kind), back = road",
        "home = road + (a -> C5), back = home",
        "road = road ++ back ++ (a -> union(k.kind, a)), back = withoutKeys(home, a) + road",
    ] {
        agreed(&source(update));
    }
}

/// A relation of `some` keeps a value for each key.
#[test]
fn a_key_without_a_value_breaks_the_declaration() {
    for (update, holds) in [
        ("road[a] = a.road + b", true),
        ("road[a] = a.road - C2", false),
    ] {
        let found = agreed(
            &roads(
                "var road: City -> some City
  init { road = map(c: City | {C2}) }",
                update,
                &["C8 not in C1.road"],
            )
            .replace("#road < 5", "#road < 12"),
        );
        let declared = outcome(&found, idealis_model::DECLARATIONS);
        assert_eq!(declared == Outcome::Holds, holds, "{update}");
    }
}

/// Integers that are computed leave the scope, or break a declaration as a
/// value or a key.
#[test]
fn computed_integers_are_stored_in_sets() {
    let step = |shape: &str, first: &str, update: &str, claims: &[&str]| {
        agreed(&format!(
            "model Marks {{
  enum Slot = S1 | S2 | S3 | S4 | S5 | S6 | S7 | S8
  entity Small = 1..9
  var marks: {shape}
  var at: one Int
  init {{ marks = {first}, at = 2 }}
  behavior step(s: Slot) {{
    guard {{ s in {{S1, S8}}, at < 7 }}
    update {{ marks = {update}, at = at + 1 }}
  }}
  {}
  scope Int = -2..12
}}",
            invariants(claims)
        ))
    };
    let kept = |found: &[(String, Outcome)]| {
        [idealis_model::SCOPE, idealis_model::DECLARATIONS]
            .map(|name| outcome(found, name) == Outcome::Holds)
    };
    for (update, in_scope, declared) in [
        ("marks + (s -> (at + 1))", true, true),
        ("marks ++ (s -> {at, at + 1})", true, true),
        ("marks + map(k: {s} | {at - 1, at})", true, true),
        ("marks + (s -> (at + 4))", true, false),
        ("marks + (s -> {at, at * 2})", true, false),
        ("marks + map(k: Slot | {at - 2, at})", true, false),
        ("marks ++ (s -> (at + 11))", true, false),
        ("marks + (S1 -> (at - 2) + S8 -> (at + 11))", true, false),
        (
            "(if { s = S1 } then marks else s -> (at + 9)) + marks",
            true,
            false,
        ),
    ] {
        let claims = ["2 not in S1.marks", "#marks < 4"];
        let found = step("Slot -> set Small", "S1 -> 3", update, &claims);
        assert_eq!(kept(&found), [in_scope, declared], "{update}");
    }
    for (update, declared) in [
        ("marks + ((at + 1) -> s)", true),
        ("marks ++ ({at, at + 1} -> s)", true),
        ("marks + ((at * 2) -> s)", false),
        ("marks ++ ((at - 2) -> s)", false),
    ] {
        let claims = ["S8 not in 4.marks", "keys(marks) != {3, 4}"];
        let found = step("Small -> set Slot", "3 -> S1", update, &claims);
        assert_eq!(kept(&found), [true, declared], "{update}");
    }
}

/// A key that a step computes may break the condition of its type.
#[test]
fn the_keys_are_records() {
    for (update, declared) in [
        ("seen = seen + (a -> r)", true),
        (
            "seen = seen + (Cell { row: a.row, column: a.row } -> r)",
            true,
        ),
        (
            "seen = seen ++ map(c: Cell | if { c.row = r } then {1, 4} else {})",
            true,
        ),
        (
            "seen = seen + (Cell { row: r, column: a.row } -> a.row)",
            false,
        ),
    ] {
        let found = agreed(&format!(
            "model Board {{
  entity Row = 1..6
  data Cell = {{ row: Row, column: Row }} where {{ row <= column }}
  var seen: Cell -> set Row
  init {{ no seen }}
  behavior look(a: Cell, r: Row) {{
    guard {{ a.row in {{1, 5}}, a.column in {{5, 6}}, r in {{4, 6}}, #seen < 3 }}
    update {{ {update} }}
  }}
  invariant Low {{ all c: Cell | c.seen in c.column or c.row = 1 }}
  invariant Few {{ #keys(seen) < 2 }}
  invariant Rows {{ keys(seen).row != {{1, 5}} }}
  scope Int = 0..6
}}"
        ));
        let kept = outcome(&found, idealis_model::DECLARATIONS) == Outcome::Holds;
        assert_eq!(kept, declared, "{update}");
    }
}

/// The parts of a sum come in another order than its own.
#[test]
fn a_sum_and_its_parts_are_keys_and_values() {
    let sorts = "enum Pawn = P1 | P2 | P3 | P4 | P5 | P6
  enum Rook = R1 | R2 | R3
  type Piece = Rook + Pawn";
    let found = agreed(&format!(
        "model Pieces {{
  {sorts}
  var hits: Piece -> set Piece
  var ranks: Rook -> set Rook
  var pawns: Pawn -> set Rook
  init {{ hits = R1 -> P1, pawns = P6 -> Rook }}
  behavior hit(by: Piece, to: Piece) {{
    guard {{ by in {{P1, R3}}, to in {{R1, P6}}, #hits < 3, #ranks < 2 }}
    update {{ hits = hits + (by -> to) + pawns & hits + ranks, pawns = pawns - (P6 -> R1) }}
  }}
  invariant Ranks {{ no ranks or ranks in hits }}
  invariant Pawns {{ pawns.Rook = P6 and #hits < 3 }}
  invariant Reach {{ R1 not in R1.closure(hits) }}
}}"
    ));
    assert_eq!(
        outcome(&found, "Ranks"),
        Outcome::Violated { depth: 0 },
        "{found:?}"
    );
}

/// A relation of few pairs may start with any value, beside the large one.
#[test]
fn every_first_value_of_a_small_relation_is_tried() {
    for declared in [
        "rel gate: Kind -> set Kind
  fact { all k: Kind | k not in k.gate }",
        "var gate: Kind -> set Kind",
        "var gate: Kind -> some Kind",
    ] {
        let gated = agreed(&format!(
            "model Gates {{
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  enum Kind = K1 | K2 | K3
  var road: City -> set City
  {declared}
  init {{ no road }}
  behavior build(a: City, b: City) {{
    guard {{ a in {{C1, C9}}, b in {{C2, C9}}, #K1.gate > #K2.gate, #road < 2 }}
    update {{ road = road + (a -> b) }}
  }}
  invariant Shut {{ no road or K1 not in K3.gate }}
  invariant Few {{ #road < 2 or #gate < 4 }}
}}"
        ));
        assert!(matches!(outcome(&gated, "Shut"), Outcome::Violated { .. }));
    }
}

#[test]
fn a_large_relation_starts_with_the_value_that_init_gives() {
    for (declared, init) in [
        ("", "road = map(c: City | City - c)"),
        ("", "all c: City | c.road = City"),
        ("", "road = City -> C9"),
        (
            "rel base: City -> set City
  fact { base = C1 -> C9 + C9 -> C1 }",
            "road = base + (C2 -> C2)",
        ),
        (
            "rel first: one City",
            "road = (if { first = C1 } then first -> C9 else City -> first)",
        ),
    ] {
        agreed(&format!(
            "model Start {{
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  {declared}
  var road: City -> set City
  init {{ {init} }}
  behavior cut(a: City) {{
    guard {{ a in {{C1, C9}}, some a.road }}
    update {{ road = withoutKeys(road, a) }}
  }}
  invariant Kept {{ some road }}
  invariant Nine {{ C9 in City.road }}
}}"
        ));
    }
    let open = "model Open {
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  var road: City -> set City
  init { some road }
  behavior rest() { guard { true } update { road = road } }
  invariant Some { some road }
}";
    let refused = rprob::analyze_safety(&parse(open), STATES).err();
    let refused = refused.expect("too many first values").to_string();
    assert!(refused.contains("81"), "{refused}");
}

#[test]
fn a_refusal_tells_whether_one_relation_or_all_exceed_the_bits() {
    let refusal = |declared: &str| {
        let source = format!(
            "model Pairs {{
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  enum Kind = K1 | K2 | K3 | K4
  {declared}
  scope steps = 1
}}"
        );
        let refused = rprob::Compiled::new(&parse(&source)).err();
        refused.expect("more than 64 pairs").to_string()
    };
    let pairs = "binary expressions require more than 64 distinct ordered pairs";
    assert_eq!(
        refusal("rel road: City -> one City"),
        format!("road: {pairs}: 81 in this relation")
    );
    assert_eq!(
        refusal("rel kind: City -> one Kind\n  rel town: Kind -> one City"),
        format!("town: {pairs}: 36 in this relation and 36 in those before it")
    );
}
