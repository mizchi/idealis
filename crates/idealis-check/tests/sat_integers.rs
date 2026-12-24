// SAT over bounded integers (#322): a model with `scope Int` is lowered to
// Alloy integers wide enough for every value and intermediate result, and
// SAT gives the reference evaluator's verdicts within its steps. A state
// that leaves the scope stops the trace, as it stops the other checkers'
// searches, and a negative answer that may miss it is unknown.
use std::path::PathBuf;
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("sat-integers-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
}

/// The answers of one checker, by question, from a run of every checker.
fn answers(name: &str, source: &str, checker: &str) -> Vec<serde_json::Value> {
    let path = write(name, source);
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", "all"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|error| {
        panic!(
            "{name}: {error}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    report
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|entry| {
            let unsupported = entry["unsupported"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|answer| {
                    serde_json::json!({
                        "question": entry["question"],
                        "checker": answer["checker"],
                        "verdict": format!("unsupported: {}", answer["reason"].as_str().unwrap()),
                    })
                });
            entry["answers"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
                .chain(unsupported)
                .filter(|answer| answer["checker"] == checker)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn verdict<'a>(answers: &'a [serde_json::Value], question: &str) -> &'a serde_json::Value {
    answers
        .iter()
        .find(|answer| answer["question"] == question)
        .unwrap_or_else(|| panic!("no answer for {question}: {answers:?}"))
}

/// SAT answers every question the way the reference evaluator does.
fn agrees(name: &str, source: &str, expected: &[(&str, &str)]) -> Vec<serde_json::Value> {
    let sat = answers(name, source, "sat");
    let reference = answers(name, source, "reference");
    for (question, wanted) in expected {
        assert_eq!(
            verdict(&reference, question)["verdict"],
            *wanted,
            "reference {question}: {reference:?}"
        );
        assert_eq!(
            verdict(&sat, question)["verdict"],
            *wanted,
            "sat {question}: {sat:?}"
        );
    }
    sat
}

/// The model of #322: a small counter inside the scope.
const COUNTER: &str = "model SatInt {
  enum Phase = Idle | Busy
  var phase: one Phase
  var n: one Nat
  init { phase = Idle, n = 0 }
  behavior go() {
    guard { phase = Idle, n < 1 }
    update {
      phase = Busy
      n = n + 1
    }
  }
  behavior back() { guard { phase = Busy } update { phase = Idle } }
  invariant AtMostOnce { n <= 1 }
  scope Int = 0..1
}
";

#[test]
fn a_counter_inside_the_scope_is_answered() {
    let sat = agrees("counter", COUNTER, &[("AtMostOnce", "holds")]);
    assert_eq!(verdict(&sat, "AtMostOnce")["coverage"]["kind"], "bounded");
}

#[test]
fn a_violation_and_a_witness_come_with_their_paths() {
    let source = "model Climb {
  var n: one Nat
  init { n = 0 }
  behavior inc() { guard { n < 3 } update { n = n + 1 } }
  behavior dec() { guard { n > 0 } update { n = n - 1 } }
  invariant Below { n <= 1 }
  reachable Three { n = 3 }
  reachable Negative expect unreachable { n < 0 }
  scope Int = 0..3, steps = 4
}
";
    let sat = agrees(
        "climb",
        source,
        &[
            ("Below", "violated"),
            ("Three", "reachable"),
            ("Negative", "unreachable"),
        ],
    );
    // A SAT path is not always the shortest: it is at least as deep as
    // the shortest and within the steps, and it is read back as commands.
    for (question, shortest) in [("Below", 2), ("Three", 3)] {
        let answer = verdict(&sat, question);
        let depth = answer["depth"].as_u64().unwrap();
        assert!((shortest..=4).contains(&depth), "{answer:?}");
        assert_eq!(
            answer["trace"]["commands"].as_array().map(Vec::len),
            Some(depth as usize),
            "{answer:?}"
        );
    }
}

