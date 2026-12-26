use crate::ir::SafetyBounds;
use crate::{SafetyProgram, SafetyResult};
use serde_json::{Value, json};

fn literal(value: bool) -> Value {
    json!({"op":"literal","value":{"type":"bool","value":value}})
}

fn call(definition: usize, arguments: Vec<Value>, captures: Vec<Value>) -> Value {
    json!({"op":"call","definition":definition,"arguments":arguments,"captures":captures})
}

fn definition(id: usize, body: Value) -> Value {
    json!({"id":id,"parameterCount":1,"captureCount":0,"bodyKind":"expression","localScope":0,"body":body})
}

fn program() -> Value {
    json!({
        "format":"modelt.safety-program",
        "version":2,
        "name":"Shared",
        "variables":["x"],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":{"op":"literal","value":{"type":"int","value":"0"}}}]}],
        "next":[{"name":"Next","steps":[{"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}}]}],
        "invariants":[{"name":"Safe","expression":call(0, vec![literal(true)], vec![])}],
        "assumptions":[],
        "checkDeadlock":false,
        "definitions":[definition(0,json!({"op":"parameter","slot":0}))]
    })
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn repeated_left_fold_pays_for_the_whole_call_across_a_worker_block() {
    use crate::ir::{Expression, Scalar};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;
    use crate::safety_work::{WORK_BLOCK, WorkBudget};
    use std::sync::Arc;

    let mut input = program();
    let items = [3, 2, 4, 1];
    input["initial"][0]["steps"][0]["value"] = json!({"op":"tuple","values":items.map(integer)});
    input["definitions"][0]["parameterCount"] = json!(2);
    input["definitions"][0]["body"] =
        json!({"op":"add","left":{"op":"parameter","slot":0},"right":{"op":"parameter","slot":1}});
    let args = vec![
        json!({"op":"bound","slot":0}),
        json!({"op":"bound","slot":1}),
    ];
    let fold = json!({
        "op":"fold","order":"sequence-left","accumulator":0,"initial":integer(0),
        "collection":{"op":"read","slot":0,"next":false},"body":call(0, args, vec![])
    });
    input["invariants"][0]["expression"] = json!({"op":"eq","left":fold,"right":integer(10)});
    let model: SafetyProgram = serde_json::from_value(input).unwrap();
    let fold: Expression = serde_json::from_value(fold).unwrap();
    let metadata = crate::safety_definitions::validate_program(&model).unwrap();
    let mut parent = Arena::new(1000);
    parent.definitions = model.definitions.as_deref().unwrap();
    parent.metadata = Some(Arc::new(metadata));
    let values = [parent.tuple(items.map(Scalar::Int).into()).unwrap()];
    let cost = {
        let budget = WorkBudget::new(WORK_BLOCK);
        let mut ordinary = parent.fork(&budget);
        let mut ctx = EvalContext::new(&values, &[]);
        ctx.reuse = false;
        repeated_successors::take();
        assert_eq!(fold.eval(ctx, &mut ordinary).unwrap(), Scalar::Int(10));
        assert_eq!(repeated_successors::take(), items.len());
        ordinary.work
    };
    assert!(cost > 1 && cost < WORK_BLOCK);
    let additions = [cost - 1, cost, cost + 1].map(|available| {
        let budget = WorkBudget::new(2 * WORK_BLOCK + available - 1);
        let mut other = parent.fork(&budget);
        other.tick().unwrap();
        let mut worker = parent.fork(&budget);
        let ctx = EvalContext::new(&values, &[]);
        assert_eq!(fold.eval(ctx, &mut worker).unwrap(), Scalar::Int(10));
        assert_eq!(repeated_successors::take(), items.len());
        assert_eq!(worker.work, cost);
        worker.consume((WORK_BLOCK - cost - 1) as usize).unwrap();
        let result = fold.eval(ctx, &mut worker).map_err(|error| error.code);
        if available < cost {
            assert_eq!(result, Err("budget"));
        } else {
            assert_eq!(result, Ok(Scalar::Int(10)));
        }
        assert_eq!(worker.work, WORK_BLOCK - 1 + cost.min(available));
        if available > cost {
            worker.tick().unwrap();
        }
        assert_eq!(worker.tick().unwrap_err().code, "budget");
        other.consume((WORK_BLOCK - 1) as usize).unwrap();
        assert_eq!(other.tick().unwrap_err().code, "budget");
        repeated_successors::take()
    });
    assert_eq!(additions, [0; 3]);
}

fn check(input: Value) -> Result<SafetyResult, crate::CoreError> {
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    program.check(SafetyBounds {
        max_depth: 64,
        max_states: 10000,
        max_work: 1000000,
        max_temporal_nodes: None,
    })
}

fn accepted(input: Value) {
    let result = check(input).unwrap();
    assert_eq!(result.status, "complete");
    assert_eq!(result.states, 1);
    assert_eq!(result.generated, 2);
}

fn refused(input: Value) {
    let program: SafetyProgram = serde_json::from_value(input.clone()).unwrap();
    assert!(crate::safety_definitions::validate_program(&program).is_err());
    let error = check(input).unwrap_err();
    assert_eq!(error.code, "protocol");
    assert!(!error.message.is_empty());
}

#[test]
fn v2_definition_acceptance_is_paired_with_self_cycle_refusal() {
    let valid = program();
    accepted(valid.clone());
    let mut invalid = valid;
    invalid["definitions"][0]["body"] = call(0, vec![json!({"op":"parameter","slot":0})], vec![]);
    refused(invalid);
}

#[test]
fn explicitly_recursive_definitions_terminate_or_report_a_bound() {
    let mut input = program();
    input["definitions"][0]["recursive"] = json!(true);
    let parameter = json!({"op":"parameter","slot":0});
    let integer = |value: &str| json!({"op":"literal","value":{"type":"int","value":value}});
    input["invariants"][0]["expression"] = call(0, vec![integer("5")], vec![]);
    input["definitions"][0]["body"] = json!({"op":"if","condition":{"op":"le","left":parameter,"right":integer("0")},"consequent":literal(true),"alternative":call(0,vec![json!({"op":"sub","left":parameter,"right":integer("1")})],vec![])});
    accepted(input.clone());
    input["definitions"][0]["body"] = call(0, vec![parameter], vec![]);
    let result = check(input.clone()).unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("evaluation"));
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let result = program
        .check(SafetyBounds {
            max_depth: 64,
            max_states: 1000,
            max_work: 7,
            max_temporal_nodes: None,
        })
        .unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("work"));
    assert_eq!(result.work, 7);
}

#[test]
fn every_member_of_a_recursive_component_must_be_marked_and_phase_checked() {
    let mut input = program();
    input["definitions"][0]["recursive"] = json!(true);
    input["definitions"]
        .as_array_mut()
        .unwrap()
        .push(definition(1, call(0, vec![literal(true)], vec![])));
    input["definitions"][0]["body"] = json!({"op":"if","condition":literal(true),"consequent":literal(true),"alternative":call(1,vec![literal(true)],vec![])});
    refused(input.clone());
    input["definitions"][1]["recursive"] = json!(true);
    accepted(input.clone());
    input["definitions"][1]["body"] = json!({"op":"and","left":call(0,vec![literal(true)],vec![]),"right":{"op":"eq","left":{"op":"read","slot":0,"next":true},"right":{"op":"read","slot":0,"next":false}}});
    refused(input);
}

#[test]
fn v2_mutual_cycle_is_refused_even_in_an_unreached_branch() {
    let mut valid = program();
    valid["definitions"]
        .as_array_mut()
        .unwrap()
        .push(definition(1, literal(true)));
    accepted(valid.clone());
    let mut invalid = valid;
    invalid["definitions"][0]["body"] = json!({"op":"if","condition":literal(true),"consequent":literal(true),"alternative":call(1,vec![literal(true)],vec![])});
    invalid["definitions"][1]["body"] = call(0, vec![literal(true)], vec![]);
    refused(invalid);
}

#[test]
fn v2_unknown_definition_ids_are_refused_at_roots_and_in_definitions() {
    let valid = program();
    accepted(valid.clone());
    for path in ["root", "definition"] {
        let mut invalid = valid.clone();
        let expression = call(1, vec![literal(true)], vec![]);
        if path == "root" {
            invalid["invariants"][0]["expression"] = expression;
        } else {
            invalid["definitions"][0]["body"] = expression;
        }
        refused(invalid);
    }
}

#[test]
fn v2_call_arity_and_capture_count_are_checked_before_evaluation() {
    let valid = program();
    accepted(valid.clone());
    for arguments in [vec![], vec![literal(true), literal(true)]] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"] = call(0, arguments, vec![]);
        refused(invalid);
    }
    let mut invalid = valid.clone();
    invalid["invariants"][0]["expression"] = call(0, vec![literal(true)], vec![literal(true)]);
    refused(invalid);
    let mut valid_capture = valid;
    valid_capture["definitions"][0]["captureCount"] = json!(1);
    valid_capture["definitions"][0]["body"] = json!({"op":"capture","slot":0});
    valid_capture["invariants"][0]["expression"] =
        call(0, vec![literal(true)], vec![literal(true)]);
    accepted(valid_capture.clone());
    valid_capture["invariants"][0]["expression"]["captures"] = json!([]);
    refused(valid_capture);
}

#[test]
fn v2_parameter_and_capture_slots_cannot_escape_the_lexical_frame() {
    let valid = program();
    accepted(valid.clone());
    for expression in [
        json!({"op":"parameter","slot":1}),
        json!({"op":"capture","slot":0}),
        json!({"op":"bound","slot":0}),
    ] {
        let mut invalid = valid.clone();
        invalid["definitions"][0]["body"] = expression;
        refused(invalid);
    }
    for op in ["parameter", "capture"] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"] = json!({"op":op,"slot":0});
        refused(invalid);
    }
    let mut valid_capture = valid;
    valid_capture["definitions"][0]["captureCount"] = json!(1);
    valid_capture["definitions"][0]["body"] = json!({"op":"capture","slot":0});
    valid_capture["invariants"][0]["expression"]["captures"] = json!([literal(true)]);
    accepted(valid_capture.clone());
    valid_capture["definitions"][0]["body"]["slot"] = json!(1);
    refused(valid_capture);
}

#[test]
fn v2_unused_arguments_still_require_valid_references_and_local_slots() {
    let mut valid = program();
    valid["definitions"][0]["body"] = literal(true);
    accepted(valid.clone());
    for expression in [
        json!({"op":"bound","slot":0}),
        json!({"op":"parameter","slot":0}),
        json!({"op":"capture","slot":0}),
        call(1, vec![], vec![]),
    ] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"]["arguments"][0] = expression;
        refused(invalid);
    }
}

#[test]
fn v2_callee_and_argument_binders_both_start_at_frame_local_slot_zero() {
    let mut valid = program();
    valid["definitions"][0]["localScope"] = json!(1);
    valid["definitions"][0]["body"] = json!({"op":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[{"op":"literal","value":{"type":"int","value":"9"}}]}}],"body":{"op":"parameter","slot":0}});
    valid["invariants"][0]["expression"]["arguments"] = json!([{"op":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[{"op":"literal","value":{"type":"int","value":"0"}}]}}],"body":{"op":"eq","left":{"op":"bound","slot":0},"right":{"op":"literal","value":{"type":"int","value":"0"}}}}]);
    accepted(valid.clone());
    let mut invalid = valid.clone();
    invalid["definitions"][0]["body"]["bounds"][0]["slot"] = json!(1);
    refused(invalid);
    let mut invalid = valid.clone();
    invalid["invariants"][0]["expression"]["arguments"][0]["bounds"][0]["slot"] = json!(1);
    refused(invalid);
    valid["definitions"][0]["localScope"] = json!(0);
    refused(valid);
}

#[test]
fn v2_local_scope_does_not_raise_the_existing_binder_limit() {
    let mut valid = program();
    valid["definitions"][0]["localScope"] = json!(40);
    accepted(valid.clone());
    valid["definitions"][0]["localScope"] = json!(41);
    refused(valid);
}

#[test]
fn v2_phase_validation_follows_calls_and_primed_parameters() {
    let mut valid = program();
    valid["definitions"][0]["body"] = json!({"op":"prime","argument":{"op":"parameter","slot":0}});
    valid["invariants"] = json!([]);
    valid["actionProperties"] = json!([{"name":"Same","expression":{"op":"eq","left":call(0,vec![json!({"op":"read","slot":0,"next":false})],vec![]),"right":{"op":"read","slot":0,"next":true}}}]);
    accepted(valid.clone());
    let mut invalid = valid.clone();
    invalid["invariants"] = invalid["actionProperties"].take();
    invalid["actionProperties"] = json!([]);
    refused(invalid);
    let mut invalid = valid;
    invalid["actionProperties"][0]["expression"]["left"]["arguments"][0]["next"] = json!(true);
    refused(invalid);
    let mut invalid = program();
    invalid["definitions"][0]["body"] = json!({"op":"read","slot":0,"next":true});
    refused(invalid);
    let mut invalid = program();
    invalid["assumptions"] = invalid["invariants"].take();
    invalid["invariants"] = json!([]);
    invalid["assumptions"][0]["expression"]["arguments"][0] =
        json!({"op":"read","slot":0,"next":false});
    refused(invalid);
}

#[test]
fn v2_definition_local_depth_keeps_the_existing_48_boundary() {
    let mut valid = program();
    let mut body = literal(true);
    for _ in 0..48 {
        body = json!({"op":"not","argument":body});
    }
    valid["definitions"][0]["body"] = body;
    accepted(valid.clone());
    let body = valid["definitions"][0]["body"].take();
    valid["definitions"][0]["body"] = json!({"op":"not","argument":body});
    refused(valid);
}

#[test]
fn v2_definition_ids_are_dense_and_follow_table_order() {
    let mut valid = program();
    valid["definitions"]
        .as_array_mut()
        .unwrap()
        .push(definition(1, literal(true)));
    accepted(valid.clone());
    for id in [0, 2] {
        let mut invalid = valid.clone();
        invalid["definitions"][1]["id"] = json!(id);
        refused(invalid);
    }
}

#[test]
fn v2_decoding_is_versioned_and_rejects_unknown_fields() {
    accepted(program());
    for (field, value) in [
        ("unknown", json!(true)),
        ("version", json!(3)),
        ("definitions", json!(null)),
    ] {
        let mut invalid = program();
        invalid[field] = value;
        assert!(serde_json::from_value::<SafetyProgram>(invalid).is_err());
    }
    let mut invalid = program();
    invalid.as_object_mut().unwrap().remove("definitions");
    assert!(serde_json::from_value::<SafetyProgram>(invalid).is_err());
    for (field, value) in [("unknown", json!(true)), ("bodyKind", json!("action"))] {
        let mut invalid = program();
        invalid["definitions"][0][field] = value;
        assert!(serde_json::from_value::<SafetyProgram>(invalid).is_err());
    }
    let mut invalid = program();
    invalid["invariants"][0]["expression"]["extra"] = json!(true);
    assert!(serde_json::from_value::<SafetyProgram>(invalid).is_err());
    let mut v1 = program();
    v1["version"] = json!(1);
    v1["invariants"][0]["expression"] = literal(true);
    assert!(serde_json::from_value::<SafetyProgram>(v1.clone()).is_err());
    v1.as_object_mut().unwrap().remove("definitions");
    accepted(v1.clone());
    for expression in [
        call(0, vec![literal(true)], vec![]),
        json!({"op":"parameter","slot":0}),
        json!({"op":"capture","slot":0}),
    ] {
        v1["invariants"][0]["expression"] = expression;
        assert!(serde_json::from_value::<SafetyProgram>(v1.clone()).is_err());
    }
}

#[test]
fn v2_nested_identity_has_exactly_four_units_of_work() {
    use crate::ir::{Definition, Expression, Scalar};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;

    let definitions: Vec<Definition> =
        serde_json::from_value(json!([definition(0, json!({"op":"parameter","slot":0}))])).unwrap();
    let expression: Expression =
        serde_json::from_value(call(0, vec![call(0, vec![literal(true)], vec![])], vec![]))
            .unwrap();
    for maximum in [3, 4, 5] {
        let mut arena = Arena::new(maximum);
        arena.definitions = &definitions;
        let result = expression.eval(EvalContext::new(&[], &[]), &mut arena);
        if maximum == 3 {
            assert_eq!(result.unwrap_err().code, "budget");
            assert_eq!(arena.work, 3);
        } else {
            assert_eq!(result.unwrap(), Scalar::Bool(true));
            assert_eq!(arena.work, 4);
        }
    }
}

