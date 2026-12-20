//! `refines` (#323): every step of a detailed model, seen through the
//! abstract model's variables, is a step of the abstract model or leaves
//! them unchanged, and every initial state is an abstract initial state.
use idealis_check::conform::{RefineStatus, refines};
use serde_json::json;

const JOB: &str = "
enum Phase = Idle | Running | Done
model Job {
  var phase: one Phase
  init { phase = Idle }
  behavior start() {
    guard { phase = Idle }
    update { phase = Running }
  }
  behavior finish() {
    guard { phase = Running }
    update { phase = Done }
  }
  behavior reset() {
    guard { phase = Done }
    update { phase = Idle }
  }
}";

/// Idle is split into Idle and Queued, and `tries` counts runs. `phase` is
/// a derive with the abstract variable's name: that is the mapping.
const QUEUE: &str = "
enum Phase = Idle | Running | Done
enum Stage = Fresh | Queued | Busy | Over
model Queue {
  var stage: one Stage
  var tries: one Nat
  init { stage = INIT, tries = 0 }
  derive phase = if { stage in Fresh + Queued } then Idle
    else if { stage = Busy } then Running
    else Done
  behavior enqueue() {
    guard { stage = Fresh }
    update { stage = Queued }
  }
  behavior run() {
    guard { stage = Queued, tries < 2 }
    update {
      stage = Busy
      tries = tries + 1
    }
  }
  behavior finish() {
    guard { stage = Busy }
    update { stage = Over }
  }
  behavior again() {
    guard { stage = Over }
    update { stage = Fresh }
  }
  EXTRA
  scope Int = 0..2
}";

fn queue(init: &str, extra: &str) -> idealis_model::Model {
    idealis_model::parse(&QUEUE.replace("INIT", init).replace("EXTRA", extra)).unwrap()
}

fn job() -> idealis_model::Model {
    idealis_model::parse(JOB).unwrap()
}

