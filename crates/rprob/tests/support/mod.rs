//! The answers of rprob next to those of the reference evaluator.
#![allow(dead_code)]
use idealis_model::reference::{self, Data, Outcome, SearchBudget, Witness};

pub fn parse(source: &str) -> idealis_model::Model {
    idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

pub const STATES: usize = 60_000;

/// Whether the answer to a question differs between the variants of a model.
pub fn is_varied(question: &str) -> bool {
    question.starts_with("Claim")
        || [idealis_model::DECLARATIONS, idealis_model::SCOPE].contains(&question)
}

/// An invariant for each claim.
pub fn invariants(claims: &[&str]) -> String {
    (claims.iter().enumerate())
        .map(|(index, claim)| format!("invariant Claim{index} {{ {claim} }}\n  "))
        .collect()
}

pub type Values = Vec<(String, Vec<Vec<Data>>)>;
pub type Call = (String, Vec<(String, Data)>);

/// The start, the steps and the end of a witness.
pub fn steps(witness: Option<Witness>) -> Option<(Values, Values, Vec<Call>, Values)> {
    witness.map(|found| {
        let calls = found
            .commands
            .into_iter()
            .map(|call| (call.action, call.args));
        (
            found.config,
            found.initial,
            calls.collect(),
            found.final_state,
        )
    })
}

/// The outcome of every question, on which the two agree, with the witness
/// of each that has one.
pub fn agreed(source: &str) -> Vec<(String, Outcome)> {
    agreed_on(source, |_| true)
}

/// `agreed` with the witnesses of some questions only.
pub fn agreed_on(source: &str, has_witness: fn(&str) -> bool) -> Vec<(String, Outcome)> {
    let model = parse(source);
    let expected = reference::analyze_actions(&model, STATES);
    let found = rprob::analyze_safety(&model, STATES)
        .unwrap_or_else(|error| panic!("{error}\n{source}"))
        .report;
    assert_eq!(found.scope, expected.scope, "{source}");
    assert_eq!(found.declarations, expected.declarations, "{source}");
    assert_eq!(found.enabled, expected.enabled, "{source}");
    let mut outcomes = vec![
        (idealis_model::SCOPE.to_owned(), expected.scope),
        (
            idealis_model::DECLARATIONS.to_owned(),
            expected.declarations,
        ),
    ];
    for verdict in &expected.verdicts {
        let name = &verdict.check;
        let asked = (found.verdicts.iter()).find(|found| found.check == *name);
        let outcome = asked.map_or_else(
            || {
                let mut report = rprob::always_reachable(&model, name, STATES).unwrap();
                assert_eq!(
                    report.trapped.remove(name),
                    expected.trapped.get(name).cloned()
                );
                report.verdicts[0].outcome
            },
            |found| found.outcome,
        );
        assert_eq!(outcome, verdict.outcome, "{name} in {source}");
        outcomes.push((name.clone(), outcome));
    }
    for (name, outcome) in &outcomes {
        let ends = matches!(
            outcome,
            Outcome::Violated { .. } | Outcome::Reachable { .. }
        );
        if !ends || !has_witness(name) {
            continue;
        }
        let expected = steps(reference::witness(&model, name, STATES).unwrap().witness);
        let budget = SearchBudget::for_states(STATES);
        for found in [
            rprob::witness(&model, name, STATES).unwrap(),
            rprob::witness_with_budget(&model, name, budget).unwrap(),
        ] {
            assert_eq!(found.outcome, *outcome, "{name}");
            assert_eq!(steps(found.witness), expected, "{name} in {source}");
        }
    }
    outcomes
}

pub fn outcome(outcomes: &[(String, Outcome)], name: &str) -> Outcome {
    outcomes.iter().find(|(found, _)| found == name).unwrap().1
}
