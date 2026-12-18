//! Judging a law's examples against its claim, with attribution (plan 0145).
use idealis_spec::{
    ExampleResult, LawExamplesStatus, compile_specification, evaluate_law_examples, from_json,
};

const MODEL: &str = r#"
model Library {
  entity Copy "a copy"
  enum Member = Aki | Ren
  var borrower: Copy -> lone Member
  var everBorrowed: set Copy
  init { no borrower, no everBorrowed }
  behavior borrow(c: Copy, m: Member) {
    guard { no c.borrower }
    update { borrower = borrower + (c -> m) everBorrowed = everBorrowed + c }
  }
  behavior giveBack(c: Copy, m: Member) {
    guard { m in c.borrower }
    update { borrower = borrower - (c -> m) }
  }
  invariant LoanIsRecorded { keys(borrower) in everBorrowed }
  invariant RenNeverBorrows { no borrower.Ren }
  reachable RenCanBorrow { some c: Copy | Ren in c.borrower }
  transition ReturnKeepsRecord on giveBack { unchanged(everBorrowed) }
  scope Copy = 2
}
"#;

fn law(claim: &str, examples: &str) -> idealis_spec::Rule {
    let source = format!(
        r#"
specification "library" {{
  name = "Library"
  model = "library.ideal"
  term "copy" {{
    kind = entity
    name = "copy"
    description = "A copy held by the library."
  }}
  law #L {{
    text = "x"
    authority = "test"
    limits = "test"
    terms = ["copy"]
    claim {claim}
    {examples}
  }}
}}
"#
    );
    let compiled = compile_specification(&source).unwrap_or_else(|error| panic!("{error}"));
    from_json(&compiled.to_string()).unwrap().rules.remove(0)
}

fn model() -> idealis_syntax::Model {
    idealis_syntax::parse(MODEL).unwrap()
}

#[test]
fn matching_examples_establish_the_law() {
    let rule = law(
        "LoanIsRecorded holds",
        r#"rejects "unrecorded" { state { borrower = Copy0 -> Aki, everBorrowed = none } }
           admits "recorded" { state { borrower = Copy0 -> Aki, everBorrowed = Copy0 } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.status, LawExamplesStatus::Matched);
    assert!(
        report
            .examples
            .iter()
            .all(|example| example.result == ExampleResult::Matched)
    );
}

#[test]
fn a_rejection_by_another_property_is_the_wrong_law() {
    // Ren borrows a recorded copy: only RenNeverBorrows is false.
    let rule = law(
        "LoanIsRecorded holds",
        r#"rejects "ren borrows" { state { borrower = Copy0 -> Ren, everBorrowed = Copy0 } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.examples[0].result, ExampleResult::WrongLaw);
    assert_eq!(report.examples[0].co_rejected_by, ["RenNeverBorrows"]);
    assert_eq!(report.status, LawExamplesStatus::Mismatch);
}

#[test]
fn another_property_that_also_rejects_is_recorded_but_does_not_fail() {
    let rule = law(
        "LoanIsRecorded holds",
        r#"rejects "both" { state { borrower = Copy0 -> Ren, everBorrowed = none } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.examples[0].result, ExampleResult::Matched);
    assert_eq!(report.examples[0].co_rejected_by, ["RenNeverBorrows"]);
}

#[test]
fn swapped_expectations_mismatch() {
    let rule = law(
        "LoanIsRecorded holds",
        r#"admits "unrecorded" { state { borrower = Copy0 -> Aki, everBorrowed = none } }
           rejects "recorded" { state { borrower = Copy0 -> Aki, everBorrowed = Copy0 } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert!(
        report
            .examples
            .iter()
            .all(|example| example.result == ExampleResult::Mismatch)
    );
    assert_eq!(report.status, LawExamplesStatus::Mismatch);
}

#[test]
fn an_invalid_example_never_passes() {
    let rule = law(
        "LoanIsRecorded holds",
        r#"rejects "unknown copy" { state { borrower = Copy9 -> Aki, everBorrowed = none } }
           rejects "fine" { state { borrower = Copy0 -> Aki, everBorrowed = none } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.examples[0].result, ExampleResult::Invalid);
    assert!(
        report.examples[0]
            .message
            .as_deref()
            .unwrap()
            .contains("Copy9")
    );
    assert_eq!(report.status, LawExamplesStatus::Invalid);
}

#[test]
fn a_law_without_a_rejecting_example_is_uncalibrated() {
    let rule = law(
        "LoanIsRecorded holds",
        r#"admits "recorded" { state { borrower = Copy0 -> Aki, everBorrowed = Copy0 } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.status, LawExamplesStatus::Uncalibrated);
    let rule = law("LoanIsRecorded holds", "");
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.status, LawExamplesStatus::Uncalibrated);
}

#[test]
fn transition_examples_and_unsupported_kinds() {
    let rule = law(
        "ReturnKeepsRecord holds",
        r#"rejects "erased" { step giveBack(c = Copy0, m = Aki) {
             before { everBorrowed = Copy0 } after { everBorrowed = none } } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.status, LawExamplesStatus::Matched);

    let rule = law(
        "RenCanBorrow reachable",
        r#"rejects "x" { state { borrower = none } }"#,
    );
    let report = evaluate_law_examples(&model(), &rule).unwrap();
    assert_eq!(report.examples[0].result, ExampleResult::Unsupported);
    assert_eq!(report.status, LawExamplesStatus::Unsupported);
}

#[test]
fn rules_and_unformalized_laws_have_no_example_report() {
    let mut rule = law("LoanIsRecorded holds", "");
    rule.law = None;
    assert!(evaluate_law_examples(&model(), &rule).is_none());
}
