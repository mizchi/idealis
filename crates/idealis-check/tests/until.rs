//! `until` and `unless` (#323): from a state where the trigger holds, the
//! second condition holds in every state until one where the third does.
//! `unless` is TLA+-free LTL `[](A => (P W Q))`: the third condition need
//! never come. `until` is `[](A => (P U Q))`: it must come, under the
//! property's fairness, as in `leads_to { A } { Q }`.
use idealis_check::{Budget, Coverage, Report, Selection, Verdict};

fn check(model: &idealis_model::Model, name: &str) -> Report {
    idealis_check::check(model, name, &Selection::All, Budget::default()).unwrap()
}

/// The explicit checker answers `expected`; the others say why they do not.
fn assert_answer(model: &idealis_model::Model, name: &str, expected: Verdict) {
    let report = check(model, name);
    let checkers: Vec<_> = report.answers.iter().map(|a| a.checker).collect();
    assert_eq!(checkers, ["explicit"], "{name}: {report:?}");
    let answer = &report.answers[0];
    assert_eq!(answer.coverage, Coverage::Complete, "{name}");
    assert_eq!(answer.verdict, expected, "{name}: {:?}", answer.detail);
    // Only the counterexample of `unless`, a finite path, has a depth.
    let weak = model
        .temporal
        .iter()
        .any(|check| check.name == name && check.until.as_ref().is_some_and(|until| !until.strong));
    assert_eq!(
        answer.depth.is_some(),
        weak && expected == Verdict::Violated,
        "{name}: {:?}",
        answer.depth
    );
    let unsupported: Vec<_> = report.unsupported.iter().map(|u| u.checker).collect();
    assert_eq!(
        unsupported,
        ["reference", "sat", "rprob"],
        "{name}: {report:?}"
    );
}

fn round_trip(model: &idealis_model::Model) -> idealis_model::Model {
    let ir = idealis_check::ir::to_ir(model).unwrap();
    let json = serde_json::to_string(&ir).unwrap();
    let (back, omitted) = idealis_check::ir::parse(&json).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    back
}

