//! Relations whose values have too many forms for one bit each, so that
//! `rprob` numbers them (#427). Every checker with structured values gives
//! the answers of the reference evaluator.
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn run(name: &str, source: &str, args: &[&str]) -> std::process::Output {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let run = RUNS.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "numbered-rows-{name}-{}-{run}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    let args = args.iter().map(|arg| match *arg {
        "MODEL" => path.to_str().unwrap(),
        arg => arg,
    });
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    output
}

/// The verdict and depth of each question, or why the checker has none.
fn answers(name: &str, source: &str, checker: &str) -> Vec<String> {
    let output = run(name, source, &["MODEL", "--checker", checker]);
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
        assert_eq!(
            answers(name, source, checker),
            expected,
            "{name}: {checker}"
        );
    }
}

/// `put` writes the logs of the places. A log of three integers of `0..3`
/// has 85 forms. Whether a place has a log is asked only where it may have
/// none: of one log it is a type error (#459).
fn logs(mult: &str, update: &str, rest: &str) -> String {
    let (guard, has, gone) = match mult {
        "one" => ("", "", ""),
        _ => (
            ", some to.logs, some b.logs",
            "some p.logs and ",
            "reachable Gone { some p: Place | no p.logs }",
        ),
    };
    format!(
        "model Store {{
  enum Place = Shelf | Cart | Bin
  sequence Log = Int, max = 3
  var count: Place -> one Nat
  var logs: Place -> {mult} Log
  var size: one Nat
  init {{ count = Place -> 1, logs = Place -> Log[], size = 0 }}
  behavior put(to: Place, b: Place) {{
    guard {{ to.count < 3{guard} }}
    update {{ count[to] = to.count + 1 {update} }}
  }}
  {rest}
  reachable Two {{ some p: Place | {has}len(p.logs) = 2 }}
  {gone}
  reachable Ones {{ all p: Place | {has}1 in elements(p.logs) }}
  scope Int = 0..3
}}\n"
    )
}

#[test]
fn one_row_of_a_numbered_relation_is_replaced() {
    for (name, mult, update, listed) in [
        (
            "row",
            "one",
            "logs[to] = append(to.logs, 1)",
            &[
                "Two reachable 2",
                "Ones reachable 3",
                "Declarations holds null",
            ][..],
        ),
        (
            "computed-element",
            "one",
            "logs[to] = append(to.logs, to.count + 1)",
            &["Two reachable 2", "Declarations holds null"],
        ),
        (
            "chosen-row",
            "one",
            "if { to != Bin } then { logs[to] = append(to.logs, 1) }",
            &["Two reachable 2", "Ones unreachable null"],
        ),
        (
            "every-row",
            "one",
            "logs = Shelf -> Log[1, 1] + Cart -> Log[1] + Bin -> Log[1]",
            &["Two reachable 1", "Ones reachable 1"],
        ),
        (
            "map",
            "one",
            "logs = map(p: Place | if { p = to } then append(p.logs, 1) else p.logs)",
            &["Two reachable 2", "Ones reachable 3"],
        ),
        (
            "map-of-some",
            "lone",
            "logs = map(p: Place - to | if { some p.logs } then append(p.logs, 1) else Log[2])",
            &["Two reachable 2", "Gone reachable 1"],
        ),
        (
            "emptied",
            "lone",
            "logs[to] = if { b = Bin } then none else append(to.logs, 1)",
            &["Two reachable 2", "Gone reachable 1"],
        ),
        (
            "missing",
            "one",
            "logs[to] = if { b = Bin } then none else append(to.logs, 1)",
            &["Declarations violated 1"],
        ),
    ] {
        agree(name, &logs(mult, update, ""), listed);
    }
}

#[test]
fn a_key_with_two_values_breaks_the_declaration() {
    for (name, update, listed) in [
        (
            "two-rows",
            "logs[to] = append(to.logs, 1) logs[b] = append(b.logs, 2)",
            &["Declarations violated 1"][..],
        ),
        (
            "same-value",
            "logs[to] = append(to.logs, 1) logs[b] = append(b.logs, 1)",
            &["Declarations unknown null", "Ones reachable 2"],
        ),
        (
            "over",
            "logs = logs ++ (to -> Log[1] + b -> Log[2])",
            &["Declarations violated 1"],
        ),
        (
            "constant",
            "logs = Place -> Log[1] + Bin -> Log[2]",
            &["Declarations violated 1", "Ones unknown null"],
        ),
        // The scope is decided first, as in the other checkers.
        (
            "scope-first",
            "logs[to] = Log[1] logs[b] = Log[2] size = size + 9",
            &["Declarations unknown null"],
        ),
        (
            "element-out-of-scope",
            "logs[to] = Log[b.count + 9] logs[b] = Log[2]",
            &["Declarations unknown null"],
        ),
    ] {
        agree(name, &logs("one", update, ""), listed);
        agree(&format!("{name}-lone"), &logs("lone", update, ""), &[]);
    }
}

