use idealis_core::{Command, Engine, Message, Request, SafetyBounds, SafetyProgram};
use serde_json::{Value, json};

const WORK_BUDGET: &str = include_str!("../../../fixtures/work-width/WorkBudget.tla");
const WORK_BUDGET_NEXT: &str = include_str!("../../../fixtures/work-width/WorkBudgetNext.tla");
const SMALL: &str = include_str!("../../../fixtures/work-width/WorkBudget_10_50.cfg");
const SMALL_NEXT: &str = include_str!("../../../fixtures/work-width/WorkBudgetNext_10_50.cfg");
const LARGE: &str = include_str!("../../../fixtures/work-width/WorkBudget_150_1300.cfg");

const REFUSAL: &str = "Invalid safety bounds: maxWork exceeds 9007199254740991";
const BASELINE: &str = "1000000";
const WIDTHS: [&str; 4] = ["1000000", "4294967295", "4294977296", "9007199254740991"];
const REFUSED: [&str; 2] = ["9007199254740992", "18446744073709551615"];
const REFUSED_BOUNDS: [SafetyBounds; 2] = [
    SafetyBounds {
        max_depth: 100_000,
        max_states: 4_294_967_295,
        max_work: 9_007_199_254_740_992,
        max_temporal_nodes: None,
    },
    SafetyBounds {
        max_depth: 100_000,
        max_states: 4_294_967_295,
        max_work: 18_446_744_073_709_551_615,
        max_temporal_nodes: None,
    },
];