#[test]
fn a_split_phase_refines_the_abstract_one() {
    let report = refines(&queue("Fresh", ""), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    // enqueue changes no abstract variable; the rest are abstract steps.
    assert_eq!(
        serde_json::to_value(&report.actions).unwrap(),
        json!({
            "again": ["reset"],
            "enqueue": ["(stutter)"],
            "finish": ["finish"],
            "run": ["start"],
        })
    );
    assert!(report.stutters > 0, "{report:?}");
    assert_eq!(report.configurations, 1);
}

#[test]
fn a_model_refines_itself() {
    let report = refines(&job(), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(report.stutters, 0);
    assert_eq!(report.states, 3);
}

#[test]
fn a_step_the_abstract_model_lacks_is_a_violation_with_its_path() {
    let skip = "behavior skip() {
    guard { stage = Queued }
    update { stage = Over }
  }";
    let report = refines(&queue("Fresh", skip), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.path.len(), 2, "{failure:?}");
    assert_eq!(failure.path[1]["kind"], "skip", "{failure:?}");
    assert_eq!(failure.before, Some(json!({ "phase": "Idle" })));
    assert_eq!(failure.after, json!({ "phase": "Done" }));
}

#[test]
fn an_initial_state_the_abstract_model_lacks_is_a_violation() {
    let report = refines(&queue("Busy", ""), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert!(failure.path.is_empty());
    assert_eq!(failure.before, None);
    assert_eq!(failure.after, json!({ "phase": "Running" }));
}

#[test]
fn an_abstract_variable_the_detailed_model_does_not_define_is_an_error() {
    let report = refines(&job(), &queue("Fresh", ""), usize::MAX);
    assert_eq!(report.status, RefineStatus::Error, "{report:?}");
    assert!(
        report.detail.as_deref().unwrap().contains("stage"),
        "{report:?}"
    );
}

#[test]
fn running_out_of_states_is_unknown_not_refined() {
    let report = refines(&queue("Fresh", ""), &job(), 2);
    assert_eq!(report.status, RefineStatus::Unknown, "{report:?}");
}

#[test]
fn the_cli_exits_one_on_a_violation() {
    let dir = std::env::temp_dir().join(format!("idealis-refines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let abstract_path = dir.join("job.ideal");
    std::fs::write(&abstract_path, JOB).unwrap();
    let run = |init: &str| {
        let path = dir.join(format!("queue-{init}.ideal"));
        std::fs::write(&path, QUEUE.replace("INIT", init).replace("EXTRA", "")).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("refines")
            .arg(&path)
            .arg(&abstract_path)
            .output()
            .unwrap()
    };
    let refined = run("Fresh");
    assert_eq!(refined.status.code(), Some(0), "{refined:?}");
    let report: serde_json::Value = serde_json::from_slice(&refined.stdout).unwrap();
    assert_eq!(report["status"], "refined");
    let violated = run("Busy");
    assert_eq!(violated.status.code(), Some(1), "{violated:?}");
}

/// The composition of two counters, seen through its two outputs. Each
/// output gets a count from LOW up for a request it has not answered.
const OUTPUTS: &str = "
enum Request = R1 | R2
model Outputs {
  var o: Request -> lone Nat
  var p: Request -> lone Nat
  init { no o, no p }
  behavior answerO(q: Request, v: Nat) {
    guard { no q.o, LOW <= v }
    update { o = o ++ q -> v }
  }
  behavior answerP(q: Request, v: Nat) {
    guard { no q.p, 0 <= v }
    update { p = p ++ q -> v }
  }
  scope Int = 0..3
}";

fn system() -> idealis_model::Model {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/composition/counters/system.ideal");
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model()
}

#[test]
fn a_composition_refines_a_flat_model_of_its_outputs() {
    let outputs = idealis_model::parse(&OUTPUTS.replace("LOW", "0")).unwrap();
    let report = refines(&system(), &outputs, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    let matched: Vec<_> = report.actions.values().flatten().collect();
    assert!(matched.contains(&&"answerO".to_owned()), "{report:?}");
    assert!(matched.contains(&&"answerP".to_owned()), "{report:?}");
}

#[test]
fn a_binary_value_the_abstract_model_forbids_is_a_violation() {
    // A counter answers its first request 0, before it counts it.
    let outputs = idealis_model::parse(&OUTPUTS.replace("LOW", "1")).unwrap();
    let report = refines(&system(), &outputs, usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.path.len(), 1, "{failure:?}");
    assert_eq!(
        failure.after["o"],
        json!({ "R1": 0, "R2": null }),
        "{failure:?}"
    );
}

/// A count up to `cap`, with every value of `cap` a configuration.
const CAPPED: &str = "
model Capped {
  rel cap: one Nat
  var n: one Nat
  init { n = 0 }
  behavior up() {
    guard { n < cap }
    update { n = n + 1 }
  }
  scope Int = 0..SCOPE
}";

/// The same count in steps of two halves; `cap` is pinned by its config.
const HALVES: &str = "
model Halves {
  rel cap: one Nat
  var n: one Nat
  var half: one Bool
  init { n = 0, half = false }
  behavior step() {
    guard { n < cap }
    update {
      half = not half
      n = if { half } then n + 1 else n
    }
  }
  config two { cap = CAP, scope Int = 0..3 }
}";

fn halves(cap: &str) -> idealis_model::Model {
    // Tests run in parallel: each load writes its own file.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "idealis-refines-halves-{}-{}.ideal",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&path, HALVES.replace("CAP", cap)).unwrap();
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model().configured("two").unwrap()
}

#[test]
fn the_abstract_configuration_is_the_one_with_the_same_values() {
    let capped = idealis_model::parse(&CAPPED.replace("SCOPE", "3")).unwrap();
    let report = refines(&halves("2"), &capped, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(report.configurations, 1);
}

#[test]
fn a_configuration_the_abstract_model_lacks_is_an_error() {
    let capped = idealis_model::parse(&CAPPED.replace("SCOPE", "1")).unwrap();
    let report = refines(&halves("2"), &capped, usize::MAX);
    assert_eq!(report.status, RefineStatus::Error, "{report:?}");
    assert!(
        report.detail.as_deref().unwrap().contains("configuration"),
        "{report:?}"
    );
}
