//! Models whose integers do not fit in the 64 atoms of a word (#450), next
//! to the reference evaluator's answers.
use idealis_model::reference::{self, Data, Outcome, SearchBudget, Witness};

fn parse(source: &str) -> idealis_model::Model {
    idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

const STATES: usize = 60_000;

/// Whether the answer to a question differs between the variants of a model.
fn is_varied(question: &str) -> bool {
    question.starts_with("Claim")
        || [idealis_model::DECLARATIONS, idealis_model::SCOPE].contains(&question)
}

/// An invariant for each claim.
fn invariants(claims: &[&str]) -> String {
    (claims.iter().enumerate())
        .map(|(index, claim)| format!("invariant Claim{index} {{ {claim} }}\n  "))
        .collect()
}

type Values = Vec<(String, Vec<Vec<Data>>)>;
type Call = (String, Vec<(String, Data)>);

/// The start, the steps and the end of a witness.
fn steps(witness: Option<Witness>) -> Option<(Values, Values, Vec<Call>, Values)> {
    witness.map(|found| {
        let calls = found
            .commands
            .into_iter()
            .map(|call| (call.action, call.args));
        (
            found.config,
            found.initial,
            calls.collect(),
            found.final_state,
        )
    })
}

/// The outcome of every question, on which the two agree, with the witness
/// of each that has one.
fn agreed(source: &str) -> Vec<(String, Outcome)> {
    agreed_on(source, |_| true)
}

/// `agreed` with the witnesses of some questions only.
fn agreed_on(source: &str, has_witness: fn(&str) -> bool) -> Vec<(String, Outcome)> {
    let model = parse(source);
    let expected = reference::analyze_actions(&model, STATES);
    let found = rprob::analyze_safety(&model, STATES)
        .unwrap_or_else(|error| panic!("{error}\n{source}"))
        .report;
    assert_eq!(found.scope, expected.scope, "{source}");
    assert_eq!(found.declarations, expected.declarations, "{source}");
    assert_eq!(found.enabled, expected.enabled, "{source}");
    let mut outcomes = vec![
        (idealis_model::SCOPE.to_owned(), expected.scope),
        (
            idealis_model::DECLARATIONS.to_owned(),
            expected.declarations,
        ),
    ];
    for verdict in &expected.verdicts {
        let name = &verdict.check;
        let asked = (found.verdicts.iter()).find(|found| found.check == *name);
        let outcome = asked.map_or_else(
            || {
                let mut report = rprob::always_reachable(&model, name, STATES).unwrap();
                assert_eq!(
                    report.trapped.remove(name),
                    expected.trapped.get(name).cloned()
                );
                report.verdicts[0].outcome
            },
            |found| found.outcome,
        );
        assert_eq!(outcome, verdict.outcome, "{name} in {source}");
        outcomes.push((name.clone(), outcome));
    }
    for (name, outcome) in &outcomes {
        let ends = matches!(
            outcome,
            Outcome::Violated { .. } | Outcome::Reachable { .. }
        );
        if !ends || !has_witness(name) {
            continue;
        }
        let expected = steps(reference::witness(&model, name, STATES).unwrap().witness);
        let budget = SearchBudget::for_states(STATES);
        for found in [
            rprob::witness(&model, name, STATES).unwrap(),
            rprob::witness_with_budget(&model, name, budget).unwrap(),
        ] {
            assert_eq!(found.outcome, *outcome, "{name}");
            assert_eq!(steps(found.witness), expected, "{name} in {source}");
        }
    }
    outcomes
}

fn outcome(outcomes: &[(String, Outcome)], name: &str) -> Outcome {
    outcomes.iter().find(|(found, _)| found == name).unwrap().1
}

/// Three numbers in 0..105, none of which has a bit.
#[test]
fn numbers_of_a_wide_scope_are_counted_and_compared() {
    let shop = agreed(
        "model Shop {
  entity Digit = 0..9
  var gold: one Nat
  var hp: one Nat
  var potions: one Nat
  init { gold = 0, hp = 100, potions = 0 }
  behavior earn() { guard { gold < 100, hp > 5 } update { gold = gold + 5, hp = hp - 5 } }
  behavior buy() { guard { gold >= 10, potions < 9 } update { gold = gold - 10, potions = potions + 1 } }
  behavior drink() { guard { potions > 0, hp <= 90 } update { potions = potions - 1, hp = hp + 10 } }
  behavior sell() { guard { potions > 0, gold <= 95 } update { potions = potions - 1, gold = gold + 5 } }
  invariant Alive { hp > 0 }
  invariant Rich { gold + 10 * potions < 60 }
  reachable Spent { gold = 0, potions = 3 }
  transition Fair { after(gold) - before(gold) <= 5 }
  always reachable Full { hp = 100 }
  always reachable Holds(n: Digit) { potions = n }
  scope Int = 0..105
}",
    );
    assert_eq!(outcome(&shop, "Alive"), Outcome::Holds);
    assert_eq!(outcome(&shop, "Full"), Outcome::Violated { depth: 4 });
}

