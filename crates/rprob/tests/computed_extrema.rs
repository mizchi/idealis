//! `max`, `min` and `choose` of computed sets, as parts of a value and in a
//! small scope (#456), next to the reference evaluator's answers.
mod support;
use support::{STATES, agreed, invariants, parse};

const SCOPES: [&str; 2] = ["0..9", "0..100"];

fn team(scope: &str, best: &str, claims: &str) -> String {
    format!(
        "model Team {{
  enum Unit = Knight | Mage
  data Banner = {{ best: Nat, size: Nat }}
  sequence Hist = Nat, max = 2
  scope Int = {scope}
  var hp: Unit -> one Nat
  var banner: one Banner
  init {{ all u: Unit | u.hp = 5, banner = Banner {{ best: 5, size: 2 }} }}
  behavior heal(u: Unit) {{
    guard {{ u.hp < 8 }}
    update {{ hp[u] = u.hp + 1, banner = Banner {{ best: {best}, size: 2 }} }}
  }}
  {claims}
}}"
    )
}

/// What a behavior stores in a field.
#[test]
fn an_extremum_is_stored_in_a_field() {
    for scope in SCOPES {
        for best in [
            "max(union({u.hp + 1}, Unit.hp))",
            "min(union({u.hp + 1}, Unit.hp))",
            "max({u.hp + 1, banner.best})",
            "max(union({u.hp + 1}, Unit.hp)) + 1",
            "choose(x: union({u.hp + 1}, Unit.hp))",
            "max(union(Unit.hp, u.hp..u.hp + 3))",
        ] {
            let claims = [
                "banner.best < 8",
                "banner.best = 5",
                "banner.best in Unit.hp",
            ];
            agreed(&team(scope, best, &invariants(&claims)));
        }
    }
}

/// The value that a property compares is not stored.
#[test]
fn an_extremum_is_a_field_of_a_compared_value() {
    let sets = [
        "Unit.hp",
        "union(Unit.hp, {5})",
        "difference(Unit.hp, {9})",
        "{Knight.hp, 3}",
        "0..banner.best",
        "if { banner.size = 2 } then Unit.hp else {3}",
        "elements(Hist[banner.best])",
        "union({Knight.hp + 1}, Unit.hp)",
    ];
    for scope in SCOPES {
        for set in sets {
            // A difference is not known to hold an integer.
            let guard = format!("some ({set}) implies");
            let claims: Vec<_> = ["max", "min"]
                .iter()
                .flat_map(|extremum| {
                    let value = format!("Banner {{ best: {extremum}({set}), size: 2 }}");
                    [
                        format!("{guard} banner = {value}"),
                        format!("{guard} banner != {value}"),
                        format!("{guard} banner in {{{value}}}"),
                        format!("{guard} ({value}).best < 8"),
                        format!("{guard} banner.best = {extremum}({set})"),
                        format!("some ({set}) and banner = {value}"),
                    ]
                })
                .collect();
            let claims: Vec<_> = claims.iter().map(String::as_str).collect();
            agreed(&team(scope, "u.hp", &invariants(&claims)));
        }
    }
}

/// A set that may leave a small scope, which has an atom for each integer.
#[test]
fn an_extremum_may_lie_outside_a_small_scope() {
    for scope in ["0..9", "-2..12", "0..100"] {
        let claims = [
            "max(union(Unit.hp, {Knight.hp + 6})) < 13",
            "min(union(Unit.hp, {Knight.hp - 9})) > 0 - 4",
            "max((Knight.hp..Knight.hp + 6) + {3}) = Knight.hp + 6",
            "max({max(union(Unit.hp, {Knight.hp + 6})), 12}) = 12",
            "choose(c: union({Knight.hp - 9}, Unit.hp)) < 0",
            "max(union(Unit.hp, {Knight.hp + 6})) in {11, 12, 13}",
            "all u: Unit | max(union(Unit.hp, {u.hp + 6})) - 6 in Unit.hp",
            "sum(u: Unit | min(union({u.hp - 9}, Unit.hp))) > 0 - 9",
            "#select(u: Unit | max(union({u.hp + 6}, Unit.hp)) > 11) < 2",
        ];
        agreed(&team(scope, "u.hp", &invariants(&claims)));
    }
}

