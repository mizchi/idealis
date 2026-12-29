//! Rows that a step computes and stores in a relation, in a scope where an
//! integer has a bit of its own (#498), next to the reference evaluator's
//! answers.
mod support;
use idealis_model::reference::Outcome;
use support::{agreed, invariants, outcome};

/// A step stores `rows` in a relation of `shape`. `more` declares a set of
/// integers, for which no storage but that of a bit for each integer is used.
fn walk(scope: &str, shape: &str, rows: &str, more: bool) -> String {
    let (bag, first, step) = match more {
        true => ("var bag: set Int", ", bag = {1}", ", bag = {at}"),
        false => ("", "", ""),
    };
    let claims = invariants(&["#next < 2", "at > 2 implies some next", "at not in at.next"]);
    format!(
        "model Walk {{
  entity Tile = 1..5
  scope Int = {scope}
  var at: one Tile
  var next: {shape}
  {bag}
  init {{ at = 1, next = {{}}{first} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{ at = t, next = {rows}{step} }}
  }}
  {claims}
}}"
    )
}

/// The answers, which are the same with and without a set of integers and in
/// each scope.
fn answers(shape: &str, rows: &str) -> Vec<(String, Outcome)> {
    let ask = |scope, more| agreed(&walk(scope, shape, rows, more));
    let answers = ask("0..6", true);
    assert_eq!(answers, ask("0..6", false), "{rows}");
    assert_eq!(answers, ask("0..30", false), "{rows}");
    answers
}

/// A stored key that its sort lacks breaks the declaration.
#[test]
fn a_computed_key_outside_its_sort_is_stored() {
    for (rows, depth) in [
        ("{at + 3} -> at", 3),
        ("next + {at + 3} -> at", 3),
        ("next ++ (at + 3) -> at", 3),
        ("next ++ {at - 1, at + 3} -> at", 1),
        ("(at..at + 2) -> at", 4),
        ("map(k: {at + 3} | at)", 3),
        ("map(k: at..at + 2 | at)", 4),
        ("map(k: at..at + 2 | k)", 4),
        ("next + map(k: {at + 3} | at)", 3),
        ("next ++ map(k: at..at + 2 | at)", 4),
        ("if { at > 2 } then map(k: {at + 3} | at) else next", 3),
        ("map(k: {at + 3} | at) + (at + 1) -> 1", 3),
        ("map(k: {at + 3} | at) ++ {}", 3),
        (
            "(map(k: {at + 3} | at) + 1 -> 9) & map(k: {at + 3} | at)",
            3,
        ),
    ] {
        for shape in ["Tile -> lone Tile", "Tile -> set Tile"] {
            let answers = answers(shape, rows);
            let declarations = outcome(&answers, idealis_model::DECLARATIONS);
            assert_eq!(declarations, Outcome::Violated { depth }, "{rows}");
        }
    }
}

/// A key that no row has when it is stored is not one of the relation.
#[test]
fn a_row_that_is_not_stored_may_have_any_key() {
    for rows in [
        "{at + 1} -> at",
        "{at, at + 1} -> at",
        "({at + 3} & Tile) -> at",
        "((at..at + 2) & Tile) -> at",
        "(if { at < 3 } then {at + 3} else {}) -> at",
        "map(k: {at + 3} & Tile | at)",
        "map(k: {at + 3} | {at} & {1})",
        "map(k: at..at + 2 | if { k < 6 } then {at} else {})",
        "map(k: {at + 3} | at) & next",
        "next - map(k: {at + 3} | at)",
        "withoutKeys(map(k: at..at + 2 | at), at + 1..9)",
        "map(k: {at + 3} | {at} & {6}) ++ at -> at",
    ] {
        for shape in ["Tile -> lone Tile", "Tile -> set Tile"] {
            let answers = answers(shape, rows);
            let declarations = outcome(&answers, idealis_model::DECLARATIONS);
            assert_eq!(declarations, Outcome::Holds, "{rows}");
        }
    }
}