#[test]
fn v2_phase_summary_validation_does_not_expand_nested_actuals_exponentially() {
    let mut input = program();
    input["definitions"][0]["body"] = json!({"op":"enabled","branches":[{"name":"Nested","steps":[{"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}},{"kind":"guard","expression":{"op":"and","left":{"op":"parameter","slot":0},"right":{"op":"prime","argument":{"op":"parameter","slot":0}}}}]}]});
    let mut expression = literal(true);
    for _ in 0..40 {
        expression = call(0, vec![expression], vec![]);
    }
    input["invariants"][0]["expression"] = expression;
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    assert!(crate::safety_definitions::validate_program(&program).is_ok());
}

#[test]
fn v2_except_old_requires_explicit_capture_and_keeps_its_lexical_value() {
    let mut valid = program();
    valid["definitions"][0]["parameterCount"] = json!(0);
    valid["definitions"][0]["captureCount"] = json!(1);
    valid["definitions"][0]["body"] = json!({"op":"at","target":{"op":"update","target":{"op":"tuple","values":[{"op":"literal","value":{"type":"int","value":"9"}}]},"updates":[{"path":[{"op":"literal","value":{"type":"int","value":"1"}}],"value":{"op":"capture","slot":0}}]},"key":{"op":"literal","value":{"type":"int","value":"1"}}});
    valid["invariants"][0]["expression"] = json!({"op":"eq","left":{"op":"update","target":{"op":"tuple","values":[{"op":"literal","value":{"type":"int","value":"7"}}]},"updates":[{"path":[{"op":"literal","value":{"type":"int","value":"1"}}],"value":call(0,vec![],vec![json!({"op":"old"})])}]},"right":{"op":"tuple","values":[{"op":"literal","value":{"type":"int","value":"7"}}]}});
    accepted(valid.clone());
    valid["definitions"][0]["captureCount"] = json!(0);
    valid["definitions"][0]["body"] = json!({"op":"old"});
    valid["invariants"][0]["expression"]["left"]["updates"][0]["value"]["captures"] = json!([]);
    refused(valid);
}

const REQUIRED_STACK: usize = 8 * 1024 * 1024;

fn call_chain(
    count: usize,
    recursive: bool,
) -> (Vec<crate::ir::Definition>, crate::ir::Expression) {
    let definitions = (0..count)
        .map(|id| {
            let body = if id + 1 == count {
                literal(true)
            } else {
                call(id + 1, vec![], vec![])
            };
            let mut input = definition(id, body);
            input["parameterCount"] = json!(0);
            if recursive {
                input["recursive"] = json!(true);
            }
            serde_json::from_value(input).unwrap()
        })
        .collect();
    (
        definitions,
        serde_json::from_value(call(0, vec![], vec![])).unwrap(),
    )
}

fn evaluate_chain(
    count: usize,
    recursive: bool,
) -> (Result<crate::ir::Scalar, crate::CoreError>, u64) {
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;

    std::thread::Builder::new()
        .stack_size(REQUIRED_STACK)
        .spawn(move || {
            let (definitions, expression) = call_chain(count, recursive);
            let mut arena = Arena::new(2000);
            arena.definitions = &definitions;
            let result = expression.eval(EvalContext::new(&[], &[]), &mut arena);
            (result, arena.work)
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn v2_dynamic_call_depth_is_checked_before_exhausting_the_native_stack() {
    use crate::ir::Scalar;

    for count in [255, 256, 257] {
        let (result, work) = evaluate_chain(count, false);
        if count == 255 {
            assert_eq!(result.unwrap(), Scalar::Bool(true));
            assert_eq!(work, 255);
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.code, "protocol");
            assert_eq!(error.message, "Safety evaluation nesting exceeds 256");
            assert_eq!(work, 256);
        }
    }
}

#[test]
fn v2_recursive_call_depth_keeps_the_former_limit() {
    use crate::ir::Scalar;

    for count in [127, 128, 129] {
        let (result, work) = evaluate_chain(count, true);
        if count == 127 {
            assert_eq!(result.unwrap(), Scalar::Bool(true));
            assert_eq!(work, 127);
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.code, "evaluation-budget");
            assert_eq!(
                error.message,
                "Recursive safety evaluation nesting exceeds 128"
            );
            assert_eq!(work, 128);
        }
    }
}

#[test]
fn v2_enabled_subscripts_keep_the_depth_of_live_branch_steps() {
    let build = |step_count| {
        let mut input = program();
        let definitions: Vec<_> = (0..3)
            .map(|id| {
                let mut steps = vec![json!({"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}})];
                for _ in 1..step_count {
                    steps.push(json!({"kind":"guard","expression":literal(true)}));
                }
                let subscript = if id == 2 {
                    literal(false)
                } else {
                    call(id + 1, vec![], vec![])
                };
                let body = json!({"op":"enabled","branches":[{"name":"Nested","steps":steps}],"subscript":subscript});
                let mut entry = definition(id, body);
                entry["parameterCount"] = json!(0);
                entry
            })
            .collect();
        input["definitions"] = json!(definitions);
        input["invariants"][0]["expression"] = json!({"op":"not","argument":call(0,vec![],vec![])});
        serde_json::from_value::<SafetyProgram>(input).unwrap()
    };
    let bounds = SafetyBounds {
        max_depth: 0,
        max_states: 1,
        max_work: 50000,
        max_temporal_nodes: None,
    };
    let control = build(10).check(bounds).unwrap();
    assert_eq!(control.status, "complete");
    assert_eq!(control.states, 1);
    assert_eq!(control.generated, 2);
    let error = std::thread::Builder::new()
        .stack_size(REQUIRED_STACK)
        .spawn(move || build(100).check(bounds).unwrap_err())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(error.code, "protocol");
    assert_eq!(error.message, "Safety evaluation nesting exceeds 256");
}

#[test]
fn v2_enabled_subscripts_keep_the_recursive_limit() {
    let build = |steps: usize, recursive: bool| {
        let mut list =
            vec![json!({"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}})];
        for _ in 1..steps {
            list.push(json!({"kind":"guard","expression":literal(true)}));
        }
        let body = json!({"op":"enabled","branches":[{"name":"Nested","steps":list}],"subscript":literal(false)});
        let mut entry = definition(0, body);
        entry["parameterCount"] = json!(0);
        entry["recursive"] = json!(recursive);
        let mut input = program();
        input["definitions"] = json!([entry]);
        input["invariants"][0]["expression"] = json!({"op":"not","argument":call(0,vec![],vec![])});
        serde_json::from_value::<SafetyProgram>(input).unwrap()
    };
    let bounds = SafetyBounds {
        max_depth: 0,
        max_states: 1,
        max_work: 50000,
        max_temporal_nodes: None,
    };
    let run = |steps, recursive| {
        let program = build(steps, recursive);
        std::thread::Builder::new()
            .stack_size(REQUIRED_STACK)
            .spawn(move || program.check(bounds).unwrap())
            .unwrap()
            .join()
            .unwrap()
    };
    for (steps, recursive, status, reason) in [
        (123, true, "complete", None),
        (124, true, "bounded", Some("evaluation")),
        (124, false, "complete", None),
    ] {
        let result = run(steps, recursive);
        assert_eq!(result.status, status, "{steps} {recursive}");
        assert_eq!(result.reason.as_deref(), reason, "{steps} {recursive}");
    }
}

fn integer(value: i32) -> Value {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

pub(crate) mod guarded_candidates {
    use super::{binary, call, definition_with, integer, parameter};
    use crate::ir::{Branch, Definition, Domain, Expression, Scalar, Step};
    use crate::safety_expressions::{EvalContext, visit_branch};
    use crate::safety_values::Arena;
    use serde_json::{Value, json};
    use std::cell::Cell;

    thread_local! {
        static BUILT: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn count() {
        BUILT.set(BUILT.get() + 1);
    }

    fn candidates() -> (Vec<Definition>, Branch) {
        let read = |slot: usize| json!({"op":"read","next":false,"slot":slot});
        let choices =
            json!({"op":"set","values":[parameter(0),binary("add",parameter(0),integer(1))]});
        let definitions = Value::Array(vec![
            definition_with(0, 1, 0, choices),
            definition_with(1, 0, 0, read(1)),
            definition_with(2, 0, 0, integer(10)),
        ]);
        let branch = json!({"name":"choose","steps":[
            {"kind":"bind","slot":0,"domain":{"kind":"value","value":call(0,vec![read(0)],vec![])}},
            {"kind":"guard","expression":call(1,vec![],vec![])},
            {"kind":"guard","expression":binary("lt",read(0),call(2,vec![],vec![]))},
            {"kind":"assign","slot":0,"value":{"op":"bound","slot":0}}
        ]});
        (
            serde_json::from_value(definitions).unwrap(),
            serde_json::from_value(branch).unwrap(),
        )
    }

    fn visit<'p>(
        branch: &'p Branch,
        arena: &mut Arena<'p>,
        number: i32,
        enabled: bool,
        output: &mut Vec<Scalar>,
    ) -> Result<bool, crate::CoreError> {
        let current = [Scalar::Int(number), Scalar::Bool(enabled)];
        let mut next = [None];
        visit_branch(
            branch,
            0,
            EvalContext::new(&current, &[]),
            &mut next,
            arena,
            &mut |row, _| {
                output.push(row[0].unwrap());
                Ok(false)
            },
        )
    }

    #[test]
    fn only_the_read_argument_selects_the_set_and_both_guards_still_decide() {
        let (definitions, branch) = candidates();
        let mut arena = Arena::new(256);
        arena.definitions = &definitions;
        let mut values = vec![];
        BUILT.set(0);
        for (number, enabled, expected) in [
            (3, true, 19),
            (3, false, 29),
            (4, true, 48),
            (3, true, 66),
            (10, true, 81),
        ] {
            assert!(!visit(&branch, &mut arena, number, enabled, &mut values).unwrap());
            assert_eq!(arena.work, expected);
        }
        assert_eq!(values, [3, 4, 4, 5, 3, 4].map(Scalar::Int));
        assert_eq!(BUILT.get(), 3);
    }

    #[test]
    fn a_repeated_set_yields_only_the_prefix_reached_within_the_budget() {
        let (definitions, branch) = candidates();
        for left in 0..=19 {
            let mut arena = Arena::new(19 + left);
            arena.definitions = &definitions;
            let mut output = vec![];
            assert!(!visit(&branch, &mut arena, 3, true, &mut output).unwrap());
            assert_eq!(output, [Scalar::Int(3), Scalar::Int(4)]);
            output.clear();
            let outcome = visit(&branch, &mut arena, 3, true, &mut output).map_err(|err| err.code);
            assert_eq!(outcome, if left < 18 { Err("budget") } else { Ok(false) });
            let expected = [Scalar::Int(3), Scalar::Int(4)];
            let len = match left {
                0..=11 => 0,
                12..=17 => 1,
                _ => 2,
            };
            assert_eq!(output.as_slice(), &expected[..len]);
            assert_eq!(arena.work, 19 + left.min(18));
        }
    }

    #[test]
    fn rejecting_the_first_tuple_does_not_hide_a_wrong_length_in_the_second() {
        let (definitions, mut branch) = candidates();
        let tuple = |length| Expression::Tuple {
            values: vec![
                Expression::Literal {
                    value: Scalar::Int(0)
                };
                length
            ],
        };
        branch.steps[0] = Step::Bind {
            slot: 0,
            domain: Domain::Set {
                values: vec![tuple(1), tuple(2)],
            },
            tuple_size: Some(1),
        };
        let mut arena = Arena::new(256);
        arena.definitions = &definitions;
        let mut output = vec![];
        let error = visit(&branch, &mut arena, 3, false, &mut output).unwrap_err();
        assert!(output.is_empty());
        assert_eq!(error.code, "protocol");
        assert_eq!(error.message, "Bound tuple pattern has the wrong length");
    }

    #[test]
    fn only_the_selected_arm_affects_reuse_at_the_state_width_limit() {
        let (mut definitions, branch) = candidates();
        let read = |slot: usize| json!({"op":"read","next":false,"slot":slot});
        let choice = json!({
            "op":"if","condition":read(2),"consequent":read(63),"alternative":read(3)
        });
        let choices = json!({"op":"set","values":[parameter(0),choice]});
        definitions[0] = serde_json::from_value(definition_with(0, 1, 0, choices)).unwrap();
        for (width, builds) in [(65, 8), (64, 5)] {
            let mut arena = Arena::new(512);
            arena.definitions = &definitions;
            BUILT.set(0);
            for (argument, arm, high, low, expected) in [
                (3, true, 6, 8, [3, 6]),
                (3, true, 6, 9, [3, 6]),
                (3, true, 7, 9, [3, 7]),
                (3, false, 7, 9, [3, 9]),
                (3, false, 8, 9, [3, 9]),
                (3, false, 8, 10, [3, 10]),
                (3, true, 6, 8, [3, 6]),
                (4, true, 6, 8, [4, 6]),
            ] {
                let mut current = [Scalar::Int(0); 65];
                current[0] = Scalar::Int(argument);
                current[1] = Scalar::Bool(true);
                current[2] = Scalar::Bool(arm);
                current[3] = Scalar::Int(low);
                current[63] = Scalar::Int(high);
                let mut output = vec![];
                let stopped = visit_branch(
                    &branch,
                    0,
                    EvalContext::new(&current[..width], &[]),
                    &mut [None; 65][..width],
                    &mut arena,
                    &mut |row, _| {
                        output.push(row[0].unwrap());
                        Ok(false)
                    },
                )
                .unwrap();
                assert!(!stopped);
                assert_eq!(output, expected.map(Scalar::Int), "selected arm");
            }
            assert_eq!(BUILT.get(), builds, "state width {width}");
        }
    }

    #[test]
    fn separate_bindings_keep_their_own_choices_for_the_same_input() {
        let (mut definitions, first) = candidates();
        let choices =
            json!({"op":"set","values":[parameter(0),binary("add",parameter(0),integer(2))]});
        definitions.push(serde_json::from_value(definition_with(3, 1, 0, choices)).unwrap());
        let mut second = first.clone();
        let read = json!({"op":"read","next":false,"slot":0});
        second.steps[0] = serde_json::from_value(json!({
            "kind":"bind","slot":0,"domain":{"kind":"value","value":call(3,vec![read],vec![])}
        }))
        .unwrap();
        let mut arena = Arena::new(256);
        arena.definitions = &definitions;
        let mut output = vec![];
        BUILT.set(0);
        for branch in [&first, &second, &second, &first] {
            assert!(!visit(branch, &mut arena, 3, true, &mut output).unwrap());
        }
        assert_eq!(output, [3, 4, 3, 5, 3, 5, 3, 4].map(Scalar::Int));
        assert_eq!(BUILT.get(), 2, "separate bindings");
    }
}

fn range_descriptor(lower: Value, upper: Value) -> Value {
    json!({"op":"map-set","bounds":[{"slot":0,"domain":{"kind":"range","lower":lower,"upper":upper}}],"body":{"op":"bound","slot":0}})
}

#[test]
fn v2_shared_range_membership_avoids_enumeration_and_preserves_call_charges() {
    use crate::ir::{Expression, Scalar};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;
    use std::sync::Arc;

    let mut input = program();
    input["definitions"][0]["parameterCount"] = json!(2);
    input["definitions"][0]["localScope"] = json!(1);
    input["definitions"][0]["body"] = range_descriptor(
        json!({"op":"parameter","slot":0}),
        json!({"op":"parameter","slot":1}),
    );
    let membership = json!({"op":"function-in","left":integer(0),"right":call(0,vec![integer(0),integer(i32::MAX)],vec![])});
    input["invariants"][0]["expression"] = json!({"op":"and","left":membership,"right":membership});
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let expression: Expression =
        serde_json::from_value(json!({"op":"and","left":membership,"right":membership})).unwrap();
    let metadata = Arc::new(crate::safety_definitions::validate_program(&program).unwrap());
    for maximum in [5, 6, 7] {
        let mut arena = Arena::new(maximum);
        arena.definitions = program.definitions.as_deref().unwrap();
        arena.metadata = Some(Arc::clone(&metadata));
        let result = expression.eval(EvalContext::new(&[], &[]), &mut arena);
        if maximum == 5 {
            assert_eq!(result.unwrap_err().code, "budget");
            assert_eq!(arena.work, 5);
        } else {
            assert_eq!(result.unwrap(), Scalar::Bool(true));
            assert_eq!(arena.work, 6);
        }
    }
}

#[test]
fn v2_range_descriptor_keeps_integer_errors_and_empty_range_order() {
    for (value, lower, upper, expected) in [
        (integer(0), 0, i32::MAX, Some(true)),
        (integer(-1), 0, i32::MAX, Some(false)),
        (literal(true), 1, 0, Some(false)),
        (
            json!({"op":"data","value":{"type":"model-value","value":"A_m"}}),
            1,
            0,
            Some(false),
        ),
        (literal(true), 0, 1, None),
        (
            json!({"op":"data","value":{"type":"model-value","value":"m"}}),
            0,
            1,
            Some(false),
        ),
    ] {
        let mut input = program();
        let membership = json!({"op":"function-in","left":value,"right":range_descriptor(integer(lower),integer(upper))});
        input["definitions"] = json!([]);
        input["invariants"][0]["expression"] = if expected == Some(false) {
            json!({"op":"not","argument":membership})
        } else {
            membership
        };
        match expected {
            Some(_) => accepted(input),
            None => {
                let error = check(input).unwrap_err();
                assert_eq!(error.code, "protocol");
                assert_eq!(error.message, "Expected an integer");
            }
        }
    }
}

#[test]
fn range_membership_avoids_enumeration_in_both_ir_versions() {
    let mut input = program();
    input["definitions"] = json!([]);
    input["invariants"][0]["expression"] = json!({"op":"function-in","left":integer(0),"right":range_descriptor(integer(0),integer(i32::MAX))});
    let bounds = SafetyBounds {
        max_depth: 64,
        max_states: 10000,
        max_work: 64,
        max_temporal_nodes: None,
    };
    let result = serde_json::from_value::<SafetyProgram>(input.clone())
        .unwrap()
        .check(bounds)
        .unwrap();
    assert_eq!(result.status, "complete");
    input["version"] = json!(1);
    input.as_object_mut().unwrap().remove("definitions");
    let result = serde_json::from_value::<SafetyProgram>(input.clone())
        .unwrap()
        .check(bounds)
        .unwrap();
    assert_eq!(result.status, "complete");
    input["version"] = json!(2);
    input["definitions"] = json!([]);
    input["invariants"][0]["expression"] = json!({"op":"eq","left":range_descriptor(integer(0),integer(i32::MAX)),"right":{"op":"set","values":[integer(0)]}});
    let result = serde_json::from_value::<SafetyProgram>(input)
        .unwrap()
        .check(bounds)
        .unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("work"));
}

#[test]
fn v2_membership_branch_keeps_descriptor_purpose_and_short_circuiting() {
    let range = range_descriptor(integer(0), integer(i32::MAX));
    let invalid = json!({"op":"head","argument":{"op":"tuple","values":[]}});
    for condition in [true, false] {
        let mut input = program();
        input["definitions"][0]["localScope"] = json!(1);
        input["definitions"][0]["body"] = json!({"op":"function-in","left":integer(0),"right":{"op":"if","condition":literal(condition),"consequent":if condition {range.clone()} else {invalid.clone()},"alternative":if condition {invalid.clone()} else {range.clone()}}});
        accepted(input);
    }
    let mut input = program();
    input["definitions"][0]["localScope"] = json!(1);
    input["definitions"][0]["body"] = json!({"op":"function-in","left":integer(0),"right":{"op":"if","condition":literal(true),"consequent":invalid,"alternative":range}});
    assert_eq!(
        check(input).unwrap_err().message,
        "Head of an empty sequence"
    );
}

fn frame(arguments: Vec<Value>, captures: Vec<Value>, body: Value) -> Value {
    json!({"op":"frame","parameterCount":arguments.len(),"captureCount":captures.len(),"localScope":0,"arguments":arguments,"captures":captures,"body":body})
}

fn action_frame(arguments: Vec<Value>, branches: Value) -> Value {
    json!({"kind":"frame","parameterCount":arguments.len(),"captureCount":0,"localScope":0,"arguments":arguments,"captures":[],"branches":branches})
}

#[test]
fn anonymous_nested_identity_has_four_work_without_eager_argument_evaluation() {
    use crate::ir::{Expression, Scalar};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;
    let parameter = json!({"op":"parameter","slot":0});
    let expression: Expression = serde_json::from_value(frame(
        vec![frame(vec![literal(true)], vec![], parameter.clone())],
        vec![],
        parameter,
    ))
    .unwrap();
    for maximum in [3, 4, 5] {
        let mut arena = Arena::new(maximum);
        let result = expression.eval(EvalContext::new(&[], &[]), &mut arena);
        if maximum == 3 {
            assert_eq!(result.unwrap_err().code, "budget");
            assert_eq!(arena.work, 3);
        } else {
            assert_eq!(result.unwrap(), Scalar::Bool(true));
            assert_eq!(arena.work, 4);
        }
    }
    let expression: Expression = serde_json::from_value(frame(
        vec![json!({"op":"head","argument":{"op":"tuple","values":[]}})],
        vec![],
        literal(true),
    ))
    .unwrap();
    let mut arena = Arena::new(1);
    assert_eq!(
        expression
            .eval(EvalContext::new(&[], &[]), &mut arena)
            .unwrap(),
        Scalar::Bool(true)
    );
    assert_eq!(arena.work, 1);
}

#[test]
fn anonymous_frames_validate_counts_and_every_unused_actual() {
    let mut valid = program();
    valid["invariants"][0]["expression"] = frame(vec![literal(true)], vec![], literal(true));
    accepted(valid.clone());
    for (field, value) in [
        ("parameterCount", json!(0)),
        ("captureCount", json!(1)),
        ("localScope", json!(41)),
    ] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"][field] = value;
        refused(invalid);
    }
    for actual in [
        json!({"op":"bound","slot":0}),
        json!({"op":"old"}),
        json!({"op":"read","slot":0,"next":true}),
        call(99, vec![], vec![]),
    ] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"]["arguments"][0] = actual;
        refused(invalid);
    }
    for field in [
        "arguments",
        "captures",
        "parameterCount",
        "captureCount",
        "localScope",
        "body",
    ] {
        let mut invalid = valid.clone();
        invalid["invariants"][0]["expression"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(serde_json::from_value::<SafetyProgram>(invalid).is_err());
    }
    valid["invariants"][0]["expression"]["unknown"] = json!(0);
    assert!(serde_json::from_value::<SafetyProgram>(valid).is_err());
}

#[test]
fn all_anonymous_frame_kinds_are_rejected_by_v1() {
    let mut v1 = program();
    v1["version"] = json!(1);
    v1.as_object_mut().unwrap().remove("definitions");
    v1["invariants"][0]["expression"] = literal(true);
    accepted(v1.clone());
    let mut expression = v1.clone();
    expression["invariants"][0]["expression"] = frame(vec![], vec![], literal(true));
    assert!(serde_json::from_value::<SafetyProgram>(expression).is_err());
    let mut action = v1.clone();
    action["next"][0]["steps"] = json!([action_frame(vec![], json!([]))]);
    assert!(serde_json::from_value::<SafetyProgram>(action).is_err());
    v1["properties"] = json!([{"name":"P","formula":{"kind":"frame","parameterCount":0,"captureCount":0,"localScope":0,"arguments":[],"captures":[],"formula":{"kind":"atom","expression":literal(true)}}}]);
    assert!(serde_json::from_value::<SafetyProgram>(v1).is_err());
}

#[test]
fn anonymous_bodies_cannot_implicitly_read_caller_locals_or_old() {
    let mut valid = program();
    valid["invariants"][0]["expression"] = json!({"op":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[literal(true)]}}],"body":frame(vec![json!({"op":"bound","slot":0})],vec![],json!({"op":"parameter","slot":0}))});
    accepted(valid.clone());
    valid["invariants"][0]["expression"]["body"]["body"] = json!({"op":"bound","slot":0});
    refused(valid);
    let mut valid = program();
    valid["invariants"][0]["expression"] = json!({"op":"eq","left":{"op":"update","target":{"op":"tuple","values":[integer(7)]},"updates":[{"path":[integer(1)],"value":frame(vec![],vec![json!({"op":"old"})],json!({"op":"capture","slot":0}))}]},"right":{"op":"tuple","values":[integer(7)]}});
    accepted(valid.clone());
    valid["invariants"][0]["expression"]["left"]["updates"][0]["value"]["body"] =
        json!({"op":"old"});
    refused(valid);
}

#[test]
fn anonymous_action_continuation_restores_caller_binder_and_keeps_next_assignments() {
    let mut valid = program();
    valid["next"][0]["steps"] = json!([
        {"kind":"bind","slot":0,"domain":{"kind":"set","values":[integer(1),integer(2)]}},
        action_frame(vec![json!({"op":"bound","slot":0})], json!([{"name":"Inner","steps":[{"kind":"assign","slot":0,"value":{"op":"parameter","slot":0}}]}])),
        {"kind":"guard","expression":{"op":"eq","left":{"op":"read","slot":0,"next":true},"right":{"op":"bound","slot":0}}}
    ]);
    let result = check(valid.clone()).unwrap();
    assert_eq!(result.status, "complete");
    assert_eq!(result.states, 3);
    assert_eq!(result.generated, 7);
    valid["next"][0]["steps"][1]["localScope"] = json!(1);
    valid["next"][0]["steps"][1]["branches"][0]["steps"]
        .as_array_mut()
        .unwrap()
        .insert(
            0,
            json!({"kind":"bind","slot":0,"domain":{"kind":"set","values":[integer(9)]}}),
        );
    let result = check(valid).unwrap();
    assert_eq!(result.status, "complete");
    assert_eq!(result.states, 3);
    assert_eq!(result.generated, 7);
}

#[test]
fn anonymous_prime_uses_requested_next_state_and_enabled_uses_fresh_candidates() {
    let mut input = program();
    input["next"][0]["steps"] = json!([
        {"kind":"bind","slot":0,"domain":{"kind":"set","values":[integer(0)]}},
        action_frame(vec![json!({"op":"add","left":{"op":"read","slot":0,"next":false},"right":{"op":"bound","slot":0}})], json!([{"name":"Step","steps":[{"kind":"assign","slot":0,"value":integer(1)},{"kind":"guard","expression":{"op":"eq","left":{"op":"prime","argument":{"op":"parameter","slot":0}},"right":integer(1)}}]}]))
    ]);
    input["invariants"][0]["expression"] =
        json!({"op":"eq","left":{"op":"read","slot":0,"next":false},"right":integer(0)});
    let result = check(input).unwrap();
    assert_eq!(result.status, "invariant-violation");
    assert_eq!(result.violation.unwrap().trace.len(), 2);
    let mut input = program();
    let enabled = json!({"op":"enabled","branches":[{"name":"Enabled","steps":[action_frame(vec![json!({"op":"bound","slot":0})],json!([{"name":"Step","steps":[{"kind":"assign","slot":0,"value":{"op":"parameter","slot":0}},{"kind":"guard","expression":{"op":"eq","left":{"op":"read","slot":0,"next":true},"right":integer(1)}}]}]))]}]});
    input["invariants"][0]["expression"] = json!({"op":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1),integer(2)]}}],"body":{"op":"eq","left":enabled,"right":{"op":"eq","left":{"op":"bound","slot":0},"right":integer(1)}}});
    accepted(input);
}

#[test]
fn anonymous_frame_bodies_cannot_hide_cycles_or_bypass_aggregate_limits() {
    let mut input = program();
    input["definitions"][0]["body"] = frame(vec![], vec![], call(0, vec![literal(true)], vec![]));
    refused(input);
    let mut input = program();
    input["next"][0]["steps"] = json!([action_frame(
        vec![],
        json!([{"name":"Inner","steps":vec![json!({"kind":"guard","expression":literal(true)});256]}])
    )]);
    refused(input);
    let mut input = program();
    let branches = json!([{"name":"A","steps":[]},{"name":"B","steps":[]}]);
    input["next"][0]["steps"] = json!(vec![action_frame(vec![], branches); 13]);
    refused(input);
}

#[test]
fn anonymous_temporal_frames_own_outer_binders_across_state_evaluations() {
    let mut input = program();
    input["properties"] = json!([{"name":"P","formula":{"kind":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(0)]}}],"formula":{"kind":"frame","parameterCount":1,"captureCount":0,"localScope":1,"arguments":[{"op":"bound","slot":0}],"captures":[],"formula":{"kind":"always","formula":{"kind":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(9)]}}],"formula":{"kind":"atom","expression":{"op":"eq","left":{"op":"parameter","slot":0},"right":{"op":"read","slot":0,"next":false}}}}}}}}]);
    accepted(input.clone());
    input["properties"][0]["formula"]["bounds"][0]["domain"]["values"] =
        json!([integer(0), integer(1)]);
    let result = check(input).unwrap();
    assert_eq!(result.status, "liveness-violation");
    assert_eq!(result.violation.unwrap().name, "P");
}