/// A step that leaves the scope ends the trace: nothing after it is
/// explored, and a negative answer is unknown, as for the other checkers.
#[test]
fn a_state_outside_the_scope_makes_a_negative_answer_unknown() {
    let source = "model Escape {
  var n: one Nat
  init { n = 0 }
  behavior inc() { update { n = n + 1 } }
  invariant Small { n <= 5 }
  reachable Two { n = 2 }
  scope Int = 0..2, steps = 4
}
";
    let sat = agrees(
        "escape",
        source,
        &[("Small", "unknown"), ("Two", "reachable")],
    );
    assert_eq!(
        verdict(&sat, "Small")["diagnostics"][0]["kind"],
        "scope_exit",
        "{sat:?}"
    );
}

/// Sets of integers, a relation from atoms to integers, and integer
/// parameters and quantifiers, which range over the scope.
#[test]
fn integer_sets_relations_and_parameters() {
    let source = "model Ledger {
  enum Key = A | B
  var seen: set Nat
  var last: Key -> lone Nat
  init { no seen, no last }
  behavior put(k: Key, v: Nat) {
    guard { v not in seen }
    update {
      seen = union(seen, v)
      last[k] = v
    }
  }
  invariant LastSeen { all k: Key | k.last in seen }
  invariant Distinct { #seen <= 3 }
  invariant Small { all v: Nat | v in seen implies v <= 2 }
  reachable SomeLarge { some v: Nat | v in seen and v > 1 }
  reachable Both { 1 in seen, 2 in seen }
  reachable TwoOnB { B.last = 2 }
  reachable Four expect unreachable { 4 in seen }
  scope Int = 0..2, steps = 3
}
";
    agrees(
        "ledger",
        source,
        &[
            ("LastSeen", "holds"),
            ("Distinct", "holds"),
            ("Small", "holds"),
            ("SomeLarge", "reachable"),
            ("Both", "reachable"),
            ("TwoOnB", "reachable"),
            ("Four", "unreachable"),
        ],
    );
}

/// Values that do not fit Alloy's widest integers are declined, never
/// wrapped into a wrong verdict.
#[test]
fn a_scope_past_alloys_integers_is_unsupported() {
    let source = "model Wide {
  var n: one Nat
  init { n = 0 }
  behavior inc() { guard { n < 40 } update { n = n + 1 } }
  invariant Bounded { n <= 40 }
  scope Int = 0..40
}
";
    let sat = answers("wide", source, "sat");
    let answer = verdict(&sat, "Bounded")["verdict"].as_str().unwrap();
    assert!(
        answer.starts_with("unsupported: ") && answer.contains("Alloy"),
        "{answer}"
    );
}

/// Three items by the 16 integers of 4 bits fit ralloy's 64 tuples per
/// field. A count of the 12 rows `seen` has room for takes 5 bits.
fn counted(properties: &str) -> String {
    format!(
        "entity Item
enum Color = C1 | C2 | C3 | C4 | C5
model Counters {{
  var seen: Item -> one Nat
  var color: one Color
  init {{
    seen = Item -> 0
    color = C1
  }}
  behavior bump(i: Item) {{
    guard {{ i.seen < 1 }}
    update {{ seen[i] = 1 }}
  }}
  {properties}
  scope Item = 3, Int = 0..3, steps = 3
}}
"
    )
}

/// A relation too wide for ralloy once a count widens the integers is
/// declined, not reported as an error (#406).
#[test]
fn a_count_that_widens_a_relation_past_ralloys_field_is_unsupported() {
    agrees(
        "uncounted",
        &counted("invariant Bounded { all i: Item | i.seen <= 3 }"),
        &[("Bounded", "holds")],
    );
    let sat = answers(
        "counted",
        &counted("invariant Bounded { all i: Item | i.seen <= #seen }"),
        "sat",
    );
    for question in ["Bounded", "Declarations"] {
        let answer = verdict(&sat, question)["verdict"].as_str().unwrap();
        assert!(
            answer.starts_with("unsupported: ") && answer.contains("seen may hold 96 tuples"),
            "{question}: {answer}"
        );
    }
}

