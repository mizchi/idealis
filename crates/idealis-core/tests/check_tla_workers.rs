use idealis_core::Engine;
use serde_json::{Value, json};

const SOURCE: &str = "---- MODULE Spread ----\nEXTENDS Integers\nVARIABLES a, b, c\nInit == a = 0 /\\ b = 0 /\\ c = 0\nNext == \\/ a < 10 /\\ a' = a + 1 /\\ UNCHANGED <<b, c>>\n        \\/ b < 10 /\\ b' = b + 1 /\\ UNCHANGED <<a, c>>\n        \\/ c < 10 /\\ c' = c + 1 /\\ UNCHANGED <<a, b>>\nWide == \\A i \\in 1..50 : i >= 1\nSmall == a + b + c < 12\n====";
const COMPLETE: &str = "INIT Init\nNEXT Next\nINVARIANT Wide\nCHECK_DEADLOCK FALSE";
const VIOLATING: &str =
    "INIT Init\nNEXT Next\nINVARIANT Wide\nINVARIANT Small\nCHECK_DEADLOCK FALSE";

fn bounds() -> Value {
    json!({"maxDepth":100,"maxStates":100000,"maxWork":100000000})
}

fn send(engine: &mut Engine, request: Value) -> Value {
    let command = json!({"version":1,"request":request});
    serde_json::to_value(engine.dispatch(&serde_json::to_vec(&command).unwrap())).unwrap()
}

fn check_tla(engine: &mut Engine, config: &str, workers: Option<Value>) -> Value {
    let mut request =
        json!({"kind":"check-tla","source":SOURCE,"config":config,"irVersion":2,"bounds":bounds()});
    if let Some(workers) = workers {
        request["workers"] = workers;
    }
    send(engine, request)
}

fn compiled_then_parallel(engine: &mut Engine, config: &str, workers: u64) -> Value {
    let compiled = send(
        engine,
        json!({"kind":"compile-tla","source":SOURCE,"config":config,"irVersion":2}),
    );
    assert_eq!(compiled["kind"], "compiled", "{compiled}");
    send(
        engine,
        json!({"kind":"check-safety-parallel","program":compiled["program"],"bounds":bounds(),"workers":workers}),
    )
}

fn without_work(mut response: Value) -> Value {
    response["result"].as_object_mut().unwrap().remove("work");
    response
}

#[test]
fn check_tla_without_workers_keeps_its_exact_response() {
    let mut engine = Engine::default();
    let response = check_tla(&mut engine, COMPLETE, None);
    assert_eq!(
        serde_json::to_string(&response).unwrap(),
        r#"{"kind":"safety","result":{"depth":30,"generated":3631,"reason":null,"states":1331,"status":"complete","violation":null,"work":19899}}"#
    );
    let response = check_tla(&mut engine, VIOLATING, None);
    assert_eq!(
        serde_json::to_string(&response).unwrap(),
        r#"{"kind":"safety","result":{"depth":12,"generated":857,"reason":null,"states":362,"status":"invariant-violation","violation":{"name":"Small","trace":[{"action":null,"values":[{"type":"int","value":"0"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"1"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"2"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"3"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"4"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"5"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"6"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"7"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"8"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"9"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"10"},{"type":"int","value":"0"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"10"},{"type":"int","value":"1"},{"type":"int","value":"0"}]},{"action":"Next","values":[{"type":"int","value":"10"},{"type":"int","value":"2"},{"type":"int","value":"0"}]}]},"work":5063}}"#
    );
}

#[test]
fn check_tla_with_workers_matches_compile_then_check_safety_parallel() {
    let mut engine = Engine::default();
    for config in [COMPLETE, VIOLATING] {
        for workers in [1u64, 2] {
            let direct = check_tla(&mut engine, config, Some(json!(workers)));
            let composed = compiled_then_parallel(&mut engine, config, workers);
            assert_eq!(direct["kind"], "safety", "{direct}");
            assert_eq!(
                without_work(direct),
                without_work(composed),
                "workers {workers}"
            );
        }
    }
}

#[test]
fn check_tla_with_workers_keeps_the_sequential_counts_and_trace() {
    let mut engine = Engine::default();
    let sequential = without_work(check_tla(&mut engine, VIOLATING, None));
    for workers in [1u64, 2] {
        let parallel = without_work(check_tla(&mut engine, VIOLATING, Some(json!(workers))));
        assert_eq!(parallel, sequential, "workers {workers}");
    }
    assert_eq!(sequential["result"]["status"], "invariant-violation");
}

#[test]
fn check_tla_with_workers_out_of_range_is_the_check_safety_parallel_error() {
    let mut engine = Engine::default();
    for workers in [0u64, 257] {
        let direct = check_tla(&mut engine, COMPLETE, Some(json!(workers)));
        let composed = compiled_then_parallel(&mut engine, COMPLETE, workers);
        assert_eq!(direct["kind"], "error", "{direct}");
        assert_eq!(direct, composed, "workers {workers}");
    }
}

const LEVELS: &str = "---- MODULE Levels ----\nEXTENDS Integers\nCONSTANT Width\nVARIABLES x, y\nInit == x \\in 1..Width /\\ y = 0\nNext == y < 4 /\\ y' = y + 1 /\\ x' = x\nInv == \\A q \\in 0..15 : q + x > 0\n====";

/// Workers expand a whole round before the root counts its states. A search
/// that `max_states` cuts has therefore spent more than one thread would.
#[test]
fn workers_expand_only_levels_that_are_worth_them() {
    let mut engine = Engine::default();
    for (width, on_workers) in [(64, false), (4096, true)] {
        let config = format!(
            "CONSTANT Width = {width}\nINIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE"
        );
        let mut check = |workers: u64, max_states: u64| {
            let request = json!({"kind":"check-tla","source":LEVELS,"config":config,"irVersion":2,
                "workers":workers,"bounds":{"maxDepth":100,"maxStates":max_states,"maxWork":100000000}});
            let response = send(&mut engine, request);
            let work = response["result"]["work"].as_u64().unwrap();
            (without_work(response), work)
        };
        let (complete, _) = check(1, 5 * width);
        assert_eq!(complete["result"]["status"], "complete");
        let (cut, work) = check(1, 4 * width + 1);
        assert_eq!(cut["result"]["status"], "bounded");
        for workers in [2, 4] {
            assert_eq!(check(workers, 5 * width).0, complete);
            let (response, spent) = check(workers, 4 * width + 1);
            assert_eq!(response, cut);
            assert_eq!(spent > work, on_workers, "width {width}, workers {workers}");
        }
    }
}