/// A request waits until it is served or dropped.
const QUEUE: &str = "enum Phase = Idle | Waiting | Served | Dropped
model Queue {
  var phase: one Phase
  init { phase = Idle }
  behavior request() {
    guard { phase = Idle }
    update { phase = Waiting }
  }
  behavior serve() {
    guard { phase = Waiting }
    update { phase = Served }
  }
  behavior drop() {
    guard { phase = Waiting }
    update { phase = Dropped }
  }
  behavior reset() {
    guard { phase in Served + Dropped }
    update { phase = Idle }
  }
  // drop leaves Waiting without serving.
  unless WaitsUntilServed expect violated { phase = Waiting } { phase = Waiting } { phase = Served }
  unless WaitsUntilDone { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
  // The second condition is checked in the trigger state itself.
  unless TriggerStateCounts expect violated { phase = Waiting } { phase = Idle } { phase = Served }
  // A trigger state where the third condition holds has nothing to wait for.
  unless DoneAtTrigger { phase = Served } { phase = Idle } { phase = Served }
  until EndsWithFairness with { weak serve } { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
  // Without fairness the run may stay Waiting forever.
  until EndsWithoutFairness expect violated with {} { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
  // The safety part of until is checked as well.
  until ServedAndWaiting expect violated with { weak serve weak drop } { phase = Waiting } { phase = Waiting } { phase = Served }
}\n";

#[test]
fn unless_requires_the_condition_until_the_end_if_it_comes() {
    let model = idealis_model::parse(QUEUE).unwrap();
    for model in [model.clone(), round_trip(&model)] {
        assert_answer(&model, "WaitsUntilServed", Verdict::Violated);
        assert_answer(&model, "WaitsUntilDone", Verdict::Holds);
        assert_answer(&model, "TriggerStateCounts", Verdict::Violated);
        assert_answer(&model, "DoneAtTrigger", Verdict::Holds);
    }
}

#[test]
fn until_also_requires_the_end_to_come() {
    let model = idealis_model::parse(QUEUE).unwrap();
    for model in [model.clone(), round_trip(&model)] {
        assert_answer(&model, "EndsWithFairness", Verdict::Holds);
        assert_answer(&model, "EndsWithoutFairness", Verdict::Violated);
        assert_answer(&model, "ServedAndWaiting", Verdict::Violated);
    }
}

/// Each client waits on its own: the obligation of one client does not
/// end with another's service.
const CLIENTS: &str = "sig Client
model Clients {
  var waiting: set Client
  var served: set Client
  init { no waiting no served }
  behavior join(c: Client) {
    guard { c not in waiting, c not in served }
    update { waiting = waiting + c }
  }
  behavior serve(c: Client) {
    guard { c in waiting }
    update {
      waiting = waiting - c
      served = served + c
    }
  }
  behavior leave(c: Client) {
    guard { c in waiting }
    update { waiting = waiting - c }
  }
  unless Waits(c: Client) expect violated { c in waiting } { c in waiting } { c in served }
  unless WaitsOrLeaves(c: Client) { c in waiting } { c in waiting or c not in served } { c in served }
  // Served by anyone is not enough.
  unless WaitsForAnyone(c: Client) expect violated { c in waiting } { c in waiting } { some served }
  until Ends(c: Client) expect violated with { weak serve(*) } { c in waiting } { c in waiting } { c in served }
  scope Client = 2
}\n";

#[test]
fn a_parameter_keeps_one_obligation_per_value() {
    let model = idealis_model::parse(CLIENTS).unwrap();
    for model in [model.clone(), round_trip(&model)] {
        assert_answer(&model, "Waits", Verdict::Violated);
        assert_answer(&model, "WaitsOrLeaves", Verdict::Holds);
        assert_answer(&model, "WaitsForAnyone", Verdict::Violated);
        // leave ends a wait without serving, so the safety part fails.
        assert_answer(&model, "Ends", Verdict::Violated);
    }
}

#[test]
fn a_plain_run_meets_every_expectation() {
    for source in [QUEUE, CLIENTS] {
        let path = std::env::temp_dir().join(format!(
            "idealis-until-{}-{}.ideal",
            std::process::id(),
            source.len()
        ));
        std::fs::write(&path, source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }
}

#[test]
fn until_and_unless_take_three_conditions() {
    for source in [
        "model M { var x: one Bool init { x = false } unless U { x } { x } }",
        "model M { var x: one Bool init { x = false } until U { x } }",
    ] {
        assert!(idealis_model::parse(source).is_err(), "{source}");
    }
    // `deadlock … unless` keeps its meaning.
    idealis_model::parse("model M { var x: one Bool init { x = false } deadlock D unless { x } }")
        .unwrap();
}

#[test]
fn a_witness_of_unless_is_a_path_and_of_until_a_lasso() {
    let model = idealis_model::parse(QUEUE).unwrap();
    let witness = |name: &str| idealis_check::conform::witness(&model, name, 10_000).unwrap();
    let kinds = |report: &serde_json::Value| -> Vec<serde_json::Value> {
        report["trace"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["kind"].clone())
            .collect()
    };
    // The shortest path to a state that breaks the second condition.
    let depth = |name: &str| check(&model, name).answers[0].depth;
    assert_eq!(depth("WaitsUntilServed"), Some(2));
    assert_eq!(depth("TriggerStateCounts"), Some(1));
    let report = witness("WaitsUntilServed");
    assert_eq!(report["verdict"], "violated", "{report}");
    assert_eq!(kinds(&report), ["request", "drop"], "{report}");
    assert!(report["trace"].get("loopStart").is_none(), "{report}");
    assert_eq!(
        report["trace"]["finalState"]["phase"], "Dropped",
        "{report}"
    );
    let report = witness("TriggerStateCounts");
    assert_eq!(kinds(&report), ["request"], "{report}");
    // A run that stays Waiting: stuttering steps are null.
    let report = witness("EndsWithoutFairness");
    assert_eq!(report["verdict"], "violated", "{report}");
    assert_eq!(report["trace"]["loopStart"], 2, "{report}");
    assert_eq!(
        report["trace"]["finalState"]["phase"], "Waiting",
        "{report}"
    );
    assert_eq!(witness("WaitsUntilDone")["verdict"], "holds");
}

#[test]
fn a_rule_holds_unless_after_deadlock_unless() {
    // In a rule, `unless {` continues the deadlock property and `unless U`
    // starts the next one.
    let model = idealis_model::parse(
        "model M {
  var x: one Bool
  init { x = false }
  behavior flip() { update { x = if { x } then false else true } }
  rule #r {
    text = \"x does not stop.\"
    terms = [#x]
    deadlock D unless { x }
    unless U expect violated { not x } { x } { x }
  }
}\n",
    )
    .unwrap();
    assert_answer(&model, "U", Verdict::Violated);
}

#[test]
fn a_component_checks_its_own_unless() {
    let source = "export enum Phase = Idle | Waiting | Served | Dropped
export model Queue {
  var phase: one Phase
  init { phase = Idle }
  export behavior request() {
    guard { phase = Idle }
    update { phase = Waiting }
  }
  export behavior drop() {
    guard { phase = Waiting }
    update { phase = Dropped }
  }
  unless WaitsUntilServed expect violated { phase = Waiting } { phase = Waiting } { phase = Served }
}

model Root {
  instance q = Queue
}\n";
    let path = std::env::temp_dir().join(format!(
        "idealis-until-{}-component.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report[0]["question"], "q_WaitsUntilServed", "{report}");
    assert_eq!(report[0]["answers"][0]["verdict"], "violated", "{report}");
    assert_eq!(report[0]["answers"][0]["depth"], 2, "{report}");
}
