use ralloy::{Model, Severity};

const MODEL: &str = "
sig Node { succ: lone Node }
fact { no n: Node | n in n.^succ }
assert Acyclic { all n: Node | n not in n.succ }
assert Total { all n: Node | some n.succ }
check Acyclic for 3 but 0 Int expect 0
check Total for 3 but 0 Int expect 1
wrong: check Acyclic for 3 but 0 Int expect 1
run { some succ } for 2 but 0 Int expect 0
run { some Node } for 2 but 0 Int
";

#[test]
fn expect_is_parsed_onto_each_command() {
    let model = Model::parse(MODEL).unwrap();
    let expects: Vec<Option<u32>> = model.commands().iter().map(|c| c.expect).collect();
    assert_eq!(expects, [Some(0), Some(1), Some(1), Some(0), None]);
}

#[test]
fn expect_without_a_scope_follows_the_command() {
    let model =
        Model::parse("sig A {}\nrun { some A } expect 1\ncheck { no A } expect 1\n").unwrap();
    assert_eq!(model.commands()[0].expect, Some(1));
    assert_eq!(model.commands()[1].expect, Some(1));
    assert_eq!(model.commands()[0].scope.signatures[0].maximum, 3);
}

#[test]
fn lint_reports_commands_whose_outcome_differs_from_their_expectation() {
    let lint = Model::parse(MODEL).unwrap().lint(5_000_000).unwrap();
    let mut mismatched: Vec<&str> = lint
        .findings
        .iter()
        .filter(|f| f.rule == "expectation-mismatch")
        .map(|f| f.subject.as_str())
        .collect();
    mismatched.sort();
    assert_eq!(mismatched, ["command-3", "wrong"]);
    assert!(
        lint.findings
            .iter()
            .filter(|f| f.rule == "expectation-mismatch")
            .all(|f| f.severity == Severity::Suspect)
    );
}

#[test]
fn lint_does_not_count_an_exhausted_budget_as_meeting_an_expectation() {
    let lint = Model::parse(MODEL).unwrap().lint(1).unwrap();
    let undecided: Vec<&str> = lint
        .findings
        .iter()
        .filter(|f| f.rule == "expectation-unknown")
        .map(|f| f.subject.as_str())
        .collect();
    assert_eq!(undecided.len(), 4, "{:?}", lint.findings);
    assert!(
        lint.findings
            .iter()
            .all(|f| f.rule != "expectation-mismatch")
    );
}