/// A number for each of three tanks: 66 pairs of a tank and a number.
#[test]
fn a_number_of_each_atom_is_one_row() {
    let source = |top: usize, last: usize| {
        format!(
            "model Tanks {{
  entity Tank {{ A, B, C }}
  var level: Tank -> one Nat
  init {{ all t: Tank | t.level = 0 }}
  behavior fill(t: Tank) {{ guard {{ t.level < {top} }} update {{ level[t] = t.level + 1 }} }}
  behavior drain(t: Tank) {{ guard {{ t.level > 0 }} update {{ level[t] = t.level - 1 }} }}
  invariant Low {{ all t: Tank | t.level <= {last} }}
  invariant Sum {{ sum(t: Tank | t.level) < 20 }}
  invariant Even {{ A.level = B.level or C.level < 2 }}
  reachable Highest {{ max(Tank.level) = 3, min(Tank.level) = 2 }}
  always reachable Fills(t: Tank, to: Nat) {{ t.level = to }}
  scope Int = 0..{last}
}}"
        )
    };
    let tanks = agreed(&source(7, 21));
    assert_eq!(outcome(&tanks, "Low"), Outcome::Holds);
    assert_eq!(outcome(&tanks, "Sum"), Outcome::Violated { depth: 20 });
    // No tank is filled to 8.
    assert_eq!(outcome(&tanks, "Fills"), Outcome::Violated { depth: 0 });
    // The reference evaluator gives up on this one.
    let model = parse(&source(30, 30));
    let report = rprob::always_reachable(&model, "Fills", STATES).unwrap();
    assert_eq!(report.verdicts[0].outcome, Outcome::Holds);
}

