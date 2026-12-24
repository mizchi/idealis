//! Replays Alloy 6.2.0's recorded answers against ralloy with roracle.
//! Regenerate a group with `just ralloy-oracle-record <group>`.
#[path = "alloy/oracle.rs"]
mod oracle;

use oracle::{AlloyModel, Outcomes};
use roracle::{CheckReport, OracleGroup};

/// Replays a group. `pending` lists (model, command) pairs recorded as known
/// gaps: such a model must stay `unknown` (budget exhausted), never a
/// mismatch or a silent pass, and its other commands must still agree with
/// Alloy one by one. Solving a gap forces this list to be updated.
fn replay(group: &str, pending: &[(&str, &str)]) {
    let saved: CheckReport<AlloyModel, Outcomes> = serde_json::from_str(
        &std::fs::read_to_string(oracle::root().join(format!("{group}.json")))
            .unwrap_or_else(|error| panic!("{group}: record it first: {error}")),
    )
    .unwrap();
    let mut oracle_group = OracleGroup::new(group);
    // Registered cases must equal the recorded inputs, so an edited model
    // without a new recording fails instead of replaying stale answers.
    for (id, model) in oracle::models(group) {
        oracle_group.case(id, model);
    }
    oracle_group
        .reference("alloy-6.2.0", |_| unreachable!("replay never runs Alloy"))
        .test_function("ralloy", oracle::ralloy);
    let report = oracle_group.replay(&saved).unwrap();
    for case in &report.cases {
        let skipped: Vec<&str> = pending
            .iter()
            .filter(|(model, _)| *model == case.case.id)
            .map(|(_, command)| *command)
            .collect();
        let expected = if skipped.is_empty() {
            roracle::Status::Matched
        } else {
            let roracle::Observation::Value { value: answers } = &case.reference else {
                panic!("{group}/{}: no recorded answers", case.case.id);
            };
            let mut others = answers.clone();
            others.retain(|label, _| !skipped.contains(&label.as_str()));
            assert_eq!(
                oracle::ralloy_except(&case.case.input, &skipped),
                roracle::Observation::value(others),
                "{group}/{}: commands besides the pending ones",
                case.case.id
            );
            roracle::Status::Unknown
        };
        for comparison in &case.comparisons {
            assert_eq!(
                comparison.status, expected,
                "{group}/{}: {:?}",
                case.case.id, comparison.actual
            );
        }
    }
    for (id, _) in pending {
        assert!(
            report.cases.iter().any(|case| case.case.id == *id),
            "{group}: unknown pending case {id}"
        );
    }
}

#[test]
fn core_agrees_with_alloy() {
    replay("core", &[]);
}

#[test]
fn nary_agrees_with_alloy() {
    // CompositionHolds exhausted the enumerator's budget (plans 0079-0084)
    // and is solved by the SAT backend since plan 0085.
    replay("nary", &[]);
}

#[test]
fn hierarchy_agrees_with_alloy() {
    replay("hierarchy", &[]);
}

#[test]
fn predicates_agree_with_alloy() {
    replay("predicates", &[]);
}

#[test]
fn integers_agree_with_alloy() {
    replay("integers", &[]);
}

#[test]
fn temporal_agrees_with_alloy() {
    replay("temporal", &[]);
}

/// Scopes Alloy derives rather than reads (issue #211): an abstract sig from
/// its children, the one child left unscoped from its parent, and enums.
#[test]
fn scopes_agree_with_alloy() {
    replay("scopes", &[]);
}

/// An enum's members in declaration order, through the names of
/// `util/ordering` (issue #208), beside another ordering and a field of the
/// same name.
#[test]
fn enums_agree_with_alloy() {
    replay("enums", &[]);
}

/// The temporal sequence `a ; b` (`a and after b`), its precedence and
/// grouping, and step scopes `exactly N` and `L..N` (issue #204).
#[test]
fn sequences_agree_with_alloy() {
    replay("sequence", &[]);
}