/// The same with a set of integers in the state, which needs their atoms.
#[test]
fn an_extremum_may_lie_outside_a_scope_kept_as_atoms() {
    let source = |claims: &str| {
        format!(
            "model Walk {{
  scope Int = 0..6
  var at: one Int
  var seen: set Int
  init {{ at = 1, seen = {{1}} }}
  behavior go() {{
    guard {{ at < 5 }}
    update {{ at = max(union({{at + 1}}, seen)), seen = union(seen, {{min(union({{at + 3}}, seen)) + 1}}) }}
  }}
  {claims}
}}"
        )
    };
    let claims = [
        "max(union(seen, {at + 4})) < 9",
        "min(union(seen, {at - 3})) > 0 - 2",
        "choose(c: union({at - 3}, seen)) < 1",
        "max(union(seen, {at + 4})) in {5, 6, 7}",
        "#union(seen, {max(union(seen, {at + 4}))}) < 4",
        "at in seen",
    ];
    agreed(&source(&invariants(&claims)));
}

/// A field of a range sort is given what may lie outside the range, or what
/// only the ends of a set show to be in it.
#[test]
fn an_extremum_is_a_field_of_a_range_sort() {
    let model = |scope: &str, lane: &str, claims: &str| {
        format!(
            "model Team {{
  enum Unit = Knight | Mage
  entity Lane = 1..5
  data Card = {{ lane: Lane, cost: Nat }}
  scope Int = {scope}
  var hp: Unit -> one Nat
  var card: one Card
  init {{ all u: Unit | u.hp = 3, card = Card {{ lane: 3, cost: 3 }} }}
  behavior heal(u: Unit) {{
    guard {{ u.hp < 7 }}
    update {{ hp[u] = u.hp + 1, card = Card {{ lane: {lane}, cost: u.hp }} }}
  }}
  {claims}
}}"
        )
    };
    let lanes = [
        "max(Unit.hp)",
        "min(Unit.hp)",
        "max(union(1..4, {2}))",
        "min(union(Unit.hp, {5}))",
        "max({card.cost, 1})",
        "if { card.cost > 3 } then max(Unit.hp) else card.lane",
        "choose(l: Unit.hp)",
    ];
    for scope in SCOPES {
        let claims: Vec<_> = (lanes.iter())
            .flat_map(|lane| {
                let value = format!("Card {{ lane: {lane}, cost: 3 }}");
                [
                    format!("card != {value}"),
                    format!("card in {{{value}}}"),
                    format!("({value}).lane < 7"),
                ]
            })
            .collect();
        let claims: Vec<_> = claims.iter().map(String::as_str).collect();
        for lane in ["card.lane", "min(union(Unit.hp, {5}))"] {
            agreed(&model(scope, lane, &invariants(&claims)));
        }
        for lane in lanes {
            agreed(&model(scope, lane, &invariants(&["card.lane < 6"])));
        }
    }
}

/// A refusal names the property or the behavior it is about.
#[test]
fn a_refusal_names_the_part_of_the_model() {
    let refusal = |source: &str| {
        (rprob::analyze_safety(&parse(source), STATES).err())
            .unwrap_or_else(|| panic!("answered {source}"))
            .to_string()
    };
    for scope in SCOPES {
        let error = refusal(&team(
            scope,
            "u.hp",
            "invariant Least { choose(h: select(h: Unit.hp | h > 5)) > 5 }",
        ));
        assert!(error.starts_with("Least: choose from a set"), "{error}");
        let error = refusal(&team(
            scope,
            "choose(h: select(h: Unit.hp | h > 5))",
            "invariant Any { #Unit.hp > 0 }",
        ));
        assert!(error.starts_with("heal: choose from a set"), "{error}");
    }
}