/// A step stores `rows` in a relation of `shape` next to `kept`, a relation of
/// the same shape.
fn board(scope: &str, shape: &str, rows: &str, more: bool) -> String {
    let (bag, first, step) = match more {
        true => ("var bag: set Int", ", bag = {1}", ", bag = {at}"),
        false => ("", "", ""),
    };
    let claims = invariants(&["#next < 2", "at > 2 implies some next", "next != kept"]);
    format!(
        "enum Color = Blue | Red
data Spot = {{ x: Tile, y: Color }}
data Note = {{ from: Int, y: Color }}
enum Level = A | B
data Grade = {{ oral: Level, points: Int }}
sequence Route = Int, max = 2
model Board {{
  entity Tile = 1..5
  scope Int = {scope}
  var at: one Tile
  var next: {shape}
  var kept: {shape}
  var best: Color -> lone Grade
  {bag}
  init {{ at = 1, next = {{}}, kept = {{}}, best = {{}}{first} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{
      at = t, kept = next, next = {rows}
      best = best ++ (if {{ at > 1 }} then Blue else Red) -> Grade {{ oral: A, points: at + 1 }}{step}
    }}
  }}
  {claims}
}}"
    )
}

/// What becomes of the declarations, which each storage answers alike.
fn declarations(shape: &str, rows: &str, scopes: &[(&str, bool)]) -> Outcome {
    let ask = |&(scope, more): &(&str, bool)| agreed(&board(scope, shape, rows, more));
    let answers: Vec<_> = scopes.iter().map(ask).collect();
    assert!(answers.iter().all(|own| *own == answers[0]), "{rows}");
    outcome(&answers[0], idealis_model::DECLARATIONS)
}

/// A field of a range sort that the key's integer leaves breaks the
/// declaration, and an integer field that leaves the scope ends the search.
#[test]
fn a_computed_record_is_a_key() {
    let scopes = [("0..7", false), ("0..7", true)];
    for (rows, outcome) in [
        (
            "map(k: {Spot { x: at + 3, y: Red }} | at)",
            Outcome::Violated { depth: 3 },
        ),
        (
            "kept ++ map(k: {Spot { x: at + 3, y: Red }} | k.x - 3)",
            Outcome::Violated { depth: 3 },
        ),
        (
            "withoutKeys(next, {Spot { x: at + 3, y: Red }}) + Spot { x: at, y: Blue } -> at",
            Outcome::Holds,
        ),
        (
            "next ++ (map(k: {Spot { x: at, y: Red }} | at) + kept & next)",
            Outcome::Holds,
        ),
    ] {
        for shape in ["Spot -> lone Int", "Spot -> lone Tile"] {
            assert_eq!(declarations(shape, rows, &scopes), outcome, "{rows}");
        }
    }
    for (rows, outcome) in [
        (
            "map(k: {Note { from: at + 4, y: Red }} | at)",
            Outcome::Unknown,
        ),
        (
            "map(k: {Note { from: at + 3, y: Red }} | k.from - 3)",
            Outcome::Holds,
        ),
        (
            "withoutKeys(next, {Note { from: at + 4, y: Red }})",
            Outcome::Holds,
        ),
    ] {
        for shape in ["Note -> lone Int", "Note -> lone Tile"] {
            assert_eq!(declarations(shape, rows, &scopes), outcome, "{rows}");
        }
    }
}

/// Rows of numbered values are stored in any scope.
#[test]
fn a_gathered_value_without_a_bit_is_stored() {
    let scopes = [("0..7", false), ("0..7", true), ("0..40", false)];
    for (shape, rows, outcome) in [
        (
            "Tile -> lone Grade",
            "map(k: at..at + 2 | Grade { oral: B, points: at + 1 })",
            Outcome::Violated { depth: 4 },
        ),
        (
            "Tile -> lone Grade",
            "next ++ map(k: {at + 3} & Tile | Grade { oral: B, points: k })",
            Outcome::Holds,
        ),
        (
            "Tile -> lone Route",
            "map(k: at..at + 1 | append(Route[at], k))",
            Outcome::Holds,
        ),
        ("Color -> lone Level", "best.oral", Outcome::Holds),
        (
            "Color -> lone Level",
            "best.oral ++ Red -> B",
            Outcome::Holds,
        ),
        ("Color -> lone Int", "best.points", Outcome::Holds),
        (
            "Color -> lone Tile",
            "best.points + Blue -> 2",
            Outcome::Violated { depth: 3 },
        ),
    ] {
        assert_eq!(declarations(shape, rows, &scopes), outcome, "{rows}");
    }
}

