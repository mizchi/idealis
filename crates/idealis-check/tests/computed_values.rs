//! Records, variants and sequences that hold an integer a step computes, in
//! expressions that only read them (#428). Every checker with structured
//! values gives the answers of the reference evaluator.
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

/// The verdict and depth of each question, or why the checker has none.
fn answers(name: &str, source: &str, checker: &str) -> Vec<String> {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let run = RUNS.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "computed-values-{name}-{}-{run}.ideal",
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
        // `explicit` writes out every value of a sort, which has a limit.
        let found = answers(name, source, checker);
        if checker == "explicit" && found[0].contains("materialization limit") {
            continue;
        }
        assert_eq!(found, expected, "{name}: {checker}");
    }
}

/// `put` notes the count after it in every kind of value, and `go` reads
/// what `put` writes. `more` makes a record too large for one bit each.
fn store(more: bool, update: &str, property: &str) -> String {
    let (fields, values) = if more {
        (", more: Int, held: Int", ", more: 0, held: 0")
    } else {
        ("", "")
    };
    let source = format!(
        "model Store {{
  enum Place = Shelf | Cart
  data Entry = {{ place: Place, left: Int{fields} }}
  variant Mark = Left(Int) | Gone
  sequence Log = Entry, max = 2
  var count: Place -> one Nat
  var note: lone Entry
  var mark: one Mark
  var marks: set Mark
  var log: one Log
  var rows: Place -> lone Entry
  var last: one Int
  init {{ count = Place -> 1, no note, mark = Gone(), no marks, log = Log[], no rows, last = 0 }}
  behavior put(to: Place) {{
    guard {{ to.count < 3 }}
    update {{
      count[to] = to.count + 1
      note = Now
      mark = Left(to.count + 1)
      marks = marks + Left(to.count + 1)
      log = append(take(log, 1), Now)
      rows[to] = Now
    }}
  }}
  behavior go(to: Place) includes put(to) {{ update {{ last = {update} }} }}
  not step put
  transition Noted on go {{ {property} }}
  reachable Three {{ last = 3 }}
  invariant Below {{ last < 3 }}
  scope Int = 0..4
}}\n"
    );
    [("Now", 1), ("Next", 2), ("Past", 9)]
        .iter()
        .fold(source, |source, (name, step)| {
            let entry = format!("Entry {{ place: to, left: to.count + {step}{values} }}");
            source.replace(name, &entry)
        })
}

#[test]
fn a_property_names_the_value_that_a_step_stores() {
    for (name, property, verdict) in [
        ("equal", "after(note) = Now", "holds null"),
        ("other", "after(note) = Next", "violated 1"),
        ("not-equal", "after(note) != Next", "holds null"),
        // No stored value is the one that leaves the scope.
        ("outside", "after(note) = Past", "violated 1"),
        ("not-outside", "after(note) != Past", "holds null"),
        ("in", "Now in after(note)", "holds null"),
        ("not-in", "Past not in after(note)", "holds null"),
        (
            "either",
            "(if { to = Cart } then Now else after(note)) = after(note)",
            "holds null",
        ),
        ("variant", "after(mark) = Left(to.count + 1)", "holds null"),
        (
            "variant-outside",
            "after(mark) = Left(to.count + 9)",
            "violated 1",
        ),
        ("row", "after(to.rows) = Now", "holds null"),
        (
            "sequence",
            "after(log) = append(take(before(log), 1), Now)",
            "holds null",
        ),
        (
            "sequence-other",
            "after(log) = append(take(before(log), 1), Next)",
            "violated 1",
        ),
        (
            "sequence-outside",
            "after(log) != append(take(before(log), 1), Past)",
            "holds null",
        ),
        (
            "literal",
            "after(log) = Log[Now] or len(after(log)) = 2",
            "holds null",
        ),
    ] {
        for more in [false, true] {
            agree(
                &format!("{name}-{more}"),
                &store(more, "0", property),
                &[&format!("Noted {verdict}")],
            );
        }
    }
}

#[test]
fn a_set_holds_values_outside_the_scope_until_it_is_stored() {
    for (name, property, verdict) in [
        ("member", "Left(to.count + 1) in after(marks)", "holds null"),
        (
            "no-member",
            "Left(to.count + 9) in after(marks)",
            "violated 1",
        ),
        (
            "added",
            "after(marks) = before(marks) + Left(to.count + 1)",
            "holds null",
        ),
        // The added value counts, though it has no code.
        (
            "counted",
            "#(before(marks) + Left(to.count + 9)) = #(before(marks)) + 1",
            "holds null",
        ),
        (
            "twice",
            "#(Left(to.count + 9) + Left(to.count + 9)) = 1",
            "holds null",
        ),
        (
            "apart",
            "#(Left(to.count + 9) + Left(to.count + 8)) = 2",
            "holds null",
        ),
        (
            "removed",
            "Left(to.count + 1) not in after(marks) - Left(to.count + 1)",
            "holds null",
        ),
        (
            "met",
            "some after(marks) & Left(to.count + 1)",
            "holds null",
        ),
        (
            "unmet",
            "no after(marks) & Left(to.count + 9)",
            "holds null",
        ),
        (
            "some",
            "some Left(to.count + 9) - before(marks)",
            "holds null",
        ),
        ("element", "Now in elements(after(log))", "holds null"),
        (
            "element-outside",
            "Past in elements(after(log))",
            "violated 1",
        ),
        (
            "elements",
            "elements(after(log)) = Now + elements(take(before(log), 1))",
            "holds null",
        ),
        ("rows", "Now in Place.after(rows)", "holds null"),
        (
            "rows-outside",
            "Past not in Place.after(rows)",
            "holds null",
        ),
    ] {
        for more in [false, true] {
            agree(
                &format!("{name}-{more}"),
                &store(more, "0", property),
                &[&format!("Noted {verdict}")],
            );
        }
    }
}

