#![cfg(not(target_arch = "wasm32"))]

use rtlc::{SafetyBounds, SafetyProgram, SafetyResult, Value};
use serde_json::{Value as Json, json};

const WORKERS: [usize; 4] = [1, 2, 4, 8];

fn int(value: i32) -> Json {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn boolean(value: bool) -> Json {
    json!({"op":"literal","value":{"type":"bool","value":value}})
}

fn read(slot: usize) -> Json {
    json!({"op":"read","slot":slot,"next":false})
}

fn parameter(slot: usize) -> Json {
    json!({"op":"parameter","slot":slot})
}

fn binary(op: &str, left: Json, right: Json) -> Json {
    json!({"op":op,"left":left,"right":right})
}

fn call(definition: usize, arguments: Vec<Json>) -> Json {
    json!({"op":"call","definition":definition,"arguments":arguments,"captures":[]})
}

fn definition(id: usize, parameters: usize, body: Json) -> Json {
    json!({"id":id,"parameterCount":parameters,"captureCount":0,"bodyKind":"expression","localScope":0,"body":body})
}

fn range(lower: i32, upper: i32) -> Json {
    json!({"kind":"range","lower":int(lower),"upper":int(upper)})
}

fn program(
    variables: Vec<&str>,
    initial: Vec<Json>,
    next: Json,
    invariant: Json,
    definitions: Vec<Json>,
) -> SafetyProgram {
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":2,"name":"CallByNeed",
        "variables":variables,
        "initial":[{"name":"Init","steps":initial}],
        "next":[{"name":"Next","steps":[next]}],
        "invariants":[{"name":"Inv","expression":invariant}],
        "assumptions":[],"checkDeadlock":false,
        "definitions":definitions
    }))
    .unwrap()
}

fn bounds(max_work: u64) -> SafetyBounds {
    SafetyBounds {
        max_depth: 64,
        max_states: 1000,
        max_work,
        max_temporal_nodes: None,
    }
}

fn on_large_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

fn layered_program() -> SafetyProgram {
    let mut definitions = vec![definition(0, 1, parameter(0))];
    definitions.extend((1..=14).map(|level| {
        definition(
            level,
            1,
            call(level - 1, vec![binary("mul", parameter(0), parameter(0))]),
        )
    }));
    definitions.push(definition(15, 0, boolean(true)));
    program(
        vec!["x"],
        vec![json!({"kind":"choose","slot":0,"domain":range(0, 31)})],
        json!({"kind":"assign","slot":0,"value":{"op":"if",
            "condition":binary("eq", read(0), int(31)),
            "consequent":int(0),
            "alternative":binary("add", read(0), call(14, vec![int(1)]))}}),
        call(15, vec![]),
        definitions,
    )
}

fn set_layers_program(levels: usize) -> SafetyProgram {
    let mut definitions = vec![definition(0, 1, parameter(0))];
    definitions.extend((1..=levels).map(|level| {
        definition(
            level,
            1,
            call(
                level - 1,
                vec![json!({"op":"cup","left":parameter(0),"right":parameter(0)})],
            ),
        )
    }));
    definitions.push(definition(levels + 1, 0, boolean(true)));
    let chosen = json!({"op":"choose","binding":{"slot":0,"domain":{"kind":"value","value":
        call(levels, vec![json!({"op":"set","values":[binary("add", read(0), int(100))]})])}},
        "body":boolean(true)});
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":2,"name":"CallByNeed",
        "variables":["x","y"],
        "initial":[{"name":"Init","steps":[
            {"kind":"choose","slot":0,"domain":range(0, 31)},
            {"kind":"assign","slot":1,"value":int(0)}]}],
        "next":[{"name":"Next","steps":[
            {"kind":"assign","slot":0,"value":read(0)},
            {"kind":"assign","slot":1,"value":chosen}]}],
        "invariants":[{"name":"Inv","expression":binary("or",
            binary("eq", read(1), int(0)),
            binary("eq", read(1), binary("add", read(0), int(100))))}],
        "assumptions":[],"checkDeadlock":false,
        "definitions":definitions
    }))
    .unwrap()
}