#[test]
fn anonymous_temporal_frame_actuals_follow_prime_at_each_state_edge() {
    let mut input = program();
    input["next"][0]["steps"][0]["value"] = integer(1);
    input["properties"] = json!([{"name":"P","formula":{"kind":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(0)]}}],"formula":{"kind":"frame","parameterCount":1,"captureCount":0,"localScope":0,"arguments":[{"op":"add","left":{"op":"bound","slot":0},"right":{"op":"read","slot":0,"next":false}}],"captures":[],"formula":{"kind":"always","formula":{"kind":"atom","expression":{"op":"eq","left":{"op":"prime","argument":{"op":"parameter","slot":0}},"right":integer(1)}}}}}}]);
    let result = check(input).unwrap();
    assert_eq!(result.status, "liveness-violation");
    assert_eq!(result.violation.unwrap().name, "P");
}

#[test]
fn public_program_deep_action_frames_are_checked_before_recursive_analysis() {
    use crate::ir::{Branch, Expression, Scalar, Step};
    let mut input: SafetyProgram = serde_json::from_value(program()).unwrap();
    let mut branches = vec![Branch {
        name: "Leaf".into(),
        steps: vec![Step::Guard {
            expression: Expression::Literal {
                value: Scalar::Bool(true),
            },
        }],
    }];
    for _ in 0..5000 {
        branches = vec![Branch {
            name: "Nested".into(),
            steps: vec![Step::Frame {
                arguments: vec![],
                captures: vec![],
                parameter_count: 0,
                capture_count: 0,
                local_scope: 0,
                branches,
            }],
        }];
    }
    input.definitions.as_mut().unwrap()[0].body = Expression::Enabled {
        branches,
        subscript: None,
    }
    .into();
    let error = crate::safety_definitions::validate_program(&input)
        .err()
        .unwrap();
    assert_eq!(error.code, "protocol");
    assert_eq!(error.message, "Safety expression nesting exceeds 48");
}

macro_rules! analysis_parity_wire_range {
    ($name:ident, $target:ty, $fixture:expr, $field:literal) => {
        #[test]
        fn $name() {
            let mut value = $fixture;
            value[$field] = json!(u32::MAX);
            assert!(serde_json::from_value::<$target>(value.clone()).is_ok());
            value[$field] = json!(u64::from(u32::MAX) + 1);
            assert!(
                serde_json::from_value::<$target>(value).is_err(),
                "wire metadata above uint32 must be rejected before usize conversion"
            );
        }
    };
}

analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_frame_parametercount,
    crate::ir::Expression,
    json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)}),
    "parameterCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_frame_capturecount,
    crate::ir::Expression,
    json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)}),
    "captureCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_frame_localscope,
    crate::ir::Expression,
    json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)}),
    "localScope"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_call_definition,
    crate::ir::Expression,
    call(0, vec![], vec![]),
    "definition"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_parameter_slot,
    crate::ir::Expression,
    json!({"op":"parameter","slot":0}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_capture_slot,
    crate::ir::Expression,
    json!({"op":"capture","slot":0}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_bound_slot,
    crate::ir::Expression,
    json!({"op":"bound","slot":0}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_read_slot,
    crate::ir::Expression,
    json!({"op":"read","slot":0,"next":false}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_expression_fold_accumulator,
    crate::ir::Expression,
    json!({"op":"fold","accumulator":0,"initial":integer(0),"collection":{"op":"tuple","values":[]},"order":"sequence-left","body":integer(0)}),
    "accumulator"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_frame_parametercount,
    crate::ir::Step,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]}),
    "parameterCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_frame_capturecount,
    crate::ir::Step,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]}),
    "captureCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_frame_localscope,
    crate::ir::Step,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]}),
    "localScope"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_bind_slot,
    crate::ir::Step,
    json!({"kind":"bind","slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_bind_tuplesize,
    crate::ir::Step,
    json!({"kind":"bind","slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
    "tupleSize"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_assign_slot,
    crate::ir::Step,
    json!({"kind":"assign","slot":0,"value":integer(0)}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_step_choose_slot,
    crate::ir::Step,
    json!({"kind":"choose","slot":0,"domain":{"kind":"set","values":[integer(0)]}}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_binding_slot,
    crate::ir::Binding,
    json!({"slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
    "slot"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_binding_tuplesize,
    crate::ir::Binding,
    json!({"slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
    "tupleSize"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_definition_id,
    crate::ir::Definition,
    definition(0, literal(true)),
    "id"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_definition_parametercount,
    crate::ir::Definition,
    definition(0, literal(true)),
    "parameterCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_definition_capturecount,
    crate::ir::Definition,
    definition(0, literal(true)),
    "captureCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_definition_localscope,
    crate::ir::Definition,
    definition(0, literal(true)),
    "localScope"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_temporal_frame_parametercount,
    crate::ir::TemporalFormula,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}}),
    "parameterCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_temporal_frame_capturecount,
    crate::ir::TemporalFormula,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}}),
    "captureCount"
);
analysis_parity_wire_range!(
    analysis_parity_wire_range_temporal_frame_localscope,
    crate::ir::TemporalFormula,
    json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}}),
    "localScope"
);

#[cfg(target_pointer_width = "64")]
macro_rules! analysis_parity_wire_direct {
    ($name:ident, $mutate:expr, $max_accepted:expr) => {
        #[test]
        fn $name() {
            let mut value = program();
            value["invariants"][0]["expression"] = literal(true);
            value["definitions"][0]["parameterCount"] = json!(0);
            value["definitions"][0]["body"] = literal(true);
            let mut input: SafetyProgram = serde_json::from_value(value).unwrap();
            let set = $mutate;
            set(&mut input, u32::MAX as usize);
            let at_max = crate::safety_definitions::validate_program(&input);
            assert_eq!(at_max.is_ok(), $max_accepted);
            set(&mut input, u32::MAX as usize + 1);
            let error = crate::safety_definitions::validate_program(&input).err();
            assert!(error.is_some(), "direct IR accepted metadata above uint32");
            assert_eq!(error.unwrap().code, "protocol");
        }
    };
}