/// A number may be missing, below zero, or outside its sort.
#[test]
fn a_number_is_missing_or_leaves_its_sort() {
    let model = |update: &str| {
        format!(
            "model Debt {{
  enum Who = A | B
  var owed: lone Int
  var held: Who -> lone Nat
  var spare: one Nat
  init {{ no owed, no held, spare = 2 }}
  behavior lend(w: Who) {{ guard {{ no w.held, spare > 0 }} update {{ held[w] = spare, spare = spare - 1 }} }}
  behavior owe() {{ guard {{ no owed }} update {{ owed = 0 - spare }} }}
  behavior more() {{ guard {{ some owed, owed > -31 }} update {{ owed = owed - 9 }} }}
  behavior clear(w: Who) {{ guard {{ some w.held, some owed }} update {{ held = withoutKeys(held, w), owed = none }} }}
  behavior step() {{ guard {{ owed = -11 }} update {{ {update} }} }}
  invariant Paid {{ some owed implies owed > -30 }}
  invariant Never {{ owed != -38 }}
  invariant Same {{ A.held = B.held }}
  invariant Both {{ no A.held or no B.held or A.held != B.held }}
  reachable Two {{ #held = 2, some held }}
  transition Keeps {{ before(some A.held) implies after(some A.held) }}
  always reachable Free {{ no held, no owed }}
  scope Int = -40..40
}}"
        )
    };
    for (update, declarations, scope) in [
        ("spare = 9", false, false),
        ("spare = 0 - 1", false, true),
        ("spare = 41", false, true),
        ("spare = owed", false, true),
        ("spare = none", true, false),
        ("held = held + (A -> 9)", true, false),
        ("held = held ++ (A -> 40)", false, false),
        ("held = (A -> 1) ++ (B -> (spare + 39))", false, true),
        ("held = map(w: Who | spare + 1)", false, false),
    ] {
        let outcomes = agreed(&model(update));
        let broken = |name| matches!(outcome(&outcomes, name), Outcome::Violated { .. });
        assert_eq!(
            broken(idealis_model::DECLARATIONS),
            declarations,
            "{update}"
        );
        assert_eq!(broken(idealis_model::SCOPE), scope, "{update}");
    }
}

