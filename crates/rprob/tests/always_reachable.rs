//! `always reachable` questions (#449), next to the reference evaluator's
//! answers.
use idealis_model::reference::{self, Data, Outcome, SearchBudget, StopReason, Trapped};

fn parse(source: &str) -> idealis_model::Model {
    idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// What the two agree on: the outcome, and the states without a path.
fn agreed(model: &idealis_model::Model, name: &str) -> (Outcome, Option<Trapped>) {
    let mut expected = reference::analyze(model, 100_000);
    let outcome = (expected.verdicts.iter())
        .find(|verdict| verdict.check == name)
        .unwrap()
        .outcome;
    let mut found = rprob::always_reachable(model, name, 100_000).unwrap();
    assert_eq!(found.verdicts.len(), 1, "{name}");
    assert_eq!(found.verdicts[0].outcome, outcome, "{name}");
    assert_eq!(found.scope, expected.scope, "{name}");
    assert_eq!(found.declarations, expected.declarations, "{name}");
    let trapped = found.trapped.remove(name);
    assert_eq!(trapped, expected.trapped.remove(name), "{name}");
    (outcome, trapped)
}

/// Every configuration has its own states and steps. What is reported is
/// over all of them.
#[test]
fn configurations_are_judged_one_by_one_and_counted_together() {
    let model = parse(
        "model Maze {
  entity Room { A, B, C }
  rel door: Room -> set Room
  rel start: one Room
  var at: one Room
  var tired: one Bool
  init { at = start, not tired }
  behavior walk(to: Room) { guard { to in at.door, not tired } update { at = to } }
  behavior rest() { guard { at.door = none } update { tired = true } }
  always reachable Visits(r: Room) { at = r }
  always reachable Leaves(from: Room, to: Room) { at = to } unless { at != from or tired }
  always reachable Home { at = start }
  always reachable Awake { not tired } unless { at = start }
}",
    );
    let (outcome, trapped) = agreed(&model, "Visits");
    assert_eq!(outcome, Outcome::Violated { depth: 0 });
    assert_eq!(trapped.unwrap().values, 3);
    assert_eq!(
        agreed(&model, "Leaves").1.unwrap().nearest().args,
        [
            ("from".to_owned(), Data::Atom("A".into())),
            ("to".to_owned(), Data::Atom("B".into())),
        ]
    );
    assert_eq!(agreed(&model, "Home").0, Outcome::Violated { depth: 1 });
    agreed(&model, "Awake");
}

/// More values than one word has bits, of which a different one lacks a path
/// in each state.
#[test]
fn many_values_are_judged_together() {
    let model = parse(
        "model Stairs {
  var x: one Nat
  var y: one Nat
  init { x = 0, y = 0 }
  behavior right() { guard { x < 14 } update { x = x + 1 } }
  behavior down() { guard { y < 9, x != 7 } update { y = y + 1 } }
  behavior back() { guard { x > 0, y = 3 } update { x = x - 1 } }
  always reachable Visits(a: Nat, b: Nat) { x = a, y = b } unless { x > a or y > b }
  always reachable Passes(a: Nat, b: Nat) { x >= a, y >= b }
  scope Int = 0..14
}",
    );
    let (_, trapped) = agreed(&model, "Visits");
    let trapped = trapped.unwrap();
    // No way down leads below 9. At 7 there is none, and a way around only
    // from 3 or above, which passes 3.
    assert_eq!((trapped.values, trapped.asked), (75 + 7, 225));
    agreed(&model, "Passes");
}

/// A value of a sum, of a range and of a record keeps its place in the order
/// of its type, whatever its bit is.
#[test]
fn the_values_are_numbered_as_the_reference_evaluator_does() {
    let model = parse(
        "model Orders {
  entity Early { E1 }
  entity Late { L1, L2 }
  type Kind = Late + Early
  entity Digit = -1..1
  data Pair = { digit: Digit, on: Bool, whose: Early }
  data Wide = { a: Digit, b: Digit, k: Kind, on: Bool, near: Digit }
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n < 2 } update { n = n + 1 } }
  always reachable Kinds(k: Kind, d: Digit) { n = 9 }
  always reachable Pairs(p: Pair) { p.on, n > p.digit + 1 }
  always reachable Wides(w: Wide) { w.a = w.b, n > w.near, w.k in Late, w.on }
  scope Int = -3..9
}",
    );
    for name in ["Kinds", "Pairs", "Wides"] {
        let (outcome, trapped) = agreed(&model, name);
        assert_eq!(outcome, Outcome::Violated { depth: 0 }, "{name}");
        assert!(trapped.unwrap().values > 1, "{name}");
    }
}