/// The reason is the expression that no form reads, though a set of integers
/// keeps one form from having enough atoms.
#[test]
fn a_refusal_tells_of_the_expression_rather_than_of_atoms() {
    let source = |claim: &str| {
        format!(
            "model Walk {{
  data Note = {{ from: Tile, loud: Int }}
  entity Tile = 1..5
  scope Int = 0..40
  var size: one Int
  var bag: set Int
  var note: one Note
  init {{ size = 0, bag = {{1}}, note = Note {{ from: 1, loud: 1 }} }}
  behavior go() {{ guard {{ size < 5 }} update {{ size = size + 1 }} }}
  invariant Claim {{ {claim} }}
}}"
        )
    };
    let refusal = |claim: &str| {
        let model = parse(&source(claim)).asking("Claim");
        (rprob::analyze_safety(&model, STATES).err()).map(|error| error.to_string())
    };
    assert_eq!(refusal("max(union(bag, {size + 1})) > 0"), None);
    let error = refusal("choose(c: bag) > 0").unwrap();
    assert!(error.starts_with("Claim: choose from a set"), "{error}");
}

/// A set is computed once, however many integers the scope has and however
/// deep the sets of its ends are (#503).
#[test]
fn an_extremum_of_nested_sets_computes_each_of_them_once() {
    let lift = |claims: &str| {
        format!(
            "model Lift {{
  scope Int = 0..20
  var at: one Int
  var seen: set Int
  init {{ at = 0, seen = {{0}} }}
  behavior up() {{
    guard {{ at < 20 }}
    update {{ at = at + 1, seen = union(seen, {{at}}) }}
  }}
  {claims}
}}"
        )
    };
    let steps: [fn(&str) -> String; 4] = [
        |inner| format!("max(union(0..{inner}, {{at}}))"),
        |inner| format!("min(union({inner}..20, {{at}}))"),
        |inner| format!("max(union(seen, {{{inner}}}))"),
        |inner| format!("max(union({inner}..{inner}, {{at}}))"),
    ];
    for step in steps {
        for depth in [1, 5] {
            let value = (0..depth).fold("at".to_owned(), |inner, _| step(&inner));
            let claims = [
                format!("{value} = at"),
                format!("{value} in seen"),
                format!("0..{value} = union(0..at, {{at}})"),
            ];
            let claims = claims.each_ref().map(String::as_str);
            agreed(&lift(&invariants(&claims)));
        }
    }
}

/// The value of a `map` is lowered for each key that its sort has, which a
/// `max` read for each pair of integers made too much for a wide scope (#499).
#[test]
fn an_extremum_is_the_value_of_a_map() {
    let walk = |scope: &str, rows: &str| {
        format!(
            "model Walk {{
  entity Tile = 1..3
  scope Int = {scope}
  var at: one Tile
  var size: one Int
  var bag: set Int
  var r: Tile -> lone Int
  init {{ at = 1, size = 0, bag = {{1}}, r = {{}} }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{ at = t, bag = {{at}}, size = size + 1, r = {rows} }}
  }}
  {}
}}",
            invariants(&["#r < 3", "at.r in {2}", "r.{2} = {}"])
        )
    };
    for rows in [
        "map(k: {size} | max({at, 2}))",
        "map(k: {size} | min({at, 2}))",
        "map(k: {size} | max({at, size, 2}))",
        "map(k: {size} | max({k, 2}))",
        "map(k: {size} | max(select(i: Tile | i <= at)))",
        "map(k: {size} | min(select(i: Tile | i <= at)))",
        "map(k: {at} | max({at, 2}))",
        "{size} -> max({at, 2})",
        "map(k: {size} | if { at > 2 } then at else 2)",
    ] {
        // `size` is 0 at first, and no tile, or 1, which is one.
        for first in ["size = 0", "size = 1"] {
            for scope in ["0..40", "0..63"] {
                agreed(&walk(scope, rows).replace("size = 0", first));
            }
        }
    }
}
