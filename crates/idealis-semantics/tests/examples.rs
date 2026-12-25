//! Hand-written states and steps evaluated against named properties only,
//! without the model's transitions (plan 0145).
use idealis_semantics::reference::{
    ExampleError, ExampleInput, ExampleStep, ExampleValues, evaluate_example,
};
use std::collections::BTreeMap;

const LIBRARY: &str = r#"
model Library {
  entity Copy "a copy"
  enum Member = Aki | Ren

  var borrower: Copy -> lone Member
  var everBorrowed: set Copy
  init { no borrower, no everBorrowed }

  behavior borrow(c: Copy, m: Member) {
    guard { no c.borrower }
    update {
      borrower = borrower + (c -> m)
      everBorrowed = everBorrowed + c
    }
  }

  behavior giveBack(c: Copy, m: Member) {
    guard { m in c.borrower }
    update { borrower = borrower - (c -> m) }
  }

  invariant LoanIsRecorded { keys(borrower) in everBorrowed }
  invariant RenNeverBorrows { no borrower.Ren }
  invariant RecordIsSmall { lone everBorrowed }
  reachable RenCanBorrow { some c: Copy | Ren in c.borrower }
  transition ReturnKeepsRecord on giveBack { unchanged(everBorrowed) }

  scope Copy = 2
}
"#;

fn model() -> idealis_syntax::Model {
    idealis_syntax::parse(LIBRARY).expect("library model")
}

fn values(entries: &[(&str, &[&[&str]])]) -> ExampleValues {
    entries
        .iter()
        .map(|(name, tuples)| {
            (
                (*name).to_owned(),
                tuples
                    .iter()
                    .map(|tuple| tuple.iter().map(|atom| (*atom).to_owned()).collect())
                    .collect(),
            )
        })
        .collect()
}

fn state(values: &ExampleValues) -> ExampleInput<'_> {
    ExampleInput {
        before: values,
        step: None,
    }
}

#[test]
fn an_invariant_is_evaluated_on_the_given_state_alone() {
    let model = model();
    let unrecorded = values(&[("borrower", &[&["Copy0", "Aki"]]), ("everBorrowed", &[])]);
    let truth = evaluate_example(&model, "LoanIsRecorded", &state(&unrecorded)).unwrap();
    assert_eq!(truth.truths.get("LoanIsRecorded"), Some(&false));

    let recorded = values(&[
        ("borrower", &[&["Copy0", "Aki"]]),
        ("everBorrowed", &[&["Copy0"]]),
    ]);
    let truth = evaluate_example(&model, "LoanIsRecorded", &state(&recorded)).unwrap();
    assert_eq!(truth.truths.get("LoanIsRecorded"), Some(&true));
}

#[test]
fn other_properties_are_reported_only_when_the_example_fixes_what_they_read() {
    let model = model();
    // `RenNeverBorrows` reads only `borrower`; `RecordIsSmall` reads only
    // `everBorrowed`. Both are fixed here.
    let both = values(&[
        ("borrower", &[&["Copy0", "Ren"]]),
        ("everBorrowed", &[&["Copy0"], &["Copy1"]]),
    ]);
    let truth = evaluate_example(&model, "LoanIsRecorded", &state(&both)).unwrap();
    assert_eq!(truth.truths.get("LoanIsRecorded"), Some(&true));
    assert_eq!(truth.truths.get("RenNeverBorrows"), Some(&false));
    assert_eq!(truth.truths.get("RecordIsSmall"), Some(&false));
    assert!(truth.unevaluated.is_empty());

    // Without `everBorrowed`, `RecordIsSmall` cannot be judged; it must not
    // be judged on a default value.
    let only_borrower = values(&[("borrower", &[&["Copy0", "Ren"]])]);
    let truth = evaluate_example(&model, "RenNeverBorrows", &state(&only_borrower)).unwrap();
    assert_eq!(truth.truths.get("RenNeverBorrows"), Some(&false));
    assert!(!truth.truths.contains_key("RecordIsSmall"));
    assert!(!truth.truths.contains_key("LoanIsRecorded"));
    assert_eq!(truth.unevaluated, ["LoanIsRecorded", "RecordIsSmall"]);
}

#[test]
fn a_var_the_target_reads_must_be_given() {
    let model = model();
    let missing = values(&[("borrower", &[&["Copy0", "Aki"]])]);
    let error = evaluate_example(&model, "LoanIsRecorded", &state(&missing)).unwrap_err();
    assert!(
        matches!(&error, ExampleError::Invalid(message) if message.contains("everBorrowed")),
        "{error:?}"
    );
}

