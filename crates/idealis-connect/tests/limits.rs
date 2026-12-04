//! Configurable structural limits: every exceeded limit is a named error, never a pass.
use idealis_connect::{
    Case, Effect, Engine, Error, ErrorKind, Generator, Limits, Plan, Session, TestResult,
    TestStatus, Verdict,
};
use serde_json::{Value, json};

/// A chain `s0 -> s1 -> ... -> s{n-1}` plus self loops, so every length up to the bound is enabled.
fn chain(states: usize, loops_per_state: usize, max_length: usize) -> Generator {
    let mut map = serde_json::Map::new();
    for index in 0..states {
        let mut edges = vec![];
        for edge in 0..loops_per_state {
            edges.push(json!({"action": format!("a{edge}"), "target": format!("s{index}")}));
        }
        if index + 1 < states {
            edges.push(json!({"action": "next", "target": format!("s{}", index + 1)}));
        }
        map.insert(format!("s{index}"), Value::Array(edges));
    }
    serde_json::from_value(json!({
        "id": "g", "version": "1", "initial": ["s0"], "states": map,
        "minLength": 0, "maxLength": max_length,
    }))
    .unwrap()
}
fn case(length: usize) -> Case {
    serde_json::from_value(json!({
        "format": "idealis.test-case", "version": 1, "rng": "xorshift32-v1",
        "generatorId": "g", "generatorVersion": "1", "seed": 1, "index": 0,
        "actions": vec!["a0"; length],
    }))
    .unwrap()
}
fn plan(generator: Generator, cases: u32, limits: Limits) -> Plan {
    Plan {
        generator,
        seed: 7,
        cases,
        max_attempts: cases.saturating_mul(2),
        max_shrink_checks: 16,
        max_work: 50_000_000,
        limits,
    }
}
fn run(mut session: Session) -> TestResult {
    loop {
        match session.effect() {
            Effect::Evaluate { id, .. } => session.resume(id, Verdict::Matched {}).unwrap(),
            Effect::Done { result } => return result,
        }
    }
}
/// The error names the limit, its configured value, the observed size and how to raise it.
fn assert_limit(error: Error, name: &str, configured: u64, actual: u64, flag: &str) {
    assert_eq!(error.kind, ErrorKind::Resource, "{error}");
    let limit = error.limit.as_ref().expect("structured limit detail");
    assert_eq!(limit.name, name);
    assert_eq!(limit.configured, configured);
    assert_eq!(limit.actual, actual);
    assert!(limit.ceiling >= configured);
    for needle in [
        format!("limits.{name}"),
        configured.to_string(),
        actual.to_string(),
        flag.to_string(),
        limit.ceiling.to_string(),
    ] {
        assert!(error.message.contains(&needle), "{needle:?} in {error}");
    }
}

#[test]
fn defaults_keep_the_previous_values() {
    let limits = Limits::default();
    assert_eq!(
        (
            limits.max_actions,
            limits.max_cases,
            limits.max_states,
            limits.max_transitions,
            limits.max_trial_bytes
        ),
        (128, 256, 1024, 10_000, 16 * 1024 * 1024)
    );
    let ceiling = Limits::CEILING;
    assert!(ceiling.max_actions >= limits.max_actions);
    assert!(ceiling.max_cases >= limits.max_cases);
    assert!(ceiling.max_states >= limits.max_states);
    assert!(ceiling.max_transitions >= limits.max_transitions);
    assert!(ceiling.max_trial_bytes >= limits.max_trial_bytes);
    limits.validate().unwrap();
    ceiling.validate().unwrap();
}

#[test]
fn case_length_names_max_actions_and_can_be_raised() {
    let error = Session::replay(case(129), None).err().unwrap();
    assert_limit(error, "maxActions", 128, 129, "--max-actions");
    let raised = Limits {
        max_actions: 200,
        ..Limits::default()
    };
    let result = run(Session::replay_with_limits(case(129), None, raised).unwrap());
    assert_eq!(result.status, TestStatus::Passed);
}

