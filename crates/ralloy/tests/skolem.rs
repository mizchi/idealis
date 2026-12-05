//! Quantifiers over relations (`some r: A -> A`) where Alloy skolemizes them:
//! an existential of a run, a universal of a check, and the relational
//! parameters of a run pred. Each becomes a relation of its own command.
use ralloy::{ErrorKind, Model, Status};

const PROPERTIES: &str = "
sig A {}
pred symmetricOnly { some r: A -> A { some r and ~r in r and no iden & r } }
pred impossible { some r: A -> A { some r and r.r in r and no iden & r and ~r in r } }
pred functional[r: A -> A] { some r and ~r.r in iden }
assert NonEmpty { all r: A -> A | some r iff (some x, y: A | x -> y in r) }
assert Wrong { all r: A -> A | some r implies some iden & r }
run symmetricOnly for 3
run impossible for 3
run functional for 3
check NonEmpty for 3
check Wrong for 3
check { all r: A -> A | r in A -> A } for 3
";

#[test]
fn existentials_of_runs_and_universals_of_checks_become_relations() {
    let model = Model::parse(PROPERTIES).unwrap();
    for (index, status) in [
        Status::Instance,
        Status::NoInstance,
        Status::Instance,
        Status::NoCounterexample,
        Status::Counterexample,
        Status::NoCounterexample,
    ]
    .into_iter()
    .enumerate()
    {
        let analysis = model.analyze(index, 20_000_000).unwrap();
        assert_eq!(analysis.status, status, "command {index}");
        if let Some(instance) = analysis.instance {
            // The skolem relation is part of the instance, as in Alloy.
            assert!(
                instance.fields.keys().any(|name| name.starts_with('$')),
                "command {index}: {:?}",
                instance.fields.keys().collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_skolem_belongs_to_its_command_only() {
    let model = Model::parse(PROPERTIES).unwrap();
    // The outline keeps the checked assertion and shows no skolem field.
    let outline = model.outline();
    assert_eq!(outline.commands[3].target.as_deref(), Some("NonEmpty"));
    assert!(
        outline
            .fields
            .iter()
            .all(|field| !field.name.starts_with('$'))
    );
    let lint = model.lint(2_000_000).unwrap();
    assert!(
        lint.findings
            .iter()
            .all(|finding| finding.rule != "unchecked-assertion"),
        "{:?}",
        lint.findings.iter().map(|f| &f.subject).collect::<Vec<_>>()
    );
}

#[test]
fn quantifiers_over_relations_that_alloy_cannot_skolemize_stay_refused() {
    for source in [
        // A universal of a run, and an existential under a universal.
        "sig A {} run { all r: A -> A | some r } for 2",
        "sig A {} run { all a: A | some r: A -> A | a in r.A } for 2",
        "sig A {} check { some r: A -> A | some r } for 2",
    ] {
        let error = Model::parse(source).err().unwrap();
        assert_eq!(
            error.kind,
            ErrorKind::Unsupported,
            "{source}: {}",
            error.message
        );
    }
}