/// Var signatures in hierarchies, with fields, scopes and multiplicities:
/// an atom never moves between var children nor back into the rest of the
/// parent, and a var signature's scope bounds the atoms it ever holds
/// (issue #207).
#[test]
fn var_signatures_agree_with_alloy() {
    replay("varsigs", &[]);
}

/// `util/ordering` and `pred/totalOrder`: orders SAT fixes to a chain of
/// atoms, and the ones it leaves free (plan 0183).
#[test]
fn orderings_agree_with_alloy() {
    replay("orderings", &[]);
}

/// The models shipped with Alloy 6.2.0 (`tests/alloy/upstream`), keyed by
/// command index. A model ralloy answers must agree with Alloy command by
/// command; a model ralloy rejects (error) or leaves undecided (unknown) is
/// unsupported, never agreement. `upstream.ratchet.json` lists the models
/// that agree: losing one fails, and so does gaining one until the list is
/// updated, so the count only moves on purpose.
/// Regenerate the recording with `just ralloy-upstream-record`.
#[test]
fn upstream_agrees_with_alloy() {
    let saved: CheckReport<AlloyModel, Outcomes> = serde_json::from_str(
        &std::fs::read_to_string(oracle::root().join("upstream.json")).expect("record it first"),
    )
    .unwrap();
    let mut group = OracleGroup::new("upstream");
    for (id, model) in oracle::upstream_models() {
        group.case(id, model);
    }
    group
        .reference("alloy-6.2.0", |_| unreachable!("replay never runs Alloy"))
        .test_function("ralloy", oracle::ralloy_by_index);
    let report = group.replay(&saved).unwrap();

    let mut agreed = Vec::new();
    let mut failures = Vec::new();
    let mut unsupported = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut not_recorded = 0;
    for case in &report.cases {
        let id = case.case.id.clone();
        if !matches!(case.reference, roracle::Observation::Value { .. }) {
            not_recorded += 1;
            continue;
        }
        let comparison = &case.comparisons[0];
        match (&comparison.status, &comparison.actual) {
            (roracle::Status::Matched, _) => agreed.push(id),
            (_, roracle::Observation::Error { message }) => {
                // Group by the message without its numbers and names.
                let reason: String = message
                    .split(':')
                    .next_back()
                    .unwrap_or(message)
                    .chars()
                    .map(|c| if c.is_ascii_digit() { 'N' } else { c })
                    .collect();
                unsupported
                    .entry(reason.trim().to_owned())
                    .or_default()
                    .push(id);
            }
            (_, roracle::Observation::Unknown { .. }) => unsupported
                .entry("work budget".into())
                .or_default()
                .push(id),
            _ => failures.push(format!(
                "{id}: {:?} vs {:?}",
                case.reference, comparison.actual
            )),
        }
    }
    eprintln!(
        "upstream: {} agree, {} unsupported, {} not answered by Alloy, of {}",
        agreed.len(),
        unsupported.values().map(Vec::len).sum::<usize>(),
        not_recorded,
        report.cases.len()
    );
    let mut reasons: Vec<_> = unsupported.iter().collect();
    reasons.sort_by_key(|(_, ids)| std::cmp::Reverse(ids.len()));
    for (reason, ids) in reasons {
        eprintln!("  {:3} {reason}", ids.len());
    }
    assert!(
        failures.is_empty(),
        "ralloy disagrees with Alloy:\n{}",
        failures.join("\n")
    );

    let ratchet: Vec<String> = serde_json::from_str::<serde_json::Value>(
        &std::fs::read_to_string(oracle::root().join("upstream.ratchet.json")).unwrap(),
    )
    .unwrap()["agree"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    let lost: Vec<_> = ratchet.iter().filter(|id| !agreed.contains(id)).collect();
    let gained: Vec<_> = agreed.iter().filter(|id| !ratchet.contains(id)).collect();
    assert!(lost.is_empty(), "no longer agree with Alloy: {lost:?}");
    assert!(
        gained.is_empty(),
        "now agree with Alloy; add them to upstream.ratchet.json: {gained:?}"
    );
}
