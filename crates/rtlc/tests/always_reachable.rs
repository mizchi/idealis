//! Whether every reachable state has a path to a goal (#441), the question a
//! linear temporal formula cannot ask.
use rtlc::{SafetyBounds, SafetyProgram, Value};
use serde_json::{Value as Json, json};

const BOUNDS: SafetyBounds = SafetyBounds {
    max_depth: 100,
    max_states: 100,
    max_work: 10_000,
    max_temporal_nodes: None,
};

fn int(value: i64) -> Json {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn x() -> Json {
    json!({"op":"read","slot":0,"next":false})
}

fn branch(name: &str, from: i64, to: i64) -> Json {
    json!({"name":name,"steps":[
        {"kind":"guard","expression":{"op":"eq","left":x(),"right":int(from)}},
        {"kind":"assign","slot":0,"value":int(to)}
    ]})
}

/// The graph of the edges given, from state 0; the goal is `goal`.
fn program(edges: &[(i64, i64)], goal: Json) -> SafetyProgram {
    let next: Vec<_> = edges
        .iter()
        .map(|(from, to)| branch(&format!("From{from}To{to}"), *from, *to))
        .collect();
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":1,"name":"Graph",
        "variables":["x"],"checkDeadlock":false,
        "assumptions":[],"initialProperties":[],"actionProperties":[],
        "properties":[],"fairness":[],"constraints":[],"actionConstraints":[],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":int(0)}]}],
        "next":next,"invariants":[{"name":"Goal","expression":goal}]
    }))
    .unwrap()
}

fn is(value: i64) -> Json {
    json!({"op":"eq","left":x(),"right":int(value)})
}

fn answer(program: &SafetyProgram) -> (String, usize, Vec<i64>) {
    let found = program.check_always_reachable(BOUNDS).unwrap();
    let trace = found.result.violation.map_or(Vec::new(), |violation| {
        assert_eq!(violation.name, "Goal");
        violation
            .trace
            .iter()
            .map(|step| match &step.values[0] {
                Value::Int(value) => value.to_string().parse().unwrap(),
                other => panic!("{other:?}"),
            })
            .collect()
    });
    (found.result.status, found.trapped, trace)
}

#[test]
fn the_first_state_without_a_path_to_the_goal_ends_the_trace() {
    // 3 and 4 circle for ever; 5 has no step at all.
    let edges = [(0, 1), (1, 2), (2, 0), (1, 3), (3, 4), (4, 3), (4, 5)];
    assert_eq!(
        answer(&program(&edges, is(2))),
        ("goal-violation".to_owned(), 3, vec![0, 1, 3])
    );
    // A goal behind a longer way round.
    assert_eq!(
        answer(&program(&edges[..3], is(0))),
        ("complete".to_owned(), 0, vec![])
    );
    // A goal that is itself a dead end.
    assert_eq!(
        answer(&program(&edges, is(5))),
        ("complete".to_owned(), 0, vec![])
    );
}

/// An invariant that is false everywhere is a mistake in a safety check;
/// a goal that is false everywhere is unreachable from the initial state.
#[test]
fn a_constant_goal_is_judged_like_any_other() {
    let literal = |value: bool| json!({"op":"literal","value":{"type":"bool","value":value}});
    let edges = [(0, 1), (1, 0)];
    assert_eq!(
        answer(&program(&edges, literal(false))),
        ("goal-violation".to_owned(), 2, vec![0])
    );
    assert_eq!(
        answer(&program(&edges, literal(true))),
        ("complete".to_owned(), 0, vec![])
    );
    let error = program(&edges, literal(false)).check(BOUNDS).unwrap_err();
    assert!(error.message.contains("Constant invariant"), "{error:?}");
}

#[test]
fn an_unfinished_search_does_not_answer() {
    let program = program(&[(0, 1), (1, 2), (0, 3)], is(2));
    assert_eq!(answer(&program).0, "goal-violation");
    for (bounds, reason) in [
        (
            SafetyBounds {
                max_states: 3,
                ..BOUNDS
            },
            "states",
        ),
        (
            SafetyBounds {
                max_depth: 1,
                ..BOUNDS
            },
            "depth",
        ),
    ] {
        let found = program.check_always_reachable(bounds).unwrap();
        assert_eq!(found.result.status, "bounded");
        assert_eq!(found.result.reason.as_deref(), Some(reason));
        assert!(found.result.violation.is_none());
    }
    // Judging the states costs work too.
    let whole = program.check_always_reachable(BOUNDS).unwrap().result.work;
    for max_work in 1..whole {
        let bounds = SafetyBounds { max_work, ..BOUNDS };
        let found = program.check_always_reachable(bounds).unwrap();
        assert_eq!(
            (found.result.status.as_str(), found.result.reason.as_deref()),
            ("bounded", Some("work")),
            "{max_work}"
        );
    }
}

/// The goal may fail to evaluate in a state. That leaves no verdict, unless
/// some state cannot reach the goal whatever its value there is.
#[test]
fn a_goal_that_fails_to_evaluate_hides_no_trap() {
    // 1 / 0 at 2: false at 0 and 1.
    let goal = json!({"op":"if","condition":is(2),
        "consequent":{"op":"eq","left":{"op":"div","left":int(1),"right":int(0)},"right":int(1)},
        "alternative":{"op":"literal","value":{"type":"bool","value":false}}});
    let reaches = program(&[(0, 2)], goal.clone());
    assert!(reaches.check_always_reachable(BOUNDS).is_err());
    let trapped = program(&[(0, 2), (0, 1)], goal);
    assert_eq!(
        answer(&trapped),
        ("goal-violation".to_owned(), 1, vec![0, 1])
    );
}
