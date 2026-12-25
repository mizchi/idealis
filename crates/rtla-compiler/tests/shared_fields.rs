use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::ir::{DefinitionBody, Step};
use rtlc::{SafetyBounds, SafetyProgram, Value};

const BOUNDS: SafetyBounds = SafetyBounds {
    max_depth: 16,
    max_states: 128,
    max_work: 1_000_000,
    max_temporal_nodes: None,
};

const LAMPS: &str = r"---- MODULE Lamps ----
EXTENDS Naturals
VARIABLES a, b, meter, ok
Larger(p, q) == IF p > q THEN p ELSE q
Output(bit, delta, reading) == [lamp |-> (bit + delta) % 2, level |-> reading]
Keep(was, now) == was /\ now
Init == a = 0 /\ b = 0 /\ meter = [peak |-> 0] /\ ok = TRUE
Flip(delta) ==
    \E side \in {0, 1} :
        \E signal \in {0, 1} :
            LET light == IF side = 0 THEN a ELSE b
                raised == [meter EXCEPT !.peak = Larger(meter.peak, signal)]
                changed == Output(light, delta, raised)
            IN  /\ a < 2
                /\ a' = IF side = 0 THEN changed.lamp ELSE a
                /\ b' = IF side = 1 THEN changed.lamp ELSE b
                /\ meter' = changed.level
                /\ ok' = Keep(ok, changed.lamp < 2)
Next == Flip(1)
Safe == ok /\ a < 2 /\ b < 2 /\ meter.peak < 2
Dark == a = 0
====";

fn compile(source: &str, invariant: &str) -> SafetyProgram {
    let module = rtla::parse_module(source).unwrap();
    let config = rtla::parse_config(&format!(
        "INIT Init\nNEXT Next\nINVARIANT {invariant}\nCHECK_DEADLOCK FALSE\n"
    ))
    .unwrap();
    compile_with_options(
        &module,
        &config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
}

fn range() -> String {
    LAMPS.replace(r"side \in {0, 1}", r"side \in 0..1")
}

fn bindings(program: &SafetyProgram) -> usize {
    let groups: Vec<_> = program
        .definitions
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|d| match &d.body {
            DefinitionBody::Action(branches) => Some(branches),
            _ => None,
        })
        .collect();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 1);
    groups[0][0]
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Bind { .. }))
        .count()
}

fn state(i: usize) -> Vec<Value> {
    let bit = |offset: usize| Value::Int(((i >> offset) & 1).to_string());
    vec![
        bit(2),
        bit(1),
        Value::Record(vec![("peak".into(), bit(0))]),
        Value::Bool(true),
    ]
}

#[test]
fn shares_the_selected_record_only_for_explicit_choices() {
    assert_eq!(bindings(&compile(&range(), "Safe")), 2);
    assert!(
        bindings(&compile(LAMPS, "Safe")) > 2,
        "missing shared binding"
    );
}

#[test]
fn preserves_the_multiplicity_of_every_lamp_transition() {
    for source in [range().as_str(), LAMPS] {
        let program = compile(source, "Safe");
        let result = program.check(BOUNDS).unwrap();
        assert_eq!(result.status, "complete");
        assert_eq!((result.states, result.generated, result.depth), (8, 33, 2));
        let graph = program.reachable_graph(BOUNDS).unwrap();
        assert_eq!(graph.states.len(), 8);
        assert_eq!(graph.successors.len(), 8);
        let index = |i| {
            graph
                .states
                .iter()
                .position(|row| row == &state(i))
                .unwrap()
        };
        assert_eq!(graph.initial, vec![index(0)]);
        for i in 0..8 {
            let mut edges = graph.successors[index(i)].clone();
            let mut expected = [i ^ 4, (i ^ 4) | 1, i ^ 2, (i ^ 2) | 1].map(index);
            edges.sort_unstable();
            expected.sort_unstable();
            assert_eq!(edges, expected, "incorrect successor for {i}");
        }
    }
}

#[test]
fn retains_the_shortest_trace_and_the_callers_action_name() {
    for source in [range().as_str(), LAMPS] {
        let result = compile(source, "Dark").check(BOUNDS).unwrap();
        assert_eq!(result.status, "invariant-violation");
        let fault = result.violation.unwrap();
        assert_eq!(fault.name, "Dark");
        assert_eq!(fault.trace.len(), 2);
        assert_eq!(fault.trace[0].action, None);
        assert_eq!(fault.trace[0].values, state(0));
        assert_eq!(fault.trace[1].action.as_deref(), Some("Flip"));
        assert_eq!(fault.trace[1].values, state(4));
    }
}

#[test]
fn evaluates_the_record_only_beyond_the_guard() {
    let active = LAMPS
        .replace("(bit + delta) % 2", r"bit \div delta")
        .replace("Flip(1)", "Flip(0)");
    let inactive = active.replacen("a < 2", "a < 0", 1);
    let stopped = compile(&inactive, "Safe").check(BOUNDS).unwrap();
    assert_eq!(stopped.status, "complete");
    assert_eq!(
        (stopped.states, stopped.generated, stopped.depth),
        (1, 1, 0)
    );
    let failure = compile(&active, "Safe").check(BOUNDS).unwrap_err();
    assert!(
        failure.message.contains("zero") || failure.message.contains("positive divisor"),
        "{}",
        failure.message
    );
}

#[test]
fn sharing_keeps_the_state_depth_and_work_limits() {
    for source in [range().as_str(), LAMPS] {
        let program = compile(source, "Safe");
        let exact = SafetyBounds {
            max_states: 8,
            max_depth: 2,
            ..BOUNDS
        };
        let full = program.check(exact).unwrap();
        assert_eq!(full.status, "complete");
        assert_eq!((full.states, full.generated, full.depth), (8, 33, 2));
        assert!(full.work > 1);
        let enough = SafetyBounds {
            max_work: full.work,
            ..exact
        };
        assert_eq!(program.check(enough).unwrap(), full);
        let states = SafetyBounds {
            max_states: 7,
            ..exact
        };
        let depth = SafetyBounds {
            max_depth: 1,
            ..exact
        };
        let work = SafetyBounds {
            max_work: full.work - 1,
            ..exact
        };
        let bounded = |limits, reason| {
            let partial = program.check(limits).unwrap();
            assert_eq!(partial.status, "bounded");
            assert_eq!(partial.reason.as_deref(), Some(reason));
            assert!(partial.violation.is_none());
            assert!(partial.states <= limits.max_states as usize);
            assert!(partial.depth <= limits.max_depth);
            assert!(partial.work <= limits.max_work);
            partial
        };
        let capped = bounded(states, "states");
        assert_eq!((capped.states, capped.depth), (7, 2));
        let shallow = bounded(depth, "depth");
        assert_eq!((shallow.states, shallow.depth), (5, 1));
        assert_eq!(bounded(work, "work").work, work.max_work);
    }
}