fn expand(program: &SafetyProgram, max_work: u64, workers: Option<usize>) -> SafetyResult {
    let program = program.clone();
    on_large_stack(move || {
        let result = match workers {
            None => program.check(bounds(max_work)).unwrap(),
            Some(workers) => program.check_parallel(bounds(max_work), workers).unwrap(),
        };
        std::mem::forget(program);
        result
    })
}

fn expand_error(program: &SafetyProgram, max_work: u64, workers: usize) -> String {
    let program = program.clone();
    on_large_stack(move || {
        let outcome = match program.check_parallel(bounds(max_work), workers) {
            Ok(result) => format!("{} work={}", result.status, result.work),
            Err(error) => format!("error {}: {}", error.code, error.message),
        };
        std::mem::forget(program);
        outcome
    })
}

fn assert_work_everywhere(
    label: &str,
    program: &SafetyProgram,
    states: usize,
    generated: u64,
    work: u64,
) {
    let mut found = vec![];
    let mut observe = |how: String, result: SafetyResult| {
        let observed = (
            result.status.as_str().to_string(),
            result.states,
            result.generated,
            result.work,
            result.violation.is_some(),
        );
        let expected = ("complete".to_string(), states, generated, work, false);
        if observed != expected {
            found.push(format!(
                "{label} {how}: expected {expected:?}, observed {observed:?}"
            ));
        }
    };
    observe("sequential".into(), expand(program, 100_000_000, None));
    for workers in WORKERS {
        observe(
            format!("workers={workers}"),
            expand(program, 100_000_000, Some(workers)),
        );
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn layered_calls_in_a_parallel_expansion_save_exactly_the_repeated_work() {
    assert_work_everywhere("P", &layered_program(), 32, 64, 1_016_372 - 31 * 32_738);
}

#[test]
fn per_state_sets_recorded_by_parallel_workers_stay_with_their_own_state() {
    assert_work_everywhere(
        "P2",
        &set_layers_program(12),
        64,
        96,
        1_049_633 - 64 * (16_382 - 38),
    );
}

fn twice_program() -> SafetyProgram {
    program(
        vec!["x"],
        vec![json!({"kind":"choose","slot":0,"domain":range(0, 15)})],
        json!({"kind":"assign","slot":0,"value":binary("sub",
            call(1, vec![call(0, vec![read(0)])]), read(0))}),
        boolean(true),
        vec![
            definition(0, 1, parameter(0)),
            definition(1, 1, binary("add", parameter(0), parameter(0))),
        ],
    )
}

#[test]
fn a_parallel_budget_that_only_the_reused_values_fit_completes_every_time() {
    let program = twice_program();
    let mut found = vec![];
    for run in 0..20 {
        let observed = expand_error(&program, 129, 2);
        if observed != "complete work=129" {
            found.push(format!(
                "run {run}: expected `complete work=129`, observed `{observed}`"
            ));
        }
    }
    let wide = expand(&program, 100_000, Some(2));
    if (wide.status.as_str(), wide.states, wide.work) != ("complete", 16, 129) {
        found.push(format!(
            "wide budget: expected (complete, 16, 129), observed ({}, {}, {})",
            wide.status, wide.states, wide.work
        ));
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn temporal_atoms_read_the_state_they_are_evaluated_in() {
    let wire = json!({"format":"modelt.safety-program","version":2,"name":"Atoms","variables":["x"],
      "assumptions":[],"invariants":[],"checkDeadlock":false,
      "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":int(0)}]}],
      "next":[{"name":"Next","steps":[{"kind":"assign","slot":0,"value":{"op":"if",
          "condition":binary("lt", read(0), int(2)),
          "consequent":binary("add", read(0), int(1)),
          "alternative":int(0)}}]}],
      "properties":[{"name":"Live","formula":{"kind":"call","definition":0,"arguments":[read(0)],"captures":[]}}],
      "definitions":[{"id":0,"parameterCount":1,"captureCount":0,"localScope":0,"bodyKind":"temporal",
        "body":{"kind":"always","formula":{"kind":"atom","expression":binary("eq", parameter(0), read(0))}}}]});
    let program: SafetyProgram = serde_json::from_value(wire).unwrap();
    let result = program
        .check(SafetyBounds {
            max_depth: 10,
            max_states: 100,
            max_work: 100_000,
            max_temporal_nodes: Some(1000),
        })
        .unwrap();
    assert_eq!(
        (
            result.status.as_str(),
            result.states,
            result.violation.is_none()
        ),
        ("complete", 3, true)
    );
}