/// The atoms of a range sort stay keys, and are read as numbers.
#[test]
fn a_range_sort_is_a_key_and_a_number() {
    let model = |update: &str, claims: &[&str]| {
        let claims = invariants(claims);
        format!(
            "model Bench {{
  entity Slot = 1..4
  entity Level = 0..70
  enum Kind = Sword | Bow
  var at: one Slot
  var picked: one Nat
  var hp: Slot -> one Nat
  var item: Slot -> lone Kind
  var next: Slot -> lone Slot
  var level: one Level
  init {{ at = 2, picked = 0, hp = Slot -> 50, no item, no next, level = 69 }}
  behavior move(s: Slot) {{ guard {{ s != at, #item < 2 }} update {{ at = s }} }}
  behavior hit(s: Slot) {{ guard {{ s.hp > 49, s = at, s in {{2, 4}} }} update {{ hp[s] = s.hp - 1 }} }}
  behavior take() {{ guard {{ no at.item, #item < 2 }} update {{ item[at] = Bow }} }}
  behavior pick(n: 1..3) {{ guard {{ picked = 0 }} update {{ picked = n }} }}
  behavior last() {{ guard {{ at = 4, picked = 3 }} update {{ {update} }} }}
  {claims}reachable Moved {{ at + picked = 7, 4.hp = 49 }}
  always reachable Back(s: Slot) {{ at = s }}
  scope Int = 0..80
}}"
        )
    };
    let claims = [
        "all s: Slot | s > 2 implies s.hp > 49",
        "2.hp = 50 or no 2.item",
        "some picked.hp implies picked.hp = 50",
        "picked in Slot implies no picked.item",
        "picked in {0, 1, at}",
        "all n: Slot.hp | n in 49..50",
        "no select(s: Slot | s.hp < 50)",
        "hp = Slot -> 50 or hp = (Slot -> 50) ++ (at -> 49)",
        "hp.50 = select(s: Slot | s != at) or no item",
        "keys(item) in {2, at}",
        "item = (2 -> Bow) or no item",
    ];
    agreed_on(&model("picked = 0", &claims), is_varied);
    for (update, claim) in [
        ("level = level + 1", "level < 70"),
        ("level = level + 2", "level < 70"),
        ("level = picked", "level > at"),
        ("next[at] = picked", "some 4.next implies 4.next = 3"),
        ("next = next + (3 -> at)", "no next.4"),
        (
            "next = next + (at -> (picked + 1))",
            "all s: keys(next) | s.next = s",
        ),
        ("next = next + (at -> (picked + 2))", "no next"),
        ("next[picked] = 1", "keys(next) = none"),
        ("item[picked] = Sword", "all s: Slot | s.item != Sword"),
        ("at = picked + 2", "at < 5"),
        ("hp[picked] = 80", "80 not in Slot.hp"),
        ("hp[picked] = 81", "80 not in Slot.hp"),
        ("at = max(select(s: Slot | s < 3 and s.hp > 49))", "at != 1"),
    ] {
        agreed_on(&model(update, &[claim]), is_varied);
    }
}

/// Numbers inside a record and a sequence.
#[test]
fn records_and_sequences_hold_wide_numbers() {
    let model = |update: &str, claims: &[&str]| {
        let claims = invariants(claims);
        format!(
            "model Ward {{
  enum Kind = Orc | Elf
  entity Row = 1..3
  entity Seen = 66..68
  data Unit = {{ kind: Kind, hp: Nat, row: Row }}
  sequence Log = Nat, max = 2
  var lead: one Unit
  var other: lone Unit
  var team: Row -> lone Unit
  var log: one Log
  init {{ lead = Unit {{ kind: Orc, hp: 68, row: 2 }}, no other, no team, log = Log[] }}
  behavior hit(n: 1..2) {{ guard {{ lead.hp > 66 }} update {{ lead = lead with {{ hp: lead.hp - n }} }} }}
  behavior note() {{ guard {{ len(log) < 2 }} update {{ log = append(log, lead.hp) }} }}
  behavior copy() {{ guard {{ no other, len(log) = 1 }} update {{ other = lead }} }}
  behavior place(r: Row) {{ guard {{ no r.team, some other, r != 1 }} update {{ team[r] = lead with {{ row: r }}, other = none }} }}
  behavior last() {{ guard {{ lead.hp = 66, len(log) = 2 }} update {{ {update} }} }}
  {claims}reachable Two {{ #team = 1, log = Log[68, 67] }}
  always reachable Noted(n: Seen) {{ n in elements(log) }}
  scope Int = 0..75
}}"
        )
    };
    let claims = [
        "lead.hp > 65",
        "all n: elements(log) | n >= lead.hp",
        "len(log) > 0 implies at(log, 0) = 68",
        "other != Unit { kind: Orc, hp: 67, row: 2 }",
        "some other implies other.hp = lead.hp",
        "Row.team.hp in 68..70",
        "all r: Row | some r.team implies r.team.row != 3",
        "#Row.team.hp + #team < 4",
    ];
    agreed_on(&model("log = tail(log)", &claims), is_varied);
    for (update, claim) in [
        ("lead = lead with { hp: lead.hp + 9 }", "lead.hp < 75"),
        ("lead = lead with { hp: lead.hp + 10 }", "lead.hp < 75"),
        ("lead = lead with { row: lead.row + 1 }", "lead.row = 2"),
        ("lead = lead with { row: lead.row + 2 }", "lead.row = 2"),
        (
            "log = removeAll(log, lead.hp)",
            "lead.hp in elements(log) or len(log) != 1",
        ),
        (
            "log = removeAll(log, lead.hp + 1)",
            "len(log) != 1 or at(log, 0) != 66",
        ),
        ("log = Log[lead.hp + 9]", "75 not in elements(log)"),
        ("log = Log[lead.hp + 10]", "75 not in elements(log)"),
    ] {
        agreed_on(&model(update, &[claim]), is_varied);
    }
}

/// The `where` of a record is kept, whatever its numbers are.
#[test]
fn a_record_with_wide_numbers_keeps_its_condition() {
    for (update, broken) in [
        ("sick = Sick { hp: 2, max: n }", false),
        ("sick = Sick { hp: 3, max: sick.max }", true),
        ("sick = sick with { max: n - 68 }", true),
    ] {
        let outcomes = agreed(&format!(
            "model Ward {{
  entity Low = 0..3
  data Sick = {{ hp: Low, max: Nat }} where {{ hp < max }}
  var sick: one Sick
  var n: one Nat
  init {{ sick = Sick {{ hp: 1, max: 3 }}, n = 69 }}
  behavior rest() {{ guard {{ sick.max = 3 }} update {{ {update}, n = 70 }} }}
  invariant Same {{ sick.max - sick.hp < n }}
  scope Int = 0..70
}}"
        ));
        let declarations = outcome(&outcomes, idealis_model::DECLARATIONS);
        assert_eq!(declarations != Outcome::Holds, broken, "{update}");
    }
}

/// Parameters, quantifiers and selections over the integers themselves.
#[test]
fn a_variable_ranges_over_a_wide_scope() {
    let outcomes = agreed(
        "model Dial {
  entity Bit = 0..1
  var n: one Nat
  var m: one Int
  init { n = 0, m = 0 }
  behavior turn(to: Nat) { guard { to = n + 7 or to = 0 } update { n = to } }
  behavior copy(by: -1..1) { guard { m + by < 3, m + by > -3 } update { m = m + by } }
  behavior back() { guard { n > 9, some select(k: Nat | k > n - 9 and k < n) }
    update { n = choose(k: Nat | k > n - 9 and k < n) + 1 } }
  invariant Sevens { some k: 0..10 | n = 7 * k }
  invariant Above { all k: Nat | k > n implies k != 70 }
  invariant Selected { select(k: Nat | k > n and k < n + 3) = {n + 1, n + 2} or n = 70 }
  invariant Most { max(select(k: Nat | k <= n)) = n }
  invariant Pair { n in {0, 7, 14, 70} or m in -2..1 }
  always reachable Dials(k: Nat) { n = k }
  always reachable Turns(k: Int, j: Bit) { n + m = k + j }
  scope Int = -3..75
}",
    );
    assert_eq!(outcome(&outcomes, "Sevens"), Outcome::Holds);
    assert_eq!(outcome(&outcomes, "Dials"), Outcome::Violated { depth: 0 });
}

/// The same answers, whether the integers have bits or not.
#[test]
fn liveness_does_not_depend_on_the_scope() {
    let source = |last: usize| {
        format!(
            "model Boil {{
  entity Pot {{ A, B }}
  entity Few = 1..2
  var heat: Pot -> one Nat
  var fire: one Nat
  init {{ heat = Pot -> 0, fire = 2 }}
  behavior warm(p: Pot) {{ guard {{ p.heat < fire }} update {{ heat[p] = p.heat + 1 }} }}
  behavior cool(p: Pot) {{ guard {{ p.heat = 3 }} update {{ heat[p] = 0 }} }}
  behavior stoke(to: 2..3) {{ guard {{ to > fire }} update {{ fire = to }} }}
  eventually Hot with {{ strong warm }} {{ max(Pot.heat) = 2 }}
  eventually Both with {{ strong warm(*) }} {{ all p: Pot | p.heat >= 2 }}
  eventually Never with {{ weak warm }} {{ B.heat = 3 }}
  leads_to Rises(p: Pot, n: Few) with {{ strong warm(*), weak stoke }} {{ p.heat = n }} {{ p.heat > n }}
  scope Int = 0..{last}
}}"
        )
    };
    for name in ["Hot", "Both", "Never", "Rises"] {
        let answers = [3, 90].map(|last| {
            let model = parse(&source(last));
            match rprob::temporal_witness(&model, name, STATES).unwrap() {
                rprob::TemporalOutcome::Holds => None,
                rprob::TemporalOutcome::Violated(trace) => {
                    Some((steps(Some(trace.witness)), trace.stutters, trace.loop_start))
                }
                _ => panic!("{name}"),
            }
        });
        assert_eq!(answers[0], answers[1], "{name}");
        assert_eq!(
            answers[0].is_none(),
            matches!(name, "Hot" | "Rises"),
            "{name}"
        );
    }
}

/// What needs a bit for each integer is still refused, with the reason.
#[test]
fn a_set_of_wide_integers_is_refused() {
    for (declared, reason) in [
        ("var seen: set Nat", "seen: a set of integers"),
        (
            "data Hit = { by: Nat, last: Nat }\n  var hits: set Hit",
            "hits: a set of Hit, which holds integers,",
        ),
        (
            "enum Kind = Orc | Elf\n  data Place = { kind: Kind, at: Nat }\n  \
             var back: Place -> lone Kind",
            "back: Place, which holds integers, as keys",
        ),
        (
            "variant Box = Full(Nat) | Empty\n  var box: lone Box",
            "Full: integers in a variant",
        ),
    ] {
        let name = declared.rsplit("var ").next().unwrap();
        let name = name.split(':').next().unwrap();
        let source = format!(
            "model Seen {{\n  {declared}\n  var n: one Nat\n  init {{ no {name}, n = 0 }}\n  \
             behavior next() {{ guard {{ n < 60 }} update {{ n = n + 1 }} }}\n  \
             invariant Low {{ n < 50 }}\n  scope Int = 0..80\n}}"
        );
        let error = rprob::safety_support(&parse(&source))
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{error}");
        assert!(error.contains("0..80"), "{error}");
    }
}

/// An argument of the wide type is found in the order of its values.
#[test]
fn an_argument_keeps_its_number() {
    let model = parse(
        "model Set {
  var n: one Nat
  var m: one Nat
  init { n = 0, m = 0 }
  behavior both(a: Nat, b: Nat) { guard { a > 98, b < 2, b > 0 } update { n = a, m = b } }
  reachable Both { n = 100, m = 1 }
  scope Int = 0..100
}",
    );
    let found = rprob::witness(&model, "Both", 1_000).unwrap();
    assert_eq!(
        found.witness.unwrap().commands[0].args,
        [
            ("a".to_owned(), Data::Int(100)),
            ("b".to_owned(), Data::Int(1))
        ]
    );
}