fn splice(request: &Value, max_work: &str) -> Vec<u8> {
    let bounds =
        |work: &str| format!(r#"{{"maxDepth":100000,"maxStates":4294967295,"maxWork":{work}}}"#);
    serde_json::to_string(&json!({"version":1,"request":request}))
        .unwrap()
        .replace("\"@bounds\"", &bounds(max_work))
        .replace("\"@baseline\"", &bounds(BASELINE))
        .into_bytes()
}

fn send(engine: &mut Engine, request: &Value, max_work: &str) -> Value {
    serde_json::to_value(engine.dispatch(&splice(request, max_work))).unwrap()
}

struct Input {
    source: &'static str,
    config: &'static str,
    program: Value,
    handle: Value,
}

fn input(engine: &mut Engine, source: &'static str, config: &'static str) -> Input {
    let compiled = send(
        engine,
        &json!({"kind":"compile-tla","source":source,"config":config,"irVersion":2}),
        BASELINE,
    );
    assert_eq!(compiled["kind"], "compiled", "{compiled}");
    let program = compiled["program"].clone();
    let prepared = send(
        engine,
        &json!({"kind":"prepare-safety","program":program}),
        BASELINE,
    );
    assert_eq!(prepared["kind"], "safety-prepared", "{prepared}");
    Input {
        source,
        config,
        program,
        handle: prepared["handle"].clone(),
    }
}

fn request(input: &Input, kind: &str) -> Value {
    let program = &input.program;
    match kind {
        "check-tla" => json!({"kind":"check-tla","source":input.source,"config":input.config,
            "irVersion":2,"bounds":"@bounds"}),
        "check-safety-1" => json!({"kind":"check-safety","program":program,"bounds":"@bounds"}),
        "check-safety-2" => json!({"kind":"check-safety","program":program,"bounds":"@bounds",
            "options":{"workers":2}}),
        "check-safety-parallel" => json!({"kind":"check-safety-parallel","program":program,
            "bounds":"@bounds","workers":2}),
        "check-safety-coverage" => {
            json!({"kind":"check-safety-coverage","program":program,"bounds":"@bounds"})
        }
        "check-prepared-safety" => json!({"kind":"check-prepared-safety","handle":input.handle,
            "bounds":"@bounds"}),
        "check-prepared-safety-batch" => json!({"kind":"check-prepared-safety-batch",
            "handle":input.handle,"jobs":[{"bounds":"@bounds"}]}),
        "check-safety-incremental" => json!({"kind":"check-safety-incremental","enabled":true,
            "program":program,"bounds":"@bounds",
            "cache":{"format":"idealis.safety-expansions","version":1,"buildDigest":"",
                "transitionIdentity":"","entries":{}},
            "buildDigest":"0".repeat(64),"maxEntries":1000}),
        other => panic!("unknown request kind {other}"),
    }
}

fn small(engine: &mut Engine) -> Input {
    input(engine, WORK_BUDGET, SMALL)
}

fn small_next(engine: &mut Engine) -> Input {
    input(engine, WORK_BUDGET_NEXT, SMALL_NEXT)
}

fn assert_widths_agree(input: &Input, engine: &mut Engine, kind: &str) {
    let request = request(input, kind);
    let baseline = send(engine, &request, BASELINE);
    assert_ne!(baseline["kind"], "error", "{kind}: {baseline}");
    for width in WIDTHS {
        let response = send(engine, &request, width);
        assert_eq!(
            serde_json::to_string(&response).unwrap(),
            serde_json::to_string(&baseline).unwrap(),
            "{kind} maxWork {width}"
        );
    }
}

fn refusal(kind: &str) -> Value {
    let error = json!({"kind":"error","code":"protocol","message":REFUSAL});
    match kind {
        "check-prepared-safety-batch" => json!({"kind":"safety-batch","results":[error]}),
        _ => error,
    }
}

fn assert_refused(input: &Input, engine: &mut Engine, kind: &str) {
    let request = request(input, kind);
    for width in REFUSED {
        assert_eq!(
            send(engine, &request, width),
            refusal(kind),
            "{kind} maxWork {width}"
        );
    }
}

macro_rules! kinds {
    ($($name:ident => $kind:literal),* $(,)?) => {
        mod widths {
            use super::*;
            $(
                #[test]
                fn $name() {
                    let mut engine = Engine::default();
                    let input = small(&mut engine);
                    assert_widths_agree(&input, &mut engine, $kind);
                }
            )*
        }
        mod refusals {
            use super::*;
            $(
                #[test]
                fn $name() {
                    let mut engine = Engine::default();
                    let input = small(&mut engine);
                    assert_refused(&input, &mut engine, $kind);
                }
            )*
        }
    };
}

kinds! {
    check_tla => "check-tla",
    check_safety_with_one_worker => "check-safety-1",
    check_safety_with_two_workers => "check-safety-2",
    check_safety_parallel => "check-safety-parallel",
    check_safety_coverage => "check-safety-coverage",
    check_prepared_safety => "check-prepared-safety",
    check_prepared_safety_batch => "check-prepared-safety-batch",
    check_safety_incremental => "check-safety-incremental",
}

#[test]
fn worker_side_cost_keeps_two_worker_check_safety_across_widths() {
    let mut engine = Engine::default();
    let input = small_next(&mut engine);
    assert_widths_agree(&input, &mut engine, "check-safety-2");
}

#[test]
fn worker_side_cost_keeps_check_safety_parallel_across_widths() {
    let mut engine = Engine::default();
    let input = small_next(&mut engine);
    assert_widths_agree(&input, &mut engine, "check-safety-parallel");
}

#[test]
fn worker_side_cost_keeps_one_worker_check_safety_across_widths() {
    let mut engine = Engine::default();
    let input = small_next(&mut engine);
    assert_widths_agree(&input, &mut engine, "check-safety-1");
}

#[test]
fn small_inputs_match_the_fixed_tlc_counts() {
    let mut engine = Engine::default();
    let plain = small(&mut engine);
    assert_eq!(
        send(&mut engine, &request(&plain, "check-tla"), BASELINE),
        json!({"kind":"safety","result":{"status":"complete","reason":null,"states":1331,
            "generated":3631,"depth":30,"work":86449,"violation":null}})
    );
    let next = small_next(&mut engine);
    assert_eq!(
        send(&mut engine, &request(&next, "check-safety-1"), BASELINE),
        json!({"kind":"safety","result":{"status":"complete","reason":null,"states":1331,
            "generated":3631,"depth":30,"work":204978,"violation":null}})
    );
}

#[test]
fn a_refused_job_is_reported_at_its_position_in_a_batch() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    let batch = json!({"kind":"check-prepared-safety-batch","handle":input.handle,
        "jobs":[{"bounds":"@baseline"},{"bounds":"@bounds"},{"bounds":"@baseline"}]});
    let single = send(
        &mut engine,
        &request(&input, "check-prepared-safety"),
        BASELINE,
    );
    for width in REFUSED {
        let response = send(&mut engine, &batch, width);
        assert_eq!(
            response,
            json!({"kind":"safety-batch","results":[
                {"kind":"safety","result":single["result"]},
                {"kind":"error","code":"protocol","message":REFUSAL},
                {"kind":"safety","result":single["result"]},
            ]}),
            "maxWork {width}"
        );
    }
}