fn chain(first: usize, count: usize, last: Json) -> Vec<Json> {
    (0..count)
        .map(|index| {
            let body = if index + 1 == count {
                last.clone()
            } else {
                call(first + index + 1, vec![])
            };
            definition(first + index, 0, body)
        })
        .collect()
}

#[test]
fn a_parallel_violation_published_first_survives_a_depth_refusal_in_a_later_range() {
    let mut definitions = chain(0, 249, binary("eq", read(0), int(0)));
    definitions.push(definition(
        249,
        1,
        json!({"op":"if","condition":parameter(0),
            "consequent":{"op":"if","condition":parameter(0),"consequent":int(16),"alternative":int(0)},
            "alternative":int(0)}),
    ));
    definitions.extend(chain(250, 300, boolean(true)));
    let program = program(
        vec!["x"],
        vec![json!({"kind":"choose","slot":0,"domain":range(0, 15)})],
        json!({"kind":"assign","slot":0,"value":{"op":"if",
            "condition":binary("eq", read(0), int(0)),
            "consequent":call(249, vec![call(0, vec![])]),
            "alternative":{"op":"if","condition":call(250, vec![]),"consequent":read(0),"alternative":read(0)}}}),
        binary("lt", read(0), int(16)),
        definitions,
    );
    let result = on_large_stack(move || {
        let result = program.check_parallel(bounds(10_000_000), 2);
        std::mem::forget(program);
        result
    });
    let result = result.unwrap_or_else(|error| {
        panic!(
            "expected a published violation, observed error {}: {}",
            error.code, error.message
        )
    });
    let violation = result.violation.expect("violation");
    let trace: Vec<Vec<Value>> = violation
        .trace
        .iter()
        .map(|step| step.values.clone())
        .collect();
    assert_eq!(
        (result.status.as_str(), violation.name.as_str(), trace),
        (
            "invariant-violation",
            "Inv",
            vec![vec![Value::Int("0".into())], vec![Value::Int("16".into())]]
        )
    );
}

fn constant_reference_work(recursive: bool, references: usize) -> u64 {
    let elements: Vec<Json> = (1..=8).map(int).collect();
    let body = if recursive {
        json!({"op":"if","condition":boolean(false),"consequent":call(0, vec![]),
            "alternative":{"op":"cardinality","argument":{"op":"set","values":elements}}})
    } else {
        int(8)
    };
    let mut constant = definition(0, 0, body);
    constant["recursive"] = json!(recursive);
    let reference = binary("eq", call(0, vec![]), int(8));
    let invariant = (1..references).fold(reference.clone(), |left, _| {
        binary("and", left, reference.clone())
    });
    let program = program(
        vec!["x"],
        vec![json!({"kind":"assign","slot":0,"value":int(0)})],
        json!({"kind":"assign","slot":0,"value":int(0)}),
        invariant,
        vec![constant],
    );
    let result = expand(&program, 1_000_000, None);
    assert_eq!(
        (result.status.as_str(), result.states),
        ("complete", 1),
        "recursive={recursive} references={references}"
    );
    result.work
}

#[test]
fn constants_in_a_recursive_component_are_evaluated_at_every_reference() {
    let differences: Vec<(usize, u64)> = [1, 2, 8, 32]
        .into_iter()
        .map(|references| {
            (
                references,
                constant_reference_work(true, references)
                    - constant_reference_work(false, references),
            )
        })
        .collect();
    let (first_count, first) = differences[0];
    let (second_count, second) = differences[1];
    let per_reference = (second - first) / (second_count - first_count) as u64;
    assert!(
        per_reference > 0
            && differences.iter().all(|&(references, difference)| {
                difference == first + (references - first_count) as u64 * per_reference
            }),
        "expected the same positive work for every further reference, observed {differences:?}"
    );
}
