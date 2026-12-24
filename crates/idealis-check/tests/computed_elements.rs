//! Sequences that hold integers a step computes (#426). `reference` and
//! `rprob` answer them alike, and where the value can be listed the model is
//! compared with one that lists it.
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

/// The verdict and depth of each question, or why the checker has none.
fn answers(name: &str, source: &str, checker: &str) -> Vec<String> {
    let path = std::env::temp_dir().join(format!(
        "computed-elements-{name}-{}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", checker])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let Ok(report) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return vec![String::from_utf8_lossy(&output.stderr).trim().to_owned()];
    };
    (report.as_array().unwrap().iter())
        .map(|entry| {
            let answer = &entry["answers"][0];
            let text = |key: &str| answer[key].as_str().unwrap_or_default().to_owned();
            format!(
                "{} {} {}",
                text("question"),
                text("verdict"),
                answer["depth"]
            )
        })
        .collect()
}

/// Every checker with sequences gives the answers of the reference
/// evaluator, among them the ones listed.
fn agree(name: &str, source: &str, listed: &[&str]) {
    let expected = answers(name, source, "reference");
    assert!(expected.len() > 1, "{name}: {expected:?}");
    for answer in listed {
        assert!(
            expected.iter().any(|found| found == answer),
            "{name}: {answer} in {expected:?}"
        );
    }
    for checker in CHECKERS {
        assert_eq!(
            answers(name, source, checker),
            expected,
            "{name}: {checker}"
        );
    }
}

struct Store<'a> {
    /// The sort `Log` and the sorts it needs.
    sorts: &'a str,
    log: &'a str,
    /// Behaviors and properties of the test.
    rest: &'a str,
    ints: &'a str,
}

impl Store<'_> {
    fn source(&self) -> String {
        let Self {
            sorts,
            log,
            rest,
            ints,
        } = self;
        format!(
            "model Store {{
  enum Place = Shelf | Cart | Bin
  {sorts}
  var count: Place -> one Nat
  var log: one Log
  var last: lone Int
  var size: one Nat
  init {{ count = Place -> 1, log = Log[], no last, size = 0 }}
  behavior put(to: Place) {{
    guard {{ to.count < 3 }}
    update {{ count[to] = to.count + 1 log = {log} }}
  }}
  {rest}
  reachable Full {{ len(log) = 2 }}
  reachable Alone {{ len(log) = 1 }}
  reachable Moved {{ all p: Place | p.count = 2 }}
  scope Int = {ints}
}}\n"
        )
    }
}

const INTS: &str = "sequence Log = Int, max = 2";

#[test]
fn a_computed_integer_is_stored_in_a_sequence() {
    let holds = "reachable Three { 3 in elements(log) }
  invariant Small { all n: Int | n in elements(log) implies n <= 3 }
  invariant Ordered { len(log) = 2 implies at(log, 0) != 1 }";
    for (name, sorts, log, ints, listed) in [
        (
            "appended",
            INTS,
            "append(log, to.count + 1)",
            "0..4",
            &["Full reachable 2", "Three reachable 2"][..],
        ),
        (
            "natural",
            "sequence Log = Nat, max = 2",
            "append(log, to.count + 1)",
            "-1..4",
            &["Full reachable 2"][..],
        ),
        (
            "negative",
            INTS,
            "append(log, to.count - 2)",
            "-2..4",
            &["Full reachable 2"][..],
        ),
        // A negative integer of the scope is no Nat, so the step leaves the
        // scope, and so does an integer past it.
        (
            "no-natural",
            "sequence Log = Nat, max = 2",
            "append(log, to.count - 2)",
            "-2..4",
            &["Full unknown null"][..],
        ),
        (
            "past-the-scope",
            INTS,
            "append(log, to.count + 4)",
            "0..4",
            &["Full unknown null"][..],
        ),
        (
            "literal",
            INTS,
            "Log[to.count + 1, #(Place & to)]",
            "0..4",
            &["Full reachable 1", "Moved reachable 3"][..],
        ),
        (
            "chosen",
            INTS,
            "if { len(log) < 2 } then append(log, to.count + 1) else log",
            "0..4",
            &["Full reachable 2", "Moved reachable 3"][..],
        ),
        // The sequence does not fit one word with the other sorts.
        (
            "long",
            "sequence Log = Int, max = 4",
            "append(log, to.count + 1)",
            "0..4",
            &["Full reachable 2", "Moved reachable 3"][..],
        ),
    ] {
        let store = Store {
            sorts,
            log,
            rest: holds,
            ints,
        };
        agree(name, &store.source(), listed);
    }
}

#[test]
fn an_element_that_is_not_stored_may_leave_the_scope() {
    for (name, log, listed) in [
        (
            "taken",
            "take(append(log, to.count + 9), len(log))",
            &["Alone unreachable null", "Moved reachable 3"][..],
        ),
        (
            "dropped",
            "tail(Log[to.count + 9, to.count + 1])",
            &["Alone reachable 1", "Moved reachable 3"][..],
        ),
        (
            "removed-at",
            "removeAt(append(log, to.count + 9), len(log))",
            &["Alone unreachable null", "Moved reachable 3"][..],
        ),
        (
            "removed-all",
            "removeAll(append(append(tail(log), to.count + 9), to.count + 1), to.count + 9)",
            &["Alone reachable 1", "Moved reachable 3"][..],
        ),
        (
            "removed-other",
            "removeAll(append(log, to.count + 9), to.count + 8)",
            &["Alone unknown null"][..],
        ),
        (
            "removed-stored",
            "append(removeAll(take(log, 1), to.count + 1), to.count + 1)",
            &["Alone reachable 1", "Full reachable 2"][..],
        ),
    ] {
        let store = Store {
            sorts: INTS,
            log,
            rest: "reachable Two { 2 in elements(log) }",
            ints: "0..4",
        };
        agree(name, &store.source(), listed);
    }
}

