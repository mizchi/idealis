//! `until` and `unless` (#323): from a state where the trigger holds, the
//! second condition holds in every state until one where the third does.
//! `unless` is TLA+-free LTL `[](A => (P W Q))`: the third condition need
//! never come. `until` is `[](A => (P U Q))`: it must come, under the
//! property's fairness, as in `leads_to { A } { Q }`.
use idealis_check::{Budget, Coverage, Report, Selection, Verdict};

fn check(model: &idealis_model::Model, name: &str) -> Report {
    idealis_check::check(model, name, &Selection::All, Budget::default()).unwrap()
}

/// Every checker that answers gives `expected`. SAT answers when the
/// question reads no fairness: `unless`, or `until` with none.
fn assert_answer(model: &idealis_model::Model, name: &str, expected: Verdict) {
    let report = check(model, name);
    let question = model
        .temporal
        .iter()
        .find(|check| check.name == name)
        .unwrap();
    let weak = question.until.as_ref().is_some_and(|until| !until.strong);
    let sat = weak
        || question
            .fairness
            .as_ref()
            .unwrap_or(&model.fairness)
            .is_empty();
    let checkers: Vec<_> = report.answers.iter().map(|a| a.checker).collect();
    let mut answering = vec!["explicit"];
    let mut unsupported = vec!["reference"];
    if sat {
        answering.push("sat");
    } else {
        unsupported.push("sat");
    }
    answering.push("rprob");
    assert_eq!(checkers, answering, "{name}: {report:?}");
    let refused: Vec<_> = report.unsupported.iter().map(|u| u.checker).collect();
    assert_eq!(refused, unsupported, "{name}: {report:?}");
    for answer in &report.answers {
        let checker = answer.checker;
        assert_eq!(
            answer.verdict, expected,
            "{name} {checker}: {:?}",
            answer.detail
        );
        let coverage = if checker == "sat" {
            Coverage::Bounded {
                steps: idealis_model::alloy_steps(model),
            }
        } else {
            Coverage::Complete
        };
        assert_eq!(answer.coverage, coverage, "{name} {checker}");
        // A finite counterexample has a depth. `unless` has only those;
        // the explicit checker answers `until` with a lasso, where rprob
        // and SAT give a finite path if the safety part breaks.
        if expected != Verdict::Violated || weak || checker == "explicit" {
            assert_eq!(
                answer.depth.is_some(),
                weak && expected == Verdict::Violated,
                "{name} {checker}: {:?}",
                answer.depth
            );
        }
    }
    // The searches over the whole graph find a shortest finite path.
    if weak {
        let depths: Vec<_> = report
            .answers
            .iter()
            .filter(|answer| answer.checker != "sat")
            .map(|answer| answer.depth)
            .collect();
        assert_eq!(depths[0], depths[1], "{name}");
    }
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
const CLIENTS: &str = "entity Client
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

#[test]
fn rprob_and_sat_give_counterexamples_the_semantics_replay() {
    let model = idealis_model::parse(QUEUE).unwrap();
    let lasso = |name: &str, checker: &str| {
        let report = check(&model, name);
        let answer = report
            .answers
            .iter()
            .find(|answer| answer.checker == checker)
            .unwrap_or_else(|| panic!("{name} {checker}: {report:?}"));
        answer.lasso.clone().unwrap()
    };
    let kinds = |trace: &serde_json::Value| -> Vec<serde_json::Value> {
        trace["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["kind"].clone())
            .collect()
    };
    let trace = lasso("WaitsUntilServed", "rprob");
    assert_eq!(kinds(&trace), ["request", "drop"], "{trace}");
    assert!(trace.get("loopStart").is_none(), "{trace}");
    // SAT finds some path within its bound; each waits and then drops.
    let trace = lasso("WaitsUntilServed", "sat");
    assert_eq!(kinds(&trace).last().unwrap(), "drop", "{trace}");
    assert_eq!(trace["finalState"]["phase"], "Dropped", "{trace}");
    assert!(trace.get("loopStart").is_none(), "{trace}");
    // The response never comes: both end in a loop that stays Waiting.
    for checker in ["rprob", "sat"] {
        let trace = lasso("EndsWithoutFairness", checker);
        assert!(trace["loopStart"].is_number(), "{checker}: {trace}");
        assert_eq!(
            trace["finalState"]["phase"], "Waiting",
            "{checker}: {trace}"
        );
    }
    // rprob gives the safety part of `until` a finite path.
    let trace = lasso("ServedAndWaiting", "rprob");
    assert_eq!(kinds(&trace), ["request", "drop"], "{trace}");
}

#[test]
fn an_external_counterexample_of_unless_needs_no_loop() {
    let source = QUEUE.replace(
        "  // drop leaves Waiting",
        "  leads_to Responds with {} { phase = Waiting } { phase = Served }\n  // drop leaves Waiting",
    );
    let root = std::env::temp_dir().join(format!("idealis-until-external-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let model = root.join("queue.ideal");
    std::fs::write(&model, source).unwrap();
    let (request, reply) = (root.join("request.json"), root.join("reply.json"));
    let run = |args: &[&std::ffi::OsStr]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .args(args)
            .output()
            .unwrap()
    };
    let verify = |name: &str, witness: serde_json::Value| {
        let output = run(&["checker-request".as_ref(), model.as_os_str(), name.as_ref()]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        std::fs::write(&request, &output.stdout).unwrap();
        let header: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let body = serde_json::json!({
            "version": 1, "requestId": header["requestId"], "verdict": "violated",
            "coverage": {"kind": "complete"}, "witness": witness,
        });
        std::fs::write(&reply, body.to_string()).unwrap();
        let output = run(&[
            "checker-verify".as_ref(),
            request.as_os_str(),
            reply.as_os_str(),
        ]);
        let report = String::from_utf8_lossy(&output.stdout).into_owned();
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.code(), report, error)
    };
    let dropped = serde_json::json!({
        "config": {}, "initial": {"phase": "Idle"},
        "commands": [{"kind": "request"}, {"kind": "drop"}],
        "finalState": {"phase": "Dropped"},
    });
    let (status, report, _) = verify("WaitsUntilServed", dropped.clone());
    assert_eq!(status, Some(0), "{report}");
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["status"], "verified", "{report}");
    assert_eq!(report["depth"], 2, "{report}");
    // The same path where the wait ends as it may.
    let (status, _, error) = verify("WaitsUntilDone", dropped.clone());
    assert_eq!(status, Some(2), "{error}");
    assert!(error.contains("does not violate"), "{error}");
    // Other temporal properties still need a loop.
    let (status, _, error) = verify("Responds", dropped);
    assert_eq!(status, Some(2), "{error}");
    assert!(error.contains("requires loopStart"), "{error}");
    // A run that stays Waiting breaks `until` only without fairness.
    let waiting = serde_json::json!({
        "config": {}, "initial": {"phase": "Idle"},
        "commands": [{"kind": "request"}, null], "loopStart": 1,
        "finalState": {"phase": "Waiting"},
    });
    let (status, _, error) = verify("EndsWithoutFairness", waiting.clone());
    assert_eq!(status, Some(0), "{error}");
    let (status, _, error) = verify("EndsWithFairness", waiting);
    assert_eq!(status, Some(2), "{error}");
    assert!(error.contains("fairness"), "{error}");
    // A loop that does not close is rejected, whatever its prefix shows.
    let unclosed = serde_json::json!({
        "config": {}, "initial": {"phase": "Idle"},
        "commands": [{"kind": "request"}, null], "loopStart": 0,
        "finalState": {"phase": "Waiting"},
    });
    let (status, _, error) = verify("TriggerStateCounts", unclosed);
    assert_eq!(status, Some(2), "{error}");
    assert!(error.contains("does not close the loop"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn sat_keeps_a_violation_before_a_step_that_breaks_a_declaration() {
    let model = idealis_model::parse(
        "enum T = A | B
model Corrupt {
  var x: lone T
  init { no x }
  behavior corrupt() { update { x = A + B } }
  unless U expect violated { no x } { some x } { some x }
}",
    )
    .unwrap();
    let report = check(&model, "U");
    let sat = report
        .answers
        .iter()
        .find(|answer| answer.checker == "sat")
        .unwrap_or_else(|| panic!("{report:?}"));
    assert_eq!(sat.verdict, Verdict::Violated, "{:?}", sat.detail);
    assert_eq!(sat.depth, Some(0), "{sat:?}");
}

#[test]
fn an_ir_until_needs_a_trigger_and_no_always() {
    let model = idealis_model::parse(QUEUE).unwrap();
    let ir = serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap();
    let index = ir["temporal"]
        .as_array()
        .unwrap()
        .iter()
        .position(|check| check["name"] == "WaitsUntilServed")
        .unwrap();
    let mut untriggered = ir.clone();
    untriggered["temporal"][index]
        .as_object_mut()
        .unwrap()
        .remove("trigger");
    let mut always = ir;
    always["temporal"][index]["always"] = serde_json::json!(true);
    for broken in [untriggered, always] {
        let parsed = idealis_check::ir::parse(&broken.to_string());
        assert!(parsed.is_err(), "{broken}");
    }
}

#[test]
fn sat_reads_the_conditions_of_until_when_it_lowers_integers() {
    // The integer width covers a count in the second condition.
    let model = idealis_model::parse(
        "enum S = S1 | S2 | S3 | S4 | S5 | S6 | S7 | S8
model Wide {
  var x: one S
  init { x = S1 }
  unless U expect violated { true } { #S < 0 } { false }
}",
    )
    .unwrap();
    let report = check(&model, "U");
    let verdicts: Vec<_> = report
        .answers
        .iter()
        .map(|answer| (answer.checker, answer.verdict.clone()))
        .collect();
    assert!(
        verdicts
            .iter()
            .all(|(_, verdict)| *verdict == Verdict::Violated),
        "{verdicts:?}"
    );
    assert!(
        verdicts.iter().any(|(checker, _)| *checker == "sat"),
        "{verdicts:?}"
    );
    // An integer form the lowering lacks, only in the second condition,
    // makes SAT answer unsupported instead of failing.
    let model = idealis_model::parse(
        "model Extreme {
  var x: one Int
  init { x = 0 }
  unless U { true } { max(x) = 0 } { false }
  scope Int = 0..3
}",
    )
    .unwrap();
    let report = check(&model, "U");
    assert!(
        report
            .unsupported
            .iter()
            .any(|refused| refused.checker == "sat"),
        "{report:?}"
    );
}
