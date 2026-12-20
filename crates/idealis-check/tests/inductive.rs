//! `inductive` (#323, plans 0170 and 0171): whether an invariant is kept by
//! initialization and every step, for every integer value, with a CTI the
//! reference semantics confirms when it is not.
use idealis_check::inductive::{Answer, inductive};

const WORK: u32 = idealis_check::inductive::DEFAULT_WORK;

fn fixture(path: &str, config: Option<&str>) -> idealis_model::Model {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    let model = model.into_model();
    match config {
        Some(name) => model.configured(name).unwrap(),
        None => model,
    }
}

fn answer(report: &idealis_check::inductive::Report, name: &str) -> Answer {
    report
        .invariants
        .iter()
        .find(|invariant| invariant.name == name)
        .unwrap_or_else(|| panic!("no invariant {name}: {report:?}"))
        .answer
}

/// A count below a limit that no config pins: no scope covers every limit.
const BELOW: &str = "
model Below {
  rel limit: one Nat
  var count: one Nat
  init { count = 0 }
  behavior up() {
    guard { count < limit }
    update { count = count + 1 }
  }
  invariant WithinLimit { count <= limit }
  scope Int = 0..3
}";

/// Steps of two from 0 never reach 5, but from 3 they do.
const EVEN: &str = "
model Even {
  var x: one Nat
  init { x = 0 }
  behavior step() { update { x = x + 2 } }
  invariant NeverFive { x != 5 }
  scope Int = 0..8
}";

#[test]
fn a_bound_by_an_unpinned_limit_is_inductive_for_every_limit() {
    let model = idealis_model::parse(BELOW).unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

#[test]
fn an_invariant_that_holds_but_is_not_inductive_has_a_confirmed_cti() {
    let model = idealis_model::parse(EVEN).unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::NotInductive, "{report:?}");
    let cti = report.invariants[0].cti.as_ref().unwrap();
    assert_eq!(cti.state["x"], 3, "{cti:?}");
    assert_eq!(cti.command.as_ref().unwrap()["kind"], "step");
}

#[test]
fn the_handshake_answers_per_config_over_unbounded_counts() {
    let path = "fixtures/composition/timed-wait/handshake.ideal";
    let alternating = inductive(&fixture(path, Some("alternating")), WORK);
    assert_eq!(answer(&alternating, "OwedIsPending"), Answer::Inductive);
    let saturating = inductive(&fixture(path, Some("saturating")), WORK);
    assert_eq!(answer(&saturating, "OwedIsPending"), Answer::NotInductive);
    let invariant = &saturating.invariants[0];
    assert_eq!(
        invariant.cti.as_ref().unwrap().command.as_ref().unwrap()["kind"],
        "request"
    );
}

#[test]
fn an_invariant_expected_violated_is_its_own_induction_hypothesis() {
    // Without itself in the state before, the CTI would already break it,
    // and the reference semantics would not confirm it (plan 0170).
    let report = inductive(
        &fixture("fixtures/derive-params/saturate.ideal", None),
        WORK,
    );
    assert_eq!(
        answer(&report, "NeverSaturated"),
        Answer::NotInductive,
        "{report:?}"
    );
}

#[test]
fn a_count_is_outside_the_fragment() {
    let model = idealis_model::parse(
        "enum Door = D1 | D2
model Doors {
  var open: set Door
  init { no open }
  behavior shut(d: Door) {
    guard { d in open }
    update { open = open - d }
  }
  invariant Few { #open <= 1 }
}",
    )
    .unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::Unsupported, "{report:?}");
    assert!(
        report.invariants[0]
            .reason
            .as_deref()
            .unwrap()
            .contains('#')
    );
}

#[test]
fn running_out_of_work_is_budget_not_inductive() {
    let model = idealis_model::parse(BELOW).unwrap();
    let report = inductive(&model, 1);
    assert_eq!(report.status, Answer::Budget, "{report:?}");
}

#[test]
fn a_model_without_invariants_is_not_a_pass() {
    let model = idealis_model::parse(
        "model Empty {
  var x: one Nat
  init { x = 0 }
  behavior step() { update { x = x + 1 } }
  scope Int = 0..3
}",
    )
    .unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::Unsupported, "{report:?}");
}

#[test]
fn the_cli_exits_by_the_answer() {
    let dir = std::env::temp_dir().join(format!("idealis-inductive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |name: &str, source: &str, extra: &[&str]| {
        let path = dir.join(format!("{name}.ideal"));
        std::fs::write(&path, source).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("inductive")
            .arg(&path)
            .args(extra)
            .output()
            .unwrap()
    };
    let below = run("below", BELOW, &[]);
    assert_eq!(below.status.code(), Some(0), "{below:?}");
    let report: serde_json::Value = serde_json::from_slice(&below.stdout).unwrap();
    assert_eq!(report["status"], "inductive");
    assert_eq!(run("even", EVEN, &[]).status.code(), Some(1));
    assert_eq!(
        run("budget", BELOW, &["--max-work", "1"]).status.code(),
        Some(2)
    );
}
