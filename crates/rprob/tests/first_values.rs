//! First values that `init` or a fact gives by an expression (#500), next to
//! the reference evaluator's answers.
mod support;
use idealis_model::{Limit, reference::Outcome};
use support::{agreed, invariants, parse};

/// The storages of a model: a bit for each integer, for which the pairs of a
/// small scope are enough or not, a number for each, and, with a set of
/// integers, no other than the bits.
const STORAGES: [(&str, bool); 5] = [
    ("0..8", false),
    ("0..40", false),
    ("0..40", true),
    ("0..63", true),
    ("0..90", false),
];

/// A relation whose first value is `rows`, where `size` is 1.
fn walk(scope: &str, more: bool, rows: &str) -> String {
    let (bag, first, step) = match more {
        true => ("var bag: set Int", "bag = {1},", ", bag = {at}"),
        false => ("", "", ""),
    };
    let claims = invariants(&["#next < 2", "at.next.from = 1", "2.next = {}"]);
    format!(
        "data Note = {{ from: Tile, loud: Int }}
model Walk {{
  entity Tile = 1..5
  scope Int = {scope}
  var at: one Tile
  var size: one Int
  var next: Tile -> lone Note
  {bag}
  init {{ at = 1, size = 1, {first} next = {rows} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{ at = t{step} }}
  }}
  {claims}
}}"
    )
}

/// The value that `init` gives is computed, and not looked for among all that
/// the relation may have.
#[test]
fn an_extremum_in_a_first_value_is_computed() {
    let (a, b) = (
        "Note { from: max({size, 1}), loud: 1 }",
        "Note { from: 3, loud: min({size + 2, 9}) }",
    );
    for rows in [
        "({1} -> A) ++ ({2} -> B)",
        "({2} -> B) ++ ({1} -> A)",
        "({1} -> A) + ({2} -> B)",
        "withoutKeys({1, 2} -> A, 1)",
        "({1, 2} -> A) - (1 -> B)",
        "({1, 2} -> A) & (1 -> A)",
        "(if { size > 1 } then {1} else {2}) -> A",
        "map(k: {1, 2} | A)",
    ] {
        let rows = rows.replace('A', a).replace('B', b);
        let ask = |(scope, more): (&str, bool)| agreed(&walk(scope, more, &rows));
        let answers = STORAGES.map(ask);
        assert!(answers.iter().all(|own| *own == answers[0]), "{rows}");
        let declarations = support::outcome(&answers[0], idealis_model::DECLARATIONS);
        assert_eq!(declarations, Outcome::Holds, "{rows}");
    }
}

/// The set of `min` is computed once, and not for each integer of the scope,
/// which would exceed the lowering limit in the widest one (#503).
#[test]
fn a_first_value_is_the_extremum_of_a_range() {
    for size in [
        "min({3} + (5..5))",
        "max({3} + (0..2))",
        "min({3} + (max({4} + (0..2))..5))",
    ] {
        let ask = |(scope, more): (&str, bool)| {
            agreed(&walk(scope, more, "{}").replace("size = 1", &format!("size = {size}")))
        };
        let answers = STORAGES.map(ask);
        assert!(answers.iter().all(|own| *own == answers[0]), "{size}");
        let declarations = support::outcome(&answers[0], idealis_model::DECLARATIONS);
        assert_eq!(declarations, Outcome::Holds, "{size}");
    }
}

/// `walk` with other constraints in `init`, and one for a configured relation.
fn configured(more: bool, fact: &str, init: &str) -> String {
    walk("0..40", more, "{}")
        .replace(
            "  var at: one Tile",
            &format!("  rel base: Tile -> lone Note\n  fact {{ {fact} }}\n  var at: one Tile"),
        )
        .replace("size = 1,", "")
        .replacen("next = {}", init, 1)
}

/// The equation that gives a value is not tested again, and every other
/// constraint is.
#[test]
fn only_the_constraint_that_gives_a_first_value_is_true_of_it() {
    let (a, b) = (
        "1 -> Note { from: max({size, 1}), loud: 1 }",
        "1 -> Note { from: 3, loud: 1 }",
    );
    for (init, outcome) in [
        ("size = 1, next = A", Outcome::Holds),
        ("size = 1, A = next", Outcome::Holds),
        ("size = 1, next = A, size > 0", Outcome::Holds),
        ("size = 1, next = A, next = next", Outcome::Holds),
        (
            "size = 1, next = A, next = 1 -> Note { from: 1, loud: 1 }",
            Outcome::Holds,
        ),
        ("size = 1, next = A, next = B", Outcome::Empty),
        ("size = 1, next = B, next = A", Outcome::Empty),
        ("size = 1, next = A, size = 2", Outcome::Empty),
        ("size = 2, next = A, size = 1", Outcome::Empty),
        ("size = 1, next = A, no next", Outcome::Empty),
        ("size = 7, next = A", Outcome::Empty),
        ("size = 1, next = base, base = A", Outcome::Empty),
        ("size = 3, next = base, base = A", Outcome::Holds),
        ("size = 3, base = next, next = A", Outcome::Holds),
    ] {
        let init = init.replace('A', a).replace('B', b);
        for more in [false, true] {
            let answers = agreed(&configured(more, &format!("base = {b}"), &init));
            let declarations = support::outcome(&answers, idealis_model::DECLARATIONS);
            assert_eq!(declarations, outcome, "{init}");
        }
    }
}

