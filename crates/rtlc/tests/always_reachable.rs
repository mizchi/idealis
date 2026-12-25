//! Whether every reachable state has a path to a goal (#441), the question a
//! linear temporal formula cannot ask.
use rtlc::{AlwaysReachable, CoreError, Goal, SafetyBounds, SafetyProgram, Value};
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

/// The one question of a program: its first invariant is the goal, and its
/// second, if there is one, holds in the states left out.
fn ask(program: &SafetyProgram, bounds: SafetyBounds) -> Result<AlwaysReachable, CoreError> {
    let unless = (program.invariants.len() > 1).then_some(1);
    program.check_always_reachable(
        bounds,
        &[Goal {
            condition: 0,
            unless,
        }],
    )
}

fn trace(found: &AlwaysReachable) -> Vec<i64> {
    let violation = found.result.violation.as_ref();
    violation.map_or(Vec::new(), |violation| {
        violation
            .trace
            .iter()
            .map(|step| match &step.values[0] {
                Value::Int(value) => value.to_string().parse().unwrap(),
                other => panic!("{other:?}"),
            })
            .collect()
    })
}

fn answer(program: &SafetyProgram) -> (String, usize, Vec<i64>) {
    let found = ask(program, BOUNDS).unwrap();
    let trace = trace(&found);
    assert_eq!(found.violated, (!trace.is_empty()).then_some(0));
    if let Some(violation) = &found.result.violation {
        assert_eq!(violation.name, "Goal");
    }
    let [trapped] = found.trapped[..] else {
        panic!("{:?}", found.trapped)
    };
    // The trace ends in the nearest of the states counted.
    assert_eq!(
        trapped.map(|trapped| trapped.depth as usize + 1),
        (!trace.is_empty()).then_some(trace.len())
    );
    let states = trapped.map_or(0, |trapped| trapped.states);
    (found.result.status, states, trace)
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
        let found = ask(&program, bounds).unwrap();
        assert_eq!(found.result.status, "bounded");
        assert_eq!(found.result.reason.as_deref(), Some(reason));
        assert!(found.result.violation.is_none());
    }
    // Judging the states costs work too.
    let whole = ask(&program, BOUNDS).unwrap().result.work;
    for max_work in 1..whole {
        let bounds = SafetyBounds { max_work, ..BOUNDS };
        let found = ask(&program, bounds).unwrap();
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
    assert!(ask(&reaches, BOUNDS).is_err());
    let trapped = program(&[(0, 2), (0, 1)], goal);
    assert_eq!(
        answer(&trapped),
        ("goal-violation".to_owned(), 1, vec![0, 1])
    );
}

/// The program with a second invariant, which holds in the states the
/// question leaves out (#442).
fn leaving_out(edges: &[(i64, i64)], goal: Json, left_out: Json) -> SafetyProgram {
    let mut program = serde_json::to_value(program(edges, goal)).unwrap();
    program["invariants"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"LeftOut","expression":left_out}));
    serde_json::from_value(program).unwrap()
}

#[test]
fn a_state_left_out_is_neither_counted_nor_reported() {
    let edges = [(0, 1), (1, 2), (2, 0), (1, 3), (3, 4), (4, 3), (4, 5)];
    // The trace may pass a state left out.
    assert_eq!(
        answer(&leaving_out(&edges, is(2), is(3))),
        ("goal-violation".to_owned(), 2, vec![0, 1, 3, 4])
    );
    let beyond = json!({"op":"lt","left":int(2),"right":x()});
    assert_eq!(
        answer(&leaving_out(&edges, is(2), beyond)),
        ("complete".to_owned(), 0, vec![])
    );
    // A path may pass one too: 1 leads to 2 through 3 alone.
    assert_eq!(
        answer(&leaving_out(&[(0, 1), (1, 3), (3, 2)], is(2), is(3))),
        ("complete".to_owned(), 0, vec![])
    );
    let literal = |value: bool| json!({"op":"literal","value":{"type":"bool","value":value}});
    assert_eq!(
        answer(&leaving_out(&edges, literal(false), literal(true))),
        ("complete".to_owned(), 0, vec![])
    );
    assert_eq!(
        answer(&leaving_out(&edges, is(2), literal(false))),
        answer(&program(&edges, is(2)))
    );
}