#[test]
fn a_step_reads_the_values_that_it_stores() {
    for (name, update) in [
        ("field", "at(log', 0).left"),
        ("atom-field", "if { at(log', 0).place = to } then 3 else 1"),
        ("whole", "if { note' = Now } then 3 else 1"),
        ("both-computed", "if { at(log', 0) = note' } then 3 else 1"),
        (
            "both-outside",
            "if { append(log, Past) = append(log, Past) } then 3 else 1",
        ),
        (
            "outside-apart",
            "if { Past in elements(append(log, Next)) } then 1 else 3",
        ),
        ("elements", "#(elements(log')) + 1"),
        ("fields", "#(elements(append(log', Past)).left) + 1"),
        ("member", "if { Now in elements(log') } then 3 else 1"),
        ("removed", "len(removeAll(log', Now)) + 2"),
        ("kept", "len(removeAll(append(log', Past), Past)) + 1"),
        ("row", "(to.(rows')).left"),
        (
            "other-row",
            "if { some Shelf.(rows') and Shelf.(rows') = note' } then 3 else 1",
        ),
        ("payload", "if { mark' = Left(to.count + 1) } then 3 else 1"),
        ("marks", "#(marks' - Left(to.count + 1)) + 2"),
    ] {
        for more in [false, true] {
            agree(
                &format!("{name}-{more}"),
                &store(more, update, "after(count) != count"),
                &["Noted holds null"],
            );
        }
    }
}

/// A stored set or sequence loses the value before it is stored, so the
/// value may leave the scope.
#[test]
fn a_removed_value_is_not_stored() {
    let source = |marks: &str, log: &str| {
        store(false, "0", "after(count) != count")
            .replace("marks = marks + Left(to.count + 1)", marks)
            .replace(
                "log = append(take(log, 1), Entry { place: to, left: to.count + 1 })",
                log,
            )
    };
    let log = "log = append(take(log, 1), Entry { place: to, left: to.count + 1 })";
    for (name, marks, log, declared) in [
        (
            "set",
            "marks = marks + Left(1) - Left(to.count + 9)",
            log,
            "holds null",
        ),
        (
            "met",
            "marks = (marks + Left(2)) & Left(to.count + 1)",
            log,
            "holds null",
        ),
        (
            "left",
            "marks = Left(to.count + 9) - Left(1)",
            log,
            "unknown null",
        ),
        (
            "sequence",
            "marks = marks",
            "log = removeAll(append(take(log, 1), Entry { place: to, left: to.count + 9 }), Entry { place: to, left: to.count + 9 })",
            "holds null",
        ),
        (
            "kept",
            "marks = marks",
            "log = removeAll(append(take(log, 1), Entry { place: to, left: to.count + 9 }), Entry { place: to, left: to.count + 1 })",
            "unknown null",
        ),
    ] {
        agree(
            name,
            &source(marks, log),
            &[&format!("Declarations {declared}")],
        );
    }
}

/// An integer of the scope can still miss the sort of its field.
#[test]
fn a_field_outside_its_range_equals_no_stored_value() {
    let source = |property: &str| {
        format!(
            "model Days {{
  entity Day = 1..2
  data Plan = {{ day: Day, left: Nat }}
  var day: one Day
  var plan: one Plan
  init {{ day = 1, plan = Plan {{ day: 1, left: 0 }} }}
  behavior turn(to: Day) {{ update {{ day = to plan = Plan {{ day: to, left: 1 }} }} }}
  transition Turned on turn {{ {property} }}
  scope Int = -1..3
}}\n"
        )
    };
    for (name, property, verdict) in [
        (
            "range",
            "after(plan) = Plan { day: day + 1, left: 1 }",
            "violated 1",
        ),
        (
            "range-apart",
            "Plan { day: day + 2, left: 1 } != after(plan)",
            "holds null",
        ),
        (
            "negative",
            "after(plan) != Plan { day: to, left: day - 2 }",
            "holds null",
        ),
        (
            "same",
            "Plan { day: day + 2, left: day - 2 } = Plan { day: day + 2, left: day - 2 }",
            "holds null",
        ),
    ] {
        agree(name, &source(property), &[&format!("Turned {verdict}")]);
    }
}

/// A binder visits the elements of a computed sequence one by one (#461).
/// Unrolling it over the sort would drop an element without a code, so
/// `select`, which gives the elements themselves, is refused.
#[test]
fn a_binder_visits_computed_values() {
    let counted = |condition: &str| {
        let next = format!("if {{ {condition} }} then 3 else 1");
        store(false, &next, "after(count) != count")
    };
    agree(
        "binder",
        &counted("some e: elements(log') | e.left = 2"),
        &["Three reachable 1", "Noted holds null"],
    );
    let source = counted("some select(e: elements(log') | e.left = 2)");
    let found = answers("selected", &source, "rprob");
    assert!(
        found.len() == 1 && found[0].contains("the domain of e may hold values outside the scope"),
        "{found:?}"
    );
}