/// A configured value is computed in the same way.
#[test]
fn an_extremum_in_a_configured_value_is_computed() {
    let a = "Note { from: max({1, 2}), loud: 1 }";
    for (fact, outcome) in [
        ("base = (1 -> A) ++ 2 -> A", Outcome::Holds),
        ("base = withoutKeys({1, 2} -> A, 1)", Outcome::Holds),
        ("base = 1 -> A, no base", Outcome::Empty),
        (
            "base = 1 -> Note { from: max({1, 6}), loud: 1 }",
            Outcome::Empty,
        ),
    ] {
        for more in [false, true] {
            let source = configured(more, &fact.replace('A', a), "size = 1, next = base");
            let declarations = support::outcome(&agreed(&source), idealis_model::DECLARATIONS);
            assert_eq!(declarations, outcome, "{fact}");
        }
    }
}

/// The refusal of a value says which relation has it, and that a larger limit
/// may allow it where that is so.
#[test]
fn a_first_value_that_is_not_read_is_refused() {
    let refusal = |scope, more, size: &str, lowering: Option<usize>| {
        let source = walk(scope, more, "{}").replace("size = 1", &format!("size = {size}"));
        let mut model = parse(&source);
        if let Some(most) = lowering {
            model.limits.set(Limit::Lowering, most).unwrap();
        }
        rprob::analyze_safety(&model, support::STATES)
            .map(|_| ())
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        refusal("0..20", false, "max(union({at - 3}, Tile))", None),
        "size: expected a scalar integer expression"
    );
    let parts: Vec<_> = (3..46).map(|part| format!("({part}..{part})")).collect();
    let long = format!("min({{3}} + {})", parts.join(" + "));
    let limited = refusal("0..63", true, &long, Some(200));
    let expected = "size: parameter and quantifier expansion exceeds the lowering limit";
    assert!(limited.starts_with(expected), "{limited}");
}

/// Constraints that each give a value leave no first state where they give
/// different ones, also where they give one to every variable.
#[test]
fn first_values_that_differ_leave_no_state() {
    for (init, outcome) in [
        ("size = 0, size = 1", Outcome::Empty),
        ("size = 1, size = 0", Outcome::Empty),
        ("size = 1, 1 = size, size = 1", Outcome::Holds),
        ("size = 0, open = {1}, open = {2}", Outcome::Empty),
        ("size = 0, open = {1}, no open", Outcome::Empty),
        ("size = 0, no open, open = {}", Outcome::Holds),
        ("size = 0, next = 1 -> 2, next = 1 -> 3", Outcome::Empty),
        ("size = 2, next = 1 -> size, next = 1 -> 3", Outcome::Empty),
        ("size = 3, next = 1 -> size, next = 1 -> 3", Outcome::Holds),
        (
            "size = 0, next = map(k: Tile | 1), next = map(k: Tile | 3)",
            Outcome::Empty,
        ),
        (
            "size = 0, next = map(k: Tile | 1), next = Tile -> 1",
            Outcome::Holds,
        ),
        ("size = base, size = 1", Outcome::Empty),
        ("size = 1, size = base", Outcome::Empty),
        ("size = 2, size = base", Outcome::Holds),
    ] {
        for scope in ["0..4", "0..40", "0..90"] {
            let source = format!(
                "model Fixed {{\n  entity Tile = 1..3\n  scope Int = {scope}\n  rel base: one Int\n  \
                 fact {{ base = 2 }}\n  var size: one Int\n{}{}  init {{ {init} }}\n  \
                 behavior stay() {{ update {{ size = size }} }}\n}}",
                if init.contains("open") {
                    "  var open: set Tile\n"
                } else {
                    ""
                },
                if init.contains("next") {
                    "  var next: Tile -> lone Int\n"
                } else {
                    ""
                },
            );
            let declarations = support::outcome(&agreed(&source), idealis_model::DECLARATIONS);
            assert_eq!(declarations, outcome, "{init}");
        }
    }
}
