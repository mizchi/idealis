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

const ITERATIONS: [usize; 2] = [64, 128];
const DEPTH: usize = 8;
const FRAME_WITH_LOCALS: usize = 3;
const FRAME_WITHOUT_LOCALS: usize = 2;

const WORK_DEEP_ARGUMENTS: [u64; 2] = [324, 644];
const WORK_SHALLOW_ARGUMENTS: [u64; 2] = [324, 644];
const WORK_DEEP_BODY: [u64; 2] = [132, 260];
const WORK_SHALLOW_BODY: [u64; 2] = [132, 260];
const WORK_INLINE_PARAMETERS: [u64; 2] = [68, 132];
const WORK_CAPTURES: [u64; 2] = [324, 644];
const WORK_INLINE_CAPTURES: [u64; 2] = [68, 132];
const WORK_TRIPLED: [u64; 2] = [324, 644];
const WORK_FORWARDED: [u64; 2] = [580, 1156];

fn int(value: i32) -> Expression {
    Expression::Literal {
        value: Scalar::Int(value),
    }
}

fn add(left: Expression, right: Expression) -> Expression {
    Expression::Add {
        left: Box::new(left),
        right: Box::new(right),
    }
}

fn read() -> Expression {
    Expression::Read {
        slot: 0,
        next: false,
    }
}

fn bound() -> Expression {
    Expression::Bound { slot: 0 }
}

fn chain(leaf: Expression, depth: usize) -> Expression {
    (0..depth).fold(leaf, |inner, _| add(bound(), inner))
}

fn at_least_zero(value: Expression) -> Expression {
    Expression::Ge {
        left: Box::new(add(value, read())),
        right: Box::new(int(0)),
    }
}

fn range(upper: usize) -> Binding {
    Binding {
        tuple_size: None,
        slot: 0,
        domain: Domain::Range {
            lower: Box::new(int(1)),
            upper: Box::new(int(upper as i32)),
        },
    }
}

fn repeated(iterations: usize, body: Expression) -> Expression {
    Expression::Forall {
        bounds: vec![range(iterations)],
        body: Box::new(body),
    }
}

fn definition(id: usize, parameters: usize, captures: usize, body: Expression) -> Definition {
    Definition {
        recursive: false,
        id,
        parameter_count: parameters,
        capture_count: captures,
        body_kind: BodyKind::Expression,
        local_scope: 0,
        body: body.into(),
    }
}

fn sum_of(references: Vec<Expression>) -> Expression {
    references.into_iter().reduce(add).unwrap()
}

fn pick() -> Definition {
    definition(
        0,
        3,
        0,
        sum_of((0..3).map(|slot| Expression::Parameter { slot }).collect()),
    )
}

fn pick_with_captures() -> Definition {
    definition(
        1,
        1,
        2,
        sum_of(vec![
            Expression::Parameter { slot: 0 },
            Expression::Capture { slot: 0 },
            Expression::Capture { slot: 1 },
        ]),
    )
}

fn forwarding_to_pick() -> Definition {
    definition(
        2,
        1,
        0,
        call(0, vec![Expression::Parameter { slot: 0 }; 3], vec![]),
    )
}

fn tripled() -> Definition {
    definition(3, 1, 0, sum_of(vec![Expression::Parameter { slot: 0 }; 3]))
}

fn call(definition: usize, arguments: Vec<Expression>, captures: Vec<Expression>) -> Expression {
    Expression::Call {
        definition,
        arguments,
        captures,
    }
}