/// It is read only where there is no path to the goal, and a state where it
/// fails is not one the question is known to ask about.
#[test]
fn a_state_whose_exemption_fails_is_not_reported() {
    let fails_at = |state: i64, otherwise: bool| {
        json!({"op":"if","condition":is(state),
            "consequent":{"op":"eq","left":{"op":"div","left":int(1),"right":int(0)},"right":int(1)},
            "alternative":{"op":"literal","value":{"type":"bool","value":otherwise}}})
    };
    let edges = [(0, 2), (0, 1), (2, 3)];
    // 1 is the only state without a path to 3.
    assert_eq!(
        answer(&leaving_out(&edges, is(3), fails_at(2, true))),
        ("complete".to_owned(), 0, vec![])
    );
    assert!(ask(&leaving_out(&edges, is(3), fails_at(1, false)), BOUNDS).is_err());
    // 2 and 3 have no path to 1.
    assert_eq!(
        answer(&leaving_out(&edges, is(1), fails_at(2, false))),
        ("goal-violation".to_owned(), 1, vec![0, 2, 3])
    );
}

/// Several goals share one search (#443): each state is judged for each of
/// them, and the trace ends in the first state that lacks a path to one.
fn asking(edges: &[(i64, i64)], conditions: &[Json], goals: &[(usize, Option<usize>)]) -> Found {
    let mut program = serde_json::to_value(program(edges, is(0))).unwrap();
    program["invariants"] = conditions
        .iter()
        .enumerate()
        .map(|(index, condition)| json!({"name":format!("I{index}"),"expression":condition}))
        .collect();
    let program: SafetyProgram = serde_json::from_value(program).unwrap();
    let goals: Vec<_> = goals
        .iter()
        .map(|&(condition, unless)| Goal { condition, unless })
        .collect();
    let found = program.check_always_reachable(BOUNDS, &goals)?;
    let trace = trace(&found);
    let name = found.result.violation.map(|violation| violation.name);
    assert_eq!(
        name,
        found
            .violated
            .map(|goal| format!("I{}", goals[goal].condition))
    );
    let trapped = (found.trapped.iter())
        .map(|trapped| trapped.map_or((0, 0), |trapped| (trapped.states, trapped.depth)))
        .collect();
    Ok((found.violated, trapped, trace))
}

/// The goal reported, by goal the states without a path and the depth of the
/// nearest, and the trace.
type Found = Result<(Option<usize>, Vec<(usize, u32)>, Vec<i64>), CoreError>;

#[test]
fn each_goal_is_judged_over_the_same_states() {
    // 0 and 1 lead to each other; 2, two steps away, and 3 lead nowhere.
    let edges = [(0, 1), (1, 0), (1, 2), (0, 3)];
    let states = [is(0), is(1), is(2), is(3)];
    let plain = |goals: &[usize]| -> Vec<_> { goals.iter().map(|&goal| (goal, None)).collect() };
    // 3 is the nearest trap for the first three, and the first of them is
    // the one reported; 2 is a trap for the last.
    assert_eq!(
        asking(&edges, &states, &plain(&[0, 1, 2, 3])).unwrap(),
        (Some(0), vec![(2, 1), (2, 1), (1, 1), (1, 2)], vec![0, 3])
    );
    // A later goal with a nearer trap goes first.
    assert_eq!(
        asking(&edges, &states, &plain(&[3, 1])).unwrap(),
        (Some(1), vec![(1, 2), (2, 1)], vec![0, 3])
    );
    assert_eq!(
        asking(&edges, &states, &plain(&[3])).unwrap(),
        (Some(0), vec![(1, 2)], vec![0, 1, 2])
    );
    // Each has its own states left out, or none.
    let dead = json!({"op":"lt","left":int(1),"right":x()});
    let conditions = [is(0), is(3), dead, is(2)];
    assert_eq!(
        asking(&edges, &conditions, &[(0, Some(2)), (1, None)]).unwrap(),
        (Some(1), vec![(0, 0), (1, 2)], vec![0, 1, 2])
    );
    assert_eq!(
        asking(&edges, &conditions, &[(0, Some(2)), (1, Some(3))]).unwrap(),
        (None, vec![(0, 0), (0, 0)], vec![])
    );
    // A question about no values at all.
    assert_eq!(
        asking(&edges, &conditions, &[]).unwrap(),
        (None, vec![], vec![])
    );
    assert!(asking(&edges, &conditions, &[(4, None)]).is_err());
    assert!(asking(&edges, &conditions, &[(0, Some(4))]).is_err());
}

/// A condition that fails to evaluate says nothing of the other goals.
#[test]
fn a_goal_that_fails_to_evaluate_leaves_the_others() {
    let fails = json!({"op":"if","condition":is(1),
        "consequent":{"op":"eq","left":{"op":"div","left":int(1),"right":int(0)},"right":int(1)},
        "alternative":{"op":"literal","value":{"type":"bool","value":false}}});
    let edges = [(0, 1)];
    assert_eq!(
        asking(&edges, &[fails.clone(), is(0)], &[(0, None), (1, None)]).unwrap(),
        (Some(1), vec![(0, 0), (1, 1)], vec![0, 1])
    );
    assert!(asking(&edges, &[fails, is(1)], &[(0, None), (1, None)]).is_err());
}