#[test]
fn a_changed_row_is_read_in_the_same_step_and_in_properties() {
    let read = |update: &str, property: &str| {
        format!(
            "behavior go(to: Place, b: Place) includes put(to, b) {{ update {{ {update} }} }}
  not step put
  transition Moved on go {{ {property} }}"
        )
    };
    for (name, update, property) in [
        (
            "row",
            "size = len(to.(logs'))",
            "after(logs) = withoutKeys(before(logs), to) + to -> append(take(before(to.logs), 2), 1)",
        ),
        (
            "other-row",
            "size = len(b.(logs'))",
            "after(logs) != withoutKeys(before(logs), to) + to -> append(take(before(to.logs), 2), 2)",
        ),
        (
            "keys",
            "size = #(keys(logs' - to -> Log[1]))",
            "to -> after(to.logs) + withoutKeys(before(logs), to) in after(logs)",
        ),
        (
            "copied",
            "size = len(b.(withoutKeys(logs', to) + to -> tail(to.(logs'))))",
            "some after(logs) - (withoutKeys(before(logs), to) + to -> Log[1])",
        ),
        (
            "every-row",
            "size = len(Bin.(logs'))",
            "after(logs) = Shelf -> after(Shelf.logs) + Cart -> after(Cart.logs) + Bin -> after(Bin.logs)",
        ),
    ] {
        agree(
            name,
            &logs(
                "one",
                "logs[to] = append(take(to.logs, 2), 1)",
                &read(update, property),
            ),
            &["Declarations holds null"],
        );
    }
}

#[test]
fn the_first_rows_are_listed() {
    for (name, rows, listed) in [
        (
            "listed",
            "Shelf -> Log[1, 1] + (Cart + Bin) -> Log[1]",
            &["Two reachable 0", "Ones reachable 0"][..],
        ),
        (
            "read-back",
            "map(p: Place | if { p = Bin } then Log[1, 1] else Log[])",
            &["Two reachable 0", "Ones unreachable null"],
        ),
    ] {
        let source = logs("one", "logs[to] = Log[]", "")
            .replace("logs = Place -> Log[],", &format!("logs = {rows},"));
        agree(name, &source, listed);
    }
}

/// `Slot` has 125 forms in `0..4`, and 27 in `0..2`.
fn slots(keys: &str, mult: &str, update: &str, high: i64) -> String {
    format!(
        "model Store {{
  {keys}
  data Slot = {{ left: Int, held: Int, kept: Int }}
  var slots: Place -> {mult} Slot
  init {{ slots = Place -> Slot {{ left: 0, held: 0, kept: 0 }} }}
  behavior put(to: Place) {{ update {{ {update} }} }}
  reachable All {{ all p: Place | p.slots.left = 1 }}
  reachable One {{ some p: Place | p.slots.left = 1 }}
  scope Int = 0..{high}
}}\n"
    )
}

#[test]
fn a_wider_scope_keeps_the_answers_of_a_record_row() {
    for (name, update) in [
        ("with", "slots[to] = to.slots with { left: 1 }"),
        (
            "computed",
            "slots[to] = Slot { left: to.slots.left + 1, held: 0, kept: to.slots.kept }",
        ),
    ] {
        for high in [2, 4] {
            agree(
                &format!("{name}-{high}"),
                &slots("enum Place = Shelf | Cart", "one", update, high),
                &["All reachable 2"],
            );
        }
    }
}