fn program(invariant: Expression) -> SafetyProgram {
    SafetyProgram {
        format: "modelt.safety-program".into(),
        version: 2,
        name: "CallArgumentAllocations".into(),
        variables: vec!["x".into()],
        initial: vec![Branch {
            name: "Init".into(),
            steps: vec![Step::Assign {
                slot: 0,
                value: int(1),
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
        definitions: Some(vec![
            pick(),
            pick_with_captures(),
            forwarding_to_pick(),
            tripled(),
        ]),
    }
}

fn measured(program: &SafetyProgram) -> (usize, u64) {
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
    let value = serde_json::to_value(&result).unwrap();
    assert_eq!(value["states"], 1);
    assert_eq!(value["generated"], 2);
    (after - after.min(before), value["work"].as_u64().unwrap())
}

fn per_iteration(name: &str, build: impl Fn(usize) -> SafetyProgram, work: [u64; 2]) -> usize {
    let [few, many] = ITERATIONS;
    let (few_allocations, few_work) = measured(&build(few));
    let (many_allocations, many_work) = measured(&build(many));
    assert_eq!([few_work, many_work], work, "{name}: work must not change");
    (many_allocations - few_allocations) / (many - few)
}

fn arguments_of_depth(depth: usize) -> impl Fn(usize) -> SafetyProgram {
    move |iterations| {
        program(repeated(
            iterations,
            at_least_zero(call(0, vec![chain(bound(), depth); 3], vec![])),
        ))
    }
}

fn function_body_of_depth(depth: usize) -> impl Fn(usize) -> SafetyProgram {
    move |iterations| {
        let function = Expression::Function {
            bounds: vec![Binding {
                tuple_size: None,
                slot: 1,
                domain: Domain::Range {
                    lower: Box::new(int(1)),
                    upper: Box::new(int(2)),
                },
            }],
            body: Box::new(chain(Expression::Bound { slot: 1 }, depth)),
        };
        program(repeated(
            iterations,
            at_least_zero(Expression::At {
                target: Box::new(function),
                key: Box::new(int(1)),
            }),
        ))
    }
}

#[test]
fn a_call_does_not_copy_its_argument_expressions() {
    let shallow = per_iteration(
        "shallow arguments",
        arguments_of_depth(0),
        WORK_SHALLOW_ARGUMENTS,
    );
    let deep = per_iteration(
        "deep arguments",
        arguments_of_depth(DEPTH),
        WORK_DEEP_ARGUMENTS,
    );
    assert_eq!(
        deep, shallow,
        "allocations per call grow with the size of the argument expressions"
    );
}

#[test]
fn a_lazy_function_does_not_copy_its_body() {
    let shallow = per_iteration("shallow body", function_body_of_depth(0), WORK_SHALLOW_BODY);
    let deep = per_iteration("deep body", function_body_of_depth(DEPTH), WORK_DEEP_BODY);
    assert_eq!(
        deep, shallow,
        "allocations per lazy function grow with the size of its body"
    );
}

#[test]
fn a_call_frame_with_locals_allocates_three_times() {
    let inline = per_iteration(
        "inline",
        |iterations| {
            program(repeated(
                iterations,
                at_least_zero(sum_of(vec![bound(); 3])),
            ))
        },
        WORK_INLINE_PARAMETERS,
    );
    let called = per_iteration("called", arguments_of_depth(0), WORK_SHALLOW_ARGUMENTS);
    assert!(
        called - inline <= FRAME_WITH_LOCALS,
        "{} allocations per call frame, at most {FRAME_WITH_LOCALS} expected",
        called - inline
    );
}

#[test]
fn a_call_frame_with_arguments_and_captures_allocates_three_times() {
    let inline = per_iteration(
        "inline",
        |iterations| {
            program(repeated(
                iterations,
                at_least_zero(sum_of(vec![bound(), bound(), read()])),
            ))
        },
        WORK_INLINE_CAPTURES,
    );
    let called = per_iteration(
        "called with captures",
        |iterations| {
            program(repeated(
                iterations,
                at_least_zero(call(1, vec![bound()], vec![bound(), read()])),
            ))
        },
        WORK_CAPTURES,
    );
    assert!(
        called - inline <= FRAME_WITH_LOCALS,
        "{} allocations per call frame, at most {FRAME_WITH_LOCALS} expected",
        called - inline
    );
}

#[test]
fn a_call_frame_without_locals_allocates_twice() {
    let tripled = per_iteration(
        "tripled",
        |iterations| {
            program(repeated(
                iterations,
                at_least_zero(call(3, vec![bound()], vec![])),
            ))
        },
        WORK_TRIPLED,
    );
    let forwarded = per_iteration(
        "forwarded to pick",
        |iterations| {
            program(repeated(
                iterations,
                at_least_zero(call(2, vec![bound()], vec![])),
            ))
        },
        WORK_FORWARDED,
    );
    assert!(
        forwarded - tripled <= FRAME_WITHOUT_LOCALS,
        "{} allocations per call frame, at most {FRAME_WITHOUT_LOCALS} expected",
        forwarded - tripled
    );
}
