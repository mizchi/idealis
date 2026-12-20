//! `--states` adds the state after each command to a witness's trace
//! (#314): `trace.states[i]` follows `trace.commands[i]`, and
//! `trace.changes[i]` lists only the variables that command changed. The
//! states come from replaying the commands, and the last one is the trace's
//! `finalState`.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn example(path: &str) -> String {
    root().join(path).to_string_lossy().into_owned()
}

fn temp(name: &str, text: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "idealis-witness-states-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

fn run(args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

const STEPS: &str = "model Steps {
  enum Phase = Idle | Busy | Done
  var phase: one Phase
  var n: one Nat
  var log: set Phase
  init { phase = Idle, n = 0, no log }
  behavior start() {
    guard { phase = Idle }
    update {
      phase = Busy
      log = log + Idle
    }
  }
  behavior work() {
    guard { phase = Busy, n < 2 }
    update { n = n + 1 }
  }
  behavior finish() {
    guard { phase = Busy, n = 2 }
    update { phase = Done }
  }
  reachable Finished { phase = Done }
  scope Int = 0..2
}\n";

/// The states and changes of `Steps`, written out by hand.
#[test]
fn each_command_is_followed_by_its_state_and_its_changes() {
    let path = temp("steps", STEPS);
    let plain = run(&["witness", &path, "Finished"]);
    let result = run(&["witness", &path, "Finished", "--states"]);
    assert_eq!(result["verdict"], "reachable");
    let trace = &result["trace"];
    assert_eq!(
        trace["commands"],
        json!([{"kind": "start"}, {"kind": "work"}, {"kind": "work"}, {"kind": "finish"}])
    );
    assert_eq!(
        trace["states"],
        json!([
            {"phase": "Busy", "n": 0, "log": ["Idle"]},
            {"phase": "Busy", "n": 1, "log": ["Idle"]},
            {"phase": "Busy", "n": 2, "log": ["Idle"]},
            {"phase": "Done", "n": 2, "log": ["Idle"]},
        ])
    );
    assert_eq!(
        trace["changes"],
        json!([
            {"phase": "Busy", "log": ["Idle"]},
            {"n": 1},
            {"n": 2},
            {"phase": "Done"},
        ])
    );
    assert_eq!(trace["states"][3], trace["finalState"]);
    // Without the option, the witness is what it was.
    assert!(plain["trace"].get("states").is_none(), "{plain}");
    assert!(plain["trace"].get("changes").is_none(), "{plain}");
    let mut without = result.clone();
    let added = without["trace"].as_object_mut().unwrap();
    added.remove("states");
    added.remove("changes");
    assert_eq!(without, plain);
}

#[test]
fn a_witness_without_a_trace_is_unchanged() {
    let path = temp(
        "holds",
        &STEPS.replace(
            "reachable Finished { phase = Done }",
            "invariant Small { n <= 2 }",
        ),
    );
    let result = run(&["witness", &path, "Small", "--states"]);
    assert_eq!(result["verdict"], "holds");
    assert_eq!(result["trace"], Value::Null);
}

/// A trace whose states must agree with its own `finalState`, and whose
/// changes are the differences between consecutive states.
fn assert_consistent(trace: &Value) {
    let commands = trace["commands"].as_array().unwrap();
    let states = trace["states"].as_array().unwrap();
    let changes = trace["changes"].as_array().unwrap();
    assert_eq!(states.len(), commands.len(), "{trace}");
    assert_eq!(changes.len(), commands.len(), "{trace}");
    if let Some(last) = states.last() {
        assert_eq!(last, &trace["finalState"], "{trace}");
    }
    let mut before = &trace["initial"];
    for (state, change) in states.iter().zip(changes) {
        let expected: serde_json::Map<String, Value> = state
            .as_object()
            .unwrap()
            .iter()
            .filter(|(name, value)| before.get(name.as_str()) != Some(value))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        assert_eq!(change, &Value::Object(expected), "{trace}");
        before = state;
    }
}

/// A stuttering edge of a lasso is a `null` command that changes nothing.
#[test]
fn a_lasso_lists_the_state_after_each_edge() {
    let path = temp(
        "wait",
        "model WaitForever { var ready: one Bool init { ready = false }
  eventually Progress { ready } scope steps = 3 }",
    );
    let result = run(&["witness", &path, "Progress", "--states"]);
    assert_eq!(result["trace"]["commands"], json!([null]));
    assert_eq!(result["trace"]["states"], json!([{"ready": false}]));
    assert_eq!(result["trace"]["changes"], json!([{}]));

    let competitive = example("examples/model-patterns/worker-fairness/competitive.ideal");
    for checker in [None, Some("rprob")] {
        let mut args = vec!["witness", &competitive, "InstanceWeak", "--states"];
        if let Some(checker) = checker {
            args.extend(["--checker", checker]);
        }
        let result = run(&args);
        assert_eq!(result["verdict"], "violated", "{checker:?}");
        assert!(result["trace"]["loopStart"].is_number(), "{result}");
        assert_consistent(&result["trace"]);
    }
}