#[test]
fn generator_length_names_max_actions_and_raised_limits_generate_longer_cases() {
    let error = Session::property(plan(chain(1, 1, 129), 1, Limits::default()))
        .err()
        .unwrap();
    assert_limit(error, "maxActions", 128, 129, "--max-actions");
    let mut generator = chain(1, 1, 300);
    generator.min_length = 300;
    let limits = Limits {
        max_actions: 300,
        ..Limits::default()
    };
    let session = Session::property(plan(generator, 1, limits)).unwrap();
    let Effect::Evaluate { case, .. } = session.effect() else {
        panic!("expected a generated case");
    };
    assert_eq!(case.actions.len(), 300);
    assert_eq!(run(session).status, TestStatus::Passed);
}

#[test]
fn session_case_count_names_max_cases_and_can_be_raised() {
    let error = Session::property(plan(chain(1, 1, 1), 257, Limits::default()))
        .err()
        .unwrap();
    assert_limit(error, "maxCases", 256, 257, "--max-cases");
    let limits = Limits {
        max_cases: 600,
        ..Limits::default()
    };
    let result = run(Session::property(plan(chain(1, 1, 1), 600, limits)).unwrap());
    assert_eq!(result.status, TestStatus::Passed);
    assert_eq!(result.cases, 600);
}

#[test]
fn generator_states_name_max_states_and_can_be_raised() {
    let error = Session::property(plan(chain(1025, 0, 4), 1, Limits::default()))
        .err()
        .unwrap();
    assert_limit(error, "maxStates", 1024, 1025, "--max-states");
    let limits = Limits {
        max_states: 2048,
        ..Limits::default()
    };
    let result = run(Session::property(plan(chain(1025, 0, 4), 4, limits)).unwrap());
    assert_eq!(result.status, TestStatus::Passed);
}

#[test]
fn generator_edges_name_max_transitions_and_can_be_raised() {
    // 2 states with 5,001 loops each, plus one `next` edge: 10,003 transitions.
    let error = Session::property(plan(chain(2, 5001, 4), 1, Limits::default()))
        .err()
        .unwrap();
    assert_limit(error, "maxTransitions", 10_000, 10_003, "--max-transitions");
    let limits = Limits {
        max_transitions: 20_000,
        ..Limits::default()
    };
    let result = run(Session::property(plan(chain(2, 5001, 4), 4, limits)).unwrap());
    assert_eq!(result.status, TestStatus::Passed);
}

#[test]
fn trial_records_name_max_trial_bytes_and_never_pass() {
    let limits = Limits {
        max_trial_bytes: 64,
        ..Limits::default()
    };
    let mut session = Session::property(plan(chain(1, 1, 4), 2, limits)).unwrap();
    let Effect::Evaluate { id, .. } = session.effect() else {
        panic!("expected a generated case");
    };
    let error = session.resume(id, Verdict::Matched {}).err().unwrap();
    assert_eq!(error.limit.as_ref().unwrap().name, "maxTrialBytes");
    assert!(error.message.contains("--max-trial-bytes"), "{error}");
    // The pending request is not consumed and the session did not complete.
    assert!(!session.is_done());
}

#[test]
fn invalid_limits_are_rejected_with_the_field_name() {
    for (limits, name) in [
        (
            Limits {
                max_actions: 0,
                ..Limits::default()
            },
            "maxActions",
        ),
        (
            Limits {
                max_cases: Limits::CEILING.max_cases + 1,
                ..Limits::default()
            },
            "maxCases",
        ),
        (
            Limits {
                max_states: 0,
                ..Limits::default()
            },
            "maxStates",
        ),
        (
            Limits {
                max_transitions: Limits::CEILING.max_transitions + 1,
                ..Limits::default()
            },
            "maxTransitions",
        ),
        (
            Limits {
                max_trial_bytes: 0,
                ..Limits::default()
            },
            "maxTrialBytes",
        ),
    ] {
        let error = limits.validate().err().unwrap();
        assert_eq!(error.kind, ErrorKind::Protocol);
        assert!(error.message.contains(name), "{name} in {error}");
        let error = Session::property(plan(chain(1, 1, 1), 1, limits))
            .err()
            .unwrap();
        assert!(error.message.contains(name), "{name} in {error}");
    }
}