#[test]
fn a_var_the_target_does_not_read_is_a_warning() {
    let model = model();
    let extra = values(&[("borrower", &[]), ("everBorrowed", &[])]);
    let truth = evaluate_example(&model, "RenNeverBorrows", &state(&extra)).unwrap();
    assert_eq!(truth.unread, ["everBorrowed"]);
}

#[test]
fn values_outside_the_types_scope_or_multiplicity_are_invalid() {
    let model = model();
    let cases: [(&str, ExampleValues); 5] = [
        (
            "unknown atom",
            values(&[("borrower", &[]), ("everBorrowed", &[&["Copy9"]])]),
        ),
        (
            "wrong sort",
            values(&[("borrower", &[]), ("everBorrowed", &[&["Aki"]])]),
        ),
        (
            "multiplicity",
            values(&[
                ("borrower", &[&["Copy0", "Aki"], &["Copy0", "Ren"]]),
                ("everBorrowed", &[&["Copy0"]]),
            ]),
        ),
        (
            "arity",
            values(&[("borrower", &[&["Copy0"]]), ("everBorrowed", &[])]),
        ),
        (
            "unknown var",
            values(&[("borrower", &[]), ("everBorrowed", &[]), ("returned", &[])]),
        ),
    ];
    for (name, case) in &cases {
        let result = evaluate_example(&model, "LoanIsRecorded", &state(case));
        assert!(
            matches!(result, Err(ExampleError::Invalid(_))),
            "{name}: {:?}",
            result.map(|truth| truth.truths)
        );
    }
}

#[test]
fn a_transition_is_evaluated_on_the_given_step() {
    let model = model();
    let before = values(&[("everBorrowed", &[&["Copy0"]])]);
    let erased = values(&[("everBorrowed", &[])]);
    let args = BTreeMap::from([
        ("c".to_owned(), "Copy0".to_owned()),
        ("m".to_owned(), "Aki".to_owned()),
    ]);
    let input = ExampleInput {
        before: &before,
        step: Some(ExampleStep {
            action: "giveBack",
            args: &args,
            after: &erased,
        }),
    };
    let truth = evaluate_example(&model, "ReturnKeepsRecord", &input).unwrap();
    assert_eq!(truth.truths.get("ReturnKeepsRecord"), Some(&false));

    let kept = ExampleInput {
        before: &before,
        step: Some(ExampleStep {
            action: "giveBack",
            args: &args,
            after: &before,
        }),
    };
    let truth = evaluate_example(&model, "ReturnKeepsRecord", &kept).unwrap();
    assert_eq!(truth.truths.get("ReturnKeepsRecord"), Some(&true));
}

#[test]
fn a_step_must_match_the_transition_and_bind_every_argument() {
    let model = model();
    let before = values(&[("everBorrowed", &[&["Copy0"]])]);
    let args = BTreeMap::from([
        ("c".to_owned(), "Copy0".to_owned()),
        ("m".to_owned(), "Aki".to_owned()),
    ]);
    let partial = BTreeMap::from([("c".to_owned(), "Copy0".to_owned())]);
    let wrong_sort = BTreeMap::from([
        ("c".to_owned(), "Aki".to_owned()),
        ("m".to_owned(), "Aki".to_owned()),
    ]);
    for (name, action, args) in [
        ("other action", "borrow", &args),
        ("missing argument", "giveBack", &partial),
        ("argument sort", "giveBack", &wrong_sort),
    ] {
        let input = ExampleInput {
            before: &before,
            step: Some(ExampleStep {
                action,
                args,
                after: &before,
            }),
        };
        let result = evaluate_example(&model, "ReturnKeepsRecord", &input);
        assert!(matches!(result, Err(ExampleError::Invalid(_))), "{name}");
    }
    // A state example cannot judge a transition, nor a step an invariant.
    assert!(matches!(
        evaluate_example(&model, "ReturnKeepsRecord", &state(&before)),
        Err(ExampleError::Invalid(_))
    ));
    let input = ExampleInput {
        before: &before,
        step: Some(ExampleStep {
            action: "giveBack",
            args: &args,
            after: &before,
        }),
    };
    assert!(matches!(
        evaluate_example(&model, "RecordIsSmall", &input),
        Err(ExampleError::Invalid(_))
    ));
}

#[test]
fn reachability_and_unknown_properties_are_not_judged() {
    let model = model();
    let empty = values(&[("borrower", &[])]);
    assert!(matches!(
        evaluate_example(&model, "RenCanBorrow", &state(&empty)),
        Err(ExampleError::Unsupported(_))
    ));
    // One state says nothing of the paths that leave it (#441).
    let source = LIBRARY.replace(
        "  scope Copy",
        "  always reachable Free { no borrower }\n  scope Copy",
    );
    let paths = idealis_syntax::parse(&source).unwrap();
    assert!(matches!(
        evaluate_example(&paths, "Free", &state(&empty)),
        Err(ExampleError::Unsupported(reason)) if reason.contains("always reachable")
    ));
    assert!(matches!(
        evaluate_example(&model, "NoSuchCheck", &state(&empty)),
        Err(ExampleError::Invalid(_))
    ));
}

