//! Variables over a part of a range sort (#493), and the elements of a
//! sequence (#505), in a field of that sort, next to the reference evaluator's
//! answers.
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

/// Tables of the integers that a field is given, by where they are read.
const TABLES: [&str; 13] = [
    "Table[1, 3, 4]",
    "Table[1, 3, 9]",
    "append(Table[2], 5)",
    "append(Table[1, 5], level)",
    "append(Table[], level + 1)",
    "tail(Table[9, 1, 2])",
    "removeAll(Table[9, 2, 9, 5], 9)",
    "take(Table[4, 5, 9], 2)",
    "if { level = 1 } then Table[1, 2] else Table[3]",
    "fold(i: 1..3, t = Table[] | append(t, i + 1))",
    "fold(i: 1..3, t = Table[] | append(t, i))",
    "fold(i: 1..30, t = Table[1, 2, 3] | append(tail(t), if { len(t) > 2 } then 4 else 3))",
    "fold(i: Step, t = Table[] | append(t, i * 4))",
];

/// `power` is an element of the table where there is one (#505).
#[test]
fn an_element_of_a_table_is_given_to_a_field() {
    let hit = |unit: &str| format!("Hit {{ by: {unit}, power: power, hand: Hand[{unit}] }}");
    let (u, mage, knight) = (hit("u"), hit("Mage"), hit("Knight"));
    for (powers, hands) in [("1..5", 1), ("1..5", 4), ("1..70", 1), ("1..70", 4)] {
        let scopes = match powers {
            "1..5" => ["0..9", "0..90"],
            _ => ["0..80", "0..90"],
        };
        for (table, scope) in TABLES.iter().zip(scopes.iter().cycle()) {
            agreed(&format!(
                "enum Unit = Knight | Mage
sequence Hand = Unit, max = {hands}
sequence Table = Int, max = 4
data Hit = {{ by: Unit, power: Power, hand: Hand }}
sequence Hits = Hit, max = 2
model Duel {{
  entity Power = {powers}
  entity Step = 0..2
  scope Int = {scope}
  var level: one Int
  var last: one Hit
  var hits: one Hits
  init {{ level = 0, last = Hit {{ by: Knight, power: 1, hand: Hand[] }}, hits = Hits[] }}
  derive power = at({table}, level)
  behavior train() {{ guard {{ level < 2 }} update {{ level = level + 1 }} }}
  behavior strike(u: Unit) {{
    guard {{ some power, {u} != last, {u} not in elements(hits), len(hits) < 2 }}
    update {{ last = {u}, hits = append(hits, {u}) }}
  }}
  invariant Fresh {{ some power implies {mage} != last }}
  invariant Weak {{ some power implies {mage}.power < 4 }}
  invariant Alone {{ some power implies Hits[{mage}] != hits }}
  invariant Kept {{ some power implies removeAll(hits, {mage}) = hits }}
  invariant Told {{ last = (if {{ some power }} then {knight} else last) or level != 2 }}
  invariant Counted {{
    fold(v: {table}, n = 0 | if {{ v = last.power }} then n + 1 else n) < 2
  }}
}}"
            ));
        }
    }
}

/// A short fold reads the elements of its domain one by one.
#[test]
fn a_fold_gives_the_elements_of_a_table_to_a_field() {
    for scope in ["0..6", "0..90"] {
        for kind in [INT, PACE] {
            let claims: Vec<_> = (["append(Sizes[], 1)", "append(Sizes[at], 2)", "Sizes[3, size]"].iter())
                .flat_map(|sizes| {
                    let note = format!("Note {{ from: v, loud: {}, long: 1 }}", kind.1);
                    [
                        format!("fold(v: {sizes}, n = 0 | if {{ v in Tile and {note} = note }} then n + 1 else n) = 0"),
                        format!("fold(v: {sizes}, r = route | if {{ v in Tile }} then removeAll(r, {note}) else r) = route"),
                    ]
                })
                .collect();
            let claims: Vec<_> = claims.iter().map(String::as_str).collect();
            let model = walk(kind, scope, &invariants(&claims));
            agreed(&format!("sequence Sizes = Int, max = 3\n{model}"));
        }
    }
}