/// A witness follows the operations of the model, from every kind of search.
#[test]
fn a_witness_has_the_steps_and_the_value() {
    let source = "model Lamps {
  entity Lamp { A, B, C }
  var lit: set Lamp
  var dead: set Lamp
  init { no lit, no dead }
  behavior light(l: Lamp) { guard { l not in dead } update { lit = lit + l } }
  behavior blow(l: Lamp) { guard { l in lit } update { lit = lit - l, dead = dead + l } }
  always reachable Lights(l: Lamp) { l in lit }
  always reachable Dark { no lit }
  invariant Few { #lit < 3 }
}";
    let model = parse(source);
    let budget = SearchBudget::for_states(1_000);
    let b = [Data::Atom("B".into())];
    for (found, lamp) in [
        (rprob::witness(&model, "Lights", 1_000), "A"),
        (rprob::witness_with_budget(&model, "Lights", budget), "A"),
        (
            rprob::witness_for_arguments(&model, "Lights", &b, 1_000, None),
            "B",
        ),
        (
            rprob::witness_for_arguments(&model, "Lights", &b, 1_000, Some(10_000)),
            "B",
        ),
    ] {
        let found = found.unwrap();
        assert_eq!(found.outcome, Outcome::Violated { depth: 2 });
        assert!(found.complete);
        let lamp = Data::Atom(lamp.into());
        assert_eq!(found.args, [("l".to_owned(), lamp.clone())]);
        let commands: Vec<_> = (found.witness.unwrap().commands.into_iter())
            .map(|command| (command.action, command.args[0].1.clone()))
            .collect();
        let steps = ["light", "blow"].map(|action| (action.to_owned(), lamp.clone()));
        assert_eq!(commands, steps);
    }
    let holds = rprob::witness(&model, "Dark", 1_000).unwrap();
    assert_eq!(holds.outcome, Outcome::Holds);
    assert!(holds.complete && holds.witness.is_none() && holds.args.is_empty());
    for args in [
        &[][..],
        &[Data::Atom("D".into())],
        &[b[0].clone(), b[0].clone()],
    ] {
        assert!(rprob::witness_for_arguments(&model, "Lights", args, 1_000, None).is_err());
    }
    assert!(rprob::witness_for_arguments(&model, "Dark", &[], 1_000, None).is_err());
    // A single set takes the shortcut of the bit toggles.
    let toggles = parse(
        "model Members {
  enum Item = A | B
  var picked: set Item
  init { no picked }
  behavior pick(item: Item) { guard { item not in picked } update { picked = picked + item } }
  always reachable Without(item: Item) { item not in picked }
}",
    );
    assert_eq!(agreed(&toggles, "Without").1.unwrap().values, 2);
    let found = rprob::witness(&toggles, "Without", 100).unwrap();
    assert_eq!(
        found.witness.unwrap().commands[0].args[0].1,
        Data::Atom("A".into())
    );
}

/// Each limit leaves the question without an answer, unless a value judged
/// before it has a counterexample.
#[test]
fn a_limit_leaves_no_answer() {
    let source = |last: &str, other: &str| {
        format!(
            "model Ring {{
  var n: one Nat
  var m: one Nat
  init {{ n = 0, m = 0 }}
  behavior next() {{ update {{ n = if {{ n < {last} }} then n + 1 else 0 }} }}
  {other}
  always reachable Comes(a: Nat, b: Nat, c: Nat) {{ n = a or n = b or n = c }}
  always reachable Many(a: Nat, b: Nat, c: Nat, d: Nat) {{ n = a }}
  always reachable Zero {{ n = 0 }}
  scope Int = 0..{last}
}}"
        )
    };
    let small = parse(&source("9", ""));
    let few = |arguments| SearchBudget {
        states: 1_000,
        arguments,
    };
    // A value is settled at the first state where the condition holds, since
    // every state leads to it. State n is the first for the values of which
    // the least is n, so the reads come to 1 + 8 + 27 + … + 1000.
    for (arguments, outcome) in [(3_025, Outcome::Holds), (3_024, Outcome::Unknown)] {
        let found = rprob::witness_with_budget(&small, "Comes", few(arguments)).unwrap();
        assert_eq!(found.outcome, outcome);
        assert_eq!(found.complete, outcome == Outcome::Holds);
        assert_eq!(
            found.stop,
            (outcome == Outcome::Unknown).then_some(StopReason::ArgumentBudget)
        );
    }
    // Without parameters only the operations tried are counted.
    let found = rprob::witness_with_budget(&small, "Zero", few(10)).unwrap();
    assert_eq!(found.outcome, Outcome::Holds);
    let found = rprob::witness_with_budget(&small, "Zero", few(9)).unwrap();
    assert_eq!(found.outcome, Outcome::Unknown);
    // No budget at all answers nothing, as in the reference evaluator.
    let still = parse(
        "model Still { var on: one Bool init { on = true } always reachable Off { not on } }",
    );
    for (arguments, outcome) in [(1, Outcome::Violated { depth: 0 }), (0, Outcome::Unknown)] {
        let found = rprob::witness_with_budget(&still, "Off", few(arguments)).unwrap();
        assert_eq!(found.outcome, outcome);
        let expected = reference::witness_with_budget(&still, "Off", few(arguments)).unwrap();
        assert_eq!(expected.outcome, outcome);
    }
    let found = rprob::always_reachable(&small, "Zero", 5).unwrap();
    assert_eq!(found.verdicts[0].outcome, Outcome::Unknown);
    assert_eq!(found.stop, Some(StopReason::Budget));
    // 3,600 states and 216,000 values are 777,600,000 pairs, of which few
    // are read.
    let other = "behavior other() { update { m = if { m < 59 } then m + 1 else 0 } }";
    let large = parse(&source("59", other));
    let found = rprob::always_reachable(&large, "Comes", 10_000).unwrap();
    assert_eq!(found.verdicts[0].outcome, Outcome::Holds);
    assert!(found.unjudged.is_empty() && found.stop.is_none());
    // 12,960,000 values are too many to start with.
    let found = rprob::always_reachable(&large, "Many", 10_000).unwrap();
    assert_eq!(found.verdicts[0].outcome, Outcome::Unknown);
    assert!(found.unjudged.contains("Many") && found.stop.is_none());
    let found = rprob::always_reachable(&large, "Zero", 10_000).unwrap();
    assert_eq!(found.verdicts[0].outcome, Outcome::Holds);
}

