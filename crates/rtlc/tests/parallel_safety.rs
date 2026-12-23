#![cfg(not(target_arch = "wasm32"))]

use rtlc::{SafetyBounds, SafetyProgram};
use serde_json::{Value, json};

fn integer(value: i32) -> Value {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn grid() -> Value {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    json!({
        "format":"modelt.safety-program","version":1,"name":"Grid","variables":["a","b"],
        "initial":[{"name":"Init","steps":[
            {"kind":"assign","slot":0,"value":integer(0)},
            {"kind":"assign","slot":1,"value":integer(0)}
        ]}],
        "next":(0..2).map(|slot| json!({"name":format!("Step{slot}"),"steps":[
            {"kind":"assign","slot":slot,"value":{"op":"if",
                "condition":{"op":"lt","left":read(slot),"right":integer(3)},
                "consequent":{"op":"add","left":read(slot),"right":integer(1)},
                "alternative":integer(0)}},
            {"kind":"assign","slot":1-slot,"value":read(1-slot)}
        ]})).collect::<Vec<_>>(),
        "invariants":[{"name":"Safe","expression":{"op":"le","left":read(0),"right":integer(3)}}],
        "assumptions":[],"checkDeadlock":true
    })
}

fn bounds() -> SafetyBounds {
    SafetyBounds {
        max_depth: 100,
        max_states: 100,
        max_work: 100_000,
        max_temporal_nodes: None,
    }
}

#[test]
fn parallel_diamond_deduplicates_and_keeps_bfs_counts() {
    let program: SafetyProgram = serde_json::from_value(grid()).unwrap();
    let expected = program.check(bounds()).unwrap();
    assert_eq!(expected.states, 16);
    assert_eq!(expected.generated, 33);
    for workers in [1, 2, 4, 8] {
        let actual = program.check_parallel(bounds(), workers).unwrap();
        assert_eq!(actual.status, expected.status);
        assert_eq!(actual.states, expected.states);
        assert_eq!(actual.generated, expected.generated);
        assert_eq!(actual.depth, expected.depth);
        assert_eq!(actual.violation, expected.violation);
        assert!(actual.work <= bounds().max_work);
    }
}

#[test]
fn parallel_constraints_keep_boundary_violations_and_counts() {
    let mut input = grid();
    for branch in input["next"].as_array_mut().unwrap() {
        branch["steps"][0]["value"]["condition"]["right"] = integer(31);
        branch["steps"].as_array_mut().unwrap().insert(
            0,
            json!({"kind":"bind","slot":0,"domain":{"kind":"set","values":[integer(0)]}}),
        );
    }
    input["invariants"][0]["expression"] = json!({"op":"le","left":{"op":"cardinality","argument":{"op":"set","values":[{"op":"read","slot":0,"next":false},{"op":"read","slot":1,"next":false}]}},"right":integer(2)});
    input["constraints"] = json!([{"name":"Limit","expression":{"op":"lt","left":{"op":"add","left":{"op":"read","slot":0,"next":false},"right":{"op":"read","slot":1,"next":false}},"right":integer(20)}}]);
    let limits = SafetyBounds {
        max_states: 2000,
        max_work: 10_000_000,
        ..bounds()
    };
    let program: SafetyProgram = serde_json::from_value(input.clone()).unwrap();
    let expected = program.check(limits).unwrap();
    assert_eq!(expected.status, "complete");
    assert_eq!(expected.states, 210);
    assert_eq!(expected.generated, 421);
    for workers in [2, 4, 8] {
        let actual = program.check_parallel(limits, workers).unwrap();
        assert_eq!(
            (actual.status, actual.states, actual.generated),
            (expected.status.clone(), 210, 421)
        );
    }
    input["invariants"][0]["expression"] = input["constraints"][0]["expression"].clone();
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let expected = program.check(limits).unwrap();
    assert_eq!(expected.status, "invariant-violation");
    assert_eq!(expected.violation.as_ref().unwrap().trace.len(), 21);
    for workers in [2, 4, 8] {
        assert_eq!(
            program.check_parallel(limits, workers).unwrap().violation,
            expected.violation
        );
    }
}

#[test]
fn parallel_trace_is_the_same_shortest_trace() {
    let mut input = grid();
    input["invariants"][0]["expression"]["right"] = integer(1);
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let expected = program.check(bounds()).unwrap();
    assert_eq!(expected.violation.as_ref().unwrap().trace.len(), 3);
    for workers in [2, 4, 8] {
        for _ in 0..10 {
            let actual = program.check_parallel(bounds(), workers).unwrap();
            assert_eq!(actual.violation, expected.violation);
            assert_eq!(actual.states, expected.states);
            assert_eq!(actual.generated, expected.generated);
        }
    }
}

#[test]
fn global_cuts_remain_bounded_and_worker_zero_is_rejected() {
    let program: SafetyProgram = serde_json::from_value(grid()).unwrap();
    assert!(program.check_parallel(bounds(), 0).is_err());
    for workers in [2, 4, 8] {
        let exact = program
            .check_parallel(
                SafetyBounds {
                    max_work: program.check(bounds()).unwrap().work,
                    ..bounds()
                },
                workers,
            )
            .unwrap();
        assert_eq!(exact.status, "complete");
        assert_eq!(exact.states, 16);
        assert_eq!(exact.generated, 33);
        for max_work in 1..program.check(bounds()).unwrap().work {
            let actual = program
                .check_parallel(
                    SafetyBounds {
                        max_work,
                        ..bounds()
                    },
                    workers,
                )
                .unwrap();
            assert_eq!(
                actual.status, "bounded",
                "workers={workers}, maxWork={max_work}, result={actual:?}"
            );
            assert_eq!(actual.reason.as_deref(), Some("work"));
            assert!(actual.work <= max_work);
        }
        for limited in [
            SafetyBounds {
                max_states: 3,
                ..bounds()
            },
            SafetyBounds {
                max_depth: 1,
                ..bounds()
            },
        ] {
            let actual = program.check_parallel(limited, workers).unwrap();
            let expected = program.check(limited).unwrap();
            assert_eq!(actual.status, expected.status);
            assert_eq!(actual.reason, expected.reason);
            assert_eq!(actual.states, expected.states);
            assert_eq!(actual.generated, expected.generated);
        }
    }
}

#[test]
fn converging_workers_validate_each_canonical_state_once() {
    let mut input = grid();
    for action in input["next"].as_array_mut().unwrap() {
        action["steps"][0]["value"]["condition"]["right"] = integer(31);
    }
    input["invariants"][0]["expression"] = json!({"op":"and", "left":{"op":"le", "left":{"op":"read","slot":0,"next":false},"right":integer(31)}, "right":{"op":"forall","bounds":[{"slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(9)}}],"body":{"op":"lt","left":{"op":"bound","slot":0},"right":integer(10)}}});
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let limits = SafetyBounds {
        max_states: 2000,
        max_work: 1_000_000,
        ..bounds()
    };
    let expected = program.check(limits).unwrap();
    assert_eq!(expected.states, 1024);
    for workers in [2, 4, 8] {
        let actual = program.check_parallel(limits, workers).unwrap();
        assert_eq!(actual.status, "complete");
        assert_eq!(actual.states, expected.states);
        assert_eq!(actual.generated, expected.generated);
        assert_eq!(
            actual.work, expected.work,
            "invariants must be checked once per canonical state, workers={workers}"
        );
    }
}

fn wide_batch() -> SafetyProgram {
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":1,"name":"WideBatch","variables":["x"],
        "initial":[{"name":"Init","steps":[
            {"kind":"choose","slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(127)}}
        ]}],
        "next":[{"name":"Step","steps":[
            {"kind":"bind","slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(31)}},
            {"kind":"assign","slot":0,"value":{"op":"if","condition":{"op":"lt","left":{"op":"read","slot":0,"next":false},"right":integer(256)},"consequent":{"op":"add","left":{"op":"read","slot":0,"next":false},"right":integer(128)},"alternative":{"op":"read","slot":0,"next":false}}}
        ]}],
        "invariants":[],"assumptions":[],"checkDeadlock":true
    })).unwrap()
}

#[test]
fn wide_duplicate_batches_keep_results_constraints_and_shortest_traces() {
    let limits = SafetyBounds {
        max_states: 1000,
        max_work: 1_000_000,
        ..bounds()
    };
    let mut program = wide_batch();
    let expected = program.check(limits).unwrap();
    assert_eq!((expected.states, expected.generated), (384, 12416));
    for workers in [2, 4, 8] {
        assert_eq!(program.check_parallel(limits, workers).unwrap(), expected);
    }
    program.constraints = serde_json::from_value(json!([{"name":"Limit","expression":{"op":"le","left":{"op":"read","slot":0,"next":false},"right":integer(257)}}])).unwrap();
    let expected = program.check(limits).unwrap();
    assert_eq!(expected.states, 258);
    for workers in [2, 4, 8] {
        assert_eq!(program.check_parallel(limits, workers).unwrap(), expected);
    }
    program.invariants = serde_json::from_value(json!([{"name":"Safe","expression":{"op":"lt","left":{"op":"read","slot":0,"next":false},"right":integer(256)}}])).unwrap();
    let expected = program.check(limits).unwrap();
    assert_eq!(expected.violation.as_ref().unwrap().trace.len(), 3);
    for workers in [2, 4, 8] {
        let actual = program.check_parallel(limits, workers).unwrap();
        assert_eq!(
            (
                actual.status,
                actual.states,
                actual.generated,
                actual.violation
            ),
            (
                expected.status.clone(),
                expected.states,
                expected.generated,
                expected.violation.clone()
            )
        );
    }
}

#[test]
fn wide_batches_keep_budget_cuts_and_action_constraint_errors() {
    let limits = SafetyBounds {
        max_states: 1000,
        max_work: 1_000_000,
        ..bounds()
    };
    let mut program = wide_batch();
    for workers in [2, 4, 8] {
        let total = program.check_parallel(limits, workers).unwrap().work;
        for max_work in [1, 511, total / 2, total - 1] {
            let result = program
                .check_parallel(SafetyBounds { max_work, ..limits }, workers)
                .unwrap();
            assert_eq!(result.status, "bounded");
            assert_eq!(result.reason.as_deref(), Some("work"));
            assert!(result.work <= max_work);
        }
        let result = program
            .check_parallel(
                SafetyBounds {
                    max_states: 130,
                    ..limits
                },
                workers,
            )
            .unwrap();
        assert_eq!(result.status, "bounded");
        assert_eq!(result.reason.as_deref(), Some("states"));
        assert_eq!(result.states, 130);
    }
    program.action_constraints = serde_json::from_value(json!([{"name":"Invalid","expression":{"op":"lt","left":{"op":"literal","value":{"type":"bool","value":true}},"right":integer(1)}}])).unwrap();
    let expected = program.check(limits).unwrap_err();
    for workers in [2, 4, 8] {
        let actual = program.check_parallel(limits, workers).unwrap_err();
        assert_eq!(
            (actual.code, actual.message),
            (expected.code, expected.message.clone())
        );
    }
}

/// A 32 by 32 grid whose invariant ranges over a domain, so it is worth
/// evaluating on the workers. `limit` bounds `a + b`.
fn costly_grid(limit: i32) -> Value {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    let mut input = grid();
    for action in input["next"].as_array_mut().unwrap() {
        action["steps"][0]["value"]["condition"]["right"] = integer(31);
    }
    input["invariants"][0]["expression"] = json!({"op":"forall",
        "bounds":[{"slot":0,"domain":{"kind":"range","lower":integer(0),"upper":integer(9)}}],
        "body":{"op":"lt",
            "left":{"op":"add","left":{"op":"add","left":read(0),"right":read(1)},"right":{"op":"bound","slot":0}},
            "right":integer(limit + 10)}});
    input
}

fn wide_limits() -> SafetyBounds {
    SafetyBounds {
        max_states: 2000,
        max_work: 1_000_000,
        ..bounds()
    }
}

#[test]
fn a_violation_at_any_depth_stops_at_the_same_state_as_the_serial_search() {
    for limit in 0..62 {
        let program: SafetyProgram = serde_json::from_value(costly_grid(limit)).unwrap();
        let expected = program.check(wide_limits()).unwrap();
        assert_eq!(expected.status, "invariant-violation");
        for workers in [2, 4, 8] {
            let actual = program.check_parallel(wide_limits(), workers).unwrap();
            assert_eq!(
                (
                    &actual.status,
                    &actual.reason,
                    actual.states,
                    actual.generated,
                    actual.depth,
                    &actual.violation
                ),
                (
                    &expected.status,
                    &expected.reason,
                    expected.states,
                    expected.generated,
                    expected.depth,
                    &expected.violation
                ),
                "limit {limit}, workers {workers}"
            );
        }
    }
}

#[test]
fn an_earlier_violation_wins_over_a_later_state_limit_error_or_deadlock() {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    let mut deadlocks = costly_grid(20);
    let mut errors = costly_grid(20);
    for slot in 0..2 {
        // The state with `b = 20` has no successor. The first one is the last
        // state at distance 20, so its round also reaches distance 21.
        deadlocks["next"][slot]["steps"]
            .as_array_mut()
            .unwrap()
            .insert(
                0,
                json!({"kind":"guard","expression":{"op":"lt","left":read(1),"right":integer(20)}}),
            );
        // The same state cannot be expanded at all.
        errors["next"][slot]["steps"]
            .as_array_mut()
            .unwrap()
            .insert(
                0,
                json!({"kind":"guard","expression":{"op":"if",
                "condition":{"op":"lt","left":read(1),"right":integer(20)},
                "consequent":{"op":"literal","value":{"type":"bool","value":true}},
                "alternative":integer(0)}}),
            );
    }
    for (name, input) in [("deadlock", &deadlocks), ("error", &errors)] {
        for limit in [19, 20, 21, 30] {
            let mut input = input.clone();
            input["invariants"] = costly_grid(limit)["invariants"].clone();
            let program: SafetyProgram = serde_json::from_value(input).unwrap();
            let expected = program.check(wide_limits());
            match &expected {
                Ok(result) if limit < 21 => assert_eq!(result.status, "invariant-violation"),
                Ok(result) => assert_eq!((name, result.status.as_str()), ("deadlock", "deadlock")),
                Err(_) => assert!(name == "error" && limit >= 21),
            }
            for workers in [2, 4, 8] {
                match (&expected, program.check_parallel(wide_limits(), workers)) {
                    (Ok(expected), Ok(actual)) => assert_eq!(
                        (&actual.status, actual.states, &actual.violation),
                        (&expected.status, expected.states, &expected.violation),
                        "{name} {limit} {workers}"
                    ),
                    (Err(expected), Err(actual)) => {
                        assert_eq!(actual.message, expected.message, "{name} {limit} {workers}");
                    }
                    (expected, actual) => panic!("{name} {limit}: {expected:?} {actual:?}"),
                }
            }
        }
    }
    // States at distance 20 have the numbers 210 to 230; the violation is at
    // the first state of distance 21.
    let program: SafetyProgram = serde_json::from_value(costly_grid(20)).unwrap();
    for max_states in 225..=236 {
        let limits = SafetyBounds {
            max_states,
            ..wide_limits()
        };
        let expected = program.check(limits).unwrap();
        for workers in [2, 4, 8] {
            let actual = program.check_parallel(limits, workers).unwrap();
            assert_eq!(
                (
                    &actual.status,
                    &actual.reason,
                    actual.states,
                    actual.generated,
                    &actual.violation
                ),
                (
                    &expected.status,
                    &expected.reason,
                    expected.states,
                    expected.generated,
                    &expected.violation
                ),
                "max states {max_states}, workers {workers}"
            );
        }
    }
}

#[test]
fn an_invariant_error_is_reported_unless_an_earlier_state_violates() {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    for (limit, message) in [(19, None), (30, Some("Expected a boolean"))] {
        let mut input = costly_grid(limit);
        input["invariants"].as_array_mut().unwrap().push(json!({
            "name":"Typed","expression":{"op":"if",
                "condition":{"op":"lt","left":{"op":"add","left":read(0),"right":read(1)},"right":integer(21)},
                "consequent":{"op":"literal","value":{"type":"bool","value":true}},
                "alternative":integer(0)}}));
        let program: SafetyProgram = serde_json::from_value(input).unwrap();
        for workers in [1, 2, 4, 8] {
            let outcome = program.check_parallel(wide_limits(), workers);
            match message {
                None => assert_eq!(outcome.unwrap().status, "invariant-violation"),
                Some(message) => assert_eq!(outcome.unwrap_err().message, message),
            }
        }
    }
}

/// Every state interns a set of its own and one that it shares with others.
#[test]
fn values_registered_by_several_workers_are_charged_once() {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    let mut input = costly_grid(62);
    let set = |base: Value| json!({"op":"set","values":(1..6).map(|n| json!({"op":"add","left":base.clone(),"right":integer(n * 100)})).collect::<Vec<_>>()});
    input["invariants"].as_array_mut().unwrap().push(json!({
        "name":"Sets","expression":{"op":"eq",
            "left":{"op":"cardinality","argument":set(read(0))},
            "right":{"op":"cardinality","argument":set(json!({"op":"add","left":read(0),"right":read(1)}))}}}));
    let program: SafetyProgram = serde_json::from_value(input).unwrap();
    let expected = program.check(wide_limits()).unwrap();
    assert_eq!(
        (expected.status.as_str(), expected.states),
        ("complete", 1024)
    );
    for workers in [2, 4, 8] {
        let actual = program.check_parallel(wide_limits(), workers).unwrap();
        assert_eq!(actual, expected, "workers {workers}");
        // The exact budget completes and one unit less does not.
        for (max_work, status) in [(expected.work, "complete"), (expected.work - 1, "bounded")] {
            let limits = SafetyBounds {
                max_work,
                ..wide_limits()
            };
            let cut = program.check_parallel(limits, workers).unwrap();
            assert_eq!(cut.status, status, "workers {workers}, work {max_work}");
        }
    }
}

/// The invariant uses a constant definition, in the states at distance `from`
/// or more. The definition is a function whose domain takes 2000 steps to
/// filter, or that domain itself when `is_set` holds.
fn closed_definition(from: i32, is_set: bool) -> SafetyProgram {
    let read = |slot| json!({"op":"read","slot":slot,"next":false});
    let bound = json!({"op":"bound","slot":0});
    let range =
        |lower, upper| json!({"kind":"range","lower":integer(lower),"upper":integer(upper)});
    let call = |id| json!({"op":"call","definition":id,"arguments":[],"captures":[]});
    let small = json!({"op":"filter","bounds":[{"slot":0,"domain":range(1, 2000)}],
        "body":{"op":"le","left":bound,"right":integer(9)}});
    let (body, uses) = if is_set {
        (
            small,
            json!({"op":"eq","left":{"op":"cardinality","argument":{"op":"cup","left":call(0),"right":{"op":"set","values":[bound]}}},"right":integer(9)}),
        )
    } else {
        (
            json!({"op":"function","bounds":[{"slot":0,"domain":{"kind":"value","value":small}}],"body":bound}),
            json!({"op":"le","left":{"op":"at","target":call(0),"key":bound},"right":integer(9)}),
        )
    };
    let safe = json!({"op":"forall","bounds":[{"slot":0,"domain":range(1, 9)}],"body":{"op":"or",
        "left":{"op":"lt","left":{"op":"add","left":read(0),"right":read(1)},"right":integer(from)},
        "right":uses}});
    let definition = |id: i32, body: Value| json!({"id":id,"parameterCount":0,"captureCount":0,"localScope":1,"bodyKind":"expression","body":body});
    let mut input = costly_grid(62);
    input["version"] = json!(2);
    input["definitions"] = json!([definition(0, body), definition(1, safe)]);
    input["invariants"][0]["expression"] = call(1);
    serde_json::from_value(input).unwrap()
}

#[test]
fn a_constant_definition_in_an_invariant_is_evaluated_once() {
    let limits = SafetyBounds {
        max_work: 100_000_000,
        ..wide_limits()
    };
    // From distance 0 the root records the definition at the initial state;
    // from distance 40 the first use is in a parallel round.
    for from in [0, 40] {
        for is_set in [false, true] {
            let program = closed_definition(from, is_set);
            let expected = program.check(limits).unwrap();
            assert_eq!(
                (expected.status.as_str(), expected.states),
                ("complete", 1024)
            );
            // Evaluating it once per state would already take 2,000,000.
            assert!(
                expected.work < 200_000,
                "from {from}, set {is_set}: {}",
                expected.work
            );
            for workers in [2, 4, 8] {
                for max_work in [limits.max_work, expected.work] {
                    let bounds = SafetyBounds { max_work, ..limits };
                    assert_eq!(
                        program.check_parallel(bounds, workers).unwrap(),
                        expected,
                        "from {from}, set {is_set}, workers {workers}, work {max_work}"
                    );
                }
            }
        }
    }
}
