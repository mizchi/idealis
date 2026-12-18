//! Fault validity (plan 0168): run each extra entry point from a fixed
//! state, and read the model's invariants on the state it leaves. A fault
//! counts as valid when it breaks an invariant, or leaves a state other than
//! the normal version's. This is not a detection method: `conform` does not
//! call these entry points.
use crate::bool_version::{permissions as bool_permissions, sessions as bool_sessions};
use crate::evidence_version::{permissions as ev_permissions, sessions as ev_sessions};
use crate::{evidence_permissions, evidence_sessions, permissions, sessions};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The features of this build that swap in a fault.
pub fn faults() -> Vec<&'static str> {
    let mut on = Vec::new();
    for (feature, enabled) in [
        ("bool_f1", cfg!(feature = "bool_f1")),
        ("bool_f2", cfg!(feature = "bool_f2")),
        ("bool_f4", cfg!(feature = "bool_f4")),
        ("bool_f5", cfg!(feature = "bool_f5")),
        ("bool_f1_direct", cfg!(feature = "bool_f1_direct")),
        ("evidence_f1", cfg!(feature = "evidence_f1")),
        ("evidence_f2", cfg!(feature = "evidence_f2")),
        ("evidence_f4", cfg!(feature = "evidence_f4")),
        ("evidence_f5", cfg!(feature = "evidence_f5")),
        ("evidence_f1_direct", cfg!(feature = "evidence_f1_direct")),
    ] {
        if enabled {
            on.push(feature);
        }
    }
    on
}

/// User0 holds Role0, which reads Doc0. Role1 reads the secret Doc1 and no
/// one holds it, so the fact holds with no cleared user.
fn permissions_config() -> permissions::Config {
    use permissions::{Doc, Role, User};
    permissions::Config {
        grants: BTreeMap::from([(User(0), BTreeSet::from([Role(0)]))]),
        reads: BTreeMap::from([
            (Role(0), BTreeSet::from([Doc(0)])),
            (Role(1), BTreeSet::from([Doc(1)])),
        ]),
        secret: BTreeSet::from([Doc(1)]),
        cleared: BTreeSet::new(),
    }
}

/// `NoLeak` and `OnlyGranted` of `fixtures/rmodel/permissions.model`.
fn permissions_violations(
    config: &permissions::Config,
    state: &permissions::State,
) -> Vec<&'static str> {
    let mut broken = Vec::new();
    let no_docs = BTreeSet::new();
    for user in permissions::User::ALL {
        let open = state.open.get(&user).unwrap_or(&no_docs);
        if open.iter().any(|d| config.secret.contains(d)) && !config.cleared.contains(&user) {
            broken.push("NoLeak");
        }
        let readable: BTreeSet<_> = config
            .grants
            .get(&user)
            .into_iter()
            .flatten()
            .flat_map(|role| config.reads.get(role).into_iter().flatten())
            .collect();
        if !open.iter().all(|d| readable.contains(d)) {
            broken.push("OnlyGranted");
        }
    }
    broken.sort();
    broken.dedup();
    broken
}

/// `Capacity` and `LockedByAdmin` of `fixtures/rmodel/sessions.model`.
fn sessions_violations(config: &sessions::Config, state: &sessions::State) -> Vec<&'static str> {
    let mut broken = Vec::new();
    if state.active.len() > 2 {
        broken.push("Capacity");
    }
    if state.locked.is_some_and(|u| !config.admins.contains(&u)) {
        broken.push("LockedByAdmin");
    }
    broken
}

fn record(
    scenario: &str,
    version: &str,
    result: Value,
    state: Value,
    violations: Vec<&str>,
) -> Value {
    json!({
        "scenario": scenario,
        "version": version,
        "result": result,
        "state": state,
        "violations": violations,
    })
}

/// Every scenario on both versions, as built.
pub fn run() -> Vec<Value> {
    use evidence_permissions::Operations as _;
    use evidence_sessions::Operations as _;
    use permissions::Permissions as _;
    use sessions::Sessions as _;
    let (u0, u1, u2) = (sessions::User(0), sessions::User(1), sessions::User(2));
    let (pu, d0, d1) = (
        permissions::User(0),
        permissions::Doc(0),
        permissions::Doc(1),
    );
    let pc = permissions_config();
    let sc = sessions::Config {
        admins: BTreeSet::from([u0]),
    };
    let mut out = Vec::new();

    // F1: open what may be read of Doc0 and Doc1.
    let mut b = bool_permissions::Permissions::<0>::new(&pc);
    let opened = b.bulk_read(pu, &[d0, d1]);
    let state = b.state();
    out.push(record(
        "F1 bulk_read",
        "bool",
        json!(opened.len()),
        state.to_json(),
        permissions_violations(&pc, &state),
    ));
    let mut e = ev_permissions::Permissions::<0>::new(&pc);
    let opened = e.bulk_read(pu, &[d0, d1]);
    let state = e.state();
    out.push(record(
        "F1 bulk_read",
        "evidence",
        json!(opened.len()),
        state.to_json(),
        permissions_violations(&pc, &state),
    ));

    // F4: open Doc0, then move to Doc1, which User0 may not read.
    let mut b = bool_permissions::Permissions::<0>::new(&pc);
    b.read(pu, d0);
    let moved = b.switch(pu, d0, d1);
    let state = b.state();
    out.push(record(
        "F4 switch",
        "bool",
        json!(moved),
        state.to_json(),
        permissions_violations(&pc, &state),
    ));
    let mut e = ev_permissions::Permissions::<0>::new(&pc);
    if let Some(allowed) = evidence_permissions::check_read(&mut e, pu, d0) {
        allowed.commit();
    }
    let moved = e.switch(pu, d0, d1);
    let state = e.state();
    out.push(record(
        "F4 switch",
        "evidence",
        json!(moved),
        state.to_json(),
        permissions_violations(&pc, &state),
    ));

    // F2: with User0 logged in, log User1 and User2 in.
    let mut b = bool_sessions::Sessions::<0>::new(&sc);
    b.login(u0);
    let pair = b.login_pair(u1, u2);
    let state = b.state();
    out.push(record(
        "F2 login_pair",
        "bool",
        json!([pair.0, pair.1]),
        state.to_json(),
        sessions_violations(&sc, &state),
    ));
    let mut e = ev_sessions::Sessions::<0>::new(&sc);
    if let Some(allowed) = evidence_sessions::check_login(&mut e, u0) {
        allowed.commit();
    }
    let pair = e.login_pair(u1, u2);
    let state = e.state();
    out.push(record(
        "F2 login_pair",
        "evidence",
        json!([pair.0, pair.1]),
        state.to_json(),
        sessions_violations(&sc, &state),
    ));

    // F5: the admin User0 logs in, then locks and leaves.
    let mut b = bool_sessions::Sessions::<0>::new(&sc);
    b.login(u0);
    let done = b.lock_and_leave(u0);
    let state = b.state();
    out.push(record(
        "F5 lock_and_leave",
        "bool",
        json!(done),
        state.to_json(),
        sessions_violations(&sc, &state),
    ));
    let mut e = ev_sessions::Sessions::<0>::new(&sc);
    if let Some(allowed) = evidence_sessions::check_login(&mut e, u0) {
        allowed.commit();
    }
    let done = e.lock_and_leave(u0);
    let state = e.state();
    out.push(record(
        "F5 lock_and_leave",
        "evidence",
        json!(done),
        state.to_json(),
        sessions_violations(&sc, &state),
    ));

    out
}
