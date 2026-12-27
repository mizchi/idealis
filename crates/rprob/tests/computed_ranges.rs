//! Ranges with computed ends as sets and as the domain of a binder (#496),
//! next to the reference evaluator's answers.
mod support;
use support::{STATES, agreed, invariants, parse};

/// Ranges that stay in `0..6`, as the sorts of what they read show.
const INSIDE: [&str; 9] = [
    "at - 1..at + 1",
    "at - 1..at",
    "max({at - 1, 1})..min({at + 1, 5})",
    "at / 2..at % 3 + 4",
    "7 - at - 1..at * 2 - at + 1",
    "if { at > 2 } then at - 2..at else at..at + 1",
    "note.from - 1..note.from + 1",
    "at + 1..at - 1",
    "min({at, note.from}) - 1..max({at, len(route)}) + 1",
];

/// Ranges that may leave it.
const OUTSIDE: [&str; 8] = [
    "size - 1..size + 1",
    "size..size + 2",
    "at..at + 2",
    "0..size + 7",
    "-2..size - 1",
    "note.loud - 1..note.loud + 1",
    "len(route) + 5..at + 6",
    "if { at > 2 } then size - 1..size else at - 1..at + 1",
];

fn walk(scope: &str, claims: &str) -> String {
    format!(
        "data Note = {{ from: Tile, loud: Int }}
sequence Route = Int, max = 2
model Walk {{
  entity Tile = 1..5
  scope Int = {scope}
  var at: one Tile
  var size: one Int
  var next: Tile -> lone Tile
  var route: one Route
  var note: one Note
  init {{ at = 1, size = 0, next = {{}}, route = Route[], note = Note {{ from: 1, loud: 1 }} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{
      at = t,
      size = size + 1,
      next = next ++ at -> t,
      route = if {{ len(route) < 2 }} then append(route, at) else Route[size],
      note = Note {{ from: at, loud: size }}
    }}
  }}
  {claims}
}}"
    )
}

/// Each place that reads a set, with a range in it.
fn questions(range: &str) -> Vec<String> {
    vec![
        format!("all t: {range} | t >= at - 1"),
        format!("some t: {range} | t > at"),
        format!("sum(t: {range} | t) = 3 * at"),
        format!("#select(t: {range} | t > at) = 1"),
        format!("#({range}) = 3"),
        format!("some ({range})"),
        format!("no ({range}) & {{at, size}}"),
        format!("keys(next) & ({range}) = keys(next)"),
        format!("(if {{ size = 0 }} then {{at, size}} else {range}) = {{at}}"),
        format!("({range}) & (size..at) = {{at}}"),
        format!("({range}) in 0..6"),
        format!("size in ({range})"),
        format!("#map(t: {range} | t) = 3"),
        format!("{{at}}.map(t: {range} | t * 2) = {{at * 2}}"),
        format!("all t: {range} | (Note {{ from: t, loud: at }}).from = t"),
        format!("len(removeAll(route, {range})) = 0"),
        format!("all s: {range} | all t: s - 1..s + 1 | t > size"),
        format!("(if {{ size > 1 }} then {range} else {{at}}) = {{at}}"),
        format!("({range}).next = {{at}}.next"),
        format!("fold(t: {range}, n = 0 | n + t) < 9"),
    ]
}

fn compare(scope: &str, ranges: &[&str]) {
    for ranges in ranges.chunks(2) {
        let claims = (ranges.iter()).flat_map(|range| questions(range));
        // A fold may not visit a whole wide scope, nor a choice of ranges.
        let claims: Vec<_> = claims
            .filter(|claim| scope == "0..6" || !claim.starts_with("fold"))
            .filter(|claim| !claim.starts_with("fold(t: if"))
            .collect();
        let claims: Vec<_> = claims.iter().map(String::as_str).collect();
        agreed(&walk(scope, &invariants(&claims)));
    }
}

/// Integers have an atom each.
#[test]
fn a_range_between_computed_ends_stays_in_the_scope() {
    compare("0..6", &INSIDE);
}

#[test]
fn a_range_may_hold_integers_outside_the_scope() {
    compare("0..6", &OUTSIDE);
}

/// Integers are numbers, with no atom each.
#[test]
fn a_range_between_computed_ends_is_read_among_numbered_integers() {
    compare("0..90", &INSIDE);
    compare("0..90", &OUTSIDE);
}