/// What was judged before the limit is reported, as incomplete.
#[test]
fn a_limit_keeps_the_values_found_before_it() {
    let model = parse(
        "model Ring {
  var n: one Nat
  init { n = 0 }
  behavior next() { update { n = if { n < 9 } then n + 1 else 0 } }
  always reachable Never(a: Nat, b: Nat, c: Nat) { n = a, n != a }
  scope Int = 0..9
}",
    );
    let zero = |name: &str| (name.to_owned(), Data::Int(0));
    // Each of the thousand values is read in all ten states, 64 at a time.
    for (arguments, outcome) in [
        (10_000, Outcome::Violated { depth: 0 }),
        (9_999, Outcome::Violated { depth: 0 }),
        // One read for each value is the least that can be enough.
        (1_000, Outcome::Violated { depth: 0 }),
        (999, Outcome::Unknown),
    ] {
        let budget = SearchBudget {
            states: 1_000,
            arguments,
        };
        let found = rprob::witness_with_budget(&model, "Never", budget).unwrap();
        assert_eq!(found.outcome, outcome, "{arguments}");
        assert_eq!(found.complete, arguments == 10_000, "{arguments}");
        assert_eq!(
            found.stop,
            (arguments < 10_000).then_some(StopReason::ArgumentBudget),
            "{arguments}"
        );
        assert_eq!(found.witness.is_some(), outcome != Outcome::Unknown);
        if outcome != Outcome::Unknown {
            assert_eq!(found.args, ["a", "b", "c"].map(zero));
        }
    }
}

/// Where a state cannot be reached again, the steps between are followed once
/// for each 64 values, and count as much as reading the condition once.
#[test]
fn a_step_without_a_way_back_is_followed_once() {
    let source = |back: &str| {
        format!(
            "model Climb {{
  var n: one Nat
  init {{ n = 0 }}
  behavior up() {{ guard {{ n < 9 }} update {{ n = n + 1 }} }}
  {back}
  always reachable Above(a: Nat) {{ n >= a }}
  always reachable Below(a: Nat) {{ n <= a }}
  scope Int = 0..9
}}"
        )
    };
    let one_way = parse(&source(""));
    let both_ways = parse(&source(
        "behavior down() { guard { n > 0 } update { n = n - 1 } }",
    ));
    let judged = |model, name, arguments| {
        let budget = SearchBudget {
            states: 1_000,
            arguments,
        };
        let found = rprob::witness_with_budget(model, name, budget).unwrap();
        (found.outcome, found.complete)
    };
    let holds = (Outcome::Holds, true);
    let unknown = (Outcome::Unknown, false);
    // The last state is read for all ten values, and the nine steps lead
    // there.
    assert_eq!(judged(&one_way, "Above", 19), holds);
    assert_eq!(judged(&one_way, "Above", 18), unknown);
    // Value a is read down from 9 to a.
    let least = Outcome::Violated { depth: 1 };
    assert_eq!(judged(&one_way, "Below", 9 + 55), (least, true));
    assert_eq!(judged(&one_way, "Below", 9 + 54), unknown);
    // Up from 0 to a, and no step is followed.
    assert_eq!(judged(&both_ways, "Above", 55), holds);
    assert_eq!(judged(&both_ways, "Above", 54), unknown);
    assert_eq!(judged(&both_ways, "Below", 20), holds);
}