/// A scope witness ends in a state outside the integer scope, and a
/// declarations witness in one that breaks a multiplicity.
#[test]
fn the_last_state_may_leave_the_scope_or_break_a_declaration() {
    let path = temp(
        "outside",
        &STEPS.replace(
            "guard { phase = Busy, n < 2 }",
            "guard { phase = Busy, n < 3 }",
        ),
    );
    for checker in [None, Some("rprob")] {
        let mut args = vec!["witness", &path, "Scope", "--states"];
        if let Some(checker) = checker {
            args.extend(["--checker", checker]);
        }
        let result = run(&args);
        assert_eq!(result["verdict"], "violated", "{checker:?}: {result}");
        assert_eq!(result["trace"]["finalState"]["n"], 3, "{result}");
        assert_consistent(&result["trace"]);
    }
    let path = temp(
        "broken",
        "model Broken {
  enum Item = A | B
  var held: lone Item
  init { no held }
  behavior take(i: Item) { update { held = held + i } }
}",
    );
    let result = run(&["witness", &path, "Declarations", "--states"]);
    assert_eq!(result["verdict"], "violated", "{result}");
    assert_eq!(
        result["trace"]["finalState"]["held"],
        json!(["A", "B"]),
        "{result}"
    );
    assert_consistent(&result["trace"]);
}

#[test]
fn witness_step_and_observation_pairs_take_the_option() {
    let path = temp("steps-step", STEPS);
    let result = run(&["witness-step", &path, "work", "after(n) = 2", "--states"]);
    assert_eq!(result["verdict"], "reachable", "{result}");
    assert_eq!(
        result["trace"]["states"],
        json!([
            {"phase": "Busy", "n": 0, "log": ["Idle"]},
            {"phase": "Busy", "n": 1, "log": ["Idle"]},
            {"phase": "Busy", "n": 2, "log": ["Idle"]},
        ])
    );
    assert_consistent(&result["trace"]);

    let model = example("examples/model-patterns/object-store/multipart-reconcile.ideal");
    let query = temp(
        "query",
        r#"{"at":"LatestObservation","observe":["observed","result","proof"],"distinguish":["versions"]}"#,
    );
    let result = run(&["observation-pair", &model, &query, "--states"]);
    assert_eq!(result["verdict"], "reachable", "{result}");
    for trace in result["pair"].as_array().unwrap() {
        assert_consistent(trace);
    }
}

/// A range sort's atoms are integers (#271): in a variable, in a command's
/// argument, and as the keys of a relation the config fills.
#[test]
fn range_sorted_values_and_keys_replay() {
    let path = temp(
        "delta",
        "model Steps {
  derive top = 1
  entity Delta = -top..top
  var d: one Delta
  var seen: set Delta
  init { d = 0 and no seen }
  behavior up() { update { d = d + 1 } }
  behavior down() { guard { d > -top } update { d = d - 1 } }
  behavior mark(x: Delta) { guard { x < d } update { seen = union(seen, x) } }
  reachable Low { d = -1 }
  reachable Marked { some x: seen | x = -1 }
  scope Int = -2..2
}\n",
    );
    let result = run(&["witness", &path, "Low", "--states"]);
    assert_eq!(result["trace"]["commands"], json!([{"kind": "down"}]));
    assert_eq!(result["trace"]["states"], json!([{"d": -1, "seen": []}]));
    assert_consistent(&result["trace"]);
    let result = run(&["witness", &path, "Marked", "--states"]);
    assert_eq!(
        result["trace"]["commands"],
        json!([{"kind": "mark", "x": -1}])
    );
    assert_eq!(result["trace"]["states"], json!([{"d": 0, "seen": [-1]}]));
    assert_consistent(&result["trace"]);

    let path = temp(
        "billing",
        "model Billing {
  rel maxMonth: one Nat
  entity Month = 1..maxMonth
  rel amount: Month -> one Nat
  fact { all m: Month | m.amount = m }
  var now: one Month
  var pub: set Month
  var pm: Month -> lone Month
  init { now = 1, no pub, no pm }
  behavior publish(m: Month) { guard { m = now, m not in pub } update { pub = union(pub, m) } }
  behavior pay(k: Month) { guard { k in pub, no k.pm } update { pm = pm ++ k -> now } }
  behavior advance() { guard { now < maxMonth } update { now = now + 1 } }
  reachable AllPaid { all k: Month | some k.pm }
  config two { maxMonth = 2 }
  scope Int = 0..3, steps = 8
}\n",
    );
    let result = run(&["witness", &path, "AllPaid", "--config", "two", "--states"]);
    assert_eq!(result["trace"]["config"]["amount"], json!({"1": 1, "2": 2}));
    assert_eq!(
        result["trace"]["finalState"]["pm"],
        json!({"1": 1, "2": 2}),
        "{result}"
    );
    assert_consistent(&result["trace"]);
}

