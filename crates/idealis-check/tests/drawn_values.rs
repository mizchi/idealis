// How many values `all`, `some`, `select`, `map` and `sum` draw from their
// domain is estimated before a model runs (#501): by the reference
// evaluator, to decline a formula that would run for hours, and by the type
// checker, to keep a sum within the integers. The estimate reads the domain,
// not only the type of its values.
use std::path::PathBuf;
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("drawn_{name}_{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The verdicts of one checker, or what it wrote where it gives none.
fn verdicts(name: &str, source: &str, checker: &str) -> Result<Vec<(String, String)>, String> {
    let path = write(&format!("{name}_{checker}"), source);
    let (_, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", checker]);
    let _ = std::fs::remove_file(&path);
    let Ok(serde_json::Value::Array(questions)) = serde_json::from_str(&stdout) else {
        return Err(stderr);
    };
    Ok(questions
        .iter()
        .map(|question| {
            (
                question["question"].as_str().unwrap().to_owned(),
                question["answers"][0]["verdict"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect())
}

/// A sale of lots that nobody stores. A lot has 1.3 * 10^19 values.
fn sale(invariants: &[&str]) -> String {
    let invariants: String = invariants
        .iter()
        .enumerate()
        .map(|(index, formula)| format!("  invariant I{index} {{ {formula} }}\n"))
        .collect();
    format!(
        "enum Card = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8
sequence Pile = Card, max = 20
data Lot = {{ cards: Pile, price: Int }}
sequence Lots = Lot, max = 3
data Trio = {{ a: Card, b: Card, c: Card }}
model Sale {{
  enum Seat = North | South
  scope Int = 0..9
  var hand: one Pile
  var paid: one Int
  var piles: Seat -> one Pile
  init {{ hand = Pile[], paid = 0, piles = Seat -> Pile[] }}
  derive first = Lot {{ cards: Pile[C1, C2], price: 3 }}
  derive second = Lot {{ cards: Pile[C5], price: paid }}
  derive table = Lots[first, second]
  behavior buy(i: 0..1) {{
    guard {{ len(hand) = 0 }}
    update {{ hand = at(table, i).cards, paid = at(table, i).price, piles[North] = at(table, i).cards }}
  }}
{invariants}}}
"
    )
}

#[test]
fn a_domain_of_a_few_values_of_a_large_type_is_read() {
    let formulas = [
        "all l: elements(table) | l.price <= 3",
        "some l: elements(table) | l.price = paid",
        "all l: elements(table) | l.price > 0",
        "sum(l: elements(table) | l.price) = 3 + (if { paid = 3 } then 0 else paid)",
        "sum(l: elements(append(append(table, first), second)) | 1) = 2",
        "#(select(l: elements(table) | l.price > paid)) <= 1",
        "all l: {first, second} | l.price <= 3",
        "all l: {first} + second | some elements(l.cards)",
        "all l: elements(table) - first | l = second",
        "all l: elements(table) & first | l = first",
        "all l: (if { paid = 0 } then elements(table) else {first}) | l.price <= 3",
        "all l: select(k: elements(table) | k.price > 0) | l.price > 0",
        "all p: {hand, Pile[C3]} | len(p) <= 2",
        "all p: {North.piles, hand} | p = hand",
        "all l: elements(table) | all k: elements(table) | all p: {l.cards, k.cards} | len(p) > 0",
        "all p: elements(table).cards | len(p) > 0",
        "fold(l: table, n = 0 | n + sum(k: elements(append(table, l)) | k.price)) >= 0",
    ];
    for (index, formula) in formulas.iter().enumerate() {
        let source = sale(&[formula]);
        let reference = verdicts(&format!("few{index}"), &source, "reference")
            .unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert_ne!(reference[0].1, "unknown", "{formula}");
        let rprob = verdicts(&format!("few{index}"), &source, "rprob")
            .unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert_eq!(reference, rprob, "{formula}");
    }
}

#[test]
fn a_whole_type_is_still_too_many_values() {
    for (index, formula) in [
        "all s, t, u: Trio | s.a = t.a or t.a = u.a or s.b != u.c",
        "all s, t, u: Trio - Trio { a: C1, b: C1, c: C1 } | s.a = t.a or t.b != u.c",
        "all s, t: Trio | all u: (if { paid = 0 } then Trio else {s}) | s.a = t.a or t.b != u.c",
        "all s, t: Trio | some u: select(v: Trio | v.a = s.a) | u.b = t.b",
        "sum(s: Trio | sum(t: Trio | sum(u: Trio | if { s.a = t.a and t.b = u.b } then 1 else 0))) > 0",
    ]
    .iter()
    .enumerate()
    {
        let error = verdicts(&format!("whole{index}"), &sale(&[formula]), "reference")
            .expect_err(formula);
        assert!(
            error.contains("conditions per evaluation, more than 16777216"),
            "{formula}: {error}"
        );
    }
}

// The refusal names the limit that is enough, so it counts what the formula
// draws: 2 lots times 1,000 times 1,000 times 10 numbers.
#[test]
fn a_refusal_counts_the_values_that_are_drawn() {
    let formula = "all l: elements(table) | all a, b: 1..1000 | all c: Int | a + b + c > l.price";
    let error = verdicts("count", &sale(&[formula]), "reference").unwrap_err();
    assert!(
        error.contains("quantifiers test 20000000 conditions per evaluation, more than 16777216; --limit tests=20000000"),
        "{error}"
    );
}

/// A model that asks whether a sum is more than zero.
fn sums(sum: &str) -> String {
    format!(
        "enum Card = A | B
sequence Nums = Int, max = 6
sequence Pile = Card, max = 1
sequence Piles = Pile, max = 4
variant Move = Skip | Pass | Put(Card)
sequence Moves = Move, max = 4
data Note = {{ at: Int, card: Card }}
sequence Notes = Note, max = 6
model Sums {{
  scope Int = 0..1
  var n: one Int
  init {{ n = 0 }}
  behavior go() {{ guard {{ n < 1 }} update {{ n = n + 1 }} }}
  invariant Positive {{ {sum} > 0 }}
}}
"
    )
}

// Computed values may be outside the scope, or longer than their type
// allows, so there may be more of them than the type has values.
#[test]
fn a_sum_over_more_values_than_its_type_has_stays_within_the_integers() {
    let max = i64::MAX;
    for (index, (domain, count)) in [
        ("elements(Nums[n, n + 1, n + 2, n + 3, n + 4])", 5),
        ("elements(Notes[Note { at: n, card: A }, Note { at: n + 1, card: A }, Note { at: n + 2, card: A }, Note { at: n + 3, card: A }, Note { at: n + 4, card: A }])", 5),
        ("elements(Moves[Skip(), Pass()])", 2),
        ("{Skip(), Pass()}", 2),
        ("elements(Piles[Pile[], Pile[A], Pile[B], append(Pile[A], B)])", 4),
    ]
    .into_iter()
    .enumerate()
    {
        let enough = sums(&format!("sum(x: {domain} | {})", max / count));
        for checker in ["reference", "rprob"] {
            let answers = verdicts(&format!("sum{index}"), &enough, checker)
                .unwrap_or_else(|error| panic!("{domain}: {error}"));
            assert_eq!(answers[0].1, "holds", "{domain}: {checker}");
        }
        let error = verdicts(
            &format!("over{index}"),
            &sums(&format!("sum(x: {domain} | {})", max / count + 1)),
            "reference",
        )
        .expect_err(domain);
        assert!(
            error.contains("integer arithmetic may exceed the supported integer range"),
            "{domain}: {error}"
        );
    }
}

// A range has its own number of values, whatever the atoms of the model.
#[test]
fn a_sum_over_a_range_counts_its_integers() {
    let max = i64::MAX;
    let model = |sum: &str| {
        format!(
            "enum Card = A | B
data Stop = {{ floor: Floor, card: Card }}
sequence Stops = Stop, max = 3
model Lift {{
  scope Int = 0..20
  entity Floor = 0..4
  var at: one Floor
  var calls: Card -> set Floor
  var last: one Stop
  var stops: one Stops
  init {{ at = 0, calls = Card -> Floor, last = Stop {{ floor: 1, card: A }}, stops = Stops[] }}
  behavior up() {{ guard {{ at < 4 }} update {{ at = at + 1 }} }}
  invariant Positive {{ {sum} > 0 }}
}}
"
        )
    };
    // Of a set that nobody stores, only the scope is known.
    for (index, (domain, most)) in [
        ("Floor", 5),
        ("A.calls", 5),
        ("select(f: Floor | f in B.calls)", 5),
        ("union(A.calls, B.calls) & Floor", 5),
        (
            "union((elements(append(stops, last)) + elements(stops)).floor, Floor)",
            21,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let enough = model(&format!("sum(f: {domain} | {})", max / most));
        for checker in ["reference", "rprob"] {
            let answers = verdicts(&format!("floors{index}"), &enough, checker)
                .unwrap_or_else(|error| panic!("{domain}: {error}"));
            assert_eq!(answers[0].1, "holds", "{domain}: {checker}");
        }
        let over = model(&format!("sum(f: {domain} | {})", max / 5 + 1));
        let error = verdicts(&format!("floors_over{index}"), &over, "reference").expect_err(domain);
        assert!(
            error.contains("integer arithmetic may exceed the supported integer range"),
            "{domain}: {error}"
        );
    }
}
