use rtlc::ir::{
    Binding, BodyKind, Branch, Definition, Domain, Expression, Predicate, Scalar, Step,
};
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

const MISS_ALLOCATIONS_BEFORE: usize = 6;
const REFERENCE_ALLOCATIONS_BEFORE: usize = 6;
const DISTINCT_ALLOCATIONS_BEFORE: usize = 1907;
const CAPTURE_LESS_ALLOCATIONS_BEFORE: usize = 506;
const DISTINCT: usize = 24;
const ITERATIONS: [usize; 2] = [64, 128];

fn int(value: i32) -> Expression {
    Expression::Literal {
        value: Scalar::Int(value),
    }
}

fn definition(id: usize, parameters: usize, captures: usize, body: Expression) -> Definition {
    Definition {
        recursive: false,
        id,
        parameter_count: parameters,
        capture_count: captures,
        body_kind: BodyKind::Expression,
        local_scope: if parameters == 1 && captures == 0 {
            1
        } else {
            0
        },
        body: body.into(),
    }
}

fn at_least_zero(call: Expression) -> Expression {
    Expression::Ge {
        left: Box::new(call),
        right: Box::new(int(0)),
    }
}

fn conjunction(parts: Vec<Expression>) -> Expression {
    parts
        .into_iter()
        .reduce(|left, right| Expression::And {
            left: Box::new(left),
            right: Box::new(right),
        })
        .unwrap()
}

fn program(definitions: Vec<Definition>) -> SafetyProgram {
    SafetyProgram {
        format: "modelt.safety-program".into(),
        version: 2,
        name: "Allocations".into(),
        variables: vec!["x".into()],
        initial: vec![Branch {
            name: "Init".into(),
            steps: vec![Step::Assign {
                slot: 0,
                value: int(0),
            }],
        }],
        next: vec![Branch {
            name: "Next".into(),
            steps: vec![Step::Assign {
                slot: 0,
                value: int(0),
            }],
        }],
        invariants: vec![Predicate {
            name: "Inv".into(),
            expression: Expression::Call {
                definition: 0,
                arguments: vec![Expression::Read {
                    slot: 0,
                    next: false,
                }],
                captures: vec![],
            },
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
        definitions: Some(definitions),
    }
}

fn loop_program(iterations: usize, references: usize) -> SafetyProgram {
    let call = Expression::Call {
        definition: 1,
        arguments: vec![],
        captures: vec![
            Expression::Bound { slot: 0 },
            Expression::Parameter { slot: 0 },
        ],
    };
    let body = Expression::Forall {
        bounds: vec![Binding {
            tuple_size: None,
            slot: 0,
            domain: Domain::Range {
                lower: Box::new(int(1)),
                upper: Box::new(int(iterations as i32)),
            },
        }],
        body: Box::new(conjunction(vec![at_least_zero(call); references])),
    };
    program(vec![
        definition(0, 1, 0, body),
        definition(
            1,
            0,
            2,
            Expression::Add {
                left: Box::new(Expression::Capture { slot: 0 }),
                right: Box::new(Expression::Capture { slot: 1 }),
            },
        ),
    ])
}

fn distinct_program(captures: Vec<Expression>) -> SafetyProgram {
    let calls = (1..=DISTINCT)
        .map(|id| {
            at_least_zero(Expression::Call {
                definition: id,
                arguments: vec![],
                captures: captures.clone(),
            })
        })
        .collect();
    let mut definitions = vec![definition(0, 1, 0, conjunction(calls))];
    definitions.extend((1..=DISTINCT).map(|id| {
        let body = if captures.is_empty() {
            int(id as i32)
        } else {
            Expression::Add {
                left: Box::new(Expression::Capture { slot: 0 }),
                right: Box::new(int(id as i32)),
            }
        };
        definition(id, 0, captures.len(), body)
    }));
    program(definitions)
}

fn allocations(program: &SafetyProgram) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    let result = program
        .check(SafetyBounds {
            max_depth: 4,
            max_states: 10,
            max_work: 10_000_000,
            max_temporal_nodes: None,
        })
        .unwrap();
    let after = ALLOCATIONS.with(Cell::get);
    assert_eq!(result.status, "complete");
    after - before
}

fn per_iteration(references: usize) -> usize {
    let [few, many] = ITERATIONS;
    (allocations(&loop_program(many, references)) - allocations(&loop_program(few, references)))
        / (many - few)
}

#[test]
fn a_missing_let_allocates_at_most_one_more_time_than_before() {
    assert!(per_iteration(1) <= MISS_ALLOCATIONS_BEFORE + 1);
}

#[test]
fn a_recorded_let_reference_allocates_less_than_an_evaluated_one() {
    let extra = per_iteration(2) - per_iteration(1);
    assert!(
        extra < REFERENCE_ALLOCATIONS_BEFORE,
        "{extra} allocations per extra reference, {REFERENCE_ALLOCATIONS_BEFORE} before"
    );
}

#[test]
fn recording_many_lets_in_one_frame_grows_the_table_logarithmically() {
    let total = allocations(&distinct_program(vec![Expression::Parameter { slot: 0 }]));
    assert!(
        total <= DISTINCT_ALLOCATIONS_BEFORE + DISTINCT + 1 + DISTINCT.ilog2() as usize + 1,
        "{total} allocations, {DISTINCT_ALLOCATIONS_BEFORE} before"
    );
}

#[test]
fn calls_without_captures_save_both_outer_bindings() {
    assert_eq!(
        allocations(&distinct_program(vec![])),
        CAPTURE_LESS_ALLOCATIONS_BEFORE - 2
    );
}