#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_frame_parametercount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression = serde_json::from_value(json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)})).unwrap();
        if let crate::ir::Expression::Frame {
            parameter_count, ..
        } = &mut node
        {
            *parameter_count = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_frame_capturecount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression = serde_json::from_value(json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)})).unwrap();
        if let crate::ir::Expression::Frame { capture_count, .. } = &mut node {
            *capture_count = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_frame_localscope,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression = serde_json::from_value(json!({"op":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"body":literal(true)})).unwrap();
        if let crate::ir::Expression::Frame { local_scope, .. } = &mut node {
            *local_scope = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_call_definition,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression =
            serde_json::from_value(call(0, vec![], vec![])).unwrap();
        if let crate::ir::Expression::Call { definition, .. } = &mut node {
            *definition = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_parameter_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression =
            serde_json::from_value(json!({"op":"parameter","slot":0})).unwrap();
        if let crate::ir::Expression::Parameter { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_capture_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression =
            serde_json::from_value(json!({"op":"capture","slot":0})).unwrap();
        if let crate::ir::Expression::Capture { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_bound_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression =
            serde_json::from_value(json!({"op":"bound","slot":0})).unwrap();
        if let crate::ir::Expression::Bound { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_read_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression =
            serde_json::from_value(json!({"op":"read","slot":0,"next":false})).unwrap();
        if let crate::ir::Expression::Read { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_expression_fold_accumulator,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Expression = serde_json::from_value(json!({"op":"fold","accumulator":0,"initial":integer(0),"collection":{"op":"tuple","values":[]},"order":"sequence-left","body":integer(0)})).unwrap();
        if let crate::ir::Expression::Fold { accumulator, .. } = &mut node {
            *accumulator = count;
        } else {
            unreachable!();
        }
        input.definitions.as_mut().unwrap()[0].body = node.into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_frame_parametercount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]})).unwrap();
        if let crate::ir::Step::Frame {
            parameter_count, ..
        } = &mut node
        {
            *parameter_count = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_frame_capturecount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]})).unwrap();
        if let crate::ir::Step::Frame { capture_count, .. } = &mut node {
            *capture_count = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_frame_localscope,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"branches":[]})).unwrap();
        if let crate::ir::Step::Frame { local_scope, .. } = &mut node {
            *local_scope = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_bind_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(json!({"kind":"bind","slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}})).unwrap();
        if let crate::ir::Step::Bind { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_bind_tuplesize,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(json!({"kind":"bind","slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}})).unwrap();
        if let crate::ir::Step::Bind { tuple_size, .. } = &mut node {
            *tuple_size = Some(count);
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_assign_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step =
            serde_json::from_value(json!({"kind":"assign","slot":0,"value":integer(0)})).unwrap();
        if let crate::ir::Step::Assign { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_step_choose_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::Step = serde_json::from_value(
            json!({"kind":"choose","slot":0,"domain":{"kind":"set","values":[integer(0)]}}),
        )
        .unwrap();
        if let crate::ir::Step::Choose { slot, .. } = &mut node {
            *slot = count;
        } else {
            unreachable!();
        }
        input.next[0].steps = vec![node];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_binding_slot,
    |input: &mut SafetyProgram, count: usize| {
        let mut binding: crate::ir::Binding = serde_json::from_value(
            json!({"slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
        )
        .unwrap();
        binding.slot = count;
        input.definitions.as_mut().unwrap()[0].local_scope = 1;
        input.definitions.as_mut().unwrap()[0].body = crate::ir::Expression::Forall {
            bounds: vec![binding],
            body: Box::new(crate::ir::Expression::Literal {
                value: crate::ir::Scalar::Bool(true),
            }),
        }
        .into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_binding_tuplesize,
    |input: &mut SafetyProgram, count: usize| {
        let mut binding: crate::ir::Binding = serde_json::from_value(
            json!({"slot":0,"tupleSize":1,"domain":{"kind":"set","values":[integer(0)]}}),
        )
        .unwrap();
        binding.tuple_size = Some(count);
        input.definitions.as_mut().unwrap()[0].local_scope = 1;
        input.definitions.as_mut().unwrap()[0].body = crate::ir::Expression::Forall {
            bounds: vec![binding],
            body: Box::new(crate::ir::Expression::Literal {
                value: crate::ir::Scalar::Bool(true),
            }),
        }
        .into();
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_definition_id,
    |input: &mut SafetyProgram, count: usize| {
        input.definitions.as_mut().unwrap()[0].id = count;
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_definition_parametercount,
    |input: &mut SafetyProgram, count: usize| {
        input.definitions.as_mut().unwrap()[0].parameter_count = count;
    },
    true
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_definition_capturecount,
    |input: &mut SafetyProgram, count: usize| {
        input.definitions.as_mut().unwrap()[0].capture_count = count;
    },
    true
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_definition_localscope,
    |input: &mut SafetyProgram, count: usize| {
        input.definitions.as_mut().unwrap()[0].local_scope = count;
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_temporal_frame_parametercount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::TemporalFormula = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}})).unwrap();
        if let crate::ir::TemporalFormula::Frame {
            parameter_count, ..
        } = &mut node
        {
            *parameter_count = count;
        } else {
            unreachable!();
        }
        input.properties = vec![crate::ir::TemporalProperty {
            name: "P".into(),
            formula: node,
        }];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_temporal_frame_capturecount,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::TemporalFormula = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}})).unwrap();
        if let crate::ir::TemporalFormula::Frame { capture_count, .. } = &mut node {
            *capture_count = count;
        } else {
            unreachable!();
        }
        input.properties = vec![crate::ir::TemporalProperty {
            name: "P".into(),
            formula: node,
        }];
    },
    false
);
#[cfg(target_pointer_width = "64")]
analysis_parity_wire_direct!(
    analysis_parity_wire_direct_temporal_frame_localscope,
    |input: &mut SafetyProgram, count: usize| {
        let mut node: crate::ir::TemporalFormula = serde_json::from_value(json!({"kind":"frame","arguments":[],"captures":[],"parameterCount":0,"captureCount":0,"localScope":0,"formula":{"kind":"atom","expression":literal(true)}})).unwrap();
        if let crate::ir::TemporalFormula::Frame { local_scope, .. } = &mut node {
            *local_scope = count;
        } else {
            unreachable!();
        }
        input.properties = vec![crate::ir::TemporalProperty {
            name: "P".into(),
            formula: node,
        }];
    },
    false
);

#[test]
fn analysis_parity_wire_arity_and_slot_controls_remain_distinct_from_range_checks() {
    for slot in [0, 1] {
        let mut value = program();
        value["definitions"][0]["body"] = json!({"op":"parameter","slot":slot});
        if slot == 0 {
            accepted(value);
        } else {
            refused(value);
        }
    }
    for count in [0, 1] {
        let mut value = program();
        value["definitions"][0]["parameterCount"] = json!(count);
        if count == 1 {
            accepted(value);
        } else {
            refused(value);
        }
    }
    for scope in [40, 41] {
        let mut value = program();
        value["definitions"][0]["localScope"] = json!(scope);
        if scope == 40 {
            accepted(value);
        } else {
            refused(value);
        }
    }
}

#[test]
fn bind_run_planning_does_not_recurse_before_the_nesting_limit_is_checked() {
    use crate::ir::{Branch, Domain, Expression, Scalar, Step};
    let outcome = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let mut input: SafetyProgram = serde_json::from_value(json!({
                "format":"modelt.safety-program",
                "version":1,
                "name":"Deep",
                "variables":["x"],
                "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":{"op":"literal","value":{"type":"int","value":"0"}}}]}],
                "next":[],
                "invariants":[],
                "assumptions":[],
                "checkDeadlock":false
            }))
            .unwrap();
            let mut guard = Expression::Literal {
                value: Scalar::Bool(true),
            };
            for _ in 0..100_000 {
                guard = Expression::Not {
                    argument: Box::new(guard),
                };
            }
            input.next = vec![Branch {
                name: "Next".into(),
                steps: vec![
                    Step::Bind {
                        slot: 0,
                        domain: Domain::Set {
                            values: vec![Expression::Literal {
                                value: Scalar::Bool(true),
                            }],
                        },
                        tuple_size: None,
                    },
                    Step::Guard { expression: guard },
                ],
            }];
            let error = input
                .check(SafetyBounds {
                    max_depth: 64,
                    max_states: 10000,
                    max_work: 1000000,
                    max_temporal_nodes: None,
                })
                .unwrap_err();
            (error.code, error.message)
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(outcome.0, "protocol");
    assert_eq!(outcome.1, "Safety expression nesting exceeds 48");
}

fn program_with_next(steps: Vec<crate::ir::Step>) -> SafetyProgram {
    let mut input: SafetyProgram = serde_json::from_value(json!({
        "format":"modelt.safety-program",
        "version":1,
        "name":"Pairs",
        "variables":["x"],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":{"op":"literal","value":{"type":"int","value":"0"}}}]}],
        "next":[],
        "invariants":[],
        "assumptions":[],
        "checkDeadlock":false
    }))
    .unwrap();
    input.next = vec![crate::ir::Branch {
        name: "Next".into(),
        steps,
    }];
    input
}

/// Refuses `input` at the branch limit and returns the work items bind-run
/// planning pushed before the refusal.
fn planned_before_refusal(input: &SafetyProgram) -> u64 {
    use crate::safety_expressions::read_work;
    read_work::take();
    let error = input
        .check(SafetyBounds {
            max_depth: 64,
            max_states: 10000,
            max_work: 1000000,
            max_temporal_nodes: None,
        })
        .unwrap_err();
    assert_eq!(error.message, "Safety branch exceeds 256 steps");
    let planned = read_work::take();
    assert!(planned > 0, "bind-run planning did not run on this thread");
    planned
}

fn enabled_pairs(pairs: usize) -> SafetyProgram {
    use crate::ir::{Domain, Expression, Step};
    program_with_next(
        (0..pairs)
            .flat_map(|_| {
                [
                    Step::Bind {
                        slot: 0,
                        domain: Domain::Set { values: vec![] },
                        tuple_size: None,
                    },
                    Step::Guard {
                        expression: Expression::Enabled {
                            branches: vec![],
                            subscript: None,
                        },
                    },
                ]
            })
            .collect(),
    )
}

#[test]
fn bind_run_planning_stops_at_the_first_enabled_before_the_branch_limit_is_checked() {
    let short = planned_before_refusal(&enabled_pairs(10_000));
    let long = planned_before_refusal(&enabled_pairs(20_000));
    // Each bind's plan stops at the ENABLED right after it, so planning grows
    // with the number of pairs, not with the steps after each bind.
    assert_eq!(long, 2 * short, "{short} then {long}");
}

fn pairs_before_the_branch_limit(tail: crate::ir::Step) -> SafetyProgram {
    use crate::ir::{Domain, Expression, Scalar, Step};
    let mut steps: Vec<Step> = (0..512)
        .flat_map(|_| {
            [
                Step::Bind {
                    slot: 0,
                    domain: Domain::Set { values: vec![] },
                    tuple_size: None,
                },
                Step::Guard {
                    expression: Expression::Literal {
                        value: Scalar::Bool(true),
                    },
                },
            ]
        })
        .collect();
    steps.push(tail);
    program_with_next(steps)
}

/// Planning the pairs in front of `tail(length)` pushes the same work items
/// for a short and a long list, so it never walks the list past its ENABLED.
fn planning_ignores_the_list_length(tail: impl Fn(usize) -> crate::ir::Step) {
    let short = planned_before_refusal(&pairs_before_the_branch_limit(tail(10)));
    let long = planned_before_refusal(&pairs_before_the_branch_limit(tail(LONG_LIST)));
    assert_eq!(long, short);
}

const LONG_LIST: usize = 100_000;

#[test]
fn bind_run_planning_checks_an_expression_in_source_order_before_its_later_siblings() {
    use crate::ir::{Expression, Scalar, Step};
    planning_ignores_the_list_length(|length| Step::Guard {
        expression: Expression::And {
            left: Box::new(Expression::Enabled {
                branches: vec![],
                subscript: None,
            }),
            right: Box::new(Expression::Set {
                values: vec![
                    Expression::Literal {
                        value: Scalar::Bool(true),
                    };
                    length
                ],
            }),
        },
    });
}

#[test]
fn bind_run_planning_checks_frame_arguments_before_any_frame_branch() {
    use crate::ir::{Branch, Expression, Step};
    let enabled = || Expression::Enabled {
        branches: vec![],
        subscript: None,
    };
    let empty = || Branch {
        name: "Empty".into(),
        steps: vec![],
    };
    let frame = |arguments: Vec<Expression>, first: Vec<Step>, length: usize| Step::Frame {
        arguments,
        captures: vec![],
        parameter_count: 0,
        capture_count: 0,
        local_scope: 0,
        branches: std::iter::once(Branch {
            name: "First".into(),
            steps: first,
        })
        .chain(std::iter::repeat_with(empty).take(length))
        .collect(),
    };
    planning_ignores_the_list_length(|length| frame(vec![enabled()], vec![], length));
    planning_ignores_the_list_length(|length| {
        frame(
            vec![],
            vec![Step::Guard {
                expression: enabled(),
            }],
            length,
        )
    });
}

#[test]
fn bind_run_planning_checks_argument_and_capture_lists_one_element_at_a_time() {
    use crate::ir::{Expression, Scalar, Step};
    let enabled = || Expression::Enabled {
        branches: vec![],
        subscript: None,
    };
    let truth = || Expression::Literal {
        value: Scalar::Bool(true),
    };
    let long = |length: usize| {
        std::iter::once(enabled())
            .chain(std::iter::repeat_with(truth).take(length))
            .collect::<Vec<_>>()
    };
    let frame = |arguments: Vec<Expression>, captures: Vec<Expression>| Step::Frame {
        arguments,
        captures,
        parameter_count: 0,
        capture_count: 0,
        local_scope: 0,
        branches: vec![],
    };
    let call = |arguments: Vec<Expression>, captures: Vec<Expression>| Step::Call {
        definition: 0,
        arguments,
        captures,
    };
    planning_ignores_the_list_length(|length| call(long(length), vec![]));
    planning_ignores_the_list_length(|length| call(vec![truth()], long(length)));
    planning_ignores_the_list_length(|length| frame(long(length), vec![]));
    planning_ignores_the_list_length(|length| frame(vec![truth()], long(length)));
}

#[test]
fn bind_run_planning_checks_a_long_child_list_one_element_at_a_time() {
    use crate::ir::{Domain, Expression, Scalar, Step};
    let values = |length: usize| {
        std::iter::once(Expression::Enabled {
            branches: vec![],
            subscript: None,
        })
        .chain(
            std::iter::repeat_with(|| Expression::Literal {
                value: Scalar::Bool(true),
            })
            .take(length),
        )
        .collect::<Vec<_>>()
    };
    planning_ignores_the_list_length(|length| Step::Guard {
        expression: Expression::Set {
            values: values(length),
        },
    });
    planning_ignores_the_list_length(|length| Step::Choose {
        slot: 0,
        domain: Domain::Set {
            values: values(length),
        },
    });
}

fn applied_function_program(passes: usize, body_calls: usize) -> SafetyProgram {
    let function = json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1)]}}],"body":call(passes + 1, vec![], vec![])});
    let mut definitions = vec![{
        let mut root = definition(0, call(1, vec![function], vec![]));
        root["parameterCount"] = json!(0);
        root["localScope"] = json!(1);
        root
    }];
    for id in 1..=passes {
        let body = if id == passes {
            json!({"op":"at","target":{"op":"parameter","slot":0},"key":integer(1)})
        } else {
            call(id + 1, vec![json!({"op":"parameter","slot":0})], vec![])
        };
        definitions.push(definition(id, body));
    }
    for index in 0..body_calls {
        let id = passes + 1 + index;
        let body = if index + 1 == body_calls {
            literal(true)
        } else {
            call(id + 1, vec![], vec![])
        };
        let mut entry = definition(id, body);
        entry["parameterCount"] = json!(0);
        definitions.push(entry);
    }
    let mut input = program();
    input["definitions"] = json!(definitions);
    input["invariants"][0]["expression"] = call(0, vec![], vec![]);
    serde_json::from_value(input).unwrap()
}

#[test]
fn v2_applied_lazy_function_body_counts_the_depth_of_its_application() {
    let bounds = SafetyBounds {
        max_depth: 0,
        max_states: 1,
        max_work: 50000,
        max_temporal_nodes: None,
    };
    let run = |passes, body_calls| {
        let program = applied_function_program(passes, body_calls);
        std::thread::Builder::new()
            .stack_size(REQUIRED_STACK)
            .spawn(move || program.check(bounds))
            .unwrap()
            .join()
            .unwrap()
    };
    let mut observed = vec![];
    for (passes, body_calls, completes) in [
        (1, 130, true),
        (70, 10, true),
        (70, 130, true),
        (130, 10, true),
        (122, 127, true),
        (122, 128, false),
        (130, 120, false),
    ] {
        let outcome = run(passes, body_calls);
        let matches = match (&outcome, completes) {
            (Ok(result), true) => result.status == "complete",
            (Err(error), false) => {
                error.code == "protocol" && error.message == "Safety evaluation nesting exceeds 256"
            }
            _ => false,
        };
        if !matches {
            observed.push(format!(
                "{passes} {body_calls}: expected {}, observed {}",
                if completes {
                    "complete"
                } else {
                    "a depth refusal"
                },
                match outcome {
                    Ok(result) => result.status,
                    Err(error) => format!("{}: {}", error.code, error.message),
                }
            ));
        }
    }
    assert!(observed.is_empty(), "\n{}", observed.join("\n"));
}

fn applied_recursive_function_program(passes: usize, body_calls: usize) -> SafetyProgram {
    let function = json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1)]}}],"body":call(passes + 1, vec![], vec![])});
    let mut definitions = vec![{
        let mut root = definition(0, call(1, vec![function], vec![]));
        root["parameterCount"] = json!(0);
        root["localScope"] = json!(1);
        root
    }];
    for id in 1..=passes {
        let body = if id == passes {
            json!({"op":"at","target":{"op":"parameter","slot":0},"key":integer(1)})
        } else {
            call(id + 1, vec![json!({"op":"parameter","slot":0})], vec![])
        };
        definitions.push(definition(id, body));
    }
    for mut entry in zero_argument_chain(passes + 1, body_calls) {
        entry["recursive"] = json!(true);
        definitions.push(entry);
    }
    let mut input = program();
    input["definitions"] = json!(definitions);
    input["invariants"][0]["expression"] = call(0, vec![], vec![]);
    serde_json::from_value(input).unwrap()
}

#[test]
fn v2_applied_lazy_function_keeps_the_forwarded_depth_of_its_snapshot() {
    let bounds = SafetyBounds {
        max_depth: 0,
        max_states: 1,
        max_work: 50000,
        max_temporal_nodes: None,
    };
    let run = |passes, body_calls| {
        let program = applied_recursive_function_program(passes, body_calls);
        std::thread::Builder::new()
            .stack_size(REQUIRED_STACK)
            .spawn(move || program.check(bounds))
            .unwrap()
            .join()
            .unwrap()
            .unwrap()
    };
    let mut observed = vec![];
    for (passes, expected_work) in [
        (70, 143),
        (63, 129),
        (62, 127),
        (61, 125),
        (60, 125),
        (57, 125),
    ] {
        let result = run(passes, 10);
        if (
            result.status.as_str(),
            result.reason.as_deref(),
            result.work,
        ) != ("bounded", Some("evaluation"), expected_work)
        {
            observed.push(format!(
                "{passes}: expected bounded/evaluation work={expected_work}, observed {}/{:?} work={}",
                result.status, result.reason, result.work
            ));
        }
    }
    let result = run(56, 10);
    if (result.status.as_str(), result.reason.as_deref()) != ("complete", None) {
        observed.push(format!(
            "56: expected complete/None, observed {}/{:?} work={}",
            result.status, result.reason, result.work
        ));
    }
    assert!(observed.is_empty(), "\n{}", observed.join("\n"));
}

const DEPTH_REFUSAL: &str = "error protocol: Safety evaluation nesting exceeds 256";
const RECURSIVE_REFUSAL: &str =
    "error evaluation-budget: Recursive safety evaluation nesting exceeds 128";

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Parameters,
    Captures,
    Alternating,
    Frames,
}

fn receives_capture(shape: Shape, index: usize) -> bool {
    match shape {
        Shape::Captures => true,
        Shape::Alternating => index % 2 == 1,
        Shape::Parameters | Shape::Frames => false,
    }
}

fn lexical(capture: bool) -> Value {
    json!({"op":if capture { "capture" } else { "parameter" },"slot":0})
}

fn hand_over(shape: Shape, index: usize, definition: usize, actual: Value) -> Value {
    if receives_capture(shape, index) {
        call(definition, vec![], vec![actual])
    } else {
        call(definition, vec![actual], vec![])
    }
}

fn forwarding_chain(shape: Shape, first: usize, size: usize) -> Vec<Value> {
    (0..size)
        .map(|index| {
            let own = lexical(receives_capture(shape, index));
            let body = if index + 1 == size {
                own
            } else if shape == Shape::Frames {
                let next = hand_over(shape, index + 1, first + index + 1, lexical(false));
                frame(vec![own], vec![], next)
            } else {
                hand_over(shape, index + 1, first + index + 1, own)
            };
            let mut entry = definition(first + index, body);
            if receives_capture(shape, index) {
                entry["parameterCount"] = json!(0);
                entry["captureCount"] = json!(1);
            }
            entry
        })
        .collect()
}

fn forwarded_root(shape: Shape, first: usize, actual: Value) -> Value {
    hand_over(shape, 0, first, actual)
}

fn evaluated(
    definitions: Vec<Value>,
    expression: Value,
    maximum: u64,
) -> (Result<crate::ir::Scalar, crate::CoreError>, u64) {
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;

    std::thread::Builder::new()
        .stack_size(REQUIRED_STACK)
        .spawn(move || {
            let definitions: Vec<crate::ir::Definition> =
                serde_json::from_value(Value::Array(definitions)).unwrap();
            let expression: crate::ir::Expression = serde_json::from_value(expression).unwrap();
            let mut arena = Arena::new(maximum);
            arena.definitions = &definitions;
            let result = expression.eval(
                EvalContext::new(&[crate::ir::Scalar::Int(0)], &[]),
                &mut arena,
            );
            (result, arena.work)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn summarized(outcome: (Result<crate::ir::Scalar, crate::CoreError>, u64)) -> String {
    let (result, work) = outcome;
    match result {
        Ok(crate::ir::Scalar::Bool(value)) => format!("{value} work={work}"),
        Ok(_) => format!("non-boolean work={work}"),
        Err(error) => format!("error {}: {} work={work}", error.code, error.message),
    }
}

fn disagreements(rows: Vec<(String, String, String)>) -> Vec<String> {
    rows.into_iter()
        .filter(|(_, expected, actual)| expected != actual)
        .map(|(label, expected, actual)| {
            format!("{label}: expected `{expected}`, observed `{actual}`")
        })
        .collect()
}

fn assert_agreement(rows: Vec<(String, String, String)>) {
    let found = disagreements(rows);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

fn without_work(text: String) -> String {
    match text.rsplit_once(" work=") {
        Some((head, _)) => head.to_string(),
        None => text,
    }
}

fn zero_argument_chain(first: usize, count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            let body = if index + 1 == count {
                literal(true)
            } else {
                call(first + index + 1, vec![], vec![])
            };
            let mut entry = definition(first + index, body);
            entry["parameterCount"] = json!(0);
            entry
        })
        .collect()
}

fn recursive_true(id: usize) -> Value {
    let mut entry = definition(id, literal(true));
    entry["parameterCount"] = json!(0);
    entry["recursive"] = json!(true);
    entry
}

fn forwarded_row(
    label: &str,
    shape: Shape,
    size: usize,
    expected: String,
) -> (String, String, String) {
    let actual = summarized(evaluated(
        forwarding_chain(shape, 0, size),
        forwarded_root(shape, 0, literal(true)),
        2000,
    ));
    (format!("{label} {size}"), expected, actual)
}

#[test]
fn v2_forwarded_arguments_do_not_add_evaluation_depth() {
    let refused = format!("{DEPTH_REFUSAL} work=256");
    let mut rows = vec![];
    for (label, shape) in [
        ("parameters", Shape::Parameters),
        ("captures", Shape::Captures),
        ("alternating", Shape::Alternating),
    ] {
        for (size, expected) in [
            (127, "true work=254".to_string()),
            (254, "true work=508".to_string()),
            (255, refused.clone()),
            (256, refused.clone()),
        ] {
            rows.push(forwarded_row(label, shape, size, expected));
        }
    }
    for (size, expected) in [
        (64, "true work=254".to_string()),
        (127, "true work=506".to_string()),
        (128, refused.clone()),
        (129, refused.clone()),
    ] {
        rows.push(forwarded_row("frames", Shape::Frames, size, expected));
    }
    assert_agreement(rows);
}

fn set_root(size: usize) -> (Vec<Value>, Value) {
    let set = json!({"op":"sequence-set","argument":{"op":"set","values":[literal(true)]}});
    (
        forwarding_chain(Shape::Parameters, 0, size),
        json!({"op":"sequence-in","left":{"op":"tuple","values":[]},"right":call(0, vec![set], vec![])}),
    )
}

fn function_root(size: usize) -> (Vec<Value>, Value) {
    let function = json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1)]}}],"body":literal(true)});
    (
        forwarding_chain(Shape::Parameters, 0, size),
        json!({"op":"at","target":call(0, vec![function], vec![]),"key":integer(1)}),
    )
}

