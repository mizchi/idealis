//! A `config` block pins `rel` values (plan 0166). The pins must reach the
//! checkers as fixed values, bound directly instead of enumerating every
//! subset of the relation's domain and filtering with a `fact`.
use idealis_semantics::fixed_initial_values;
use idealis_semantics::reference::{Outcome, SearchBudget, analyze_with_budget};

const SEQUENCED: &str = "model Sequenced {
  enum Run = R1 | R2 | R3
  rel seq: Run -> one Nat
  rel limit: one Nat
  var at: one Nat
  init { at = 0 }
  behavior step() { guard { at < limit } update { at = at + 1 } }
  invariant Ordered { R1.seq < R2.seq and R2.seq < R3.seq }
  config wide { R1.seq = 1, R2.seq = 2, R3.seq = 3, limit = 12, scope Int = 0..12 }
}\n";

#[test]
fn whole_and_per_member_pins_are_fixed_values() {
    let model = idealis_syntax::parse(SEQUENCED).unwrap();
    let wide = model.configured("wide").expect("config wide");
    let fixed = fixed_initial_values(&wide);
    assert!(fixed.contains_key("limit"), "{fixed:?}");
    assert!(fixed.contains_key("seq"), "{fixed:?}");
}

#[test]
fn a_per_member_pin_over_a_wide_scope_is_checked_without_enumerating_subsets() {
    let model = idealis_syntax::parse(SEQUENCED).unwrap();
    let wide = model.configured("wide").unwrap();
    let report = analyze_with_budget(&wide, SearchBudget::for_states(1_000));
    let ordered = report
        .verdicts
        .iter()
        .find(|verdict| verdict.check == "Ordered")
        .unwrap();
    assert_eq!(ordered.outcome, Outcome::Holds, "{:?}", report.stop);
}

#[test]
fn a_config_replaces_the_scope_and_keeps_the_model_unconfigured() {
    let model = idealis_syntax::parse(SEQUENCED).unwrap();
    assert_eq!(model.config_names().collect::<Vec<_>>(), ["wide"]);
    assert!(model.configured("narrow").is_none());
    let wide = model.configured("wide").unwrap();
    assert_eq!(wide.scope.ints, Some((0, 12)));
    assert!(wide.config_names().next().is_none());
}

/// A pin that names pinned relations is fixed to their values, whatever the
/// order of the conjuncts, and a var initialised from them too (issue #244).
/// A pin that names an unpinned relation still enumerates it.
#[test]
fn pins_that_name_pinned_relations_are_fixed_values() {
    let model = idealis_syntax::parse(
        "model Chained {
  rel total: one Nat
  rel half: one Nat
  rel free: one Nat
  rel open: one Nat
  var target: one Nat
  var copy: one Nat
  var loose: one Nat
  fact { total = half + half, half = 3, open = free }
  init { copy = target, target = total + 1, loose = free }
  behavior step() { guard { target < 13 } update { target = target + 1 } }
  config c { scope Int = 0..13 }
}\n",
    )
    .unwrap()
    .configured("c")
    .unwrap();
    let fixed = fixed_initial_values(&model);
    let names: Vec<_> = fixed.keys().copied().collect();
    assert_eq!(names, ["copy", "half", "target", "total"], "{fixed:?}");
    // The substituted values are closed: no relation names remain.
    for (name, value) in &fixed {
        assert!(model.closed_value(value, None), "{name}: {value:?}");
    }
}