#[test]
fn a_row_outside_the_range_of_the_keys_breaks_the_declaration() {
    let slot = "Slot { left: 1, held: 0, kept: 0 }";
    // A key is written as a number outside the ends only where a config pins
    // them (#433).
    let pinned = "rel last: one Nat
  entity Place = 1..last
  config two { last = 2 }";
    for (name, update, listed) in [
        (
            "inside",
            format!("slots[2] = {slot}"),
            "Declarations holds null",
        ),
        (
            "row",
            format!("slots[3] = {slot}"),
            "Declarations violated 1",
        ),
        (
            "over",
            format!("slots = slots ++ 3 -> {slot}"),
            "Declarations violated 1",
        ),
        (
            "chosen",
            format!("slots = slots ++ (if {{ to = 1 }} then 3 else to) -> {slot}"),
            "Declarations violated 1",
        ),
        (
            "removed",
            "slots = withoutKeys(slots, 3)".to_owned(),
            "Declarations holds null",
        ),
        (
            "read",
            format!("slots[to] = if {{ some 1.slots }} then {slot} else {slot} with {{ left: 2 }}"),
            "Declarations holds null",
        ),
    ] {
        for mult in ["one", "lone"] {
            for high in [3, 4] {
                agree(
                    &format!("{name}-{mult}-{high}"),
                    &slots(pinned, mult, &update, high),
                    &[listed],
                );
            }
        }
    }
}

/// A key may have two values where such rows are compared as a whole (#467).
#[test]
fn rows_that_give_a_key_two_values_are_compared() {
    let rows = "withoutKeys(logs, to + b) + to -> Log[1] + b -> Log[2]";
    for (test, found) in [
        ("after(logs) !=", "Moved holds null"),
        ("after(logs) in", "Moved violated 1"),
    ] {
        let source = logs(
            "one",
            "logs[to] = append(to.logs, 1)",
            &format!("transition Moved on put {{ {test} {rows} }}"),
        );
        agree("compared", &source, &[found]);
    }
}

/// So may a key outside its sort be there.
#[test]
fn rows_with_a_key_outside_its_sort_are_compared() {
    let rows = "slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }";
    for (test, found) in [
        ("after(slots) !=", "T holds null"),
        ("after(slots) in", "T violated 1"),
    ] {
        let update = "slots[1] = Slot { left: 1, held: 0, kept: 0 }";
        let source = slots("entity Place = 1..2", "one", update, 4).replace(
            "  scope Int",
            &format!("  transition T on put {{ {test} {rows} }}\n  scope Int"),
        );
        agree("outside", &source, &[found]);
    }
}

/// A digit holds one value, so a relation that is only read must not need
/// two for a key.
#[test]
fn a_refused_relation_is_named() {
    let refused = |name: &str, source: &str, reason: &str| {
        let found = answers(name, source, "rprob");
        assert!(
            found.len() == 1 && found[0].contains(reason),
            "{name}: {found:?}"
        );
    };
    let property = |text: &str| {
        logs(
            "one",
            "logs[to] = append(to.logs, 1)",
            &format!("transition Moved on put {{ {text} }}"),
        )
    };
    refused(
        "two-values",
        &property("#(withoutKeys(logs, to + b) + to -> Log[1] + b -> Log[2]) > 3"),
        "the rows of logs that + joins may give one key two values",
    );
    refused(
        "outside",
        &slots(
            "entity Place = 1..2",
            "one",
            "slots[1] = Slot { left: 1, held: 0, kept: 0 }",
            4,
        )
        .replace(
            "  scope Int",
            "  transition T on put { #(slots ++ 3 -> Slot { left: 1, held: 0, kept: 0 }) = 3 }\n  scope Int",
        ),
        "a key of slots may lie outside its sort",
    );
}

/// The trace of a step that gives one key two values ends in both rows,
/// though no digit holds them: the last step is replayed (#450).
#[test]
fn the_trace_of_two_values_ends_in_both_rows() {
    let source = logs("one", "logs[to] = Log[1] logs[b] = Log[2]", "");
    let trace = |checker: &[&str]| {
        let args = [&["witness", "MODEL", "Declarations"], checker].concat();
        let output = run("trace", &source, &args);
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["verdict"], "violated");
        report["trace"].clone()
    };
    let found = trace(&["--checker", "rprob"]);
    assert_eq!(found["commands"][0]["to"], found["commands"][0]["b"]);
    let to = found["commands"][0]["to"].as_str().unwrap();
    let sequence = |item| serde_json::json!({ "$sequence": [item] });
    assert_eq!(
        found["finalState"]["logs"][to],
        serde_json::json!([sequence(1), sequence(2)])
    );
    assert_eq!(found, trace(&[]));
}