#[test]
fn v2_forwarded_sets_and_functions_do_not_add_evaluation_depth() {
    let mut rows = vec![];
    for (label, build, extra) in [
        ("set", set_root as fn(usize) -> (Vec<Value>, Value), 3),
        ("function", function_root, 2),
    ] {
        for size in [125, 250] {
            let (definitions, root) = build(size);
            rows.push((
                format!("{label} {size}"),
                format!("true work={}", 2 * size + extra),
                summarized(evaluated(definitions, root, 5000)),
            ));
        }
        let (definitions, root) = build(251);
        rows.push((
            format!("{label} 251"),
            DEPTH_REFUSAL.to_string(),
            without_work(summarized(evaluated(definitions, root, 5000))),
        ));
    }
    assert_agreement(rows);
}

#[test]
fn v2_refusal_moves_to_the_deepest_point_after_forwarding() {
    let both = |forwards: usize, calls: usize| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, forwards);
        definitions.extend(zero_argument_chain(forwards, calls));
        let root = json!({"op":"and","left":forwarded_root(Shape::Parameters, 0, literal(true)),"right":call(forwards, vec![], vec![])});
        summarized(evaluated(definitions, root, 5000))
    };
    assert_agreement(vec![
        (
            "forward 100 and call 198".into(),
            "true work=398".into(),
            both(100, 198),
        ),
        (
            "forward 200 and call 300".into(),
            format!("{DEPTH_REFUSAL} work=655"),
            both(200, 300),
        ),
    ]);
}

#[test]
fn v2_refusal_continuation_enters_recursion_after_forwarding() {
    let enter = |forwards: usize| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, forwards);
        definitions.push(recursive_true(forwards));
        let root = forwarded_root(Shape::Parameters, 0, call(forwards, vec![], vec![]));
        summarized(evaluated(definitions, root, 5000))
    };
    assert_agreement(vec![
        (
            "forward 254 into a recursive call".into(),
            format!("{RECURSIVE_REFUSAL} work=509"),
            enter(254),
        ),
        (
            "forward 128 into a recursive call".into(),
            format!("{RECURSIVE_REFUSAL} work=257"),
            enter(128),
        ),
    ]);
}

#[test]
fn v2_forwarding_hops_charge_one_unit_of_work_each() {
    let chain = |maximum: u64| {
        summarized(evaluated(
            forwarding_chain(Shape::Parameters, 0, 6),
            forwarded_root(Shape::Parameters, 0, literal(true)),
            maximum,
        ))
    };
    let rows = (0..=13)
        .map(|maximum| {
            let expected = if maximum < 12 {
                format!("error budget: Safety work budget exhausted work={maximum}")
            } else {
                "true work=12".to_string()
            };
            (format!("budget {maximum}"), expected, chain(maximum))
        })
        .collect();
    assert_agreement(rows);
}

#[test]
fn v2_forwarding_charges_each_hop_before_the_next_reference() {
    let broken = |maximum: u64| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, 6);
        definitions[3]["body"]["arguments"][0]["slot"] = json!(5);
        summarized(evaluated(
            definitions,
            forwarded_root(Shape::Parameters, 0, literal(true)),
            maximum,
        ))
    };
    assert_agreement(vec![
        (
            "budget 7".into(),
            "error budget: Safety work budget exhausted work=7".into(),
            broken(7),
        ),
        (
            "budget 2000".into(),
            "error protocol: Invalid lexical reference work=8".into(),
            broken(2000),
        ),
    ]);
}

#[test]
fn v2_forwarding_refuses_before_the_next_reference() {
    let chain = |second: Option<usize>, maximum: u64| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, 255);
        if let Some(slot) = second {
            definitions[253]["body"]["arguments"][0]["slot"] = json!(slot);
        }
        summarized(evaluated(
            definitions,
            forwarded_root(Shape::Parameters, 0, literal(true)),
            maximum,
        ))
    };
    let refusal = format!("{DEPTH_REFUSAL} work=256");
    assert_agreement(vec![
        ("budget 256".into(), refusal.clone(), chain(None, 256)),
        (
            "unreadable second reference".into(),
            refusal.clone(),
            chain(Some(5), 2000),
        ),
        ("budget 2000".into(), refusal, chain(None, 2000)),
    ]);
}

#[test]
fn v2_recursive_forwarding_keeps_the_former_limit() {
    let marked = |size: usize| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, size);
        for entry in &mut definitions {
            entry["recursive"] = json!(true);
        }
        summarized(evaluated(
            definitions,
            forwarded_root(Shape::Parameters, 0, literal(true)),
            2000,
        ))
    };
    assert_agreement(vec![
        ("recursive 63".into(), "true work=126".into(), marked(63)),
        (
            "recursive 64".into(),
            format!("{RECURSIVE_REFUSAL} work=128"),
            marked(64),
        ),
        (
            "recursive 65".into(),
            format!("{RECURSIVE_REFUSAL} work=128"),
            marked(65),
        ),
    ]);
}

#[test]
fn v2_recursion_entered_after_forwarding_keeps_the_former_limit() {
    let mut definitions = forwarding_chain(Shape::Parameters, 0, 64);
    definitions.push(recursive_true(64));
    let root = forwarded_root(Shape::Parameters, 0, call(64, vec![], vec![]));
    assert_agreement(vec![(
        "forward 64 into a recursive call".into(),
        format!("{RECURSIVE_REFUSAL} work=129"),
        summarized(evaluated(definitions, root, 5000)),
    )]);
}

fn enabled_body(steps: usize, subscript: Option<Value>) -> Value {
    let mut list =
        vec![json!({"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}})];
    for _ in 1..steps {
        list.push(json!({"kind":"guard","expression":literal(true)}));
    }
    let mut body = json!({"op":"enabled","branches":[{"name":"Step","steps":list}]});
    if let Some(subscript) = subscript {
        body["subscript"] = subscript;
    }
    body
}

fn forwarded_subscript(forwards: usize, steps: usize, recursive: bool) -> (Vec<Value>, Value) {
    let mut definitions = forwarding_chain(Shape::Parameters, 0, forwards + 1);
    definitions[forwards]["body"] = enabled_body(steps, Some(lexical(false)));
    if recursive {
        for entry in &mut definitions {
            entry["recursive"] = json!(true);
        }
    }
    (
        definitions,
        forwarded_root(
            Shape::Parameters,
            0,
            json!({"op":"read","slot":0,"next":false}),
        ),
    )
}

fn recursive_definition(id: usize, body: Value) -> Value {
    let mut entry = definition(id, body);
    entry["parameterCount"] = json!(0);
    entry["recursive"] = json!(true);
    entry
}

#[test]
fn v2_forwarded_depth_reaches_enabled_and_snapshots() {
    let enters = |definition: Value, extra: Vec<Value>, actual: Value| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, 60);
        definitions.push(definition);
        definitions.extend(extra);
        summarized(evaluated(
            definitions,
            forwarded_root(Shape::Parameters, 0, actual),
            50_000,
        ))
    };
    let enabled = |steps, subscript| recursive_definition(60, enabled_body(steps, subscript));
    let lazy_function = json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1)]}}],"body":call(60, vec![], vec![])});
    let lazy_chain = (0..10)
        .map(|index| {
            let body = if index == 9 {
                literal(true)
            } else {
                call(61 + index + 1, vec![], vec![])
            };
            recursive_definition(61 + index, body)
        })
        .collect();
    assert_agreement(vec![
        (
            "subscript".into(),
            format!("{RECURSIVE_REFUSAL} work=127"),
            enters(
                enabled(5, Some(literal(false))),
                vec![],
                call(60, vec![], vec![]),
            ),
        ),
        (
            "step".into(),
            format!("{RECURSIVE_REFUSAL} work=127"),
            enters(enabled(10, None), vec![], call(60, vec![], vec![])),
        ),
        (
            "snapshot".into(),
            format!("{RECURSIVE_REFUSAL} work=125"),
            enters(
                recursive_definition(60, call(61, vec![], vec![])),
                lazy_chain,
                json!({"op":"at","target":lazy_function,"key":integer(1)}),
            ),
        ),
    ]);
}

#[test]
fn v2_enabled_subscripts_resolve_forwarded_parameters_without_depth() {
    let observed = |forwards: usize, steps: usize| {
        let (definitions, root) = forwarded_subscript(forwards, steps, false);
        summarized(evaluated(definitions, root, 50_000))
    };
    let stuttering =
        |forwards: usize, steps: usize| format!("false work={}", 3 * (forwards + 1) + steps + 1);
    assert_agreement(vec![
        (
            "10 forwards, 60 steps".into(),
            stuttering(10, 60),
            observed(10, 60),
        ),
        (
            "60 forwards, 131 steps".into(),
            stuttering(60, 131),
            observed(60, 131),
        ),
        (
            "60 forwards, 132 steps".into(),
            stuttering(60, 132),
            observed(60, 132),
        ),
        (
            "100 forwards, 60 steps".into(),
            stuttering(100, 60),
            observed(100, 60),
        ),
        (
            "100 forwards, 151 steps".into(),
            stuttering(100, 151),
            observed(100, 151),
        ),
        (
            "100 forwards, 152 steps".into(),
            DEPTH_REFUSAL.into(),
            without_work(observed(100, 152)),
        ),
    ]);
}

#[test]
fn v2_enabled_subscripts_keep_the_recursive_limit_for_forwarded_parameters() {
    let observed = |forwards: usize, steps: usize| {
        let (definitions, root) = forwarded_subscript(forwards, steps, true);
        without_work(summarized(evaluated(definitions, root, 50_000)))
    };
    assert_agreement(vec![
        (
            "40 forwards, 43 steps".into(),
            "false".into(),
            observed(40, 43),
        ),
        (
            "40 forwards, 44 steps".into(),
            RECURSIVE_REFUSAL.into(),
            observed(40, 44),
        ),
        (
            "45 forwards, 40 steps".into(),
            RECURSIVE_REFUSAL.into(),
            observed(45, 40),
        ),
    ]);
}

fn read_x() -> Value {
    json!({"op":"read","slot":0,"next":false})
}

fn checked(definitions: Vec<Value>, invariant: Value) -> Result<SafetyResult, crate::CoreError> {
    let mut input = program();
    input["definitions"] = Value::Array(definitions);
    input["invariants"][0]["expression"] = invariant;
    check(input)
}

fn walk_program(guard: Value, definitions: Vec<Value>) -> Value {
    let mut input = program();
    input["next"][0]["steps"] = json!([
        {"kind":"assign","slot":0,"value":{"op":"if",
            "condition":{"op":"lt","left":read_x(),"right":integer(4)},
            "consequent":{"op":"add","left":read_x(),"right":integer(1)},
            "alternative":integer(0)}},
        {"kind":"guard","expression":guard}
    ]);
    input["invariants"][0]["expression"] = literal(true);
    input["definitions"] = Value::Array(definitions);
    input
}

fn walked(result: Result<SafetyResult, crate::CoreError>) -> String {
    match result {
        Ok(result) => format!(
            "{} states={} generated={}",
            result.status, result.states, result.generated
        ),
        Err(error) => format!("error {}: {}", error.code, error.message),
    }
}

#[test]
fn v2_primed_forwarding_keeps_the_primed_values() {
    let observed = |forwards: usize, right: Value| {
        let guard = json!({"op":"eq",
            "left":{"op":"prime","argument":forwarded_root(Shape::Parameters, 0, read_x())},
            "right":right});
        walked(check(walk_program(
            guard,
            forwarding_chain(Shape::Parameters, 0, forwards),
        )))
    };
    let primed_terminal = || {
        forwarded_root(
            Shape::Parameters,
            0,
            json!({"op":"prime","argument":read_x()}),
        )
    };
    assert_agreement(vec![
        (
            "10 forwards, unprimed right side".into(),
            "complete states=1 generated=1".into(),
            observed(10, forwarded_root(Shape::Parameters, 0, read_x())),
        ),
        (
            "10 forwards".into(),
            "complete states=5 generated=6".into(),
            observed(10, primed_terminal()),
        ),
        (
            "150 forwards".into(),
            "complete states=5 generated=6".into(),
            observed(150, primed_terminal()),
        ),
    ]);
}

const STRING_FOLD_DIAGNOSTIC: &str = "error protocol: Unsupported TLA input: set fold order for strings requires TLC intern IDs absent from the IR";
const RECORD_FOLD_DIAGNOSTIC: &str = "error protocol: Unsupported TLA input: set fold order for records requires TLC field-name intern IDs absent from the IR";

fn text(value: &str) -> Value {
    json!({"op":"data","value":{"type":"string","value":value}})
}

fn element_record(value: i32) -> Value {
    json!({"op":"record","fields":[["a", integer(value)]]})
}

fn union_fold(collection: Value, element: Value) -> Value {
    json!({"op":"fold","accumulator":0,"order":"set-members",
        "initial":{"op":"set","values":[]},"collection":collection,
        "body":{"op":"cup","left":{"op":"bound","slot":0},"right":{"op":"set","values":[element]}}})
}

fn cardinality_at_least_zero(fold: Value) -> Value {
    json!({"op":"ge","left":{"op":"cardinality","argument":fold},"right":integer(0)})
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod argument_sets {
    use crate::ir::{Binding, Domain, Expression, Scalar};
    use crate::safety_expressions::{CallFrame, EvalContext};
    use crate::safety_values::Arena;
    use crate::safety_work::WorkBudget;
    use std::cell::Cell;

    thread_local! {
        static BUILT: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn count() {
        BUILT.set(BUILT.get() + 1);
    }

    fn singleton(element: Expression) -> Expression {
        mapped(element, Expression::Bound { slot: 0 })
    }

    fn mapped(element: Expression, body: Expression) -> Expression {
        Expression::FunctionIn {
            left: Box::new(Expression::Parameter { slot: 0 }),
            right: Box::new(Expression::MapSet {
                bounds: vec![Binding {
                    slot: 0,
                    tuple_size: None,
                    domain: Domain::Set {
                        values: vec![element],
                    },
                }],
                body: Box::new(body),
            }),
        }
    }

    fn check<'p>(
        expression: &'p Expression,
        argument: &'p Expression,
        pass: &'p [Expression],
        current: Scalar,
        arena: &mut Arena<'p>,
    ) -> Result<Scalar, &'static str> {
        let values = [current];
        let mut ctx = EvalContext::new(&values, &[]);
        let origin = CallFrame::new(std::slice::from_ref(argument), &[], ctx);
        ctx.frame = Some(&origin);
        let inner;
        if !pass.is_empty() {
            inner = CallFrame::new(pass, &[], ctx);
            ctx.frame = Some(&inner);
        }
        expression.eval(ctx, arena).map_err(|err| err.code)
    }

    #[test]
    fn repeated_arguments_avoid_rebuilding_sets_and_keep_forwarding_charges() {
        let expression = singleton(Expression::Parameter { slot: 0 });
        let one = Expression::Literal {
            value: Scalar::Int(1),
        };
        let truth = Expression::Literal {
            value: Scalar::Bool(true),
        };
        let pass = [Expression::Parameter { slot: 0 }];
        let parent = Arena::new(1024);
        let budget = WorkBudget::new(1024);
        let mut child = parent.fork(&budget);
        BUILT.set(0);
        for (arg, forwarded, total) in [
            (&one, false, 4),
            (&one, false, 7),
            (&one, false, 10),
            (&truth, false, 14),
            (&one, false, 17),
            (&one, true, 22),
            (&one, true, 27),
        ] {
            let route: &[Expression] = if forwarded { &pass } else { &[] };
            assert_eq!(
                check(&expression, arg, route, Scalar::Int(0), &mut child),
                Ok(Scalar::Bool(true))
            );
            assert_eq!(child.work, total);
        }
        assert!((1..7).contains(&BUILT.get()));
        child.consume(997).unwrap();
        assert_eq!(child.tick().unwrap_err().code, "budget");
        assert_eq!(budget.borrow(1), 0);
    }

    #[test]
    fn separate_comprehensions_keep_their_own_results_for_the_same_argument() {
        let identity = singleton(Expression::Parameter { slot: 0 });
        let constant = mapped(
            Expression::Parameter { slot: 0 },
            Expression::Literal {
                value: Scalar::Int(0),
            },
        );
        let one = Expression::Literal {
            value: Scalar::Int(1),
        };
        let parent = Arena::new(1024);
        let budget = WorkBudget::new(1024);
        let mut child = parent.fork(&budget);
        for total in [8, 14, 20] {
            BUILT.set(0);
            for (set, expected) in [(&identity, true), (&constant, false)] {
                assert_eq!(
                    check(set, &one, &[], Scalar::Int(0), &mut child),
                    Ok(Scalar::Bool(expected))
                );
            }
            assert_eq!(child.work, total);
        }
        assert_eq!(BUILT.get(), 0);
        child.consume(1004).unwrap();
        assert_eq!(child.tick().unwrap_err().code, "budget");
        assert_eq!(budget.borrow(1), 0);
    }

    #[test]
    fn the_same_argument_does_not_freeze_the_current_state() {
        let expression = singleton(Expression::Read {
            slot: 0,
            next: false,
        });
        let one = Expression::Literal {
            value: Scalar::Int(1),
        };
        let parent = Arena::new(1024);
        let budget = WorkBudget::new(1024);
        let mut child = parent.fork(&budget);
        for n in [1, 1, 1, 2, 1] {
            assert_eq!(
                check(&expression, &one, &[], Scalar::Int(n), &mut child),
                Ok(Scalar::Bool(n == 1))
            );
        }
        assert_eq!(child.work, 12);
    }

    #[test]
    fn reusing_a_set_preserves_the_evaluation_depth_limit() {
        let expression = singleton(Expression::Parameter { slot: 0 });
        let arguments = [Expression::Literal {
            value: Scalar::Int(1),
        }];
        let parent = Arena::new(1024);
        let budget = WorkBudget::new(1024);
        let mut child = parent.fork(&budget);
        let mut evaluate = |depth| {
            let mut ctx = EvalContext::new(&[], &[]);
            ctx.evaluation_depth = depth;
            let frame = CallFrame::new(&arguments, &[], ctx);
            ctx.frame = Some(&frame);
            expression.eval(ctx, &mut child).map_err(|err| err.message)
        };
        assert_eq!(evaluate(250), Ok(Scalar::Bool(true)));
        assert_eq!(evaluate(250), Ok(Scalar::Bool(true)));
        BUILT.set(0);
        assert_eq!(evaluate(250), Ok(Scalar::Bool(true)));
        assert_eq!(BUILT.get(), 0);
        assert_eq!(
            evaluate(251),
            Err("Safety evaluation nesting exceeds 256".into())
        );
        assert_eq!(evaluate(250), Ok(Scalar::Bool(true)));
    }

    #[test]
    fn union_with_nested_calls_keeps_work_at_each_depth() {
        use super::{call, definition, integer, program};
        use serde_json::json;
        use std::sync::Arc;

        let mut input = program();
        let mut closed = definition(1, json!({"op":"set","values":[integer(1)]}));
        closed["parameterCount"] = json!(0);
        input["definitions"].as_array_mut().unwrap().push(closed);
        let model: crate::SafetyProgram = serde_json::from_value(input).unwrap();
        let nested = call(0, vec![call(1, vec![], vec![])], vec![]);
        let expression = Expression::FunctionIn {
            left: Box::new(Expression::Parameter { slot: 0 }),
            right: Box::new(Expression::Union {
                argument: Box::new(Expression::MapSet {
                    bounds: vec![Binding {
                        slot: 0,
                        tuple_size: None,
                        domain: Domain::Set {
                            values: vec![Expression::Parameter { slot: 0 }],
                        },
                    }],
                    body: Box::new(serde_json::from_value(nested).unwrap()),
                }),
            }),
        };
        let args = [Expression::Literal {
            value: Scalar::Int(1),
        }];
        let mut parent = Arena::new(1024);
        parent.definitions = model.definitions.as_deref().unwrap();
        parent.metadata = Some(Arc::new(
            crate::safety_definitions::validate_program(&model).unwrap(),
        ));
        let run = |limit, reuse: bool| {
            let budget = WorkBudget::new(limit);
            let mut worker = parent.fork(&budget);
            BUILT.set(0);
            let mut trace = vec![];
            for depth in [3, 3, 3, 3, 15, 15, 15, 15, 3, 3, 3] {
                if !reuse {
                    worker.repeat_sets = Default::default();
                }
                let mut ctx = EvalContext::new(&[], &[]);
                ctx.evaluation_depth = depth;
                let frame = CallFrame::new(&args, &[], ctx);
                ctx.frame = Some(&frame);
                let value = expression.eval(ctx, &mut worker).map_err(|err| err.code);
                trace.push((value, worker.work));
                if value.is_err() {
                    break;
                }
            }
            (trace, BUILT.get())
        };
        let (reference, built) = run(1024, false);
        assert_eq!(reference.len(), 11);
        assert!(reference.iter().all(|(v, _)| *v == Ok(Scalar::Bool(true))));
        let (cached, fewer) = run(1024, true);
        assert_eq!(cached, reference);
        assert!(fewer < built);
        for limit in 1..=reference.last().unwrap().1 {
            assert_eq!(run(limit, true).0, run(limit, false).0, "limit {limit}");
        }
    }

    #[test]
    fn a_repeated_argument_still_needs_the_full_set_cost() {
        let expression = singleton(Expression::Parameter { slot: 0 });
        let one = Expression::Literal {
            value: Scalar::Int(1),
        };
        for limit in [7, 8, 9, 10, 11, 256, 257, 258, 4095, 4096, 4097] {
            let parent = Arena::new(limit);
            let budget = WorkBudget::new(limit);
            let mut child = parent.fork(&budget);
            for total in [4, 7, 10] {
                let value = check(&expression, &one, &[], Scalar::Int(0), &mut child);
                assert_eq!(
                    value,
                    if limit < total {
                        Err("budget")
                    } else {
                        Ok(Scalar::Bool(true))
                    }
                );
                assert_eq!(child.work, limit.min(total));
            }
            child.consume(limit.saturating_sub(10) as usize).unwrap();
            assert_eq!(child.tick().unwrap_err().code, "budget");
            assert_eq!(budget.borrow(1), 0);
        }
    }
}

