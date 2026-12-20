//! Mutants of a model judged by conformance (#316): the implementation
//! behind a driver kills a mutant of its model when `conform` finds them
//! different. The implementation stays the same; only the model changes.
use idealis_check::conform::{Budget, Driver};
use idealis_check::mutate::{Outcome, Status, conform};
use serde_json::{Value, json};

/// A door that may be locked only while closed. No property: conformance
/// is the test.
const DOOR: &str = "model Door {
  var open: one Bool
  var locked: one Bool
  init { open = false, locked = false }
  behavior lock() {
    guard { not open }
    update { locked = true }
  }
  behavior unlock() { update { locked = false } }
  behavior push() {
    guard { not locked }
    update { open = true }
  }
  behavior close() { update { open = false } }
}";

/// The implementation. `LOOSE` locks an open door too.
#[derive(Default)]
struct Door<const LOOSE: bool> {
    open: bool,
    locked: bool,
}

impl<const LOOSE: bool> Door<LOOSE> {
    fn state(&self) -> Value {
        json!({"open": self.open, "locked": self.locked})
    }
}

impl<const LOOSE: bool> Driver for Door<LOOSE> {
    fn reset(&mut self, _: &Value) -> Result<Value, String> {
        *self = Self::default();
        Ok(self.state())
    }
    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {
        let accepted = match command["kind"].as_str() {
            Some("lock") if LOOSE || !self.open => {
                self.locked = true;
                true
            }
            Some("unlock") => {
                self.locked = false;
                true
            }
            Some("push") if !self.locked => {
                self.open = true;
                true
            }
            Some("close") => {
                self.open = false;
                true
            }
            Some(_) => false,
            None => return Err(format!("no kind in {command}")),
        };
        Ok((accepted, self.state()))
    }
}

fn door() -> idealis_model::Model {
    idealis_model::parse(DOOR).unwrap()
}

fn outcome<'a>(report: &'a idealis_check::mutate::Report, id: &str) -> &'a Outcome {
    &report
        .mutants
        .iter()
        .find(|mutant| mutant.id == id)
        .unwrap_or_else(|| panic!("no mutant {id}: {report:?}"))
        .outcome
}

#[test]
fn the_implementation_kills_the_mutants_it_disagrees_with() {
    let report = conform(
        &door(),
        &mut Door::<false>::default(),
        Budget::default(),
        None,
    );
    assert_eq!(report.status, Status::Completed, "{report:?}");
    // The mutant locks an open door; the implementation refuses.
    assert!(
        matches!(
            outcome(&report, "guard-drop:lock#0"),
            Outcome::Killed { .. }
        ),
        "{report:?}"
    );
    // No property constrains unlocking, but the implementation shows it.
    assert!(
        matches!(
            outcome(&report, "update-drop:unlock.locked"),
            Outcome::Killed { .. }
        ),
        "{report:?}"
    );
    // A model without unlock never sends it, so nothing differs.
    assert_eq!(outcome(&report, "action-drop:unlock"), &Outcome::Survived);
    let totals = &report.totals;
    assert_eq!(totals.killed + totals.survived, report.mutants.len());
    assert!(report.score.unwrap() < 1.0, "{report:?}");
}

#[test]
fn an_implementation_that_differs_from_the_model_runs_no_mutant() {
    let report = conform(
        &door(),
        &mut Door::<true>::default(),
        Budget::default(),
        None,
    );
    assert_eq!(report.status, Status::BaselineFailed, "{report:?}");
    assert!(report.mutants.is_empty());
    assert_eq!(report.score, None);
}

#[test]
fn a_baseline_cut_by_the_budget_is_not_a_failure() {
    let budget = Budget {
        calls: 2,
        ..Budget::default()
    };
    let report = conform(&door(), &mut Door::<false>::default(), budget, None);
    assert_eq!(report.status, Status::BaselineUnknown, "{report:?}");
    assert!(report.mutants.is_empty());
}

#[test]
fn an_observation_judges_on_the_fields_the_implementation_shows() {
    let report = conform(
        &door(),
        &mut Door::<false>::default(),
        Budget::default(),
        Some(&["open".into(), "locked".into()]),
    );
    assert_eq!(report.status, Status::Completed, "{report:?}");
    assert!(matches!(
        outcome(&report, "guard-drop:lock#0"),
        Outcome::Killed { .. }
    ));
}

#[test]
fn the_cli_lists_the_mutant_ids_without_judging_them() {
    let path =
        std::env::temp_dir().join(format!("idealis-mutate-316-{}.ideal", std::process::id()));
    std::fs::write(&path, DOOR).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["mutate", path.to_str().unwrap(), "--list"])
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let ids: Vec<String> = serde_json::from_slice(&output.stdout).unwrap();
    let expected: Vec<String> = idealis_check::mutate::mutants(&door())
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, expected);
    assert!(ids.contains(&"guard-drop:lock#0".to_owned()));
}