/// Rows that meet give a key the values of both, which is not one integer.
#[test]
fn integers_of_rows_that_meet_break_the_declaration() {
    let scopes = [("0..7", true), ("0..40", false), ("0..40", true)];
    for rows in [
        "next + map(k: {Blue} | at + 1)",
        "map(k: {Blue} | at + 1) + {Blue} -> 1",
        "next + Blue -> (at + 1)",
    ] {
        for shape in ["Color -> lone Int", "Color -> lone Nat"] {
            let found = declarations(shape, rows, &scopes);
            assert!(
                matches!(found, Outcome::Violated { .. }),
                "{rows}: {found:?}"
            );
        }
    }
}

/// `balance` falls to -1 in two steps, which has an atom in the scope.
fn bank(others: &str, scope: &str, key: &str, rows: &str) -> String {
    format!(
        "{others}
data Place = {{ slot: Slot }}
data Mark = {{ slot: Slot, rank: Nat }} where {{ rank < 2 }}
model Bank {{
  entity Slot = 1..3
  scope Int = {scope}
  var balance: one Int
  var saved: {key} -> lone Nat
  init {{ balance = 1, saved = {{}} }}
  behavior spend() {{ guard {{ balance > -2 }} update {{ balance = balance - 1 }} }}
  behavior save(slot: Slot) {{ guard {{ saved = {{}} }} update {{ saved = {rows} }} }}
  invariant Few {{ #saved < 3 }}
}}"
    )
}

/// A negative integer of the scope is no value of `Nat`, so a step that stores
/// it leaves the scope, whether the rows have a bit for each pair or for each
/// value of a key (#506).
#[test]
fn a_negative_integer_in_a_row_of_nat_leaves_the_scope() {
    let place = "Place { slot: slot }";
    let mark = "Mark { slot: slot, rank: 1 }";
    for (key, own) in [("Slot", "slot"), ("Place", place), ("Mark", mark)] {
        for (rows, depth) in [
            (format!("{own} -> balance"), 3),
            (format!("saved ++ ({own} -> balance)"), 3),
            (format!("map(k: {{{own}}} | balance)"), 3),
            (
                format!("map(k: {{{own}}} | if {{ balance < 0 }} then balance else 1)"),
                3,
            ),
            (
                format!("if {{ balance < 0 }} then {own} -> balance else saved"),
                3,
            ),
            (format!("{own} -> (balance - 1)"), 2),
        ] {
            for others in ["", "enum Team = Red | Blue | Green"] {
                for scope in ["-2..4", "-2..9"] {
                    let answers = agreed(&bank(others, scope, key, &rows));
                    let left = outcome(&answers, idealis_model::SCOPE);
                    assert_eq!(left, Outcome::Violated { depth }, "{rows}");
                    let declarations = outcome(&answers, idealis_model::DECLARATIONS);
                    assert_eq!(declarations, Outcome::Unknown, "{rows}");
                }
            }
        }
    }
}

/// A row with a negative value leaves the scope also where its key is outside
/// its sort. Such a key alone breaks the declaration.
#[test]
fn a_negative_value_counts_before_a_key_outside_its_sort() {
    let broken = |depth| Outcome::Violated { depth };
    for others in ["", "enum Team = Red | Blue | Green"] {
        for (rows, declarations) in [
            ("(balance - 4) -> (balance - 2)", Outcome::Unknown),
            ("map(k: {balance - 4} | balance - 2)", Outcome::Unknown),
            (
                "saved ++ ((balance - 4) -> (balance - 2))",
                Outcome::Unknown,
            ),
            ("map(k: {balance - 2} | k)", Outcome::Unknown),
            ("saved ++ ((balance - 4) -> balance)", broken(1)),
            ("saved ++ ((balance + 7) -> balance)", broken(1)),
            ("map(k: {balance + slot} | 1)", broken(1)),
            ("map(k: {balance} | k)", broken(2)),
        ] {
            let answers = agreed(&bank(others, "-2..4", "Slot", rows));
            let own = outcome(&answers, idealis_model::DECLARATIONS);
            assert_eq!(own, declarations, "{rows}");
        }
    }
}
