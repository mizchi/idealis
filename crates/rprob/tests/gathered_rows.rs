//! `map` over values that have no atom each, so that its rows are gathered one
//! by one (#467), next to the reference evaluator's answers.
mod support;
use idealis_model::reference::Outcome;
use support::{STATES, agreed, invariants, parse};

fn outcome(answers: &[(String, Outcome)], name: &str) -> Outcome {
    let found = answers.iter().find(|(question, _)| question == name);
    found.unwrap_or_else(|| panic!("no {name}")).1
}

/// The elements of a sequence are the keys, and integers the values.
#[test]
fn numbered_records_are_keys() {
    let claims = invariants(&[
        "all q: elements(quotes) | all v: q.total | v <= 4",
        "some q: elements(quotes) | 4 in q.total",
        "#total = 2",
        "#keys(total) < 2",
        "some total",
        "no total",
        "one total",
        "lone total",
        "keys(total) = elements(quotes)",
        "all q: elements(quotes) | #(q.total) = 1",
        "sum(q: keys(total) | q.base) < 3",
        "all q: elements(quotes) | q.total = {q.base + q.tax + q.fee}",
        "elements(quotes).total != {2, 4}",
        "#select(q: elements(quotes) | some v: q.total | v > 2) = 0",
        "total.{4} = {}",
        "all q: total.{2} | q.base = 1",
        "Quote { base: 9, tax: 9, fee: 9 }.total = {}",
        "sum(v: elements(quotes).total | v) < 6",
    ]);
    let answers = agreed(&format!(
        "data Quote = {{ base: Int, tax: Int, fee: Int }}
sequence Quotes = Quote, max = 2
model Billing {{
  scope Int = 0..4
  var quotes: one Quotes
  init {{ quotes = Quotes[] }}
  behavior offer() {{
    guard {{ len(quotes) < 2 }}
    update {{ quotes = append(quotes, Quote {{ base: len(quotes) + 1, tax: len(quotes), fee: 1 }}) }}
  }}
  behavior drop() {{
    guard {{ some q: elements(quotes) | some v: q.total | v > 1 }}
    update {{ quotes = tail(quotes) }}
  }}
  derive total = map(q: elements(quotes) | q.base + q.tax + q.fee)
  invariant Small {{ all q: elements(quotes) | all v: q.total | v <= 6 }}
  reachable Two {{ #total = 2 }}
  transition Fewer on drop {{ #total > #after(total) }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Small"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Two"), Outcome::Reachable { depth: 2 });
}

const SCHOOL: &str = "enum Level = A | B | C | D | F
data Grade = { oral: Level, written: Level, term: Level }
model School {
  scope Int = 0..200
  var grade: lone Grade
  var last: lone Grade
  var seen: set Level
  init { grade = none, last = none, seen = {} }";

/// Atoms and numbered records are the values.
#[test]
fn values_of_every_kind_are_read() {
    let claims = invariants(&[
        "all g: grade | A in g.levels",
        "all g: grade | g.levels = {g.oral, g.written, g.term}",
        "#keys(levels) != 2",
        "(grade + last).levels != Level - {F}",
        "keys(levels) = grade + last",
        "levels.{C} = {}",
        "all g: levels.{B} | g.oral = B",
        "all g: grade | some l: g.levels | l not in seen",
        "all g: grade | g.levels in seen",
        "#levels < 5",
        "all l: Level | l in grade.levels implies l != D",
        "all g: grade | g.turned.oral = g.written",
        "all g: grade | g.turned = grade",
        "grade.turned != last",
        "all g: grade.turned | g.oral != B",
        "#(Grade.turned) < 2",
        "Grade { oral: A, written: B, term: A } not in grade.turned",
        "#every = 125",
        "all g: grade + last | g.every = g.oral",
        "every.{A} = select(g: Grade | g.oral = A)",
        "grade.every = grade.oral",
        "#keys(some_rows) != 1",
        "map(g: grade | g.oral) = {}",
    ]);
    let answers = agreed(&format!(
        "{SCHOOL}
  derive levels = map(g: grade + last | {{g.oral, g.written, g.term}})
  derive turned = map(g: grade + last | Grade {{ oral: g.written, written: g.oral, term: g.term }})
  derive every = map(g: Grade | g.oral)
  derive some_rows = map(g: grade + last | if {{ g.oral = A }} then {{g.written}} else {{}})
  behavior mark(x: Level) {{
    guard {{ x not in grade.levels and #seen < 4 }}
    update {{ grade = Grade {{ oral: x, written: if {{ x = B }} then C else B, term: A }}, last = grade, seen = seen + grade.levels }}
  }}
  behavior turn() {{ update {{ grade = grade.turned }} }}
  behavior clear() {{ guard {{ C in seen }} update {{ grade = none, last = none, seen = {{}} }} }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim1"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim17"), Outcome::Holds);
}

/// Maps are compared and combined by their rows.
#[test]
fn maps_are_combined() {
    let claims = invariants(&[
        "levels = oral",
        "oral in levels",
        "levels in oral",
        "levels - oral != {}",
        "oral & levels = oral",
        "#(oral + written) < 3",
        "oral + written = levels",
        "(oral ++ written) = written",
        "oral ++ map(g: last | C) != oral",
        "keys((oral ++ written) - oral) = {}",
        "all g: grade | g.(oral ++ map(h: last | C)) != C",
        "(if { some last } then oral else written) = oral",
        "#withoutKeys(oral, grade) = 0",
        "(grade -> A) in levels",
        "all g: grade | (g -> g.oral) in oral",
    ]);
    agreed(&format!(
        "{SCHOOL}
  derive oral = map(g: grade + last | g.oral)
  derive written = map(g: grade + last | g.written)
  derive levels = map(g: grade + last | {{g.oral, g.written}})
  behavior mark(x: Level, y: Level) {{ update {{ grade = Grade {{ oral: x, written: y, term: A }}, last = grade }} }}
  transition Kept on mark {{ map(g: grade | g.oral) in after(oral) }}
  {claims}
}}"
    ));
}

/// Keys that a step computes may leave the scope.
#[test]
fn computed_values_are_keys() {
    let claims = invariants(&[
        "{3}.next = {4}",
        "{4}.next = {5}",
        "keys(next) = {n + 1}",
        "#next = 1",
        "n.next = {}",
        "next.{4} = {}",
        "all k: keys(next) | k < 4",
        "all p: keys(points) | p.x <= 2",
        "Pt { x: n + 1, up: 0 }.points = n",
        "keys(points) = {Pt { x: 3, up: 0 }}",
        "#keys(longer) = 2",
        "append(path, A).longer = 3",
        "all p: keys(longer) | len(p) < 3",
        "path not in keys(longer)",
        "sum(v: {4}.next | v) > 4",
        "all v: {4}.next | v + 1 != 6",
        "all k: next.{5} | k + 1 != 5",
        "all p: points.{3} | p.x + 1 != 5",
        "all p: union(keys(longer), path) | append(p, A) != append(path, B)",
    ]);
    agreed(&format!(
        "enum Side = A | B
sequence Path = Side, max = 2
data Pt = {{ x: Int, up: Int }}
model Dial {{
  scope Int = 0..3
  var n: one Nat
  var path: one Path
  init {{ n = 0, path = Path[] }}
  behavior up() {{ guard {{ n < 3 }} update {{ n = n + 1 }} }}
  behavior go(s: Side) {{ guard {{ len(path) < 2 }} update {{ path = append(path, s) }} }}
  behavior jump() {{ guard {{ 2 in union(n.next, (n + 1).next) }} update {{ n = 3 }} }}
  derive next = map(k: {{n + 1}} | k + 1)
  derive points = map(p: {{Pt {{ x: n + 1, up: 0 }}}} | p.x - 1)
  derive longer = map(p: {{append(path, A), append(path, B)}} | len(p))
  {claims}
}}"
    ));
}

/// The same with integers that have no atoms.
#[test]
fn integers_without_atoms_are_values() {
    let claims = invariants(&[
        "all q: quote | q.cost = q.base + 1",
        "keys(cost) = quote",
        "cost.{15} = {}",
        "#cost = 1",
        "all q: quote | all v: q.cost | v < 15",
        "quote.cost = {8, 9}",
        "map(q: quote | q.base) = cost",
        "map(k: {n + 7} | k + n) = map(k: {n + 7} | 2 * n + 7)",
        "{n + 7}.map(k: {n + 7} | k + n) != 21",
        "77 not in keys(map(k: {n + 7} | k))",
        "all v: {n + 7}.map(k: {n + 7} | k + n) | v + 1 != 134",
        "{n}.map(k: {0, 7} | quote) != quote",
        "all k: map(k: {n + 7} | A).{A} | k < 77",
    ]);
    let answers = agreed(&format!(
        "enum Side = A | B
data Quote = {{ base: Nat, side: Side }}
model Billing {{
  scope Int = 0..75
  var n: one Nat
  var quote: lone Quote
  init {{ n = 0, quote = none }}
  behavior offer(s: Side) {{ guard {{ n < 70 }} update {{ n = n + 7, quote = Quote {{ base: n, side: s }} }} }}
  behavior cancel() {{ guard {{ some v: quote.cost | v > 57 }} update {{ quote = none, n = 0 }} }}
  derive cost = map(q: quote | if {{ q.side = A }} then q.base + 1 else q.base)
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim1"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim7"), Outcome::Holds);
}

/// The rows that a relation leads to are pairs, though its integers are
/// numbers.
#[test]
fn a_joined_relation_of_integers_is_no_set() {
    let claims = invariants(&[
        "#(path -> A).cost = 1",
        "#(map(p: {path} | A)).cost = 1",
        "some (path -> B).cost",
        "(path -> A).cost != {}",
        "#(map(p: {path, Path[]} | A)).cost = 2",
        "path.(path -> A).cost = 1",
    ]);
    let answers = agreed(&format!(
        "enum Side = A | B
sequence Path = Side, max = 3
model Walk {{
  scope Int = 0..2
  var path: one Path
  var cost: Side -> one Int
  var next: Side -> set Side
  init {{ path = Path[B], cost = Side -> 1, next = {{}} }}
  behavior go(s: Side) {{ guard {{ len(path) < 3 }} update {{ path = append(path, s), cost[s] = len(path) - 1, next[s] = {{s}} }} }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim0"), Outcome::Holds);
}

/// Stored relations are combined with the rows of a map, before and after a
/// step.
#[test]
fn stored_relations_are_read_with_maps() {
    let claims = invariants(&[
        "#map(t: Side | t.cost + 1) = 2",
        "map(t: Side | t.cost + n) != cost",
        "map(t: Side | t.best) = best",
        "map(t: seen | t.best) in best",
        "#map(t: Side | t.best) < 2",
        "seen.(map(t: Side | t.best)) != point",
        "(A -> Pt { x: n + 1, side: A }) not in best",
        "map(t: Side | t.best) ++ (A -> Pt { x: n + 1, side: A }) != best",
        "#map(k: {n + 1} | A).cost = 1",
        "map(k: {point} | A).best = point -> A.best",
        "best.(map(p: {point} | p.x)) = {}",
        "keys(map(t: seen | point)) = seen",
        "map(t: Side | point).{point} = Side",
        "{append(path, A)}.(map(p: {path} | A)) = {}",
        "withoutKeys(map(p: {path} | A), {append(path, B)}) != {}",
    ]);
    let answers = agreed(&format!(
        "enum Side = A | B
sequence Path = Side, max = 2
data Pt = {{ x: Int, side: Side }}
model Walk {{
  scope Int = 0..40
  var n: one Nat
  var path: one Path
  var point: one Pt
  var seen: set Side
  var cost: Side -> one Int
  var best: Side -> lone Pt
  init {{ n = 0, path = Path[], point = Pt {{ x: 0, side: B }}, seen = {{}}, cost = Side -> 1, best = {{}} }}
  behavior go(s: Side) {{
    guard {{ n < 3 }}
    update {{ n = n + 1, path = Path[s], point = Pt {{ x: n, side: s }}, seen = seen + s, cost[s] = n, best[s] = point }}
  }}
  transition Paid on go {{ map(t: Side | t.cost + 1) = after(map(t: Side | t.cost + 1)) }}
  transition Kept on go {{ map(t: seen | t.best) in after(map(t: seen | t.best)) }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim2"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim9"), Outcome::Holds);
}

const STORE: &str = "enum Place = Bin | Cart | Shelf
sequence Log = Int, max = 3
data Slot = { left: Int, held: Int, kept: Int }
model Store {
  scope Int = 0..100
  var size: one Nat
  var logs: Place -> one Log
  var spare: Place -> lone Log
  var count: Place -> one Nat
  init { size = 0, logs = Place -> Log[], spare = {}, count = Place -> 1 }
  behavior put(to: Place) {
    guard { size < 2 }
    update { size = size + 1, logs[to] = Log[1], spare[to] = to.logs, count[to] = size + 2 }
  }";

/// A key may have two values where `+` joins rows to a stored relation of
/// numbered values (#468).
#[test]
fn rows_that_give_a_key_two_values_are_read() {
    let tests = [
        "#({rows}) = 3",
        "#({rows}) > 3",
        "keys({rows}) = Place",
        "#keys({rows}) > 1",
        "#(to.({rows})) < 2",
        "to.({rows}) = {value}",
        "{value} in Place.({rows})",
        "({rows}).{{value}} = {to}",
        "all p: Place - to | p.({rows}) = p.({stored})",
        "sum(p: keys({rows}) | 1) = #keys({rows})",
        "lone Bin.({rows})",
        "({rows}) = {stored}",
        "withoutKeys({rows}, to) = withoutKeys({stored}, to)",
        "after({stored}) in ({rows})",
        "#(after({rows})) = 3",
    ];
    for (stored, value) in [("logs", "Log[1]"), ("spare", "Log[]"), ("count", "3")] {
        for rows in [
            format!("{stored} + to -> {value}"),
            format!("withoutKeys({stored}, Bin) + to -> {value}"),
            format!("{stored} ++ to -> {value} + Bin -> {value}"),
            format!("{stored} + (if {{ size > 0 }} then to -> {value} else {{}})"),
            format!("{stored} + {stored}"),
        ] {
            let claims: Vec<_> = (tests.iter().enumerate())
                .map(|(place, test)| {
                    let test = test
                        .replace("{rows}", &rows)
                        .replace("{stored}", stored)
                        .replace("{value}", value);
                    format!("transition Claim{place} on put {{ {test} }}")
                })
                .collect();
            agreed(&format!("{STORE}\n  {}\n}}", claims.join("\n  ")));
        }
    }
}

/// What a step computes may be outside the scope there, since nothing stores
/// it.
#[test]
fn values_outside_the_scope_are_added_to_stored_rows() {
    let claims = [
        "#(logs + to -> append(append(append(to.logs, 2), 2), 2)) > 3",
        "all l: to.(logs + to -> append(append(append(to.logs, 2), 2), 2)) | len(l) < 4",
        "all v: to.(count + to -> (size + 100)) | v < 101",
        "keys(count + to -> (size + 100)) = Place",
        "#(count + to -> (size + 100)) = 4",
        "(count + to -> (size + 100)).{size + 100} = {to}",
        "to.(logs ++ to -> {Log[1], Log[2]}) = {Log[1], Log[2]}",
        "#(count ++ to -> {size, size + 100}) = 4",
        "some p: Place | #(p.(count + to -> (size + 100))) = 1",
        "select(p: Place | 1 in p.(count + to -> 2)) != Place",
    ];
    let claims: Vec<_> = (claims.iter().enumerate())
        .map(|(place, test)| format!("transition Claim{place} on put {{ {test} }}"))
        .collect();
    let answers = agreed(&format!("{STORE}\n  {}\n}}", claims.join("\n  ")));
    assert_eq!(outcome(&answers, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim2"), Outcome::Violated { depth: 2 });
    assert_eq!(outcome(&answers, "Claim3"), Outcome::Holds);
}

/// The row of a key is one value, which is read further as any other is.
#[test]
fn the_row_of_a_key_is_read_as_one_value() {
    let log = [
        "len({row}) > 1",
        "append({row}, 1) != Log[]",
        "{row} = append(to.logs, 1)",
        "removeAll({row}, 1) = Log[]",
        "removeAll({row}, elements(b.logs)) = Log[]",
        "removeAll(append({row}, 2), 2) = {row}",
        "take({row}, 1) = Log[1]",
        "elements({row}) = {{1}}",
        "sum(i: elements({row}) | i) = 1",
        "all i: elements({row}) | i < 2",
        "fold(i: {row}, sum = 0 | sum + i) = 1",
        "fold(i: b.logs, left = {row} | removeAll(left, i)) = Log[]",
        "#(logs ++ b -> append({row}, 1)) = 3",
        "Slot {{ left: len({row}), held: 0, kept: 0 }} != to.slots",
    ];
    let slot = [
        "{row}.left > 1",
        "{row}.left = {row}.held + 1",
        "{row} != to.slots",
        "({row} with {{ held: 0 }}) != to.slots",
        "Log[{row}.left] != to.logs",
        "#{{{row}, to.slots}} = 2",
        "#(slots ++ b -> {row}) = 3",
    ];
    let computed = "Slot { left: size + 3, held: size, kept: 0 }";
    let rows: [(&[&str], [String; 2]); 2] = [
        (
            &log,
            [
                "to.(logs ++ to -> append(to.logs, 1))".to_owned(),
                "to.map(p: Place | append(p.logs, 1))".to_owned(),
            ],
        ),
        (
            &slot,
            [
                format!("to.(slots ++ to -> {computed})"),
                format!("to.map(p: Place | if {{ p = to }} then {computed} else p.slots)"),
            ],
        ),
    ];
    // How values and integers are held depends on how many they are.
    for (high, max) in [(4, 2), (4, 3), (100, 3)] {
        for (tests, rows) in &rows {
            for row in rows {
                let claims: Vec<_> = (tests.iter().enumerate())
                    .map(|(place, test)| {
                        let test = test
                            .replace("{{", "{")
                            .replace("}}", "}")
                            .replace("{row}", row);
                        format!("transition Claim{place} on put {{ {test} }}")
                    })
                    .collect();
                agreed(&format!(
                    "enum Place = Bin | Cart | Shelf
sequence Log = Int, max = {max}
data Slot = {{ left: Int, held: Int, kept: Int }}
model Store {{
  scope Int = 0..{high}
  var size: one Nat
  var logs: Place -> one Log
  var slots: Place -> one Slot
  init {{
    size = 0, logs = Place -> Log[]
    slots = Place -> Slot {{ left: 0, held: 0, kept: 0 }}
  }}
  behavior put(to: Place, b: Place) {{
    guard {{ size < 2 }}
    update {{
      size = size + 1, logs[to] = Log[1]
      slots[to] = Slot {{ left: 1, held: size, kept: 0 }}
    }}
  }}
  {}
}}",
                    claims.join("\n  ")
                ));
            }
        }
    }
}

/// A key that the sort of the relation lacks has a row as well.
#[test]
fn rows_with_a_key_outside_its_sort_are_read() {
    let claims = invariants(&[
        "#(slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }) = 3",
        "keys(slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }) = {1, 2, 3}",
        "#(slots ++ (size + 1) -> Slot { left: 1, held: 0, kept: 0 }) = 2",
        "(size + 1).(slots ++ (size + 1) -> Slot { left: 1, held: 0, kept: 0 }) != {}",
        "all k: keys(slots ++ (size + 2) -> Slot { left: 1, held: 0, kept: 0 }) | k < 4",
        "all s: 3.(slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }) | s.left = 1",
        "#(slots - 3 -> Slot { left: 1, held: 0, kept: 0 }) = 2",
        "1 in keys(withoutKeys(slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }, size))",
        "all s: 2.slots | #((slots ++ 3 -> s).{s}) > 1",
    ]);
    let answers = agreed(&format!(
        "data Slot = {{ left: Int, held: Int, kept: Int }}
model Store {{
  scope Int = 0..4
  entity Place = 1..2
  var size: one Nat
  var slots: Place -> one Slot
  init {{ size = 0, slots = Place -> Slot {{ left: 0, held: 0, kept: 0 }} }}
  behavior put(to: Place) {{
    guard {{ size < 2 }}
    update {{ size = size + 1, slots[to] = Slot {{ left: 1, held: size, kept: 0 }} }}
  }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim1"), Outcome::Holds);
}

/// An argument or a bound variable of a range sort is a key, and a value, in
/// every form that may give it: it is compared with other keys as an integer.
#[test]
fn variables_of_a_range_sort_are_found_among_the_keys() {
    let claims: String = [
        "some reachableFrom(t, next).(Tile -> note)",
        "reachableFrom(t, next) -> note = t -> note",
        "some keys(t -> note).(Tile -> note)",
        "some (Place.(Place -> t)).(Tile -> note)",
        "some (Place.(map(p: Place | t))).(t -> note)",
        "some g.amount.(Tile -> note)",
        "(g.amount -> note) = map(k: g.amount | note)",
        "note -> t = note -> reachableFrom(t, next)",
        "note.(note -> g.amount) = {g.amount}",
        "t.(t -> t).(Tile -> note) = {note}",
        "withoutKeys(Tile -> note, reachableFrom(t, next)) = withoutKeys(Tile -> note, t)",
        "#withoutKeys(Tile -> note, g.amount) = 3",
        "(if { size > 0 } then t else g.amount).(Tile -> note) = {note}",
        "max(g.own.(g.own -> 1)) in {1, 2}",
        "g.own.(Place -> 1) = {t}",
        "some t.(map(k: Tile | k)).(Tile -> note)",
        "some keys(map(k: Tile | k)).(Tile -> note)",
        "some (map(k: Tile | k)).{t}.(t -> note)",
        "some t.(map(k: Tile | reachableFrom(k, next))).(Tile -> note)",
        "some t.(map(k: Tile | fold(i: 0..2, a = k | a))).(Tile -> note)",
        "some Bin.(Bin -> t).(Tile -> note)",
        "some g.own.((Bin + Cart) -> t).(Tile -> note)",
        "some keys(t -> Bin).(Tile -> note)",
        "some (t -> {Bin, Cart}).{Bin}.(Tile -> note)",
    ]
    .iter()
    .enumerate()
    .map(|(place, claim)| format!("transition Claim{place} on go {{ {claim} }}\n"))
    .collect();
    let answers = agreed(&format!(
        "enum Place = Bin | Cart | Shelf
data Coin = {{ amount: Tile, own: Place }}
data Note = {{ loud: Int, long: Int, wide: Int }}
model Walk {{
  scope Int = 0..100
  entity Tile = 1..4
  var size: one Nat
  var note: one Note
  var next: Tile -> lone Tile
  init {{ size = 0, note = Note {{ loud: 0, long: 0, wide: 0 }}, next = {{}} }}
  behavior go(t: Tile, g: Coin) {{
    guard {{ size < 2 }}
    update {{ size = size + 1, next[t] = g.amount }}
  }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Claim0"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim5"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Claim13"), Outcome::Holds);
}

/// Values of every kind that a field may hold: atoms, integers, records and
/// sequences.
const FIELDS: &str = "enum Place = Bin | Cart | Shelf
enum Level = A | B | C | D | F
data Grade = { oral: Level, written: Level, term: Level }
data Slot = { left: Int, held: Int, kept: Int }
data Box = { slot: Slot, who: Place }
sequence Log = Int, max = 2
data Page = { log: Log, at: Place }
sequence Slots = Slot, max = 2
model Store {
  scope Int = 0..HIGH
  var size: one Nat
  var grade: lone Grade
  var prior: one Grade
  var best: Level -> lone Grade
  var slot: one Slot
  var slots: Place -> one Slot
  var spare: Place -> lone Slot
  var boxes: Place -> one Box
  var pages: Place -> one Page
  var list: one Slots
  init {
    size = 0, grade = none, prior = Grade { oral: A, written: B, term: A }, best = {}
    slot = Slot { left: 0, held: 1, kept: 0 }, slots = Place -> Slot { left: 0, held: 0, kept: 0 }
    spare = {}, boxes = Place -> Box { slot: Slot { left: 0, held: 0, kept: 0 }, who: Bin }
    pages = Place -> Page { log: Log[1], at: Shelf }, list = Slots[]
  }
  behavior put(to: Place, x: Level) {
    guard { size < 2 }
    update {
      size = size + 1, grade = Grade { oral: x, written: B, term: A }
      prior = Grade { oral: B, written: x, term: x }, best[x] = Grade { oral: x, written: B, term: A }
      slot = Slot { left: size, held: 1, kept: 0 }, slots[to] = Slot { left: 1, held: size, kept: 0 }
      spare[to] = to.slots, boxes[to] = Box { slot: slot, who: Cart }
      pages[to] = Page { log: Log[size, 1], at: to }, list = append(list, slot)
    }
  }";

/// Asks each claim about the steps of a model whose integers have atoms, and
/// of one whose integers have none.
fn agreed_on(model: &str, action: &str, claims: &[&str]) {
    for high in ["6", "100"] {
        for claims in claims.chunks(16) {
            let claims: String = (claims.iter().enumerate())
                .map(|(place, claim)| {
                    format!("transition Claim{place} on {action} {{ {claim} }}\n")
                })
                .collect();
            let answers = agreed(&format!("{}\n{claims}}}", model.replace("HIGH", high)));
            let checked = |(_, answer): &(String, Outcome)| {
                matches!(answer, Outcome::Holds | Outcome::Violated { .. })
            };
            assert!(answers.iter().all(checked), "{answers:?}");
        }
    }
}

/// A field of each value of a set, the values of which are numbered (#469).
#[test]
fn a_field_of_each_value_in_a_set_is_read() {
    agreed_on(
        FIELDS,
        "put",
        &[
            "(grade + prior).oral = {A}",
            "some (grade + prior).written",
            "#(grade + prior).oral > 1",
            "x in (grade + prior).oral",
            "all l: (grade + prior).oral | l != C",
            "(grade + prior).oral - {A} != {}",
            "Level.best.oral = {A}",
            "Level.best.oral = {x}",
            "(if { size > 0 } then grade + prior else prior).oral = {A}",
            "(slot + to.slots).left = {0}",
            "#(slot + to.slots).left = 2",
            "1 in (slot + to.slots).left",
            "all i: (slot + to.slots).left | i < 1",
            "max((slot + to.slots).left) in {1, 2}",
            "sum(i: (slot + to.slots).left | i) > 1",
            "Place.slots.left = {0}",
            "elements(list).left = {0}",
            "sum(i: elements(list).held | i) > 1",
            "select(s: elements(list) | s.left > 0).held = {1}",
            "(after(slot) + slot).left = {0}",
            "(slot + Slot { left: size + 3, held: 0, kept: 0 }).left = {0, 3}",
            "all s: Box { slot: Slot { left: size + 99, held: 1, kept: 0 }, who: to }.slot | s.left > 99",
            "some select(s: Box { slot: Slot { left: size + 99, held: 1, kept: 0 }, who: to }.slot + slot | s.left < 99)",
            "all s: keys(Slot { left: size + 99, held: 1, kept: 0 } -> x) | s.left > 99",
            "all s: (Slot { left: size + 99, held: 1, kept: 0 } -> x).{x} | s.left > 99",
            "all s: reachableFrom(slot, slot -> Slot { left: size + 99, held: 1, kept: 0 }) - slot | s.left > 99",
            "Place.boxes.slot = {slot}",
            "#(Place.boxes.slot) > 1",
            "slot in Place.boxes.slot",
            "all s: Place.boxes.slot | s.left < 1",
            "Place.boxes.slot.left = {0}",
            "Place.boxes.who = {Bin}",
            "Place.pages.log = {Log[1]}",
            "#(Place.pages.log) > 1",
            "some l: Place.pages.log | len(l) = 2",
            "Place.pages.at = {Shelf}",
        ],
    );
}

/// A field of each value in the rows of a relation (#469).
#[test]
fn a_field_of_each_value_in_rows_is_read() {
    agreed_on(
        FIELDS,
        "put",
        &[
            "some best.oral",
            "one best.oral",
            "#best.oral > 1",
            "best.oral = Level -> A",
            "best.oral in Level -> {A, B}",
            "x.(best.oral) = {x}",
            "x.(best.oral) = x.best.oral",
            "(best.oral).{A} = {A}",
            "keys(best.oral) = keys(best)",
            "some best.oral & x -> x",
            "#(best.oral ++ x -> A) > 1",
            "#(best.oral + x -> A) > 1",
            "withoutKeys(best.oral, x) = {}",
            "all l: Level.(best.oral) | l = A",
            "select(l: Level | l.(best.oral) = l) = {A}",
            "best.oral = map(l: Level | l.best.oral)",
            "slots.left = Place -> 0",
            "#slots.left = 3",
            "to.(slots.left) = 1",
            "(slots.left).{0} = Place",
            "sum(i: Place.(slots.left) | i) > 1",
            "slots.left = spare.left",
            "slots.left != after(slots).left",
            "after(slots.left) = slots.left",
            "#(spare.left ++ to -> size) > 1",
            "boxes.slot = slots",
            "boxes.slot != Place -> slot",
            "to.(boxes.slot) = slot",
            "#boxes.slot > 3",
            "boxes.slot.left = Place -> 0",
            "boxes.who = Place -> Bin",
            "pages.log = Place -> Log[1]",
            "to.(pages.log) = Log[1]",
            "(slots ++ to -> Slot { left: size + 3, held: 0, kept: 0 }).left = slots.left",
            "(slots + to -> Slot { left: size + 3, held: 0, kept: 0 }).left != slots.left",
            "map(s: Place | s.slots).left = slots.left",
            "some map(g: grade | g).oral",
            "grade.(map(g: grade | g).oral) = grade.oral",
            "map(g: grade + prior | g).oral.{A} != {}",
            "map(s: slot + to.slots | s).left = map(s: slot + to.slots | s.left)",
            "map(g: grade | g).oral.(map(l: Level | l)) = map(g: grade | g.oral)",
            "map(i: {size + 200} | slot).left = {}",
            "map(s: Place | s.boxes).slot.left = Place -> 0",
            "some map(s: Place | elements(list)).left",
            "map(s: Place | s.boxes.who).slots.left = Place -> 0",
            "boxes.who.slots.left.{0} = Place",
            "max(Place.(slots.left)) in {1}",
            "all s: Place.(map(p: Place | Box { slot: Slot { left: size + 99, held: 1, kept: 0 }, who: p }).slot) | s.left > 99",
            "all s: to.((to -> Box { slot: Slot { left: size + 99, held: 1, kept: 0 }, who: to }).slot) | s.left > 99",
        ],
    );
}

/// Paths through rows that a key outside its sort is taken from, or whose
/// values have no atoms (#469).
#[test]
fn paths_through_gathered_rows_are_followed() {
    let up = "map(a: Tile | select(b: Tile | b = a + 1))";
    let cut = format!("withoutKeys({up}, {{at + 3}})");
    let claims = [
        format!("some closure({cut})"),
        format!("#closure({cut}) = 10"),
        format!("closure({cut}) = closure({up})"),
        format!("at.closure({cut}) = at.closure({up})"),
        format!("keys(closure({cut})) = 1..4"),
        format!("(closure({cut})).{{5}} = {{4}}"),
        format!("all b: at.closure({cut}) | b > at"),
        format!("closure(closure({cut})) = closure({up})"),
        format!("t in at.closure({cut} ++ t -> at)"),
        format!("closure(next - withoutKeys({up}, {{size + 7}})) = next"),
        format!("closure(if {{ size > 0 }} then {cut} else next) = next"),
        format!("#closure(next.({cut})) = 0"),
        "closure(withoutKeys(map(a: Tile | a.next), {at + 3})) = next".to_owned(),
        "closure(next ++ map(a: {at + 1} & Tile | at)) != {}".to_owned(),
        "t.(heard.from) = {at}".to_owned(),
        "t.(map(a: Tile | Note { from: a, loud: size, long: 0 }).from) = {t}".to_owned(),
        "(heard.from).{at} = {t}".to_owned(),
        "sum(a: Tile.(heard.from) | a) > 2".to_owned(),
        "#(heard.from.(Tile -> t.heard)) = 1".to_owned(),
        "closure(heard.from) = heard.from".to_owned(),
        "at.closure(heard.from) = {}".to_owned(),
        "at in at.closure(heard.from)".to_owned(),
        "closure(map(a: Tile | a.heard.from).heard.from) = {}".to_owned(),
        format!("reachableFrom(at, {cut}) = at..5"),
        format!("#reachableFrom(at, {cut}) > 2"),
        format!("all b: reachableFrom(at, {cut}) | b < 5"),
        "some b: reachableFrom(at, withoutKeys(map(a: Tile | a.next), {at + 3})) | b != at"
            .to_owned(),
        "reachableFrom(at, heard.from) = {at}".to_owned(),
        "reachableFrom(t.heard, t.heard -> at.heard) = t.heard + at.heard".to_owned(),
        "#reachableFrom(t.heard, map(n: Tile.heard | Tile.heard)) = 2".to_owned(),
        "all n: reachableFrom(t.heard, t.heard -> at.heard) | n.loud < 2".to_owned(),
        "reachableFrom(t.heard, t.heard -> at.heard).loud = {0}".to_owned(),
    ];
    let claims: Vec<_> = claims.iter().map(String::as_str).collect();
    agreed_on(
        "entity Tile = 1..5
data Note = { from: Tile, loud: Int, long: Int }
model Walk {
  scope Int = 0..HIGH
  var size: one Nat
  var at: one Tile
  var next: Tile -> lone Tile
  var heard: Tile -> lone Note
  init { size = 0, at = 1, next = {}, heard = {} }
  behavior go(t: Tile) {
    guard { size < 2 }
    update {
      size = size + 1, at = t, next[t] = at
      heard[t] = Note { from: at, loud: size, long: size }
    }
  }",
        "go",
        &claims,
    );
}

/// A stored relation needs an atom for each key.
#[test]
fn gathered_rows_are_not_stored() {
    let model = parse(
        "enum Level = A | B | C | D | F
data Grade = { oral: Level, written: Level, term: Level }
model School {
  var bonus: Grade -> lone Level
  init { bonus = {} }
  behavior mark(x: Level) { update { bonus = map(g: {Grade { oral: x, written: A, term: A }} | g.oral) } }
  reachable Best { some bonus }
}",
    );
    let refusal = rprob::analyze_safety(&model, STATES).err();
    let refusal = refusal.expect("a refusal").to_string();
    assert!(
        refusal.contains("a relation from Grade needs an atom for each of the 125 values of Grade"),
        "{refusal}"
    );
}