/// The ends read the variable of another binder, and a parameter.
#[test]
fn the_ends_of_a_range_read_bound_variables() {
    for scope in ["0..6", "0..90"] {
        let claims = [
            "all a: Tile | all t: a - 1..a + 1 | t < 7",
            "all a: Tile | #(a - 1..a + 1) = 3",
            "all a: keys(next) | some t: a..a + 2 | t = at + 1",
            "all a: {size, at} | sum(t: a - 1..a + 1 | t) = 3 * a",
            "select(a: Tile | some b: a + 1..a + 2 | b = at).next = {at}",
            "all a: Int | all t: a..a + 1 | t <= size + 90",
            "all a: 1..at | all b: a + 1..at | all t: a..b | t in 1..5",
        ];
        let step = "behavior skip(t: Tile) {
    guard { t = at + 2, some u: t - 1..t + 1 | u = at + 1, #(t..t + 2) = 3 }
    update { at = t, size = sum(u: at..t | 1) }
  }";
        agreed(&walk(scope, &format!("{step}\n  {}", invariants(&claims))));
    }
}

/// The body of a binder is not read where its range surely holds nothing.
#[test]
fn a_range_that_is_always_empty_has_no_values() {
    let claims = ["3..0", "at + 6..at", "max({at, 2})..1", "{at} & (6..size)"].map(|range| {
        [
            format!("#map(t: {range} | min({{len(route), size}})) = 0"),
            format!("all t: {range} | min({{len(route), size}}) = t"),
            format!("sum(t: {range} | t) = 0"),
        ]
    });
    let claims: Vec<_> = claims.iter().flatten().map(String::as_str).collect();
    agreed(&walk("0..6", &invariants(&claims)));
}

/// A domain may take such integers from a range in any place, and none of them
/// is left out without a word: `rprob` answers as the reference evaluator, or
/// says why it does not.
#[test]
fn no_integer_of_a_domain_is_left_out() {
    let domains = [
        "0..7",
        "-2..-1",
        "{5} + (-3..-2)",
        "select(s: 9..12 | s > at)",
        "select(s: {at} + (95..96) | s != size)",
        "(size - 1..size + 1) & (at..at + 9)",
        "(8..9) & (1..3)",
        "{max({5} + (95..96))}",
        "{min({at} + (-3..-2))}",
        "{choose(c: {8} + (8..9))}",
        "{max({at, size} + (95..96))} - {at}",
        "elements(Route[max({5} + (95..96))])",
        "{(Note { from: at, loud: max({5} + (95..96)) }).loud}",
        "keys(map(k: 95..96 | 1))",
        "{at}.map(k: {at} | max({5} + (95..96)))",
        "{fold(k: 1..2, n = 95 | max({n} + (n..n + 1)))}",
    ];
    for (scope, answered) in [("0..6", 8), ("0..90", domains.len())] {
        let mut read = 0;
        for domain in domains {
            let claims = [
                format!("all t: {domain} | t < 8"),
                format!("some t: {domain} | t != at"),
                format!("sum(t: {domain} | t) < 9"),
                format!("#select(t: {domain} | t > 7 or t < 0) = 0"),
            ];
            let claims: Vec<_> = claims.iter().map(String::as_str).collect();
            let model = walk(scope, &invariants(&claims));
            if rprob::analyze_safety(&parse(&model), STATES).is_ok() {
                agreed(&model);
                read += 1;
            }
        }
        assert_eq!(read, answered, "of the domains in {scope}");
    }
}

/// Keys outside the scope have no row, whatever set gives them.
#[test]
fn a_relation_is_read_with_keys_outside_the_scope() {
    for scope in ["0..6", "0..90"] {
        let sets = [
            "{size + 1}",
            "{size - 1, size}",
            "{at + 3}",
            "size - 1..size + 1",
            "0..at + 5",
        ];
        let claims: Vec<_> = (sets.iter())
            .flat_map(|set| {
                [
                    format!("next.({set}) in {{at}}"),
                    format!("#withoutKeys(next, {set}) < 3"),
                    format!("all t: {set} | t.next in keys(next)"),
                ]
            })
            .chain(["{size - 1, size}.next = {at}.next".to_owned()])
            .collect();
        let claims: Vec<_> = claims.iter().map(String::as_str).collect();
        agreed(&walk(scope, &invariants(&claims)));
    }
}

/// What is stored outside the scope ends the search there.
#[test]
fn a_stored_range_may_leave_the_scope() {
    for (high, scope) in [
        ("size + 1", "0..6"),
        ("at + 1", "0..6"),
        ("size + 3", "0..4"),
    ] {
        agreed(&format!(
            "model Fill {{
  entity Tile = 1..4
  scope Int = {scope}
  var at: one Tile
  var size: one Int
  var seen: set Int
  init {{ at = 1, size = 0, seen = {{}} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{ at = t, size = size + 1, seen = at..{high} }}
  }}
  invariant Few {{ #seen < 4 }}
}}"
        ));
    }
}

/// The greatest of integers that may leave the scope is still refused.
#[test]
fn a_refusal_names_the_set() {
    let model = walk(
        "0..6",
        "invariant Most { max((size..size + 1) + {size}) > size }",
    );
    let error = rprob::analyze_safety(&parse(&model), STATES)
        .err()
        .expect("a refusal")
        .to_string();
    assert!(
        error.contains("the set of max or min may hold integers outside the integer scope"),
        "{error}"
    );
}
