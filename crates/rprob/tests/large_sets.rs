//! Sets of more than 20 elements (#453), next to the reference evaluator's
//! answers. No more than 20 are enumerated, but a set whose first value is
//! given is not enumerated.
mod support;

use idealis_model::reference::{self, Outcome};
use support::*;

/// A hand from a deck of 30 cards, with a set for each kind of element.
#[test]
fn a_hand_is_drawn_from_a_deck_of_thirty_cards() {
    let source = |init: &str| {
        format!(
            "model Draft {{
  entity Card = 1..30
  var hand: set Card
  init {{ {init} }}
  behavior draw(c: Card) {{ guard {{ c not in hand, #hand < 2 }} update {{ hand = union(hand, {{c}}) }} }}
  behavior fold() {{ guard {{ some hand }} update {{ hand = {{}} }} }}
  invariant Small {{ #hand <= 2 }}
  invariant Low {{ sum(c: hand | c) < 59 }}
  reachable High {{ hand = {{29, 30}} }}
  transition Grows on draw {{ before(hand) in after(hand) }}
  always reachable Empty {{ no hand }}
  scope Int = 0..30
}}"
        )
    };
    for init in ["no hand", "hand = {}"] {
        let draft = agreed(&source(init));
        assert_eq!(outcome(&draft, "Small"), Outcome::Holds);
        assert_eq!(outcome(&draft, "Low"), Outcome::Violated { depth: 2 });
        assert_eq!(outcome(&draft, "Empty"), Outcome::Holds);
    }
}

/// Twenty-one pairs of a player and a card, with the rows given in each way
/// that gives a relation its first value.
#[test]
fn players_hold_sets_of_cards() {
    for init in [
        "no hand",
        "hand = Player -> {}",
        "all p: Player | p.hand = {}",
        "Ann.hand = {}, Ben.hand = {}, Cam.hand = {}",
        "hand = Ann -> {7}",
        "hand = map(p: Player | if { p = Ann } then {dealt} else {})",
        "hand = Player -> Card",
        "hand = Player -> select(c: Card | c > dealt)",
    ] {
        let deal = agreed(&format!(
            "model Deal {{
  enum Player = Ann | Ben | Cam
  entity Card = 1..7
  rel dealt: one Card
  var hand: Player -> set Card
  fact {{ dealt in {{6, 7}} }}
  init {{ {init} }}
  behavior take(p: Player, c: Card) {{ guard {{ c not in Player.hand, #p.hand < 2, #hand < 3 }} update {{ hand = union(hand, {{p -> c}}) }} }}
  invariant Once {{ all c: Card | lone hand.c }}
  invariant Few {{ all p: Player | #p.hand < 2 }}
  reachable Three {{ #hand = 3, 7 in Ann.hand }}
  scope Int = 0..7
}}"
        ));
        assert_eq!(
            outcome(&deal, "Once") == Outcome::Holds,
            !init.contains("Player -> Card") && !init.contains("select"),
            "{init}"
        );
    }
}

/// Elements in every bit of a word, and elements of each kind.
#[test]
fn a_set_has_up_to_sixty_four_elements() {
    for (elements, element, all, first, last) in [
        ("entity Item = 1..64", "Item", "Item", "1", "64"),
        ("entity Item = 1..21", "Nat", "0..31", "0", "31"),
        (
            "data Item = { row: Row, column: Row }\n  enum Row = R1 | R2 | R3 | R4 | R5",
            "Item",
            "Item",
            "Item { row: R1, column: R1 }",
            "Item { row: R5, column: R5 }",
        ),
    ] {
        let scope = if element == "Nat" { 31 } else { 64 };
        let int = if elements.contains("data") {
            String::new()
        } else {
            format!("scope Int = 0..{scope}")
        };
        let marks = agreed(&format!(
            "model Marks {{
  {elements}
  var on: set {element}
  init {{ on = {{{first}}} }}
  behavior add() {{ update {{ on = union(on, {{{last}}}) }} }}
  behavior clear() {{ update {{ on = difference(on, {{{first}}}) }} }}
  behavior rest() {{ update {{ on = difference({all}, on) }} }}
  invariant Both {{ not ({first} in on and {last} in on) }}
  reachable Most {{ #difference({all}, on) = 2 }}
  {int}
}}"
        ));
        assert_eq!(outcome(&marks, "Both"), Outcome::Violated { depth: 1 });
    }
}

/// Sets of the configuration, and first values that differ between
/// configurations. A team that loses its last member breaks its declaration.
#[test]
fn a_first_value_may_come_from_the_configuration() {
    for (fact, init) in [
        ("rare = {7, 29}", "team = rare"),
        ("rare = select(c: Card | c > least)", "team = {1, 2}"),
        (
            "rare = 28..30",
            "team = select(c: Card | c in rare and c > least)",
        ),
    ] {
        let source = format!(
            "model Team {{
  entity Card = 1..30
  rel least: one Nat
  rel rare: set Card
  var team: some Card
  fact {{ least in {{27, 28}}, {fact} }}
  init {{ {init} }}
  behavior leave(c: Card) {{ guard {{ c in team }} update {{ team = difference(team, {{c}}) }} }}
  behavior join(c: Card) {{ guard {{ c in rare, c not in team, #team < 3 }} update {{ team = union(team, {{c}}) }} }}
  invariant Rare {{ team in rare }}
  reachable Best {{ 30 in team, #team = 1 }}
  scope Int = 0..30
}}"
        );
        let team = agreed(&source);
        assert_eq!(
            outcome(&team, idealis_model::DECLARATIONS),
            Outcome::Violated { depth: 2 },
            "{fact}"
        );
        // The configurations and first states are counted alike.
        let model = parse(&source);
        let compiled = rprob::Compiled::new(&model).unwrap();
        for budget in [0, 1, 2, 3, 4, 9, 40, STATES] {
            let expected = reference::analyze(&model, budget);
            let found = compiled.analyze(budget);
            assert_eq!(found.verdicts, expected.verdicts, "{fact}, {budget}");
            assert_eq!(found.scope, expected.scope, "{fact}, {budget}");
        }
    }
}

/// A set that would have to be enumerated is refused by name, as by the
/// reference evaluator.
#[test]
fn a_large_set_without_a_first_value_is_refused() {
    let refused = |last: usize, fact: &str, init: &str| {
        let model = parse(&format!(
            "model Free {{
  entity Card = 1..{last}
  rel rare: set Card
  var hand: set Card
  fact {{ {fact} }}
  init {{ {init} }}
  behavior rest() {{ update {{ hand = hand }} }}
  invariant Two {{ #hand = 2 }}
  scope Int = 0..30
}}"
        ));
        let expected = reference::enumerable(&model).err();
        let found = rprob::safety_support(&model).err();
        assert_eq!(found.map(|error| error.to_string()), expected);
        expected
    };
    let hand = "hand has 21 possible tuples, more than 20, and init does not give its value: \
                write init { hand = … }; --limit pairs=21 allows it";
    assert_eq!(refused(21, "no rare", "#hand = 2").as_deref(), Some(hand));
    let rare = "rare has 21 possible tuples, more than 20, and fact does not give its value: \
                write fact { rare = … }; --limit pairs=21 allows it";
    assert_eq!(refused(21, "#rare = 2", "no hand").as_deref(), Some(rare));
    assert_eq!(refused(20, "no rare", "#hand = 2"), None);
}

/// The cells of a board need an atom each, which a scope of integers may
/// not leave to them: then the integers are numbered.
#[test]
fn a_set_of_records_takes_the_atoms_of_integers() {
    for (positions, first, last) in [
        ("enum Pos = A | B | C | D | E | F", "A", "F"),
        ("entity Pos = 1..6", "1", "6"),
    ] {
        for scope in [6, 20, 30, 70] {
            let fog = agreed(&format!(
                "model Fog {{
  {positions}
  data Cell = {{ x: Pos, y: Pos }}
  var hp: one Nat
  var seen: set Cell
  init {{ hp = 6, seen = {{Cell {{ x: {first}, y: {first} }}}} }}
  behavior look(c: Cell) {{ guard {{ hp > 4 }} update {{ hp = hp - 1, seen = union(seen, {{c}}) }} }}
  invariant Few {{ #seen < 3 }}
  invariant Corner {{ Cell {{ x: {last}, y: {last} }} not in seen or hp < 6 }}
  scope Int = 0..{scope}
}}"
            ));
            assert_eq!(outcome(&fog, "Few"), Outcome::Violated { depth: 2 });
            assert_eq!(outcome(&fog, "Corner"), Outcome::Holds);
        }
    }
}
