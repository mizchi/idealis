//! `all`, `some`, `sum` and `select` over values that are too many for an atom
//! each and are numbered (#465), next to the reference evaluator's answers.
mod support;
use idealis_model::reference::Outcome;
use support::{STATES, agreed, invariants, parse};

fn outcome(answers: &[(String, Outcome)], name: &str) -> Outcome {
    let found = answers.iter().find(|(question, _)| question == name);
    found.unwrap_or_else(|| panic!("no {name}")).1
}

const QUOTE: &str = "data Quote = { base: Int, tax: Int, fee: Int }";

/// A slot that holds one value or none.
#[test]
fn a_stored_value_is_bound() {
    let claims = invariants(&[
        "all q: quote | q.tax = 0",
        "some q: last + quote | q.base = 1",
        "sum(q: last + quote | q.base) < 5",
        "sum(q: {last, last} | q.base) = last.base",
        "#select(q: last + quote | q.tax = 0) <= 1",
        "select(q: quote | q.fee = 1) = quote",
        "select(q: quote | q.tax = 1) != quote",
        "all q: quote | q in {last} or q.base > 0",
        "all q: quote | some r: {last} + quote | r = q",
        "all q: {last} - quote | q.base < 2",
        "all q: quote & {last} | q = last",
        "all q: if { day > 1 } then quote else last | q.base < 3",
        "all q: {last with { tax: day + 9 }} | q.tax > 9",
        "all q: quote | all r: {q with { base: q.base + 8 }} | r.base > 9",
        "sum(q: quote | sum(r: {last} | q.base - r.base)) < 1",
        "all q: quote | fold(i: 1..12, t = q | if { t.base < 9 } then t with { base: t.base + i } else t) != q",
        "all k: 0..day | some q: {last} | q.base <= k",
    ]);
    let answers = agreed(&format!(
        "{QUOTE}
model Billing {{
  scope Int = 0..9
  var day: one Nat
  var quote: lone Quote
  var last: one Quote
  init {{ day = 0, quote = none, last = Quote {{ base: 0, tax: 0, fee: 0 }} }}
  behavior offer() {{
    guard {{ day < 3, all q: quote | q.base < 4 }}
    update {{ day = day + 1, quote = Quote {{ base: day + 1, tax: day, fee: 1 }} }}
  }}
  behavior accept() {{
    guard {{ some q: quote | q != last }}
    update {{ last = quote, quote = select(q: quote | q.tax > 1), day = sum(q: quote | q.tax) }}
  }}
  behavior cancel() {{ update {{ quote = none }} }}
  invariant Small {{ all q: quote | q.base + q.tax + q.fee <= 6 }}
  reachable Taxed {{ some q: quote | q.tax > 0 }}
  transition Kept on accept {{ all q: quote | after(last) = q }}
  transition Dropped on accept {{ all q: after(quote) | q.tax > 1 }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Small"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Taxed"), Outcome::Reachable { depth: 2 });
}

/// The elements of a sequence, and sequences themselves.
#[test]
fn elements_and_sequences_are_bound() {
    let claims = invariants(&[
        "all q: elements(quotes) | q.base < 2",
        "some q: elements(quotes) | q.tax = 1",
        "sum(q: elements(quotes) | q.base) < 3",
        "#select(q: elements(quotes) | q.tax > 0) = 0",
        "all q: elements(tail(quotes)) | q.tax = 1",
        "all s: {quotes, tail(quotes)} | len(s) < 2",
        "some s: {quotes, Quotes[]} | len(s) = 0",
        "sum(s: {quotes, tail(quotes)} | len(s)) < 3",
        "all s: {quotes} | all q: elements(s) | q in elements(quotes)",
        "#select(s: {quotes, Quotes[]} | s != quotes) = 1",
        "all s: {append(quotes, Quote { base: 9, tax: 0, fee: 0 })} | len(s) <= 2",
        "all q: elements(quotes) | some s: {quotes} | at(s, 0) = q",
    ]);
    let answers = agreed(&format!(
        "{QUOTE}
sequence Quotes = Quote, max = 2
model Billing {{
  scope Int = 0..4
  var quotes: one Quotes
  init {{ quotes = Quotes[] }}
  behavior offer() {{
    guard {{ len(quotes) < 2 }}
    update {{ quotes = append(quotes, Quote {{ base: len(quotes) + 1, tax: len(quotes), fee: 1 }}) }}
  }}
  behavior drop() {{ guard {{ some q: elements(quotes) | q.fee > 0 }} update {{ quotes = tail(quotes) }} }}
  invariant Small {{ all q: elements(quotes) | q.base + q.tax + q.fee <= 6 }}
  {claims}
}}"
    ));
    assert_eq!(outcome(&answers, "Small"), Outcome::Holds);
}

/// The rows of a relation, by a key that is bound as well.
#[test]
fn rows_with_numbered_values_are_bound() {
    let claims = invariants(&[
        "all s: Shop | all q: s.quote | q.base < 3",
        "all s: Shop | some q: s.quote | q.base = 0",
        "sum(s: Shop | sum(q: s.quote | q.base)) < 5",
        "#select(q: East.quote | q.tax > 0) = 0",
        "all q: East.quote + West.quote | q.fee = 0",
        "all q: East.quote | q not in West.quote",
        "all s: keys(quote) | some q: s.quote | q.base >= q.tax",
    ]);
    agreed(&format!(
        "{QUOTE}
enum Shop = East | West
model Billing {{
  scope Int = 0..5
  var day: one Nat
  var quote: Shop -> lone Quote
  init {{ day = 0, quote = {{}} }}
  behavior offer(s: Shop) {{
    guard {{ day < 3, all q: s.quote | q.base < 2 }}
    update {{ day = day + 1, quote[s] = Quote {{ base: day, tax: 0, fee: 0 }} }}
  }}
  behavior tax(s: Shop) {{
    guard {{ some q: s.quote | q.tax = 0 }}
    update {{ quote[s] = select(q: s.quote | q.base > 0), day = 3 }}
  }}
  {claims}
}}"
    ));
}

/// Records without integers may be too many for an atom each, too.
#[test]
fn records_of_atoms_are_bound() {
    let answers = agreed(
        "enum Level = A | B | C | D | F
data Grade = { oral: Level, written: Level, term: Level }
model School {
  var grade: lone Grade
  init { grade = none }
  behavior mark(x: Level, y: Level) { update { grade = Grade { oral: x, written: y, term: A } } }
  invariant Terms { all g: grade | g.term = A }
  invariant Equal { all g: grade | g.oral = g.written }
  reachable Best { some g: grade | g = Grade { oral: A, written: A, term: A } }
}",
    );
    assert_eq!(outcome(&answers, "Terms"), Outcome::Holds);
    assert_eq!(outcome(&answers, "Equal"), Outcome::Violated { depth: 1 });
    assert_eq!(outcome(&answers, "Best"), Outcome::Reachable { depth: 1 });
}

/// Nothing lists the values of a sort whose values are numbered, and the rows
/// of a `map` need a key that has an atom.
#[test]
fn a_whole_sort_and_a_map_are_refused() {
    for claim in [
        "some g: Grade | g.oral = A and grade = g",
        "#select(g: Grade | g.oral = A) = 25",
        "some map(g: grade | g.oral)",
    ] {
        let model = parse(&format!(
            "enum Level = A | B | C | D | F
data Grade = {{ oral: Level, written: Level, term: Level }}
model School {{
  var grade: lone Grade
  init {{ grade = none }}
  behavior mark(x: Level) {{ update {{ grade = Grade {{ oral: x, written: A, term: A }} }} }}
  reachable Asked {{ {claim} }}
}}"
        ));
        let refusal = rprob::analyze_safety(&model, STATES).err();
        let refusal = refusal.expect("a refusal").to_string();
        assert!(
            refusal.contains("the values of Grade are too many for an atom each"),
            "{claim}: {refusal}"
        );
    }
}