fn forwarded_element(first: usize, slot: usize) -> Value {
    call(first, vec![json!({"op":"bound","slot":slot})], vec![])
}

#[test]
fn v2_fold_bodies_resolve_forwarded_elements_without_depth() {
    let observed = |forwards: usize| {
        walked(checked(
            forwarding_chain(Shape::Parameters, 0, forwards),
            cardinality_at_least_zero(union_fold(
                json!({"op":"set","values":[text("a"), text("b")]}),
                forwarded_element(0, 1),
            )),
        ))
    };
    assert_agreement(vec![
        (
            "5 forwards".into(),
            "complete states=1 generated=2".into(),
            observed(5),
        ),
        (
            "200 forwards".into(),
            "complete states=1 generated=2".into(),
            observed(200),
        ),
        (
            "300 forwards".into(),
            STRING_FOLD_DIAGNOSTIC.into(),
            observed(300),
        ),
    ]);
}

#[test]
fn v2_fold_rewrites_follow_the_first_refusal_after_forwarding() {
    let observed = |first: usize, second: usize| {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, first);
        definitions.extend(forwarding_chain(Shape::Parameters, first, second));
        let strings = json!({"op":"set","values":[text("a"), text("b")]});
        let records = json!({"op":"set","values":[element_record(1), element_record(2)]});
        let invariant = json!({"op":"if",
            "condition":{"op":"eq","left":read_x(),"right":integer(0)},
            "consequent":cardinality_at_least_zero(union_fold(strings.clone(), forwarded_element(0, 1))),
            "alternative":{"op":"if",
                "condition":{"op":"eq","left":read_x(),"right":integer(1)},
                "consequent":cardinality_at_least_zero(union_fold(records, forwarded_element(first, 1))),
                "alternative":cardinality_at_least_zero(union_fold(strings, json!({"op":"div","left":integer(1),"right":{"op":"mul","left":integer(0),"right":{"op":"cardinality","argument":{"op":"set","values":[{"op":"bound","slot":1}]}}}})))}});
        let mut input = program();
        input["next"][0]["steps"] = json!([
            {"kind":"assign","slot":0,"value":{"op":"if",
                "condition":{"op":"lt","left":read_x(),"right":integer(2)},
                "consequent":{"op":"add","left":read_x(),"right":integer(1)},
                "alternative":integer(2)}}
        ]);
        input["definitions"] = Value::Array(definitions);
        input["invariants"][0]["expression"] = invariant;
        walked(check(input))
    };
    assert_agreement(vec![
        (
            "5 and 6 forwards: state 2 divides by zero".into(),
            STRING_FOLD_DIAGNOSTIC.into(),
            observed(5, 6),
        ),
        (
            "5 and 300 forwards: state 1 reaches the limit".into(),
            RECORD_FOLD_DIAGNOSTIC.into(),
            observed(5, 300),
        ),
        (
            "200 and 300 forwards: state 0 passes, state 1 reaches the limit".into(),
            RECORD_FOLD_DIAGNOSTIC.into(),
            observed(200, 300),
        ),
    ]);
}

#[test]
fn v2_fold_rewrites_skip_folds_without_a_replacement() {
    let observed = |forwards: usize| {
        let inner = json!({"op":"fold","accumulator":2,"order":"sequence-left",
            "initial":literal(true),
            "collection":{"op":"tuple","values":[{"op":"bound","slot":1}]},
            "body":forwarded_element(0, 3)});
        let outer = json!({"op":"fold","accumulator":0,"order":"set-members",
            "initial":{"op":"set","values":[]},
            "collection":{"op":"set","values":[text("a"), text("b")]},
            "body":{"op":"cup","left":{"op":"bound","slot":0},"right":{"op":"set","values":[inner]}}});
        walked(checked(
            forwarding_chain(Shape::Parameters, 0, forwards),
            cardinality_at_least_zero(outer),
        ))
    };
    assert_agreement(vec![
        (
            "5 forwards".into(),
            "complete states=1 generated=2".into(),
            observed(5),
        ),
        (
            "200 forwards".into(),
            "complete states=1 generated=2".into(),
            observed(200),
        ),
        (
            "300 forwards".into(),
            STRING_FOLD_DIAGNOSTIC.into(),
            observed(300),
        ),
    ]);
}

#[test]
fn v2_forwarding_errors_keep_their_messages_and_work() {
    let unreadable = {
        let mut definitions = forwarding_chain(Shape::Parameters, 0, 40);
        definitions[10]["body"]["arguments"][0]["slot"] = json!(5);
        summarized(evaluated(
            definitions,
            forwarded_root(Shape::Parameters, 0, literal(true)),
            2000,
        ))
    };
    let outside_a_frame = summarized(evaluated(
        forwarding_chain(Shape::Parameters, 0, 40),
        forwarded_root(Shape::Parameters, 0, lexical(false)),
        2000,
    ));
    assert_agreement(vec![
        (
            "unreadable slot 29 hops away".into(),
            "error protocol: Invalid lexical reference work=69".into(),
            unreadable,
        ),
        (
            "forwarded argument outside any frame".into(),
            "error protocol: Missing lexical call frame work=80".into(),
            outside_a_frame,
        ),
    ]);
}

#[test]
fn v2_forwarded_bound_and_old_keep_their_lexical_values() {
    let quantified = checked(
        forwarding_chain(Shape::Parameters, 0, 5),
        json!({"op":"forall","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1), integer(2)]}}],
            "body":{"op":"ge","left":call(0, vec![json!({"op":"bound","slot":0})], vec![]),"right":integer(1)}}),
    );
    let excepted = checked(
        forwarding_chain(Shape::Captures, 0, 5),
        json!({"op":"eq",
            "left":{"op":"update","target":{"op":"tuple","values":[integer(7)]},
                "updates":[{"path":[integer(1)],"value":forwarded_root(Shape::Captures, 0, json!({"op":"old"}))}]},
            "right":{"op":"tuple","values":[integer(7)]}}),
    );
    assert_agreement(vec![
        (
            "quantified variable".into(),
            "complete states=1 generated=2".into(),
            walked(quantified),
        ),
        (
            "EXCEPT old value".into(),
            "complete states=1 generated=2".into(),
            walked(excepted),
        ),
    ]);
}

#[test]
fn v1_enabled_subscripts_at_256_skip_the_depth_check() {
    use crate::ir::{Branch, Expression, Scalar, Step};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;

    let mut steps = vec![Step::Assign {
        slot: 0,
        value: Expression::Read {
            slot: 0,
            next: false,
        },
    }];
    steps.extend((0..254).map(|_| Step::Guard {
        expression: Expression::Literal {
            value: Scalar::Bool(true),
        },
    }));
    let expression = Expression::Enabled {
        branches: vec![Branch {
            name: "Longest".into(),
            steps,
        }],
        subscript: Some(Box::new(Expression::Read {
            slot: 0,
            next: false,
        })),
    };
    assert_eq!(
        expression
            .eval(
                EvalContext::new(&[Scalar::Int(0)], &[]),
                &mut Arena::new(10_000)
            )
            .unwrap(),
        Scalar::Bool(false)
    );
}

pub(crate) mod repeated_successors {
    use super::{binary, integer, program};
    use crate::SafetyProgram;
    use crate::ir::SafetyBounds;
    use serde_json::{Value, json};
    use std::cell::Cell;

    thread_local! {
        static SUMS: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn count() {
        add(1);
    }

    /// Moves the additions evaluated on a worker to the thread of the test.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take() -> usize {
        SUMS.replace(0)
    }

    pub(crate) fn add(sums: usize) {
        SUMS.set(SUMS.get() + sums);
    }

    fn bounds(max_work: u64) -> SafetyBounds {
        SafetyBounds {
            max_work,
            max_depth: 8,
            max_states: 16,
            max_temporal_nodes: None,
        }
    }

    fn read(slot: usize) -> Value {
        json!({"op":"read","slot":slot,"next":false})
    }