/// The replay still holds a range sort's atoms to its range: `-2` is in the
/// integer scope but not in `Delta`, and `3` is not a month of `two`.
#[test]
fn an_argument_outside_its_range_sort_is_not_replayed() {
    let model = idealis_model::parse(
        "model Steps {
  entity Delta = -1..1
  var d: one Delta
  var seen: set Delta
  init { d = 0 and no seen }
  behavior mark(x: Delta) { guard { x < d } update { seen = union(seen, x) } }
  scope Int = -2..2
}\n",
    )
    .unwrap();
    let mut report = json!({"trace": {
        "config": {},
        "initial": {"d": 0, "seen": []},
        "commands": [{"kind": "mark", "x": -2}],
        "finalState": {"d": 0, "seen": [-2]},
    }});
    let error = idealis_check::conform::add_states(&model, &mut report).unwrap_err();
    assert!(
        error.contains("step 1") && error.contains("invalid input"),
        "{error}"
    );

    // A key outside the range a config pins.
    let model = idealis_model::parse(
        "model Billing {
  rel maxMonth: one Nat
  entity Month = 1..maxMonth
  rel amount: Month -> one Nat
  var now: one Month
  init { now = 1 }
  behavior advance() { guard { now < maxMonth } update { now = now + 1 } }
  config two { maxMonth = 2 }
  scope Int = 0..3
}\n",
    )
    .unwrap()
    .configured("two")
    .unwrap();
    let trace = |amount: Value| {
        json!({"trace": {
            "config": {"maxMonth": 2, "amount": amount},
            "initial": {"now": 1},
            "commands": [{"kind": "advance"}],
            "finalState": {"now": 2},
        }})
    };
    let mut report = trace(json!({"1": 0, "2": 0}));
    idealis_check::conform::add_states(&model, &mut report).unwrap();
    assert_eq!(report["trace"]["states"], json!([{"now": 2}]));
    for amount in [json!({"1": 0, "2": 0, "3": 0}), json!({"1": 0, "02": 0})] {
        let mut report = trace(amount.clone());
        let error = idealis_check::conform::add_states(&model, &mut report).unwrap_err();
        assert!(error.contains("step 0"), "{amount}: {error}");
    }
}

/// With no commands the trace ends where it starts, so its `finalState`
/// must be its initial state.
#[test]
fn a_trace_without_commands_ends_in_its_initial_state() {
    let model = idealis_model::parse(STEPS).unwrap();
    let initial = json!({"phase": "Idle", "n": 0, "log": []});
    let mut report = json!({"trace": {
        "config": {},
        "initial": initial,
        "commands": [],
        "finalState": {"phase": "Busy", "n": 0, "log": []},
    }});
    let error = idealis_check::conform::add_states(&model, &mut report).unwrap_err();
    assert!(error.contains("finalState"), "{error}");

    let mut report = json!({"trace": {
        "config": {},
        "initial": initial,
        "commands": [],
        "finalState": {"log": [], "n": 0, "phase": "Idle"},
    }});
    idealis_check::conform::add_states(&model, &mut report).unwrap();
    assert_eq!(report["trace"]["states"], json!([]));
    assert_eq!(report["trace"]["changes"], json!([]));
}
