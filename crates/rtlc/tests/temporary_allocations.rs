use rtlc::ir::{Binding, Branch, Domain, Expression, Predicate, Scalar, Step};
use rtlc::{SafetyBounds, SafetyProgram};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

fn count() {
    let _ = ALLOCATIONS.try_with(|allocations| allocations.set(allocations.get() + 1));
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const ITERATIONS: usize = 64;

const VARIANT_TAG: (usize, u64) = (187, 71);
const SETS_OF_SETS: (usize, u64) = (462, 210);
const SETS_OF_TUPLES: (usize, u64) = (470, 210);
const TUPLE: (usize, u64) = (569, 709);
const SET: (usize, u64) = (309, 709);
const NESTED_BINDINGS: (usize, u64) = (295, 388);
const FUNCTION: (usize, u64) = (335, 261);
const RECORD: (usize, u64) = (567, 456);

fn int(value: i32) -> Expression {
    Expression::Literal {
        value: Scalar::Int(value),
    }
}

fn boolean(value: bool) -> Expression {
    Expression::Literal {
        value: Scalar::Bool(value),
    }
}

fn read() -> Expression {
    Expression::Read {
        slot: 0,
        next: false,
    }
}

fn equal(left: Expression, right: Expression) -> Expression {
    Expression::Eq {
        left: Box::new(left),
        right: Box::new(right),
    }
}

fn set(values: Vec<Expression>) -> Expression {
    Expression::Set { values }
}

fn tuple(values: Vec<Expression>) -> Expression {
    Expression::Tuple { values }
}

fn record(names: &[&str], value: impl Fn() -> Expression) -> Expression {
    Expression::Record {
        fields: names
            .iter()
            .map(|name| ((*name).to_string(), value()))
            .collect(),
    }
}

fn cardinality_is(argument: Expression, expected: i32) -> Expression {
    equal(
        Expression::Cardinality {
            argument: Box::new(argument),
        },
        int(expected),
    )
}

fn range(slot: usize, upper: usize) -> Binding {
    Binding {
        tuple_size: None,
        slot,
        domain: Domain::Range {
            lower: Box::new(int(1)),
            upper: Box::new(int(upper as i32)),
        },
    }
}

fn repeated(body: Expression) -> Expression {
    Expression::Forall {
        bounds: vec![range(0, ITERATIONS)],
        body: Box::new(body),
    }
}

fn program(initial: Expression, invariant: Expression) -> SafetyProgram {
    SafetyProgram {
        format: "modelt.safety-program".into(),
        version: 2,
        name: "TemporaryAllocations".into(),
        variables: vec!["x".into()],
        initial: vec![Branch {
            name: "Init".into(),
            steps: vec![Step::Assign {
                slot: 0,
                value: initial,
            }],
        }],
        next: vec![Branch {
            name: "Next".into(),
            steps: vec![Step::Assign {
                slot: 0,
                value: read(),
            }],
        }],
        invariants: vec![Predicate {
            name: "Inv".into(),
            expression: invariant,
        }],
        assumptions: vec![],
        check_deadlock: false,
        symmetry: None,
        initial_properties: vec![],
        action_properties: vec![],
        properties: vec![],
        fairness: vec![],
        constraints: vec![],
        action_constraints: vec![],
        definitions: Some(vec![]),
    }
}

fn bounds() -> SafetyBounds {
    SafetyBounds {
        max_depth: 4,
        max_states: 10,
        max_work: 10_000_000,
        max_temporal_nodes: None,
    }
}

fn measured(program: &SafetyProgram) -> (usize, u64) {
    let before = ALLOCATIONS.with(Cell::get);
    let result = program.check(bounds()).unwrap();
    let after = ALLOCATIONS.with(Cell::get);
    assert_eq!(result.status, "complete");
    let value = serde_json::to_value(&result).unwrap();
    assert_eq!(value["states"], 1);
    assert_eq!(value["generated"], 2);
    (after - after.min(before), value["work"].as_u64().unwrap())
}

fn refusal(program: &SafetyProgram) -> String {
    let error = program.check(bounds()).unwrap_err();
    assert_eq!(error.code, "protocol");
    error.message
}

fn assert_budget(
    name: &str,
    program: &SafetyProgram,
    (allocations_before, work): (usize, u64),
    saved: usize,
) {
    let (allocations, measured_work) = measured(program);
    assert_eq!(
        measured_work, work,
        "{name}: work must not change ({allocations} allocations)"
    );
    assert!(
        allocations + saved <= allocations_before,
        "{name}: {allocations} allocations, {allocations_before} before, at least {saved} fewer expected"
    );
}

#[test]
fn variant_tag_reads_the_key_without_listing_entries() {
    let tag = || Expression::VariantTag {
        argument: Box::new(read()),
    };
    let program = program(record(&["Tag"], || int(1)), repeated(equal(tag(), tag())));
    assert_budget("variant_tag", &program, VARIANT_TAG, 2 * ITERATIONS);
}

#[test]
fn ordering_sets_of_sets_collects_no_pairs() {
    let program = program(
        set(vec![
            set(vec![set(vec![int(1), int(2)])]),
            set(vec![set(vec![int(3), int(4)])]),
        ]),
        repeated(cardinality_is(
            Expression::Union {
                argument: Box::new(read()),
            },
            2,
        )),
    );
    assert_budget("sets_of_sets", &program, SETS_OF_SETS, ITERATIONS);
}

#[test]
fn ordering_sets_of_tuples_collects_no_pairs() {
    let program = program(
        set(vec![
            set(vec![tuple(vec![int(1), int(2)])]),
            set(vec![tuple(vec![int(3), int(4)])]),
        ]),
        repeated(cardinality_is(
            Expression::Union {
                argument: Box::new(read()),
            },
            2,
        )),
    );
    assert_budget("sets_of_tuples", &program, SETS_OF_TUPLES, ITERATIONS);
}

#[test]
fn a_five_element_tuple_is_sized_once() {
    let five = || tuple(vec![read(), read(), read(), read(), read()]);
    let program = program(int(1), repeated(equal(five(), five())));
    assert_budget("tuple", &program, TUPLE, 4 * ITERATIONS);
}

#[test]
fn a_five_element_set_is_sized_once() {
    let five = || set(vec![read(), read(), read(), read(), read()]);
    let program = program(int(1), repeated(equal(five(), five())));
    assert_budget("set", &program, SET, 2 * ITERATIONS);
}

#[test]
fn nested_bindings_copy_the_locals_once() {
    let program = program(
        int(1),
        repeated(Expression::Forall {
            bounds: vec![range(1, 2)],
            body: Box::new(boolean(true)),
        }),
    );
    assert_budget("nested_bindings", &program, NESTED_BINDINGS, ITERATIONS);
}

#[test]
fn first_binding_saves_one_allocation_per_unary_call() {
    use rtlc::ir::{BodyKind, Definition};
    let cost = |arity: usize, rounds: usize| {
        let mut arguments = vec![Expression::Bound { slot: 0 }];
        if arity == 2 {
            arguments.push(int(0));
        }
        let call = Expression::Call {
            definition: 0,
            arguments,
            captures: vec![],
        };
        let invariant = Expression::Forall {
            bounds: vec![range(0, rounds)],
            body: Box::new(equal(call, Expression::Bound { slot: 0 })),
        };
        let mut subject = program(int(0), invariant);
        subject.definitions = Some(vec![Definition {
            recursive: false,
            id: 0,
            parameter_count: arity,
            capture_count: 0,
            body_kind: BodyKind::Expression,
            local_scope: 0,
            body: Expression::Parameter { slot: 0 }.into(),
        }]);
        measured(&subject)
    };
    let growth = |arity| {
        let (once, start) = cost(arity, 1);
        let (many, end) = cost(arity, ITERATIONS);
        assert!(end > start);
        (many - once, end - start)
    };
    let (unary, work) = growth(1);
    let (binary, other) = growth(2);
    assert_eq!(work, other);
    assert_eq!(
        binary,
        unary + 2 * (ITERATIONS - 1),
        "unexpected call allocations: unary {unary}, binary {binary}"
    );
    let baseline = |rounds| {
        let value = Expression::Bound { slot: 0 };
        let direct = Expression::Forall {
            bounds: vec![range(0, rounds)],
            body: Box::new(equal(value.clone(), value)),
        };
        measured(&program(int(0), direct)).0
    };
    let shared = baseline(ITERATIONS) - baseline(1);
    assert_eq!(unary, shared + 4 * (ITERATIONS - 1));
    assert_eq!(binary, shared + 6 * (ITERATIONS - 1));
}

#[test]
fn a_function_with_one_bound_builds_no_key_vector() {
    let function = || Expression::Function {
        bounds: vec![range(0, ITERATIONS)],
        body: Box::new(Expression::Bound { slot: 0 }),
    };
    let program = program(int(1), equal(function(), function()));
    assert_budget("function", &program, FUNCTION, 2 * ITERATIONS);
}

#[test]
fn a_record_interns_field_names_without_copying() {
    let names = ["a", "b", "c"];
    let program = program(
        int(1),
        repeated(equal(record(&names, read), record(&names, read))),
    );
    assert_budget("record", &program, RECORD, 6 * ITERATIONS - names.len());
}

#[test]
fn variant_tag_refuses_what_is_not_a_singleton_string_domain() {
    let message = "Unsupported TLA input: VariantTag requires a singleton string domain";
    let tag = |initial: Expression| {
        program(
            initial,
            equal(
                Expression::VariantTag {
                    argument: Box::new(read()),
                },
                int(0),
            ),
        )
    };
    assert_eq!(refusal(&tag(record(&["A", "B"], || int(1)))), message);
    assert_eq!(refusal(&tag(record(&[], || int(1)))), message);
    assert_eq!(refusal(&tag(tuple(vec![int(1)]))), message);
    assert_eq!(refusal(&tag(int(1))), "Expected a collection or string");
    assert_eq!(refusal(&tag(set(vec![]))), "Expected a function");
}

#[test]
fn ordering_refuses_incomparable_nested_values_and_accepts_the_rest() {
    let union = |outer: Expression| {
        program(
            outer,
            cardinality_is(
                Expression::Union {
                    argument: Box::new(read()),
                },
                0,
            ),
        )
    };
    let incomparable_sets = set(vec![
        set(vec![set(vec![int(1)])]),
        set(vec![set(vec![boolean(true)])]),
    ]);
    let incomparable_functions = set(vec![
        set(vec![tuple(vec![int(1), int(2)])]),
        set(vec![tuple(vec![int(1), boolean(true)])]),
    ]);
    assert_eq!(
        refusal(&union(incomparable_sets)),
        "Incomparable TLA values"
    );
    assert_eq!(
        refusal(&union(incomparable_functions)),
        "Incomparable TLA values"
    );
    let different_lengths = set(vec![
        set(vec![set(vec![int(1), int(2)])]),
        set(vec![set(vec![boolean(true)])]),
    ]);
    let (_, work) = {
        let program = program(different_lengths, boolean(true));
        measured(&program)
    };
    assert!(work > 0);
}