/// Rows whose numbers `init` fixes are not enumerated: three of 0..100 have
/// 101 * 101 * 101 candidates.
#[test]
fn the_first_numbers_of_rows_are_known() {
    let source = |init: &str, mult: &str| {
        format!(
            "model Guards {{
  entity Unit {{ A, B, C }}
  rel full: Unit -> one Nat
  var hp: Unit -> {mult} Nat
  fact {{ all u: Unit | u.full = 99 }}
  init {{ {init} }}
  behavior hit(u: Unit) {{ guard {{ some u.hp, u.hp > 98 }} update {{ hp[u] = u.hp - 1 }} }}
  behavior fall(u: Unit) {{ guard {{ u.hp = 98 }} update {{ hp[u] = none }} }}
  reachable Lowest {{ all u: Unit | u.hp = 98 }}
  invariant Claim {{ all u: Unit | some u.hp implies u.hp <= u.full }}
  scope Int = 0..100
}}"
        )
    };
    let check = |init, mult| {
        let model = parse(&source(init, mult));
        let report = rprob::analyze_safety(&model, STATES).unwrap().report;
        (report.verdicts.iter().map(|verdict| verdict.outcome)).collect::<Vec<_>>()
    };
    let reachable = Outcome::Reachable { depth: 3 };
    let violated = Outcome::Violated { depth: 0 };
    let all = check("all u: Unit | u.hp = 99", "lone");
    assert_eq!(all, [reachable, Outcome::Holds]);
    // One row is open, and one that has no number.
    let open = check("A.hp = 99, no B.hp", "lone");
    assert_eq!(open, [Outcome::Unreachable, violated]);
    // No first state: a key has two numbers, or none where it needs one.
    let empty = [Outcome::Empty; 2];
    assert_eq!(
        check("A.hp = 99, A.hp = 98, B.hp = 1, C.hp = 1", "lone"),
        empty
    );
    assert_eq!(check("A.hp = 99, B.hp = 1, no C.hp", "one"), empty);
}
