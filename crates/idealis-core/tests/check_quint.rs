use idealis_core::Engine;
use rquint::{FoldOperators, Options, translate_entry_with_folds};
use serde_json::{Value, json};

const LONG_FOLD: &str = include_str!("../../rquint/tests/fixtures/long-fold.json");
const DEADLOCK: &str = include_str!("fixtures/deadlock.json");

fn bounds() -> Value {
    json!({"maxDepth":8,"maxStates":20,"maxWork":2000000})
}

fn send(engine: &mut Engine, request: Value) -> Value {
    let command = json!({"version":1,"request":request});
    serde_json::to_value(engine.dispatch(&serde_json::to_vec(&command).unwrap())).unwrap()
}

fn check_quint(
    bundle: &str,
    roots: (&str, &str, &[&str]),
    check_deadlock: bool,
    workers: Option<u64>,
) -> Value {
    let (init, step, invariants) = roots;
    let mut request = json!({
        "kind":"check-quint","bundle":bundle,"init":init,"step":step,
        "invariants":invariants,"checkDeadlock":check_deadlock,
        "irVersion":2,"bounds":bounds()
    });
    if let Some(workers) = workers {
        request["workers"] = json!(workers);
    }
    send(&mut Engine::default(), request)
}

fn check_tla_of_translation(
    bundle: &str,
    roots: (&str, &str, &[&str]),
    folds: FoldOperators,
    deadlock: &str,
    workers: Option<u64>,
) -> Value {
    let (init, step, invariants) = roots;
    let translation = translate_entry_with_folds(
        bundle,
        &Options {
            init: init.into(),
            step: step.into(),
            invariants: invariants.iter().map(|name| (*name).into()).collect(),
        },
        folds,
    )
    .unwrap();
    let mut request = json!({
        "kind":"check-tla","source":translation.source,
        "config":format!("{}CHECK_DEADLOCK {deadlock}\n", translation.config),
        "irVersion":2,"bounds":bounds()
    });
    if let Some(workers) = workers {
        request["workers"] = json!(workers);
    }
    send(&mut Engine::default(), request)
}

fn outcome(response: &Value) -> (&str, &str, &Value, &Value) {
    (
        response["kind"].as_str().unwrap(),
        response["result"]["status"].as_str().unwrap_or(""),
        &response["result"]["states"],
        &response["result"]["depth"],
    )
}

#[test]
fn check_quint_answers_as_check_tla_on_the_apalache_fold_translation() {
    for (invariant, status) in [("good", "complete"), ("bad", "invariant-violation")] {
        for workers in [None, Some(2)] {
            let roots = ("init", "step", &[invariant][..]);
            let direct = check_quint(LONG_FOLD, roots, false, workers);
            let translated = check_tla_of_translation(
                LONG_FOLD,
                roots,
                FoldOperators::Apalache,
                "FALSE",
                workers,
            );
            assert_eq!(direct, translated, "{invariant} {workers:?}");
            assert_eq!(
                outcome(&direct),
                ("safety", status, &json!(2), &json!(1)),
                "{invariant} {workers:?}"
            );
        }
    }
}

#[test]
fn check_quint_does_not_spend_evaluation_depth_on_fold_iteration() {
    let roots = ("init", "step", &["good"][..]);
    let standard =
        check_tla_of_translation(LONG_FOLD, roots, FoldOperators::Standard, "FALSE", None);
    assert_eq!(
        (outcome(&standard).1, &standard["result"]["reason"]),
        ("bounded", &json!("evaluation"))
    );
    let direct = check_quint(LONG_FOLD, roots, false, None);
    assert_eq!(
        (outcome(&direct).1, &direct["result"]["reason"]),
        ("complete", &Value::Null)
    );
}

#[test]
fn check_deadlock_selects_the_configuration_deadlock_policy() {
    let roots = ("q::init", "q::step", &["q::inv"][..]);
    for (check, policy, status) in [(true, "TRUE", "deadlock"), (false, "FALSE", "complete")] {
        let direct = check_quint(DEADLOCK, roots, check, None);
        let translated =
            check_tla_of_translation(DEADLOCK, roots, FoldOperators::Apalache, policy, None);
        assert_eq!(direct, translated, "{policy}");
        assert_eq!(outcome(&direct).1, status, "{policy}");
    }
}

