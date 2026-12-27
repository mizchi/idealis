//! Variables over a part of a range sort in a field of that sort (#493), next
//! to the reference evaluator's answers.
mod support;
use support::{STATES, agreed, invariants, parse};

/// Sets that hold only tiles, whatever the state is.
const TILES: [&str; 18] = [
    "1..3",
    "at..5",
    "{at, 1}",
    "keys(next)",
    "{at}.next",
    "next.{at}",
    "elements(route).from",
    "select(u: Tile | u != at)",
    "select(u: Tile | u > at)",
    "select(u: keys(next) | u > 1)",
    "keys(next) & (0..6)",
    "keys(withoutKeys(next, {at}) + at -> 1)",
    "reachableFrom({at}, next)",
    "if { at > 2 } then 2..4 else keys(next)",
    "{len(route) + 1, at}",
    "max(keys(next))",
    "{min({at, 3}), choose(u: {at, 2})}",
    "2..1",
];

/// `own` is what a note holds beside its tile, of the sort `loud`.
fn walk((loud, own): (&str, &str), scope: &str, claims: &str) -> String {
    format!(
        "data Note = {{ from: Tile, loud: {loud}, long: {loud} }}
sequence Route = Note, max = 2
model Walk {{
  entity Tile = 1..5
  entity Pace = 1..3
  scope Int = {scope}
  var at: one Tile
  var size: one Int
  var next: Tile -> lone Tile
  var route: one Route
  var note: one Note
  init {{
    at = 1, size = 0, next = {{}}, route = Route[], note = Note {{ from: 1, loud: 1, long: 1 }}
  }}
  behavior go(t: Tile) {{
    guard {{ t = at + 1 }}
    update {{
      at = t,
      size = size + 1,
      next = next ++ at -> t,
      route = if {{ len(route) < 2 }} then append(route, note) else Route[note],
      note = Note {{ from: at, loud: {own}, long: 1 }}
    }}
  }}
  {claims}
}}"
    )
}

const INT: (&str, &str) = ("Int", "at");
const PACE: (&str, &str) = ("Pace", "2");

/// Each kind of binder over a domain, with the record of its variable.
fn questions(domain: &str, own: &str) -> Vec<String> {
    let of = |name: &str| format!("Note {{ from: {name}, loud: {own}, long: 1 }}");
    let note = of("t");
    vec![
        format!("all t: {domain} | ({note}).long = 1"),
        format!("all t: {domain} | ({note}).from = t"),
        format!("all t: {domain} | {note} != note"),
        format!("some t: {domain} | {note} = note"),
        format!("sum(t: {domain} | ({note}).from) = sum(t: {domain} | t)"),
        format!("select(t: {domain} | ({note}).from > at) = select(t: {domain} | t > at)"),
        format!("#map(t: {domain} | {note}) = #({domain})"),
        format!(
            "all t: {domain} | t.map(k: {domain} | {}) = {{{note}}}",
            of("k")
        ),
        format!("all t: {domain} | all u: {{t, 1}} | ({}).from = u", of("u")),
        format!("note in ({domain}).map(t: {domain} | {note})"),
    ]
}

fn compare(kind: (&str, &str), scope: &str) {
    for domains in TILES.chunks(3) {
        let claims: Vec<_> = (domains.iter())
            .flat_map(|domain| questions(domain, kind.1))
            .collect();
        let claims: Vec<_> = claims.iter().map(String::as_str).collect();
        agreed(&walk(kind, scope, &invariants(&claims)));
    }
}

/// The record has too many values for an atom each, though its tile has one.
#[test]
fn a_part_of_a_range_is_a_field_of_numbered_records() {
    compare(INT, "0..6");
}

#[test]
fn a_part_of_a_range_is_a_field_of_records_with_atoms() {
    compare(PACE, "0..6");
}

/// The integers of the scope are numbers, with no atom each.
#[test]
fn a_part_of_a_range_is_a_field_among_numbered_integers() {
    compare(INT, "0..90");
    compare(PACE, "0..90");
}

/// The field has too many values for an atom each, though the tiles have one.
#[test]
fn a_part_of_a_range_is_a_field_of_a_numbered_range() {
    for scope in ["0..60", "0..90"] {
        for domains in TILES.chunks(6) {
            let claims: Vec<_> = (domains.iter())
                .flat_map(|domain| questions(domain, "at"))
                .collect();
            let claims: Vec<_> = claims.iter().map(String::as_str).collect();
            let model = walk(INT, scope, &invariants(&claims));
            let model = model.replace("from: Tile", "from: Place");
            agreed(&model.replace("entity Tile", "entity Place = 1..60\n  entity Tile"));
        }
    }
}

/// Domains that may leave the range are visited, and the records outside it
/// are told apart.
#[test]
fn a_variable_may_leave_the_range() {
    let domains = [
        "{at, size}",
        "{size}",
        "0..6",
        "0..at",
        "{at + 3}",
        "{size - 1}",
        "select(n: Int | n > at)",
        "keys(next ++ size -> 1)",
        "if { at > 2 } then 0..1 else keys(next)",
        "keys(map(u: Tile | u) ++ size -> 1)",
    ];
    for kind in [INT, PACE] {
        for scope in ["0..6", "0..90"] {
            for domains in domains.chunks(4) {
                let claims: Vec<_> = (domains.iter())
                    .flat_map(|domain| questions(domain, kind.1))
                    .collect();
                let claims: Vec<_> = claims.iter().map(String::as_str).collect();
                agreed(&walk(kind, scope, &invariants(&claims)));
            }
        }
    }
}

/// A binder over every integer has no domain to read.
#[test]
fn every_integer_may_be_given_to_a_field() {
    for kind in [INT, PACE] {
        for scope in ["0..6", "0..90"] {
            let note = format!("Note {{ from: n, loud: {}, long: 1 }}", kind.1);
            let claims = [
                format!("all n: Int | ({note}).from = n"),
                format!("some n: Int | {note} = note"),
                format!("all n: Int | {note} != note"),
                format!("#select(n: Int | ({note}).from <= at) = at + 1"),
            ];
            let claims: Vec<_> = claims.iter().map(String::as_str).collect();
            agreed(&walk(kind, scope, &invariants(&claims)));
        }
    }
}

/// The parameters of a behavior are given one by one, so none is visited.
#[test]
fn a_refusal_names_the_variable_that_may_leave_the_range() {
    for kind in [INT, PACE] {
        for scope in ["0..6", "0..90"] {
            let step = format!(
                "behavior stay(n: Int) {{
    guard {{ (Note {{ from: n, loud: {}, long: 1 }}).from = at }}
    update {{ size = size }}
  }}",
                kind.1
            );
            let error = rprob::analyze_safety(&parse(&walk(kind, scope, &step)), STATES)
                .err()
                .expect("a refusal")
                .to_string();
            assert!(error.contains("Note.from"), "{error}");
            assert!(error.contains("n may be outside Tile"), "{error}");
        }
    }
}