#[test]
fn shrink_accepts_limits_for_long_counterexamples() {
    let error = Session::shrink(chain(1, 1, 200), case(150), 16, 1_000_000)
        .err()
        .unwrap();
    assert_limit(error, "maxActions", 128, 200, "--max-actions");
    let limits = Limits {
        max_actions: 200,
        ..Limits::default()
    };
    let session =
        Session::shrink_with_limits(chain(1, 1, 200), case(150), 16, 1_000_000, limits).unwrap();
    assert!(matches!(session.effect(), Effect::Evaluate { .. }));
}

fn request(engine: &mut Engine, request: Value) -> Value {
    engine.dispatch(&serde_json::to_vec(&json!({"version":1,"request":request})).unwrap())
}

#[test]
fn wire_limits_default_when_absent_and_errors_carry_the_limit() {
    let generator = serde_json::to_value(chain(1, 1, 1)).unwrap();
    let base = json!({"generator":generator,"seed":1,"cases":257,"maxAttempts":600,"maxShrinkChecks":2,"maxWork":100000});
    let mut engine = Engine::default();
    let error = request(&mut engine, json!({"kind":"property","plan":base}));
    assert_eq!(error["kind"], "error");
    assert_eq!(error["error"]["kind"], "resource");
    assert_eq!(
        error["error"]["limit"],
        json!({"name":"maxCases","configured":256,"actual":257,"ceiling":Limits::CEILING.max_cases})
    );
    // A partial limits object keeps the other defaults.
    let mut raised = base.clone();
    raised["limits"] = json!({"maxCases": 300});
    let pending = request(&mut engine, json!({"kind":"property","plan":raised}));
    assert_eq!(pending["effect"]["kind"], "evaluate", "{pending}");
    request(&mut engine, json!({"kind":"cancel"}));
    // Unknown limit fields and zero values are protocol errors.
    for limits in [json!({"maxCase": 300}), json!({"maxCases": 0})] {
        let mut wrong = base.clone();
        wrong["limits"] = limits;
        let error = request(&mut engine, json!({"kind":"property","plan":wrong}));
        assert_eq!(error["error"]["kind"], "protocol", "{error}");
    }
    // Errors without a limit keep the previous two-field shape.
    let error = request(
        &mut engine,
        json!({"kind":"resume","id":1,"verdict":{"status":"matched"}}),
    );
    assert_eq!(
        error["error"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["kind", "message"]
    );
    // Replay and shrink requests accept the same limits.
    let long = serde_json::to_value(case(150)).unwrap();
    let error = request(
        &mut engine,
        json!({"kind":"replay","case":long,"expectedSignature":null}),
    );
    assert_eq!(error["error"]["limit"]["name"], "maxActions");
    let replay = request(
        &mut engine,
        json!({"kind":"replay","case":long,"expectedSignature":null,"limits":{"maxActions":150}}),
    );
    assert_eq!(replay["effect"]["kind"], "evaluate", "{replay}");
    request(&mut engine, json!({"kind":"cancel"}));
    let shrink = request(
        &mut engine,
        json!({"kind":"shrink","generator":serde_json::to_value(chain(1, 1, 150)).unwrap(),"case":long,"maxChecks":4,"maxWork":100000,"limits":{"maxActions":150}}),
    );
    assert_eq!(shrink["effect"]["kind"], "evaluate", "{shrink}");
}