#[test]
fn a_bundle_that_rquint_refuses_is_an_error_response() {
    let refusal = translate_entry_with_folds(
        LONG_FOLD,
        &Options {
            init: "init".into(),
            step: "step".into(),
            invariants: vec!["absent".into()],
        },
        FoldOperators::Apalache,
    )
    .unwrap_err();
    let missing = check_quint(LONG_FOLD, ("init", "step", &["absent"][..]), false, None);
    assert_eq!(
        missing,
        json!({"kind":"error","code":"protocol","message":refusal.0})
    );
    let malformed = check_quint("{", ("init", "step", &[][..]), false, None);
    assert_eq!(malformed["kind"], "error");
    assert_eq!(malformed["code"], "protocol");
    assert!(
        malformed["message"]
            .as_str()
            .unwrap()
            .starts_with("IR JSON: "),
        "{malformed}"
    );
}

#[test]
fn check_quint_requires_a_deadlock_policy_and_refuses_unknown_fields() {
    let mut engine = Engine::default();
    let without_policy = send(
        &mut engine,
        json!({"kind":"check-quint","bundle":LONG_FOLD,"init":"init","step":"step",
               "invariants":["good"],"irVersion":2,"bounds":bounds()}),
    );
    assert_eq!(without_policy["kind"], "error", "{without_policy}");
    assert!(
        without_policy["message"]
            .as_str()
            .unwrap()
            .starts_with("missing field `checkDeadlock`"),
        "{without_policy}"
    );
    let unknown = send(
        &mut engine,
        json!({"kind":"check-quint","bundle":LONG_FOLD,"init":"init","step":"step",
               "invariants":["good"],"checkDeadlock":false,"folds":"standard",
               "irVersion":2,"bounds":bounds()}),
    );
    assert_eq!(unknown["kind"], "error", "{unknown}");
    assert!(
        unknown["message"]
            .as_str()
            .unwrap()
            .starts_with("unknown field `folds`"),
        "{unknown}"
    );
}

#[test]
fn check_quint_matches_the_tlc_oracle_of_the_quint_generated_models() {
    let oracle: Value = serde_json::from_str(include_str!(
        "../../../fixtures/quint-generated/tlc-oracle.json"
    ))
    .unwrap();
    let bundles = [
        (
            "Counter",
            include_str!("fixtures/quint-generated/Counter.json"),
        ),
        (
            "SetFold",
            include_str!("fixtures/quint-generated/SetFold.json"),
        ),
        (
            "SequenceFold",
            include_str!("fixtures/quint-generated/SequenceFold.json"),
        ),
        (
            "Choice",
            include_str!("fixtures/quint-generated/Choice.json"),
        ),
        ("Match", include_str!("fixtures/quint-generated/Match.json")),
        (
            "NestedFold",
            include_str!("fixtures/quint-generated/NestedFold.json"),
        ),
    ];
    let mut compared = 0;
    for expected in oracle.as_array().unwrap() {
        let name = expected["name"].as_str().unwrap();
        let property = expected["property"].as_str().unwrap();
        let (_, bundle) = bundles.iter().find(|(model, _)| *model == name).unwrap();
        let response = send(
            &mut Engine::default(),
            json!({
                "kind":"check-quint","bundle":bundle,"init":"init","step":"step",
                "invariants":[property],"checkDeadlock":true,"irVersion":2,
                "bounds":{"maxDepth":64,"maxStates":10000,"maxWork":1000000}
            }),
        );
        let result = &response["result"];
        assert_eq!(
            result["status"], expected["status"],
            "{name} {property} {response}"
        );
        assert_eq!(result["reason"], Value::Null, "{name} {property}");
        for count in ["states", "generated"] {
            if !expected[count].is_null() {
                assert_eq!(result[count], expected[count], "{name} {property} {count}");
            }
        }
        compared += 1;
    }
    assert_eq!(compared, 2 * bundles.len());
}

#[test]
fn check_quint_with_workers_out_of_range_is_the_check_tla_error() {
    let roots = ("init", "step", &["good"][..]);
    for workers in [0, 257] {
        let direct = check_quint(LONG_FOLD, roots, false, Some(workers));
        let translated = check_tla_of_translation(
            LONG_FOLD,
            roots,
            FoldOperators::Apalache,
            "FALSE",
            Some(workers),
        );
        assert_eq!(direct["kind"], "error", "{direct}");
        assert_eq!(direct, translated, "workers {workers}");
    }
}
