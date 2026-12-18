//! Plan 0168 controls: the generated files are fresh, both normal versions
//! conform to the reference semantics with the same report, and the normal
//! entry points leave the model's invariants intact.
use idealis_check::conform::{Budget, Status};
use idealis_evidence_types::bool_version::{
    permissions::Permissions as BP, sessions::Sessions as BS,
};
use idealis_evidence_types::evidence_version::{
    permissions::Permissions as EP, sessions::Sessions as ES,
};
use idealis_evidence_types::{
    evidence_permissions, evidence_sessions, permissions, scenarios, sessions,
};

#[test]
fn generated_files_are_fresh() {
    idealis_evidence_types::fresh().unwrap();
}

#[test]
fn both_normal_versions_conform_alike() {
    let budget = Budget::default();
    for (name, a, b) in [
        (
            "permissions",
            permissions::conformance::<BP<0>>(budget),
            evidence_permissions::conformance::<EP<0>>(budget),
        ),
        (
            "sessions",
            sessions::conformance::<BS<0>>(budget),
            evidence_sessions::conformance::<ES<0>>(budget),
        ),
    ] {
        assert_eq!(a.status, Status::Matched, "{name}: {a:?}");
        assert_eq!(b.status, Status::Matched, "{name}: {b:?}");
        assert_eq!(
            (a.configurations, a.states, a.transitions, a.calls),
            (b.configurations, b.states, b.transitions, b.calls),
            "{name}"
        );
    }
}

#[test]
fn normal_entry_points_keep_the_invariants() {
    if !scenarios::faults().is_empty() {
        return; // a fault build: the runner reads these records instead
    }
    let records = scenarios::run();
    assert_eq!(records.len(), 8);
    for record in &records {
        assert_eq!(record["violations"], serde_json::json!([]), "{record}");
    }
    // Both versions leave the same state and answer the same.
    for pair in records.chunks(2) {
        assert_eq!(pair[0]["state"], pair[1]["state"], "{pair:?}");
        assert_eq!(pair[0]["result"], pair[1]["result"], "{pair:?}");
    }
}