/// The sequence after a step is read in the same step and in properties.
#[test]
fn a_sequence_of_computed_integers_is_read() {
    for (name, update, listed) in [
        ("length", "size = len(log')", &["Size reachable 2"][..]),
        ("item", "last = at(log', 0)", &["Last reachable 1"][..]),
        // Only one of the two integers is stored.
        (
            "newest",
            "last = at(append(log, to.count + 1), len(log))",
            &["Last reachable 1"][..],
        ),
        (
            "missing",
            "last = at(append(log, to.count + 9), 5)",
            &["Last unreachable null"][..],
        ),
        (
            "past-the-scope",
            "last = at(append(log, to.count + 9), len(log))",
            &["Last unknown null"][..],
        ),
        (
            "counted",
            "size = #(elements(append(log', to.count + 9)))",
            &["Size reachable 1"][..],
        ),
        (
            "member",
            "size = if { to.count + 1 in elements(log') and to.count + 9 not in elements(log') } then 2 else 0",
            &["Size reachable 1"][..],
        ),
        (
            "compared",
            "size = if { log' = append(log, to.count + 1) and log' != append(log, to.count + 9) } then 2 else 0",
            &["Size reachable 1"][..],
        ),
    ] {
        let rest = format!(
            "behavior go(to: Place) includes put(to) {{ guard {{ len(log) < 2 }} update {{ {update} }} }}
  transition Logged on go {{ after(log) = append(before(log), to.count + 1) }}
  transition Literal on go {{ no elements(before(log)) implies after(log) = Log[before(to.count) + 1] }}
  transition Other on go {{ after(log) != append(before(log), to.count + 9) }}
  transition Same on go {{ append(before(log), to.count + 9) = append(before(log), to.count + 9) }}
  transition Wrong on go {{ after(log) = append(before(log), to.count + 2) }}
  reachable Last {{ last = 2 }}
  reachable Size {{ size = 2 }}"
        );
        let store = Store {
            sorts: INTS,
            log: "append(log, to.count + 1)",
            rest: &rest,
            ints: "0..4",
        };
        agree(name, &store.source(), listed);
    }
}

#[test]
fn records_and_variants_in_a_sequence_hold_computed_integers() {
    let records = "data Entry = { place: Place, left: Nat }\n  sequence Log = Entry, max = 2";
    let months = "entity Month = 1..3\n  data Entry = { place: Place, month: Month }\n  sequence Log = Entry, max = 2";
    let variants = "variant Mark = Left(Int) | Gone\n  sequence Log = Mark, max = 2";
    for (name, sorts, log, listed) in [
        (
            "record",
            records,
            "append(log, Entry { place: to, left: to.count + 1 })",
            &["Full reachable 2"][..],
        ),
        (
            "record-past-the-scope",
            records,
            "append(log, Entry { place: to, left: to.count + 4 })",
            &["Full unknown null"][..],
        ),
        (
            "record-not-stored",
            records,
            "take(append(log, Entry { place: to, left: to.count + 9 }), len(log))",
            &["Alone unreachable null", "Moved reachable 3"][..],
        ),
        // Outside its range a field breaks the declaration.
        (
            "record-outside-its-range",
            months,
            "append(log, Entry { place: to, month: to.count + 3 })",
            &["Declarations violated 1"][..],
        ),
        (
            "variant",
            variants,
            "append(log, Left(to.count + 1))",
            &["Full reachable 2"][..],
        ),
        (
            "variant-past-the-scope",
            variants,
            "append(log, Left(to.count + 4))",
            &["Full unknown null"][..],
        ),
        (
            "variant-chosen",
            variants,
            "append(log, if { to = Bin } then Gone() else Left(to.count + 1))",
            &["Full reachable 2"][..],
        ),
    ] {
        let store = Store {
            sorts,
            log,
            rest: "behavior go(to: Place) includes put(to) { guard { len(log) < 2 } update { size = len(log') } }
  reachable Size { size = 2 }",
            ints: "0..4",
        };
        agree(name, &store.source(), listed);
    }
}

/// A relation holds a sequence for each key, whose values fit one word or
/// are numbered.
#[test]
fn each_row_may_hold_a_sequence_of_computed_integers() {
    for (max, update) in [
        (2, "logs[to] = append(to.logs, to.count + 1)"),
        (3, "logs = logs ++ to -> append(to.logs, to.count + 1)"),
    ] {
        let source = format!(
            "model Store {{
  enum Place = Shelf | Cart
  sequence Log = Int, max = {max}
  var count: Place -> one Nat
  var logs: Place -> one Log
  var size: one Nat
  init {{ count = Place -> 1, logs = Place -> Log[], size = 0 }}
  behavior put(to: Place) {{
    guard {{ to.count < 3 }}
    update {{ count[to] = to.count + 1 {update} }}
  }}
  behavior go(to: Place) includes put(to) {{ update {{ size = len(to.(logs')) }} }}
  invariant Held {{ all p: Place | len(p.logs) = p.count - 1 }}
  reachable Both {{ all p: Place | 2 in elements(p.logs) }}
  reachable Size {{ size = 2 }}
  transition Logged on go {{ to.after(logs) = append(to.before(logs), to.count + 1) }}
  scope Int = 0..3
}}\n"
        );
        agree(
            &format!("rows-{max}"),
            &source,
            &["Held holds null", "Both reachable 2", "Size reachable 2"],
        );
    }
}