#[test]
fn the_rust_api_refuses_the_same_widths_as_the_wire() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    let program: SafetyProgram = serde_json::from_value(input.program.clone()).unwrap();
    for bounds in REFUSED_BOUNDS {
        let error = program.check(bounds).unwrap_err();
        assert_eq!(error.code, "protocol");
        assert_eq!(error.message, REFUSAL);
        let message = Engine::default().handle(Command {
            version: 1,
            request: Request::CheckSafety {
                program: program.clone(),
                bounds,
                options: None,
            },
        });
        match message {
            Message::Error { code, message } => {
                assert_eq!(code, "protocol");
                assert_eq!(message, REFUSAL);
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

#[test]
fn an_engine_keeps_answering_after_a_refusal() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    for kind in [
        "check-tla",
        "check-safety-1",
        "check-safety-2",
        "check-safety-parallel",
        "check-safety-coverage",
        "check-prepared-safety",
        "check-prepared-safety-batch",
        "check-safety-incremental",
    ] {
        let request = request(&input, kind);
        for width in REFUSED {
            let refused = send(&mut engine, &request, width);
            let code = if refused["code"].is_null() {
                &refused["results"][0]["code"]
            } else {
                &refused["code"]
            };
            assert_eq!(code, "protocol", "{kind} maxWork {width}");
        }
        let next = send(&mut engine, &request, BASELINE);
        assert_ne!(next["kind"], "error", "{kind}: {next}");
    }
    let complete = send(&mut engine, &request(&input, "check-tla"), BASELINE);
    assert_eq!(complete["result"]["status"], "complete");
}

#[test]
fn two_to_the_64_is_a_protocol_error_at_decode() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    let response = send(
        &mut engine,
        &request(&input, "check-safety-1"),
        "18446744073709551616",
    );
    assert_eq!(response["kind"], "error");
    assert_eq!(response["code"], "protocol");
    let complete = send(&mut engine, &request(&input, "check-tla"), BASELINE);
    assert_eq!(complete["result"]["status"], "complete");
}

#[test]
fn decode_errors_for_a_malformed_maxwork_name_u64() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    for width in ["-1", "1.5", "\"7\"", "18446744073709551616"] {
        let response = send(&mut engine, &request(&input, "check-safety-1"), width);
        assert_eq!(response["kind"], "error", "maxWork {width}");
        assert_eq!(response["code"], "protocol", "maxWork {width}");
        let message = response["message"].as_str().unwrap();
        assert!(
            message.contains("expected u64"),
            "maxWork {width}: {message}"
        );
    }
}

#[test]
fn a_zero_budget_keeps_its_wording() {
    let mut engine = Engine::default();
    let input = small(&mut engine);
    for kind in ["check-safety-1", "check-safety-coverage"] {
        assert_eq!(
            send(&mut engine, &request(&input, kind), "0"),
            json!({"kind":"error","code":"protocol","message":"Invalid safety program or bounds"}),
            "{kind}"
        );
    }
}

fn large_check(engine: &mut Engine, max_work: &str, workers: Option<u64>) -> Value {
    let large = input(engine, WORK_BUDGET, LARGE);
    let request = match workers {
        None => request(&large, "check-tla"),
        Some(count) => json!({"kind":"check-safety","program":large.program,"bounds":"@bounds",
            "options":{"workers":count}}),
    };
    send(engine, &request, max_work)
}

#[test]
#[ignore = "uses more than 2^32 work"]
fn work_width_sequential_check_completes_with_the_fixed_tlc_counts() {
    let mut engine = Engine::default();
    let response = large_check(&mut engine, "8589934592", None);
    assert_eq!(
        response,
        json!({"kind":"safety","result":{"status":"complete","reason":null,"states":3442951,
            "generated":10260451,"depth":450,"work":4530651209u64,"violation":null}})
    );
}

#[test]
#[ignore = "uses more than 2^32 work"]
fn work_width_four_workers_complete_with_the_fixed_tlc_counts() {
    let mut engine = Engine::default();
    let response = large_check(&mut engine, "8589934592", Some(4));
    let result = &response["result"];
    assert_eq!(result["status"], "complete", "{response}");
    assert_eq!(result["states"], 3_442_951);
    assert_eq!(result["generated"], 10_260_451);
    assert_eq!(result["depth"], 450);
    let work = result["work"].as_u64().unwrap();
    assert!(work > 4_294_967_295 && work <= 8_589_934_592, "{work}");
}

#[test]
#[ignore = "uses more than 2^32 work"]
fn work_width_the_old_ceiling_still_stops_at_its_budget() {
    let mut engine = Engine::default();
    let response = large_check(&mut engine, "4294967295", None);
    assert_eq!(
        response,
        json!({"kind":"safety","result":{"status":"bounded","reason":"work","states":3263873,
            "generated":9723148,"depth":349,"work":4294967295u64,"violation":null}})
    );
}