/// A count in a transition property declines that property only: the state
/// properties keep the narrower integers (#406).
#[test]
fn a_count_in_a_transition_property_declines_only_that_property() {
    let sat = agrees(
        "counted-transition",
        &counted(
            "invariant Bounded { all i: Item | i.seen <= 3 }
  transition Few { all i: Item | i.after(seen) <= #after(seen) }",
        ),
        &[("Bounded", "holds"), ("Declarations", "holds")],
    );
    let answer = verdict(&sat, "Few")["verdict"].as_str().unwrap();
    assert!(
        answer.starts_with("unsupported: ") && answer.contains("seen may hold 96 tuples"),
        "{answer}"
    );
}

/// A model whose sets of integers stay as `init` makes them.
fn integer_sets(init: &str, property: &str, scope: &str) -> String {
    format!(
        "model Sets {{
  var kept: set Int
  var other: set Int
  var n: one Int
  init {{ {init} }}
  behavior stay() {{}}
  invariant Property {{ {property} }}
  scope Int = {scope}, steps = 1
}}
"
    )
}

/// A set of integers has as many elements as the scope and what is computed
/// allow, not as many as the atoms of the model: 8 does not fit the 4 bits
/// that hold the integers, where it would be -8.
#[test]
fn a_count_of_integers_does_not_wrap() {
    let full = "kept = {0, 1, 2, 3, 4, 5, 6, 7} other = 0 n = 7";
    let halves = "kept = {0, 1, 2, 3} other = {4, 5, 6, 7} n = 0";
    let seven = "kept = {0, 1, 2, 3, 4, 5, 6} other = 0 n = 6";
    for (init, counted, scope) in [
        (full, "kept", "0..7"),
        (full, "select(i: Int | i = i)", "0..7"),
        (full, "select(i: Nat | i = i)", "-1..7"),
        (full, "select(i: kept | i <= n)", "0..7"),
        (full, "(0..n)", "0..7"),
        (halves, "union(kept, other)", "0..7"),
        (seven, "union(kept, n + 1)", "0..6"),
        (seven, "select(i: 0..n + 1 | i >= 0)", "0..6"),
    ] {
        agrees(
            "count",
            &integer_sets(init, &format!("#{counted} = 8 and #{counted} >= 0"), scope),
            &[("Property", "holds")],
        );
    }
}

/// A set of 16 integers has no count in Alloy's widest integers.
#[test]
fn a_count_past_alloys_integers_is_unsupported() {
    let all: Vec<String> = (0..15).map(|value| value.to_string()).collect();
    let init = format!("kept = {{{}}} other = 0 n = 14", all.join(", "));
    let source = integer_sets(&init, "#union(kept, n + 1) >= 0", "0..14");
    let sat = answers("count-past", &source, "sat");
    let answer = verdict(&sat, "Property")["verdict"].as_str().unwrap();
    assert!(answer.contains("capacity 16"), "{answer}");
}

/// A variable bound over an explicit domain can leave the scope, and what is
/// computed from it is as large as the domain makes it.
#[test]
fn arithmetic_on_a_variable_past_the_scope_does_not_wrap() {
    let init = "kept = 0 other = 0 n = 3";
    for property in [
        "all i: 0..7 | i + 1 > 0",
        "all i: 0..7 | all j: 0..i | j + 1 > 0",
        "7 in select(i: 0..7 | i + 1 > 0)",
        "all i: union(kept, n + 4) | i + 1 > 0",
    ] {
        agrees(
            "domain",
            &integer_sets(init, property, "0..3"),
            &[("Property", "holds")],
        );
    }
    let source = integer_sets(init, "all i: 0..15 | i + 1 > 0", "0..3");
    let sat = answers("domain-past", &source, "sat");
    let answer = verdict(&sat, "Property")["verdict"].as_str().unwrap();
    assert!(
        answer.starts_with("unsupported: integer values"),
        "{answer}"
    );
}
