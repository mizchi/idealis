//! `law-check` and the law rows of `spec-check` (plan 0145).
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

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
  invariant RenNeverBorrowsTwice { lone borrower.Ren }
  transition ReturnKeepsRecord on giveBack { unchanged(everBorrowed) }
  scope Copy = 1
}
"#;

fn spec(loan_examples: &str) -> String {
    format!(
        r#"
specification "library" {{
  name = "Library"
  model = "library.ideal"
  term "copy" {{
    kind = entity
    name = "copy"
    description = "A copy held by the library."
  }}
  law #LOAN-IS-RECORDED {{
    text = "Every lent copy is in the loan record."
    authority = "docs/ideal-tutorial.md"
    limits = "One copy."
    terms = ["copy"]
    claim LoanIsRecorded holds
    {loan_examples}
  }}
  law #RETURN-KEEPS-RECORD {{
    text = "Returning keeps the record."
    authority = "docs/ideal-tutorial.md"
    limits = "One copy."
    terms = ["copy"]
    claim ReturnKeepsRecord holds
    rejects "erased" {{ step giveBack(c = Copy0, m = Aki) {{
      before {{ everBorrowed = Copy0 }} after {{ everBorrowed = none }} }} }}
  }}
  rule #FEW-REN-LOANS {{
    text = "Ren borrows at most one copy."
    terms = ["copy"]
    claim RenNeverBorrowsTwice holds
  }}
}}
"#
    )
}

fn workspace(name: &str, loan_examples: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("law-check-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("library.ideal"), MODEL).unwrap();
    std::fs::write(root.join("main.spec.ideal"), spec(loan_examples)).unwrap();
    root
}

fn run(root: &Path, arguments: &[&str], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .current_dir(root)
        .args(arguments)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

const MATCHING: &str = r#"rejects "unrecorded" { state { borrower = Copy0 -> Aki, everBorrowed = none } }
    admits "recorded" { state { borrower = Copy0 -> Aki, everBorrowed = Copy0 } }"#;

#[test]
fn law_check_reports_only_laws_with_examples_and_derived_limits() {
    let root = workspace("matched", MATCHING);
    let report = run(&root, &["law-check", "main.spec.ideal"], 0);
    let rules = report["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 2, "plain rules are not laws");
    let law = &rules[0]["law"];
    assert_eq!(law["authority"]["default"], "docs/ideal-tutorial.md");
    assert_eq!(law["limits"]["default"], "One copy.");
    assert_eq!(law["examples"]["status"], "matched");
    assert_eq!(law["examples"]["examples"][0]["result"], "matched");
    assert_eq!(law["derivedLimits"]["checker"], "reference");
    assert_eq!(law["derivedLimits"]["scope"]["Copy"], 1);
    assert_eq!(law["derivedLimits"]["verdict"], "holds");
    assert_eq!(rules[0]["status"], "matched");

    let one = run(
        &root,
        &[
            "law-check",
            "main.spec.ideal",
            "--law",
            "RETURN-KEEPS-RECORD",
        ],
        0,
    );
    assert_eq!(one["rules"].as_array().unwrap().len(), 1);
}

#[test]
fn a_wrong_law_example_fails_the_law_and_the_specification() {
    // Ren holds the copy and it is recorded: LoanIsRecorded holds, so the
    // rejection is not the claim's.
    let root = workspace(
        "wrong",
        r#"rejects "ren" { state { borrower = Copy0 -> Ren, everBorrowed = Copy0 } }"#,
    );
    let report = run(&root, &["law-check", "main.spec.ideal"], 1);
    assert_eq!(
        report["rules"][0]["law"]["examples"]["examples"][0]["result"],
        "mismatch"
    );
    assert_eq!(report["rules"][0]["status"], "mismatch");
    let checked = run(&root, &["spec-check", "main.spec.ideal"], 1);
    assert_eq!(checked["rules"][0]["law"]["examples"]["status"], "mismatch");
}

#[test]
fn an_invalid_example_is_invalid_not_matched() {
    let root = workspace(
        "invalid",
        r#"rejects "nobody" { state { borrower = Copy0 -> Nobody, everBorrowed = none } }"#,
    );
    let report = run(&root, &["law-check", "main.spec.ideal"], 2);
    assert_eq!(report["rules"][0]["status"], "invalid");
}

#[test]
fn calibration_is_required_only_on_request() {
    let root = workspace(
        "uncalibrated",
        r#"admits "recorded" { state { borrower = Copy0 -> Aki, everBorrowed = Copy0 } }"#,
    );
    let report = run(&root, &["law-check", "main.spec.ideal"], 0);
    assert_eq!(
        report["rules"][0]["law"]["examples"]["status"],
        "uncalibrated"
    );
    let required = run(
        &root,
        &["law-check", "main.spec.ideal", "--require-calibration"],
        3,
    );
    assert_eq!(required["rules"][0]["status"], "unknown");
}

#[test]
fn derived_limits_show_the_claim_s_own_fairness_and_checker() {
    // The model has no fairness of its own; the temporal claim overrides it
    // with one weak fairness for every argument tuple of giveBack.
    let root = std::env::temp_dir().join(format!("law-check-temporal-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let model = MODEL.replace(
        "scope Copy = 1",
        "leads_to LoanEventuallyReturns(c: Copy) with { weak giveBack(*) }\n  { some c.borrower }\n  { no c.borrower }\nscope Copy = 1",
    );
    std::fs::write(root.join("library.ideal"), model).unwrap();
    std::fs::write(
        root.join("main.spec.ideal"),
        r#"
specification "library" {
  name = "Library"
  model = "library.ideal"
  term "copy" {
    kind = entity
    name = "copy"
    description = "A copy held by the library."
  }
  law #LOAN-RETURNS {
    text = "A lent copy is eventually returned."
    authority = "docs/ideal-tutorial.md"
    limits = "One copy."
    terms = ["copy"]
    claim LoanEventuallyReturns holds
  }
}
"#,
    )
    .unwrap();
    let report = run(&root, &["law-check", "main.spec.ideal"], 0);
    let limits = &report["rules"][0]["law"]["derivedLimits"];
    assert_eq!(limits["verdict"], "holds");
    assert_eq!(limits["fairness"], serde_json::json!(["weak giveBack(*)"]));
    assert_eq!(limits["checker"], "explicit");
}