#[test]
fn property_reads_separate_the_states_before_and_after_a_step() {
    let model = model();
    let set = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(
        idealis_semantics::reference::property_reads(&model, "LoanIsRecorded"),
        Some((set(&["borrower", "everBorrowed"]), set(&[])))
    );
    assert_eq!(
        idealis_semantics::reference::property_reads(&model, "ReturnKeepsRecord"),
        Some((set(&["everBorrowed"]), set(&["everBorrowed"])))
    );
    assert_eq!(
        idealis_semantics::reference::property_reads(&model, "RenCanBorrow"),
        None
    );
}

#[test]
fn a_configuration_read_after_the_step_is_given_before_it() {
    // A configuration relation does not change, so `after(staff)` reads the
    // value given before the step and the after state does not repeat it.
    let model = idealis_syntax::parse(&LIBRARY.replace(
        "scope Copy = 2",
        "rel staff: set Member\ntransition StaffReturn on giveBack { m in after(staff) }\nscope Copy = 2",
    ))
    .expect("model with a configuration relation");
    assert_eq!(
        idealis_semantics::reference::property_reads(&model, "StaffReturn"),
        Some((["staff".to_owned()].into(), Default::default()))
    );
    let args = BTreeMap::from([
        ("c".to_owned(), "Copy0".to_owned()),
        ("m".to_owned(), "Aki".to_owned()),
    ]);
    let after = values(&[]);
    for (staff, expected) in [("Aki", true), ("Ren", false)] {
        let before = values(&[("staff", &[&[staff]])]);
        let input = ExampleInput {
            before: &before,
            step: Some(ExampleStep {
                action: "giveBack",
                args: &args,
                after: &after,
            }),
        };
        let truth = evaluate_example(&model, "StaffReturn", &input).unwrap();
        assert_eq!(truth.truths.get("StaffReturn"), Some(&expected), "{staff}");
    }
}

#[test]
fn an_atom_is_resolved_within_the_sort_it_must_belong_to() {
    // The entity atom of A and the enum member A0 display alike.
    let model = idealis_syntax::parse(
        r#"
model Clash {
  entity A "an entity"
  enum E = A0 | Other
  var selected: set A
  var chosen: lone E
  init { no selected, no chosen }
  behavior pick(a: A) { update { selected = selected + a } }
  invariant NothingSelected { no selected }
  invariant NothingChosen { no chosen }
  scope A = 1
}
"#,
    )
    .expect("model with clashing display names");
    let entity = values(&[("selected", &[&["A0"]])]);
    let truth = evaluate_example(&model, "NothingSelected", &state(&entity)).unwrap();
    assert_eq!(truth.truths.get("NothingSelected"), Some(&false));
    let member = values(&[("chosen", &[&["A0"]])]);
    let truth = evaluate_example(&model, "NothingChosen", &state(&member)).unwrap();
    assert_eq!(truth.truths.get("NothingChosen"), Some(&false));
}

/// A property that chooses from a set the example leaves empty has no truth
/// there (#320): the target is an error, and a property judged alongside it
/// is not evaluated.
#[test]
fn a_choose_from_an_empty_set_gives_no_truth() {
    let model = idealis_syntax::parse(
        "model Pick {\n\
         entity W { Wz, Wa }\n\
         var idle: set W\n\
         init { idle = W }\n\
         behavior take(w: W) {\n  guard { w in idle }\n  update { idle = idle - w }\n}\n\
         invariant FirstIsWz { choose(x: idle) = Wz }\n\
         invariant Small { lone idle }\n}\n",
    )
    .expect("model");
    let empty = values(&[("idle", &[])]);
    let result = evaluate_example(&model, "FirstIsWz", &state(&empty));
    assert!(
        matches!(&result, Err(ExampleError::Invalid(message)) if message.contains("choose")),
        "{result:?}"
    );
    let truth = evaluate_example(&model, "Small", &state(&empty)).expect("Small evaluates");
    assert_eq!(truth.truths.get("Small"), Some(&true), "{truth:?}");
    assert!(!truth.truths.contains_key("FirstIsWz"), "{truth:?}");
    assert!(
        truth.unevaluated.contains(&"FirstIsWz".to_owned()),
        "{truth:?}"
    );
}