    fn pairs(filtered: bool, tail: Value) -> Value {
        let mut spec = program();
        spec["variables"] = json!(["a", "b"]);
        spec["invariants"] = json!([]);
        spec["checkDeadlock"] = json!(true);
        let start = |name: &str, a: i32, b: i32| {
            json!({"name":name, "steps":[
                {"kind":"assign","slot":0,"value":integer(a)},
                {"kind":"assign","slot":1,"value":integer(b)}
            ]})
        };
        spec["initial"] = json!([
            start("First", 1, 0),
            start("Second", 1, 1),
            start("Third", 2, 1)
        ]);
        let mut steps = vec![];
        if filtered {
            let bound = json!({"op":"bound","slot":0});
            steps.push(json!({"kind":"bind","slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(2)}}));
            steps.push(json!({"kind":"guard","expression":binary("lt",bound,integer(2))}));
        }
        steps.push(json!({"kind":"assign","slot":0,"value":binary("add",read(0),integer(0))}));
        steps.push(json!({"kind":"assign","slot":1,"value":tail}));
        spec["next"] = json!([{"name":"Step","steps":steps}]);
        spec
    }

    #[test]
    fn repeated_outputs_keep_their_multiplicity_and_reach_the_fourth_state() {
        for (filtered, generated, work) in [(false, 7, 21), (true, 11, 49)] {
            let input: SafetyProgram = serde_json::from_value(pairs(filtered, integer(0))).unwrap();
            SUMS.set(0);
            let result = input.check(bounds(64)).unwrap();
            assert_eq!(result.status, "complete");
            assert_eq!(
                (result.states, result.generated, result.depth, result.work),
                (4, generated, 1, work)
            );
            assert_eq!(SUMS.get(), 2);
            SUMS.set(0);
            assert_eq!(
                input.check_with_coverage(bounds(64)).unwrap().result,
                result
            );
            assert_eq!(SUMS.get(), if filtered { 8 } else { 4 });
        }
    }

    #[test]
    fn a_second_read_keeps_all_three_parent_states_distinct() {
        let input: SafetyProgram = serde_json::from_value(pairs(false, read(1))).unwrap();
        SUMS.set(0);
        let result = input.check(bounds(64)).unwrap();
        assert_eq!(result.status, "complete");
        assert_eq!(
            (result.states, result.generated, result.depth, result.work),
            (3, 6, 0, 18)
        );
        assert_eq!(SUMS.get(), 3);
    }

    #[test]
    fn each_work_cutoff_and_the_state_and_depth_limits_match_exhaustive_visits() {
        for filtered in [false, true] {
            let input: SafetyProgram = serde_json::from_value(pairs(filtered, integer(0))).unwrap();
            for limits in (1..=50).map(bounds).chain([
                SafetyBounds {
                    max_states: 3,
                    ..bounds(64)
                },
                SafetyBounds {
                    max_depth: 0,
                    ..bounds(64)
                },
            ]) {
                assert_eq!(
                    input.check(limits).unwrap(),
                    input.check_with_coverage(limits).unwrap().result,
                    "{filtered} {limits:?}"
                );
            }
        }
    }

    #[test]
    fn the_counterexample_uses_the_parent_that_first_reaches_the_bad_state() {
        let mut spec = pairs(false, integer(0));
        let property = binary(
            "or",
            binary("eq", read(0), integer(1)),
            binary("eq", read(1), integer(1)),
        );
        spec["invariants"] = json!([{"name":"AtLeastOne","expression":property}]);
        let input: SafetyProgram = serde_json::from_value(spec).unwrap();
        let result = input.check(bounds(64)).unwrap();
        assert_eq!(result.status, "invariant-violation");
        assert_eq!((result.states, result.generated, result.depth), (4, 6, 1));
        assert_eq!(
            result,
            input.check_with_coverage(bounds(64)).unwrap().result
        );
        let violation = result.violation.unwrap();
        assert_eq!(violation.name, "AtLeastOne");
        assert_eq!(violation.trace.len(), 2);
        assert_eq!(violation.trace[0].action, None);
        assert_eq!(violation.trace[1].action.as_deref(), Some("Step"));
        for (row, y) in violation.trace.iter().zip([1, 0]) {
            assert_eq!(
                serde_json::to_value(&row.values).unwrap(),
                json!([integer(2)["value"], integer(y)["value"]])
            );
        }
    }

    fn overlapping_calls() -> Value {
        let mut spec = pairs(false, integer(0));
        let step = |name: &str, start: i32| {
            json!({"name":name,"steps":[
                {"kind":"bind","slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(0)}},
                {"kind":"guard","expression":binary("eq",json!({"op":"bound","slot":0}),integer(0))},
                {"kind":"bind","slot":1,"domain":{"kind":"range","lower":integer(start),"upper":integer(1)}},
                {"kind":"call","definition":0,"arguments":[{"op":"bound","slot":1}],"captures":[]}
            ]})
        };
        spec["definitions"] = json!([{
            "id":0,"parameterCount":1,"captureCount":0,"localScope":0,"bodyKind":"action",
            "body":[{"name":"Apply","steps":[
                {"kind":"assign","slot":0,"value":binary("add",read(0),integer(0))},
                {"kind":"assign","slot":1,"value":{"op":"parameter","slot":0}}
            ]}]
        }]);
        spec["next"] = json!([step("One", 1), step("Both", 0)]);
        spec
    }

    #[test]
    fn overlapping_calls_share_only_the_same_argument_and_parent_read() {
        let input: SafetyProgram = serde_json::from_value(overlapping_calls()).unwrap();
        SUMS.set(0);
        let exhaustive = input.check_with_coverage(bounds(512)).unwrap().result;
        assert_eq!(SUMS.get(), 12);
        SUMS.set(0);
        let result = input.check(bounds(512)).unwrap();
        assert_eq!(result.status, "complete");
        assert_eq!(
            (result.states, result.generated, result.depth),
            (4, 15, 1),
            "reachable pairs"
        );
        assert_eq!(result, exhaustive);
        assert_eq!(SUMS.get(), 4, "distinct inputs");
    }

    #[test]
    fn overlapping_calls_preserve_every_prefix_and_the_failing_action() {
        let mut spec = overlapping_calls();
        let input: SafetyProgram = serde_json::from_value(spec.clone()).unwrap();
        let full = input.check_with_coverage(bounds(512)).unwrap().result;
        assert_eq!(full.status, "complete");
        assert!((1..=512).contains(&full.work));
        for limit in 1..=full.work {
            let expected = input.check_with_coverage(bounds(limit)).unwrap().result;
            assert_eq!(input.check(bounds(limit)).unwrap(), expected, "{limit}");
        }
        let property = binary(
            "or",
            binary("eq", read(0), integer(1)),
            binary("eq", read(1), integer(1)),
        );
        spec["invariants"] = json!([{"name":"OnePresent","expression":property}]);
        let input: SafetyProgram = serde_json::from_value(spec).unwrap();
        let result = input.check(bounds(512)).unwrap();
        assert_eq!(result.status, "invariant-violation");
        assert_eq!((result.states, result.generated, result.depth), (4, 11, 1));
        assert_eq!(
            result,
            input.check_with_coverage(bounds(512)).unwrap().result
        );
        let violation = result.violation.unwrap();
        assert_eq!(violation.name, "OnePresent");
        assert_eq!(violation.trace.len(), 2);
        assert_eq!(violation.trace[0].action, None);
        assert_eq!(violation.trace[1].action.as_deref(), Some("Both"));
        for (row, y) in violation.trace.iter().zip([1, 0]) {
            assert_eq!(
                serde_json::to_value(&row.values).unwrap(),
                json!([integer(2)["value"], integer(y)["value"]])
            );
        }
    }
}

fn definition_with(id: usize, parameters: usize, captures: usize, body: Value) -> Value {
    json!({"id":id,"parameterCount":parameters,"captureCount":captures,"bodyKind":"expression","localScope":0,"body":body})
}

fn parameter(slot: usize) -> Value {
    json!({"op":"parameter","slot":slot})
}

fn binary(op: &str, left: Value, right: Value) -> Value {
    json!({"op":op,"left":left,"right":right})
}

fn evaluated_with_metadata(
    definitions: Vec<Value>,
    expression: Value,
    maximum: u64,
) -> (Result<crate::ir::Scalar, crate::CoreError>, u64) {
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;
    use std::sync::Arc;

    std::thread::Builder::new()
        .stack_size(REQUIRED_STACK)
        .spawn(move || {
            let mut input = program();
            input["definitions"] = Value::Array(definitions);
            let program: SafetyProgram = serde_json::from_value(input).unwrap();
            let metadata = Arc::new(crate::safety_definitions::validate_program(&program).unwrap());
            let expression: crate::ir::Expression = serde_json::from_value(expression).unwrap();
            let mut arena = Arena::new(maximum);
            arena.definitions = program.definitions.as_deref().unwrap();
            arena.metadata = Some(metadata);
            let result = expression.eval(
                EvalContext::new(&[crate::ir::Scalar::Int(0)], &[]),
                &mut arena,
            );
            (result, arena.work)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn evaluated_in_state(
    definitions: Vec<Value>,
    expression: Value,
    current: i32,
    next: i32,
    maximum: u64,
) -> (Result<crate::ir::Scalar, crate::CoreError>, u64) {
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;

    std::thread::Builder::new()
        .stack_size(REQUIRED_STACK)
        .spawn(move || {
            let definitions: Vec<crate::ir::Definition> =
                serde_json::from_value(Value::Array(definitions)).unwrap();
            let expression: crate::ir::Expression = serde_json::from_value(expression).unwrap();
            let mut arena = Arena::new(maximum);
            arena.definitions = &definitions;
            let result = expression.eval(
                EvalContext::new(
                    &[crate::ir::Scalar::Int(current)],
                    &[Some(crate::ir::Scalar::Int(next))],
                ),
                &mut arena,
            );
            (result, arena.work)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn assert_budget_ladder(
    run: &dyn Fn(u64) -> (Result<crate::ir::Scalar, crate::CoreError>, u64),
    exhausted_at: u64,
    expected: crate::ir::Scalar,
    expected_work: u64,
) {
    let mut found = Vec::new();
    for maximum in [exhausted_at, exhausted_at + 1, exhausted_at + 2] {
        let (result, work) = run(maximum);
        if maximum == exhausted_at {
            match result {
                Err(error) if error.code == "budget" && work == maximum => {}
                other => found.push(format!(
                    "maxWork {maximum}: expected budget exhaustion at {maximum}, observed {:?} work={work}",
                    other.map_err(|error| error.code)
                )),
            }
        } else if result.as_ref().ok() != Some(&expected) || work != expected_work {
            found.push(format!(
                "maxWork {maximum}: expected {expected:?} work={expected_work}, observed {:?} work={work}",
                result.map_err(|error| error.code)
            ));
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn v2_repeated_parameter_reads_reuse_the_argument_value() {
    let definitions = vec![
        definition(0, parameter(0)),
        definition(1, binary("and", parameter(0), parameter(0))),
    ];
    let expression = call(1, vec![call(0, vec![literal(true)], vec![])], vec![]);
    assert_budget_ladder(
        &|maximum| evaluated(definitions.clone(), expression.clone(), maximum),
        4,
        crate::ir::Scalar::Bool(true),
        5,
    );
}

#[test]
fn v2_repeated_argumentless_calls_evaluate_again_for_each_call() {
    let definitions = vec![
        definition_with(0, 0, 0, literal(true)),
        definition_with(
            1,
            0,
            0,
            binary("and", call(0, vec![], vec![]), call(0, vec![], vec![])),
        ),
        definition_with(
            2,
            0,
            0,
            binary("and", call(1, vec![], vec![]), call(1, vec![], vec![])),
        ),
    ];
    let expression = call(2, vec![], vec![]);
    assert_budget_ladder(
        &|maximum| evaluated(definitions.clone(), expression.clone(), maximum),
        6,
        crate::ir::Scalar::Bool(true),
        7,
    );
}

#[test]
fn v2_forwarded_argument_reaches_the_origin_value_through_each_hop() {
    let definitions = vec![
        definition(0, parameter(0)),
        definition(
            1,
            binary(
                "add",
                call(0, vec![parameter(0)], vec![]),
                call(0, vec![parameter(0)], vec![]),
            ),
        ),
    ];
    let expression = call(1, vec![call(0, vec![integer(1)], vec![])], vec![]);
    assert_budget_ladder(
        &|maximum| evaluated(definitions.clone(), expression.clone(), maximum),
        8,
        crate::ir::Scalar::Int(2),
        9,
    );
}

#[test]
fn v2_repeated_record_field_reads_reuse_the_function_view() {
    let record = json!({"op":"record","fields":[["a", integer(1)],["b", integer(2)]]});
    let definitions = vec![definition(
        0,
        binary(
            "add",
            json!({"op":"at","target":parameter(0),"key":text("a")}),
            json!({"op":"at","target":parameter(0),"key":text("b")}),
        ),
    )];
    let expression = call(0, vec![record], vec![]);
    assert_budget_ladder(
        &|maximum| evaluated_with_metadata(definitions.clone(), expression.clone(), maximum),
        6,
        crate::ir::Scalar::Int(3),
        7,
    );
}

fn empty_head() -> Value {
    json!({"op":"head","argument":{"op":"tuple","values":[]}})
}

#[test]
fn v2_unused_and_forwarded_arguments_stay_unevaluated() {
    let definitions = vec![
        definition(0, parameter(0)),
        definition_with(1, 2, 0, binary("add", parameter(0), parameter(0))),
        definition(
            2,
            call(
                1,
                vec![call(0, vec![integer(1)], vec![]), parameter(0)],
                vec![],
            ),
        ),
    ];
    let expression = call(2, vec![empty_head()], vec![]);
    assert_budget_ladder(
        &|maximum| evaluated(definitions.clone(), expression.clone(), maximum),
        5,
        crate::ir::Scalar::Int(2),
        6,
    );
}

#[test]
fn v2_argument_errors_keep_their_message_after_reused_values() {
    let definitions = vec![
        definition(0, parameter(0)),
        definition_with(
            1,
            2,
            0,
            binary(
                "add",
                binary("add", parameter(0), parameter(0)),
                parameter(1),
            ),
        ),
    ];
    let expression = call(
        1,
        vec![call(0, vec![integer(1)], vec![]), empty_head()],
        vec![],
    );
    let (result, work) = evaluated(definitions, expression, 1000);
    let error = result.unwrap_err();
    assert_eq!(error.code, "protocol");
    assert!(
        error.message.contains("Head of an empty sequence"),
        "{}",
        error.message
    );
    assert_eq!(work, 7);
}

fn set_of(count: i32) -> Value {
    json!({"op":"set","values":(1..=count).map(integer).collect::<Vec<_>>()})
}

#[test]
fn v2_value_size_cap_sits_between_256_and_257_nodes() {
    let definitions = vec![definition(
        0,
        binary(
            "add",
            json!({"op":"cardinality","argument":parameter(0)}),
            json!({"op":"cardinality","argument":parameter(0)}),
        ),
    )];
    let work_of = |elements: i32| {
        let (result, work) = evaluated(
            definitions.clone(),
            call(0, vec![set_of(elements)], vec![]),
            1_000_000,
        );
        assert_eq!(result.unwrap(), crate::ir::Scalar::Int(2 * elements));
        work
    };
    let found: Vec<String> = [(255, 259u64), (256, 516u64), (65_536, 131_076u64)]
        .into_iter()
        .filter_map(|(elements, expected)| {
            let observed = work_of(elements);
            (observed != expected).then(|| {
                format!("{elements} elements: expected work {expected}, observed {observed}")
            })
        })
        .collect();
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

const FUNCTION_VIEW_BEFORE_256: u64 = 387;
const FUNCTION_VIEW_BEFORE_257: u64 = 389;

fn record_with_last_field(last: Value) -> Value {
    let mut fields: Vec<Value> = (1..=126)
        .map(|index| json!([format!("k{index}"), integer(index)]))
        .collect();
    fields.push(json!(["k127", last]));
    json!({"op":"record","fields":fields})
}

#[test]
fn v2_function_view_size_cap_sits_between_256_and_257_nodes() {
    let definitions = vec![definition(
        0,
        binary(
            "add",
            json!({"op":"at","target":parameter(0),"key":text("k1")}),
            json!({"op":"at","target":parameter(0),"key":text("k1")}),
        ),
    )];
    let work_of = |last: Value| {
        let (result, work) = evaluated_with_metadata(
            definitions.clone(),
            call(0, vec![record_with_last_field(last)], vec![]),
            1_000_000,
        );
        assert_eq!(result.unwrap(), crate::ir::Scalar::Int(2));
        work
    };
    let one_element = json!({"op":"set","values":[integer(1)]});
    let two_elements = json!({"op":"set","values":[integer(1), integer(2)]});
    let found: Vec<String> = [
        ("256 nodes", one_element, FUNCTION_VIEW_BEFORE_256 - 128),
        ("257 nodes", two_elements, FUNCTION_VIEW_BEFORE_257),
    ]
    .into_iter()
    .filter_map(|(label, last, expected)| {
        let observed = work_of(last);
        (observed != expected)
            .then(|| format!("{label}: expected work {expected}, observed {observed}"))
    })
    .collect();
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

fn two_element_set(first: i32) -> Value {
    json!({"op":"set","values":[integer(first), integer(first + 1)]})
}

fn size_cap_differences(
    body: Value,
    cases: Vec<(String, Value, crate::ir::Scalar, u64)>,
) -> Vec<String> {
    let definitions = vec![definition(0, body)];
    cases
        .into_iter()
        .filter_map(|(label, argument, expected_result, expected_work)| {
            let (result, observed) = evaluated(
                definitions.clone(),
                call(0, vec![argument], vec![]),
                1_000_000,
            );
            match result {
                Ok(value) if value == expected_result && observed == expected_work => None,
                Ok(value) => Some(format!(
                    "{label}: expected {expected_result:?} with work {expected_work}, observed {value:?} with work {observed}"
                )),
                Err(error) => Some(format!("{label}: unexpected error {}", error.message)),
            }
        })
        .collect()
}

#[test]
fn v2_value_size_cap_counts_function_keys_and_values_between_255_and_257_nodes() {
    let body = binary(
        "add",
        json!({"op":"len","argument":parameter(0)}),
        json!({"op":"len","argument":parameter(0)}),
    );
    let tuple_of =
        |count: i32| json!({"op":"tuple","values":(1..=count).map(integer).collect::<Vec<_>>()});
    let found = size_cap_differences(
        body,
        vec![
            (
                "127 integers (255 nodes)".into(),
                tuple_of(127),
                crate::ir::Scalar::Int(254),
                131,
            ),
            (
                "128 integers (257 nodes)".into(),
                tuple_of(128),
                crate::ir::Scalar::Int(256),
                260,
            ),
        ],
    );
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn v2_value_size_cap_counts_set_children_between_256_and_259_nodes() {
    let body = binary(
        "add",
        json!({"op":"cardinality","argument":parameter(0)}),
        json!({"op":"cardinality","argument":parameter(0)}),
    );
    let set_of_pairs = |count: i32| json!({"op":"set","values":(1..=count).map(two_element_set).collect::<Vec<_>>()});
    let found = size_cap_differences(
        body,
        vec![
            (
                "85 pairs (256 nodes)".into(),
                set_of_pairs(85),
                crate::ir::Scalar::Int(170),
                344,
            ),
            (
                "86 pairs (259 nodes)".into(),
                set_of_pairs(86),
                crate::ir::Scalar::Int(172),
                606,
            ),
        ],
    );
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn v2_value_size_cap_counts_tuple_children_between_253_and_257_nodes() {
    let body = binary(
        "add",
        json!({"op":"len","argument":parameter(0)}),
        json!({"op":"len","argument":parameter(0)}),
    );
    let tuple_of_pairs = |count: i32| json!({"op":"tuple","values":(1..=count).map(two_element_set).collect::<Vec<_>>()});
    let found = size_cap_differences(
        body,
        vec![
            (
                "63 pairs (253 nodes)".into(),
                tuple_of_pairs(63),
                crate::ir::Scalar::Int(126),
                256,
            ),
            (
                "64 pairs (257 nodes)".into(),
                tuple_of_pairs(64),
                crate::ir::Scalar::Int(128),
                452,
            ),
        ],
    );
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

const PACKED_FUNCTION_BEFORE_63: u64 = 445;
const PACKED_FUNCTION_BEFORE_64: u64 = 452;

#[test]
fn v2_value_size_cap_counts_reference_keys_of_a_packed_function_between_253_and_257_nodes() {
    let body = binary("eq", parameter(0), parameter(0));
    let function_over_pairs = |count: i32| json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":(1..=count).map(two_element_set).collect::<Vec<_>>()}}],"body":literal(true)});
    let found = size_cap_differences(
        body,
        vec![
            (
                "63 pair keys (253 nodes)".into(),
                function_over_pairs(63),
                crate::ir::Scalar::Bool(true),
                PACKED_FUNCTION_BEFORE_63 - 3 * 63,
            ),
            (
                "64 pair keys (257 nodes)".into(),
                function_over_pairs(64),
                crate::ir::Scalar::Bool(true),
                PACKED_FUNCTION_BEFORE_64,
            ),
        ],
    );
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn v2_prime_reads_never_reuse_a_value_recorded_outside_prime() {
    let definitions = vec![definition(0, parameter(0))];
    let frame_with_prime = frame(
        vec![call(
            0,
            vec![json!({"op":"read","slot":0,"next":false})],
            vec![],
        )],
        vec![],
        binary(
            "add",
            parameter(0),
            json!({"op":"prime","argument":parameter(0)}),
        ),
    );
    let (result, work) = evaluated_in_state(definitions, frame_with_prime, 1, 5, 1000);
    assert_eq!(result.unwrap(), crate::ir::Scalar::Int(6));
    assert_eq!(work, 7);
}

#[test]
fn v2_enabled_branch_reads_never_reuse_the_value_recorded_outside() {
    let definitions = vec![definition(0, parameter(0))];
    let outer = binary("eq", parameter(0), integer(1));
    let inner = binary(
        "and",
        binary("eq", parameter(0), integer(1)),
        binary("eq", parameter(0), integer(1)),
    );
    let enabled = json!({"op":"enabled","branches":[{"name":"B","steps":[{"kind":"guard","expression":inner}]}]});
    let with_enabled = frame(
        vec![call(
            0,
            vec![json!({"op":"read","slot":0,"next":false})],
            vec![],
        )],
        vec![],
        binary("and", outer.clone(), enabled),
    );
    let literal_guards = json!({"op":"enabled","branches":[{"name":"B","steps":[{"kind":"guard","expression":binary(
        "and",
        binary("eq", integer(1), integer(1)),
        binary("eq", integer(1), integer(1)),
    )}]}]});
    let without_reads = frame(
        vec![call(
            0,
            vec![json!({"op":"read","slot":0,"next":false})],
            vec![],
        )],
        vec![],
        binary("and", outer, literal_guards),
    );
    let (reference, reference_work) =
        evaluated_in_state(definitions.clone(), without_reads, 1, 5, 1000);
    assert_eq!(reference.unwrap(), crate::ir::Scalar::Bool(true));
    let (result, work) = evaluated_in_state(definitions, with_enabled, 1, 5, 1000);
    assert_eq!(result.unwrap(), crate::ir::Scalar::Bool(true));
    assert_eq!(work - reference_work, 6);
}

#[test]
fn v2_argumentless_calls_with_other_captures_or_old_values_keep_their_own_value() {
    let definitions = vec![definition_with(0, 0, 1, json!({"op":"capture","slot":0}))];
    let d = |capture: Value| call(0, vec![], vec![capture]);
    let pair = json!({"op":"tuple","values":[d(integer(1)), d(integer(2))]});
    let by_expression = frame(
        vec![],
        vec![],
        binary(
            "eq",
            pair,
            json!({"op":"tuple","values":[integer(1), integer(2)]}),
        ),
    );
    let old = json!({"op":"old"});
    let update = json!({"op":"update","target":{"op":"tuple","values":[integer(10), integer(20)]},"updates":[
        {"path":[integer(1)],"value":binary("add", d(old.clone()), d(old.clone()))},
        {"path":[integer(2)],"value":binary("add", d(old.clone()), d(old))}
    ]});
    let by_old = frame(
        vec![],
        vec![],
        binary(
            "eq",
            update,
            json!({"op":"tuple","values":[integer(20), integer(40)]}),
        ),
    );
    let nested = frame(
        vec![],
        vec![],
        binary(
            "eq",
            json!({"op":"tuple","values":[
                d(binary("add", integer(1), d(integer(1)))),
                d(integer(1))
            ]}),
            json!({"op":"tuple","values":[integer(2), integer(1)]}),
        ),
    );
    let found: Vec<String> = [
        ("capture expression", by_expression),
        ("old", by_old),
        ("evaluating record, other key", nested),
    ]
    .into_iter()
    .filter_map(|(label, expression)| {
        let (result, _) = evaluated(definitions.clone(), expression, 10_000);
        (result.ok() != Some(crate::ir::Scalar::Bool(true))).then(|| label.to_string())
    })
    .collect();
    assert!(found.is_empty(), "wrong value for: {found:?}");
}

#[test]
fn v2_loop_that_never_reads_its_argument_keeps_the_recursive_limit_work() {
    let mut input = program();
    input["definitions"][0]["recursive"] = json!(true);
    input["definitions"][0]["body"] = call(0, vec![parameter(0)], vec![]);
    let result = check(input).unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("evaluation"));
    assert_eq!(result.work, 128);
}

fn frame_with_scope(
    arguments: Vec<Value>,
    captures: Vec<Value>,
    scope: usize,
    body: Value,
) -> Value {
    json!({"op":"frame","parameterCount":arguments.len(),"captureCount":captures.len(),"localScope":scope,"arguments":arguments,"captures":captures,"body":body})
}

fn reread_inside_fold(chain: usize, trailing: Option<()>) -> String {
    let mut definitions = zero_argument_chain(0, chain);
    let fold = json!({"op":"fold","accumulator":0,"order":"set-members",
        "initial":{"op":"set","values":[]},
        "collection":{"op":"set","values":[text("a"), text("b")]},
        "body":{"op":"if","condition":parameter(0),
            "consequent":{"op":"cup","left":{"op":"bound","slot":0},"right":{"op":"set","values":[{"op":"bound","slot":1}]}},
            "alternative":{"op":"bound","slot":0}}});
    let body = json!({"op":"if","condition":parameter(0),
        "consequent":binary("eq", fold, json!({"op":"set","values":[text("a"), text("b")]})),"alternative":literal(false)});
    let mut invariant = frame_with_scope(vec![call(0, vec![], vec![])], vec![], 2, body);
    if trailing.is_some() {
        definitions.extend(zero_argument_chain(chain, 300));
        invariant = binary("and", invariant, call(chain, vec![], vec![]));
    }
    walked(checked(definitions, invariant))
}

#[test]
fn v2_fold_body_reuses_an_argument_whose_second_read_would_pass_the_depth_limit() {
    assert_eq!(
        reread_inside_fold(252, None),
        "complete states=1 generated=2"
    );
}

#[test]
fn v2_fold_diagnostic_is_dropped_when_the_reread_hits_but_a_later_chain_still_refuses() {
    assert_eq!(reread_inside_fold(251, Some(())), DEPTH_REFUSAL);
}

fn reread_in_recursion(levels: i32, chain: usize, read_first: bool) -> String {
    let mut definitions = zero_argument_chain(0, chain);
    let mut recursive = definition_with(
        chain,
        2,
        0,
        json!({"op":"if","condition":binary("eq", parameter(1), integer(0)),
            "consequent":parameter(0),
            "alternative":call(chain, vec![parameter(0), binary("sub", parameter(1), integer(1))], vec![])}),
    );
    recursive["recursive"] = json!(true);
    definitions.push(recursive);
    let invariant = frame(
        vec![call(0, vec![], vec![])],
        vec![],
        if read_first {
            binary(
                "and",
                parameter(0),
                call(chain, vec![parameter(0), integer(levels)], vec![]),
            )
        } else {
            call(chain, vec![parameter(0), integer(levels)], vec![])
        },
    );
    match checked(definitions, invariant) {
        Ok(result) => format!(
            "{}/{:?} states={} generated={}",
            result.status, result.reason, result.states, result.generated
        ),
        Err(error) => format!("error {}: {}", error.code, error.message),
    }
}

#[test]
fn v2_recursive_body_reuses_a_value_recorded_outside_recursion() {
    assert_eq!(
        reread_in_recursion(10, 100, true),
        "complete/None states=1 generated=2"
    );
}

#[test]
fn v2_recursive_body_still_refuses_a_chain_nothing_recorded() {
    assert_eq!(
        reread_in_recursion(10, 100, false),
        "bounded/Some(\"evaluation\") states=0 generated=0"
    );
    assert_eq!(
        reread_in_recursion(10, 60, false),
        "complete/None states=1 generated=2"
    );
}

fn hop_chain(first: usize, size: usize, end: impl Fn() -> Value) -> Vec<Value> {
    (0..size)
        .map(|index| {
            let body = if index + 1 == size {
                end()
            } else {
                call(first + index + 1, vec![parameter(0)], vec![])
            };
            definition(first + index, body)
        })
        .collect()
}

fn completed(result: Result<SafetyResult, crate::CoreError>) -> String {
    match result {
        Ok(result) => format!(
            "{}/{:?} states={} generated={}",
            result.status, result.reason, result.states, result.generated
        ),
        Err(error) => format!("error {}: {}", error.code, error.message),
    }
}

fn reread_after_nested_forwarding(hops: usize) -> String {
    let recursive_call = hops + 1;
    let recursive_leaf = hops + 2;
    let mut definitions = vec![definition(
        0,
        binary("and", parameter(0), call(1, vec![parameter(0)], vec![])),
    )];
    definitions.extend(hop_chain(1, hops, || {
        call(
            recursive_call,
            vec![binary("and", parameter(0), literal(true))],
            vec![],
        )
    }));
    definitions.push(definition(
        recursive_call,
        binary(
            "and",
            parameter(0),
            call(recursive_leaf, vec![parameter(0)], vec![]),
        ),
    ));
    let mut leaf = definition(recursive_leaf, parameter(0));
    leaf["recursive"] = json!(true);
    definitions.push(leaf);
    completed(checked(definitions, call(0, vec![literal(true)], vec![])))
}

fn reread_recursive_argument_after_forwarding(hops: usize, read_first: bool) -> String {
    let mut definitions = vec![recursive_true(0)];
    definitions.push(definition(
        1,
        if read_first {
            binary("and", parameter(0), call(2, vec![parameter(0)], vec![]))
        } else {
            call(2, vec![parameter(0)], vec![])
        },
    ));
    definitions.extend(hop_chain(2, hops, || parameter(0)));
    completed(checked(
        definitions,
        call(1, vec![call(0, vec![], vec![])], vec![]),
    ))
}

#[test]
fn v2_value_recorded_before_nested_forwarding_is_reused_inside_a_recursive_body() {
    assert_eq!(
        reread_after_nested_forwarding(70),
        "complete/None states=1 generated=2"
    );
}

#[test]
fn v2_recursive_argument_is_reused_after_forwarding_through_a_long_chain() {
    assert_eq!(
        reread_recursive_argument_after_forwarding(70, true),
        "complete/None states=1 generated=2"
    );
}

#[test]
fn v2_recursive_argument_read_only_after_a_long_chain_is_still_refused() {
    assert_eq!(
        reread_recursive_argument_after_forwarding(70, false),
        "bounded/Some(\"evaluation\") states=0 generated=0"
    );
    assert_eq!(
        reread_recursive_argument_after_forwarding(30, false),
        "complete/None states=1 generated=2"
    );
}

pub(crate) mod forwarded_identity {
    use super::{Shape, forwarded_root, forwarding_chain, integer, literal, program, summarized};
    use crate::SafetyProgram;
    use crate::ir::{Expression, Scalar};
    use crate::safety_expressions::EvalContext;
    use crate::safety_values::Arena;
    use serde_json::{Value, json};
    use std::cell::Cell;
    use std::sync::Arc;

    thread_local! {
        static FRAMES: Cell<u32> = const { Cell::new(0) };
    }

    pub(crate) fn record_frame() {
        FRAMES.set(FRAMES.get() + 1);
    }

    fn run(definitions: Vec<Value>, root: Value, limit: u64) -> (String, u32) {
        let mut input = program();
        input["definitions"] = Value::Array(definitions);
        input["invariants"][0]["expression"] = root.clone();
        let model: SafetyProgram = serde_json::from_value(input).unwrap();
        let metadata = Arc::new(crate::safety_definitions::validate_program(&model).unwrap());
        let expr: Expression = serde_json::from_value(root).unwrap();
        let mut arena = Arena::new(limit);
        arena.definitions = model.definitions.as_deref().unwrap();
        arena.metadata = Some(metadata);
        FRAMES.set(0);
        let result = expr.eval(EvalContext::new(&[Scalar::Int(0)], &[]), &mut arena);
        (summarized((result, arena.work)), FRAMES.get())
    }

    #[test]
    fn forwarding_a_parameter_or_capture_uses_only_the_parent_frame() {
        for shape in [Shape::Alternating, Shape::Captures] {
            let value = forwarded_root(shape, 0, literal(true));
            let (result, frames) = run(forwarding_chain(shape, 0, 2), value, 4);
            assert_eq!(result, "true work=4");
            assert_eq!(frames, 1, "redundant forwarding frame");
        }
    }

    #[test]
    fn function_forwarding_keeps_each_budget_boundary() {
        let pair = forwarded_root(
            Shape::Alternating,
            0,
            json!({"op":"tuple","values":[literal(true)]}),
        );
        let root = json!({"op":"at","target":pair,"key":integer(1)});
        let mut counts = Vec::new();
        for limit in 0..=6 {
            let (result, frames) = run(
                forwarding_chain(Shape::Alternating, 0, 2),
                root.clone(),
                limit,
            );
            let expected = if limit < 5 {
                format!("error budget: Safety work budget exhausted work={limit}")
            } else {
                "true work=5".to_owned()
            };
            assert_eq!(result, expected);
            counts.push(frames);
        }
        assert_eq!(counts, [0, 1, 1, 1, 1, 1, 1], "redundant forwarding frame");
    }

    #[test]
    fn repeated_local_calls_keep_their_recorded_result() {
        for shape in [Shape::Alternating, Shape::Captures] {
            let mut defs = forwarding_chain(shape, 0, 2);
            let call = defs[0]["body"].clone();
            defs[0]["body"] = json!({"op":"and","left":call,"right":call});
            for limit in 0..=6 {
                let root = forwarded_root(shape, 0, literal(true));
                let (result, _) = run(defs.clone(), root, limit);
                let expected = if limit < 5 {
                    format!("error budget: Safety work budget exhausted work={limit}")
                } else {
                    "true work=5".into()
                };
                assert_eq!(result, expected);
            }
        }
    }

    #[test]
    fn parameter_calls_still_create_both_frames() {
        let outer = forwarded_root(Shape::Parameters, 0, literal(true));
        let (result, frames) = run(forwarding_chain(Shape::Parameters, 0, 2), outer, 4);
        assert_eq!(result, "true work=4");
        assert_eq!(frames, 2);
    }
}

#[test]
fn v2_lazy_function_arguments_are_evaluated_again_for_each_read() {
    let function = json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"set","values":[integer(1)]}}],"body":integer(1)});
    let select = || json!({"op":"at","target":parameter(0),"key":integer(1)});
    let definitions = vec![definition(0, binary("add", select(), select()))];
    assert_budget_ladder(
        &|maximum| {
            evaluated_with_metadata(
                definitions.clone(),
                call(0, vec![function.clone()], vec![]),
                maximum,
            )
        },
        4,
        crate::ir::Scalar::Int(2),
        5,
    );
}

fn lazy_function_with_built_domain(
    reads: usize,
) -> (Result<crate::ir::Scalar, crate::CoreError>, u64) {
    let function = json!({"op":"function",
        "bounds":[{"slot":0,"domain":{"kind":"value","value":call(1, vec![], vec![])}}],
        "body":integer(1)});
    let select = || json!({"op":"at","target":parameter(0),"key":integer(1)});
    let mut body = select();
    for _ in 1..reads {
        body = binary("add", body, select());
    }
    let definitions = vec![
        definition(0, body),
        definition(1, json!({"op":"set","values":[integer(1)]})),
    ];
    evaluated_with_metadata(definitions, call(0, vec![function], vec![]), 1000)
}

#[test]
fn v2_lazy_function_construction_is_paid_again_for_each_read() {
    let works: Vec<u64> = (1..=3)
        .map(|reads| lazy_function_with_built_domain(reads).1)
        .collect();
    assert_eq!(works, [6, 9, 12]);
}

fn range_binding(slot: usize) -> Value {
    json!({"slot":slot,"domain":{"kind":"range","lower":integer(0),"upper":integer(2)}})
}

fn closed_candidate(expression: &Value, parameters: usize, captures: usize) -> bool {
    let mut input = program();
    input["definitions"] = json!([{
        "id":0,"parameterCount":parameters,"captureCount":captures,
        "bodyKind":"expression","localScope":2,"body":expression
    }]);
    input["invariants"][0]["expression"] = literal(true);
    input["next"][0]["steps"][0]["value"] = call(
        0,
        vec![literal(true); parameters],
        vec![literal(true); captures],
    );
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    crate::safety_definitions::validate_program(&program)
        .unwrap()
        .is_closed_definition(0)
}

#[test]
fn a_definition_with_only_its_own_bindings_is_closed() {
    let bound = json!({"op":"bound","slot":0});
    let bodies = [
        json!({"op":"forall","bounds":[range_binding(0)],"body":{"op":"ge","left":bound,"right":integer(0)}}),
        json!({"op":"exists","bounds":[range_binding(0)],"body":{"op":"ge","left":bound,"right":integer(0)}}),
        json!({"op":"map-set","bounds":[range_binding(0)],"body":bound}),
        json!({"op":"function","bounds":[range_binding(0)],"body":bound}),
        json!({"op":"choose","binding":range_binding(0),"body":{"op":"ge","left":bound,"right":integer(0)}}),
        json!({"op":"update",
            "target":{"op":"function","bounds":[range_binding(0)],"body":bound},
            "updates":[{"path":[integer(1)],"value":{"op":"add","left":{"op":"old"},"right":integer(1)}}]}),
    ];
    for body in &bodies {
        assert!(closed_candidate(body, 0, 0), "{body}");
    }
}

#[test]
fn a_definition_that_reads_state_or_its_frame_is_not_closed() {
    let read = json!({"op":"read","slot":0,"next":false});
    let bodies = [
        (read.clone(), 0, 0),
        (json!({"op":"prime","argument":read}), 0, 0),
        (json!({"op":"parameter","slot":0}), 1, 0),
        (json!({"op":"capture","slot":0}), 0, 1),
        (
            json!({"op":"function","bounds":[range_binding(0)],"body":{"op":"add","left":{"op":"bound","slot":0},"right":read}}),
            0,
            0,
        ),
        (
            json!({"op":"function","bounds":[range_binding(0)],"body":{"op":"add","left":{"op":"bound","slot":0},"right":{"op":"parameter","slot":0}}}),
            1,
            0,
        ),
    ];
    for (body, parameters, captures) in &bodies {
        assert!(!closed_candidate(body, *parameters, *captures), "{body}");
    }
}

#[test]
fn bindings_keep_an_expression_from_being_context_free() {
    let input = program();
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let metadata = crate::safety_definitions::validate_program(&program).unwrap();
    let quantified = |expression: Value| -> crate::ir::Expression {
        serde_json::from_value(expression).unwrap()
    };
    let bound = json!({"op":"bound","slot":0});
    assert!(!metadata.is_context_free(&quantified(
        json!({"op":"forall","bounds":[range_binding(0)],"body":{"op":"ge","left":bound,"right":integer(0)}})
    )));
    assert!(metadata.is_context_free(&quantified(integer(1))));
}

#[cfg(test)]
pub(crate) mod domain_branches {
    use super::{call, definition, literal, program};
    use crate::ir::SafetyBounds;
    use crate::{SafetyProgram, SafetyResult};
    use serde_json::{Value, json};
    use std::cell::Cell;
    thread_local! {
        static EVALUATED:Cell<u32>=const{Cell::new(0)};
    }
    pub(crate) fn count() {
        EVALUATED.set(EVALUATED.get() + 1);
    }
    #[derive(Clone, Copy, Debug)]
    enum Input {
        Stored,
        Composite,
        Wide,
        DifferentArgument,
        DifferentDefinition,
        Heavy,
    }
    fn specimen(
        kind: Input,
        sequence: &[&str],
        selected: Option<usize>,
        control: bool,
    ) -> SafetyProgram {
        let mut spec = program();
        let current = json!({"op":"read","slot":0,"next":false});
        let mut fields = vec![json!(["blue", literal(true)])];
        if matches!(kind, Input::Wide) {
            fields.push(json!(["green", literal(false)]));
        }
        if matches!(kind, Input::Heavy) {
            fields[0][1] = json!({"op":"tuple","values":vec![literal(true);260]});
        }
        spec["initial"][0]["steps"][0]["value"] = json!({"op":"record","fields":fields});
        let selector = |id: usize, expr: Value| json!({"id":id,"parameterCount":0,"captureCount":1,"localScope":0,"bodyKind":"expression","body":expr});
        let mut defs = vec![Value::Null, selector(1, json!({"op":"capture","slot":0}))];
        let mut args = vec![current.clone()];
        if matches!(kind, Input::Composite) {
            args[0] = json!({"op":"record","fields":[["blue",current]]});
        }
        if matches!(kind, Input::DifferentArgument) {
            args.push(json!({"op":"record","fields":[["green",literal(true)]]}));
        }
        if matches!(kind, Input::DifferentDefinition) {
            defs.push(selector(
                2,
                json!({"op":"record","fields":[["green",{"op":"capture","slot":0}]]}),
            ));
        }
        let mut tree = literal(false);
        for (index, label) in sequence.iter().enumerate().rev() {
            let arg = usize::from(index > 0 && matches!(kind, Input::DifferentArgument));
            let id = if index > 0 && matches!(kind, Input::DifferentDefinition) {
                2
            } else {
                1
            };
            let alias = call(id, vec![], vec![json!({"op":"parameter","slot":arg})]);
            let mut condition = json!({
                "op":"in",
                "value":{"op":"data","value":{"type":"string","value":label}},
                "domain":{"kind":"value","value":{"op":"domain","argument":alias}}
            });
            if control {
                condition = json!({"op":"and","left":condition,"right":literal(true)});
            }
            tree = json!({"op":"if","condition":condition,"consequent":literal(Some(index)==selected),"alternative":tree});
        }
        defs[0] = definition(0, tree);
        defs[0]["parameterCount"] = json!(args.len());
        spec["definitions"] = json!(defs);
        spec["invariants"][0]["expression"] = call(0, args, vec![]);
        serde_json::from_value(spec).unwrap()
    }
    fn run(p: &SafetyProgram, prepared: bool, work: u64) -> (SafetyResult, u32) {
        let bounds = SafetyBounds {
            max_depth: 8,
            max_states: 10,
            max_work: work,
            max_temporal_nodes: None,
        };
        EVALUATED.set(0);
        let r = if prepared {
            p.clone().prepare().unwrap().check(bounds)
        } else {
            p.check(bounds)
        }
        .unwrap();
        (r, EVALUATED.get())
    }
    #[test]
    fn skips_repeated_domain_evaluation() {
        let names = ["red", "green", "blue"];
        let input = specimen(Input::Stored, &names, Some(2), false);
        let plain = specimen(Input::Stored, &names, Some(2), true);
        for prepared in [false, true] {
            let (baseline, visited) = run(&plain, prepared, 100);
            assert_eq!(
                (
                    baseline.status.as_str(),
                    baseline.states,
                    baseline.generated,
                    baseline.work,
                    visited
                ),
                ("complete", 1, 2, 16, 3)
            );
            let (result, count) = run(&input, prepared, 100);
            assert_eq!(result, baseline);
            assert_eq!(count, 1, "redundant domain evaluations");
        }
    }
    #[test]
    fn preserves_selection_and_budgets() {
        use Input::*;
        for (case, labels, expected) in [
            (Stored, vec!["blue", "blue"], Some(0)),
            (Stored, vec!["red", "green", "blue", "blue"], Some(2)),
            (Stored, vec!["red", "red", "red", "blue"], Some(3)),
            (Stored, vec!["red", "green", "black"], None),
            (Composite, vec!["red", "green", "blue"], Some(2)),
            (Composite, vec!["red", "red", "green"], None),
            (Wide, vec!["red", "green", "blue"], Some(1)),
            (DifferentArgument, vec!["red", "green", "blue"], Some(1)),
            (DifferentDefinition, vec!["red", "green", "blue"], Some(1)),
            (Heavy, vec!["red", "green", "blue"], Some(2)),
        ] {
            let probe = specimen(case, &labels, expected, false);
            let plain = specimen(case, &labels, expected, true);
            for prepared in [false, true] {
                let (reference, calls) = run(&plain, prepared, 2000);
                let violation = expected.is_none();
                assert_eq!(
                    reference.status,
                    if violation {
                        "invariant-violation"
                    } else {
                        "complete"
                    },
                    "{case:?}"
                );
                assert_eq!(reference.states, 1);
                assert_eq!(reference.generated, if violation { 1 } else { 2 });
                assert_eq!(reference.violation.is_some(), violation);
                assert_eq!(
                    calls as usize,
                    expected.map_or(labels.len(), |index| index + 1)
                );
                for work in 1..=reference.work + 1 {
                    let expected_result = run(&plain, prepared, work).0;
                    let (actual, observed) = run(&probe, prepared, work);
                    assert_eq!(
                        actual, expected_result,
                        "{case:?} {labels:?} {prepared} {work}"
                    );
                    if work >= reference.work {
                        assert_eq!(actual, reference);
                        if matches!(case, Wide | Heavy) {
                            assert_eq!(observed, calls);
                        }
                    }
                }
            }
        }
    }
}
