#![allow(dead_code)]

use rtlc::ir::{
    Binding, BodyKind, Branch, Definition, Domain, Expression, Predicate, Scalar, Step,
    TemporalFormula, TemporalProperty, Update,
};
use rtlc::{SafetyBounds, SafetyProgram};

pub const KINDS: [&str; 24] = [
    "operator",
    "value",
    "call",
    "membership",
    "binding",
    "enabled",
    "bind-run",
    "lazy",
    "temporal",
    "forward",
    "capture",
    "mixed",
    "forward-set",
    "forward-function",
    "update",
    "function",
    "action",
    "record-hit",
    "let-capture",
    "let-hit-shallow-first",
    "let-hit-deep-first",
    "let-single",
    "closed-operator",
    "closed-alternating",
];

const PER_DEFINITION: usize = 30;
const RECORD_HIT_LEVELS: usize = 100;

fn int(value: i32) -> Expression {
    Expression::Literal {
        value: Scalar::Int(value),
    }
}

fn truth() -> Expression {
    Expression::Literal {
        value: Scalar::Bool(true),
    }
}

fn x() -> Expression {
    Expression::Read {
        slot: 0,
        next: false,
    }
}

fn call(definition: usize) -> Expression {
    Expression::Call {
        definition,
        arguments: vec![],
        captures: vec![],
    }
}

fn singleton(value: Expression) -> Expression {
    Expression::Set {
        values: vec![value],
    }
}

fn definition(id: usize, local_scope: usize, body: Expression) -> Definition {
    parametrized(id, 0, local_scope, body)
}

fn parametrized(
    id: usize,
    parameter_count: usize,
    local_scope: usize,
    body: Expression,
) -> Definition {
    Definition {
        recursive: false,
        id,
        parameter_count,
        capture_count: 0,
        body_kind: BodyKind::Expression,
        local_scope,
        body: body.into(),
    }
}

fn layered(
    size: usize,
    per: usize,
    leaf: Expression,
    layer: impl Fn(usize, Expression) -> Expression,
) -> (Expression, Vec<Definition>) {
    scoped(size, per, 0, leaf, layer)
}

fn scoped(
    size: usize,
    per: usize,
    local_scope: usize,
    leaf: Expression,
    layer: impl Fn(usize, Expression) -> Expression,
) -> (Expression, Vec<Definition>) {
    let count = size.div_ceil(per).max(1);
    let definitions = (0..count)
        .map(|id| {
            let levels = if id + 1 == count {
                size - per * (count - 1)
            } else {
                per
            };
            let inner = if id + 1 == count {
                leaf.clone()
            } else {
                call(id + 1)
            };
            definition(
                id,
                local_scope,
                (0..levels)
                    .rev()
                    .fold(inner, |inner, level| layer(level, inner)),
            )
        })
        .collect();
    (call(0), definitions)
}

#[derive(Clone, Copy)]
enum Passing {
    Argument,
    Capture,
}

fn reference(passing: Passing) -> Expression {
    match passing {
        Passing::Argument => Expression::Parameter { slot: 0 },
        Passing::Capture => Expression::Capture { slot: 0 },
    }
}

fn received(kind: &str, id: usize) -> Passing {
    match kind {
        "capture" => Passing::Capture,
        "mixed" if id % 2 == 1 => Passing::Capture,
        _ => Passing::Argument,
    }
}

fn forwarding_call(kind: &str, definition: usize, actual: Expression) -> Expression {
    let (arguments, captures) = match received(kind, definition) {
        Passing::Argument => (vec![actual], vec![]),
        Passing::Capture => (vec![], vec![actual]),
    };
    Expression::Call {
        definition,
        arguments,
        captures,
    }
}

fn forwarding_chain(kind: &str, size: usize) -> Vec<Definition> {
    let count = size.max(1);
    (0..count)
        .map(|id| {
            let own = reference(received(kind, id));
            let body = if id + 1 == count {
                own
            } else {
                forwarding_call(kind, id + 1, own)
            };
            let (parameter_count, capture_count) = match received(kind, id) {
                Passing::Argument => (1, 0),
                Passing::Capture => (0, 1),
            };
            Definition {
                recursive: false,
                id,
                parameter_count,
                capture_count,
                body_kind: BodyKind::Expression,
                local_scope: 0,
                body: body.into(),
            }
        })
        .collect()
}

fn forwarded(kind: &str, size: usize) -> (Expression, Vec<Definition>) {
    (
        forwarding_call(kind, 0, truth()),
        forwarding_chain(kind, size),
    )
}

fn forwarded_set(size: usize) -> (Expression, Vec<Definition>) {
    (
        Expression::SequenceIn {
            left: Box::new(Expression::Tuple { values: vec![] }),
            right: Box::new(forwarding_call(
                "forward",
                0,
                Expression::SequenceSet {
                    argument: Box::new(singleton(truth())),
                },
            )),
        },
        forwarding_chain("forward", size),
    )
}

fn forwarded_function(size: usize) -> (Expression, Vec<Definition>) {
    let function = Expression::Function {
        bounds: vec![Binding {
            tuple_size: None,
            slot: 0,
            domain: Domain::Set {
                values: vec![int(1)],
            },
        }],
        body: Box::new(x()),
    };
    (
        Expression::Ge {
            left: Box::new(Expression::At {
                target: Box::new(forwarding_call("forward", 0, function)),
                key: Box::new(int(1)),
            }),
            right: Box::new(int(0)),
        },
        forwarding_chain("forward", size),
    )
}

fn bindings(count: usize, body: Expression) -> Expression {
    Expression::Forall {
        bounds: (0..count)
            .map(|slot| Binding {
                tuple_size: None,
                slot,
                domain: Domain::Set {
                    values: vec![int(1)],
                },
            })
            .collect(),
        body: Box::new(body),
    }
}

fn enabled(steps: Vec<Step>) -> Expression {
    Expression::Enabled {
        branches: vec![Branch {
            name: "Step".into(),
            steps,
        }],
        subscript: None,
    }
}

fn chained(
    size: usize,
    local_scope: usize,
    body: impl Fn(usize, Expression) -> Expression,
) -> (Expression, Vec<Definition>) {
    let count = size.div_ceil(PER_DEFINITION).max(1);
    let definitions = (0..count)
        .map(|id| {
            let levels = if id + 1 == count {
                size - PER_DEFINITION * (count - 1)
            } else {
                PER_DEFINITION
            };
            let inner = if id + 1 == count {
                truth()
            } else {
                call(id + 1)
            };
            definition(id, local_scope, body(levels, inner))
        })
        .collect();
    (call(0), definitions)
}

fn parameter() -> Expression {
    Expression::Parameter { slot: 0 }
}

fn domain_size(argument: Expression) -> Expression {
    Expression::Cardinality {
        argument: Box::new(Expression::Domain {
            argument: Box::new(argument),
        }),
    }
}

fn domain_is_not_empty(argument: Expression) -> Expression {
    Expression::Ge {
        left: Box::new(domain_size(argument)),
        right: Box::new(int(1)),
    }
}

fn call_with(definition: usize, argument: Expression) -> Expression {
    Expression::Call {
        definition,
        arguments: vec![argument],
        captures: vec![],
    }
}

fn record_hit(size: usize) -> (Expression, Vec<Definition>) {
    let nested = RECORD_HIT_LEVELS;
    let mut definitions = vec![parametrized(0, 1, 0, parameter())];
    definitions.extend((1..=nested).map(|level| {
        parametrized(
            level,
            1,
            0,
            Expression::Record {
                fields: vec![("f".into(), call_with(level - 1, parameter()))],
            },
        )
    }));
    let reader = nested + 1;
    let first_chain_hop = reader + 1;
    let count = size.max(1);
    definitions.push(parametrized(
        reader,
        1,
        0,
        Expression::And {
            left: Box::new(domain_is_not_empty(parameter())),
            right: Box::new(call_with(first_chain_hop, parameter())),
        },
    ));
    definitions.extend((0..count).map(|hop| {
        let body = if hop + 1 == count {
            domain_is_not_empty(parameter())
        } else {
            call_with(first_chain_hop + hop + 1, parameter())
        };
        parametrized(first_chain_hop + hop, 1, 0, body)
    }));
    (call_with(reader, call_with(nested, truth())), definitions)
}

fn let_capture(size: usize) -> (Expression, Vec<Definition>) {
    let count = size.max(1);
    let definitions = (0..count)
        .map(|id| {
            let capture = Expression::Capture { slot: 0 };
            let body = if id + 1 == count {
                capture
            } else {
                Expression::Add {
                    left: Box::new(capture.clone()),
                    right: Box::new(Expression::Call {
                        definition: id + 1,
                        arguments: vec![],
                        captures: vec![capture],
                    }),
                }
            };
            Definition {
                recursive: false,
                id,
                parameter_count: 0,
                capture_count: 1,
                body_kind: BodyKind::Expression,
                local_scope: 0,
                body: body.into(),
            }
        })
        .collect();
    (
        Expression::Eq {
            left: Box::new(Expression::Call {
                definition: 0,
                arguments: vec![],
                captures: vec![x()],
            }),
            right: Box::new(int(0)),
        },
        definitions,
    )
}

const LET_BODY_DEPTH: usize = 220;

fn negated(levels: usize, inner: Expression) -> Expression {
    (0..levels).fold(inner, |inner, _| Expression::Neg {
        argument: Box::new(inner),
    })
}

fn let_hit(size: usize, deep_first: bool) -> (Expression, Vec<Definition>) {
    let_references(size, deep_first, true)
}

fn let_references(size: usize, deep_first: bool, twice: bool) -> (Expression, Vec<Definition>) {
    let reference = Expression::Call {
        definition: 1,
        arguments: vec![],
        captures: vec![parameter()],
    };
    let shallow = Expression::Eq {
        left: Box::new(reference.clone()),
        right: Box::new(int(1)),
    };
    let deep = Expression::Eq {
        left: Box::new(negated(size, reference)),
        right: Box::new(int(1)),
    };
    let (left, right) = if deep_first {
        (deep, shallow)
    } else {
        (shallow, deep)
    };
    let reader = if twice {
        Expression::And {
            left: Box::new(left),
            right: Box::new(right),
        }
    } else {
        left
    };
    let mut definitions = vec![parametrized(0, 1, 0, reader)];
    let count = LET_BODY_DEPTH.div_ceil(PER_DEFINITION);
    definitions.extend((0..count).map(|index| {
        let id = index + 1;
        let capture = Expression::Capture { slot: 0 };
        let body = if index + 1 == count {
            negated(LET_BODY_DEPTH - PER_DEFINITION * index, capture)
        } else {
            negated(
                PER_DEFINITION,
                Expression::Call {
                    definition: id + 1,
                    arguments: vec![],
                    captures: vec![capture],
                },
            )
        };
        Definition {
            recursive: false,
            id,
            parameter_count: 0,
            capture_count: 1,
            body_kind: BodyKind::Expression,
            local_scope: 0,
            body: body.into(),
        }
    }));
    (call_with(0, int(1)), definitions)
}

fn closed_operator(size: usize) -> (Expression, Vec<Definition>) {
    let count = size.max(1);
    let constant = Expression::Cardinality {
        argument: Box::new(call(count)),
    };
    let mut definitions: Vec<Definition> = (0..count)
        .map(|id| {
            let inner = if id + 1 == count {
                parameter()
            } else {
                call_with(id + 1, parameter())
            };
            parametrized(
                id,
                1,
                0,
                Expression::Add {
                    left: Box::new(inner),
                    right: Box::new(constant.clone()),
                },
            )
        })
        .collect();
    definitions.push(definition(count, 0, singleton(int(1))));
    (
        Expression::Ge {
            left: Box::new(call_with(0, int(0))),
            right: Box::new(int(0)),
        },
        definitions,
    )
}

fn closed_alternating(size: usize) -> (Expression, Vec<Definition>) {
    let count = size.max(1);
    let mut definitions = Vec::with_capacity(2 * count);
    for level in 0..count {
        definitions.push(definition(2 * level, 0, call_with(2 * level + 1, int(1))));
        let body = if level + 1 == count {
            parameter()
        } else {
            Expression::Add {
                left: Box::new(parameter()),
                right: Box::new(call(2 * level + 2)),
            }
        };
        definitions.push(parametrized(2 * level + 1, 1, 0, body));
    }
    (
        Expression::Ge {
            left: Box::new(call(0)),
            right: Box::new(int(0)),
        },
        definitions,
    )
}

fn invariant(size: usize, kind: &str) -> (Expression, Vec<Definition>) {
    match kind {
        "operator" => {
            let (root, definitions) =
                layered(size, PER_DEFINITION, x(), |_, inner| Expression::Neg {
                    argument: Box::new(inner),
                });
            (
                Expression::Ne {
                    left: Box::new(root),
                    right: Box::new(int(1000)),
                },
                definitions,
            )
        }
        "value" => {
            let (root, definitions) = layered(size, PER_DEFINITION / 2, int(1), |_, inner| {
                Expression::Cardinality {
                    argument: Box::new(singleton(inner)),
                }
            });
            (
                Expression::Ge {
                    left: Box::new(root),
                    right: Box::new(int(0)),
                },
                definitions,
            )
        }
        "call" => layered(size, 1, truth(), |_, inner| inner),
        "membership" => {
            let (root, definitions) =
                layered(size, PER_DEFINITION, singleton(truth()), |_, inner| {
                    Expression::SequenceSet {
                        argument: Box::new(inner),
                    }
                });
            (
                Expression::SequenceIn {
                    left: Box::new(Expression::Tuple { values: vec![] }),
                    right: Box::new(root),
                },
                definitions,
            )
        }
        "binding" => chained(size, PER_DEFINITION, bindings),
        "enabled" => chained(size, 0, |levels, inner| {
            let mut steps: Vec<Step> = (1..levels.max(1))
                .map(|_| Step::Guard {
                    expression: truth(),
                })
                .collect();
            steps.push(Step::Guard { expression: inner });
            enabled(steps)
        }),
        "bind-run" => chained(size, PER_DEFINITION, |levels, inner| {
            let mut steps: Vec<Step> = (0..levels)
                .map(|slot| Step::Bind {
                    slot,
                    domain: Domain::Set {
                        values: vec![int(1)],
                    },
                    tuple_size: None,
                })
                .collect();
            steps.push(Step::Guard { expression: inner });
            enabled(steps)
        }),
        "lazy" => {
            let (root, definitions) =
                layered(size, PER_DEFINITION / 2, x(), |_, inner| Expression::At {
                    target: Box::new(Expression::Tuple {
                        values: vec![inner],
                    }),
                    key: Box::new(int(1)),
                });
            (
                Expression::Ge {
                    left: Box::new(root),
                    right: Box::new(int(0)),
                },
                definitions,
            )
        }
        "forward" | "capture" | "mixed" => forwarded(kind, size),
        "forward-set" => forwarded_set(size),
        "record-hit" => record_hit(size),
        "let-capture" => let_capture(size),
        "let-hit-shallow-first" => let_hit(size, false),
        "let-hit-deep-first" => let_hit(size, true),
        "let-single" => let_references(size, false, false),
        "closed-operator" => closed_operator(size),
        "closed-alternating" => closed_alternating(size),
        "forward-function" => forwarded_function(size),
        "update" => {
            let (root, definitions) = layered(
                size,
                PER_DEFINITION,
                Expression::Tuple {
                    values: vec![int(0)],
                },
                |_, inner| Expression::Update {
                    target: Box::new(inner),
                    updates: vec![Update {
                        path: vec![int(1)],
                        value: int(1),
                    }],
                },
            );
            (
                Expression::Eq {
                    left: Box::new(Expression::At {
                        target: Box::new(root),
                        key: Box::new(int(1)),
                    }),
                    right: Box::new(int(1)),
                },
                definitions,
            )
        }
        "function" => scoped(
            size,
            PER_DEFINITION / 2,
            PER_DEFINITION / 2,
            truth(),
            |level, inner| Expression::At {
                target: Box::new(Expression::Function {
                    bounds: vec![Binding {
                        tuple_size: None,
                        slot: level,
                        domain: Domain::Set {
                            values: vec![int(1)],
                        },
                    }],
                    body: Box::new(inner),
                }),
                key: Box::new(int(1)),
            },
        ),
        _ => panic!("kind {kind}"),
    }
}

fn steps(size: usize) -> (Vec<Step>, Vec<Definition>) {
    let size = size.max(1);
    let count = size.div_ceil(PER_DEFINITION);
    let chunk = |index: usize| -> Vec<Step> {
        let last = index + 1 == count;
        let length = if last {
            size - PER_DEFINITION * (count - 1)
        } else {
            PER_DEFINITION
        };
        let mut steps: Vec<Step> = (1..length)
            .map(|_| Step::Guard {
                expression: truth(),
            })
            .collect();
        steps.push(if last {
            Step::Assign {
                slot: 0,
                value: int(0),
            }
        } else {
            Step::Call {
                definition: index + 1,
                arguments: vec![],
                captures: vec![],
            }
        });
        steps
    };
    let mut definitions = vec![definition(0, 0, truth())];
    definitions.extend((1..count).map(|index| Definition {
        recursive: false,
        id: index,
        parameter_count: 0,
        capture_count: 0,
        body_kind: BodyKind::Action,
        local_scope: 0,
        body: rtlc::ir::DefinitionBody::Action(vec![Branch {
            name: "Step".into(),
            steps: chunk(index),
        }]),
    }));
    (chunk(0), definitions)
}

fn temporal(size: usize) -> (TemporalFormula, Vec<Definition>) {
    let count = size.max(1);
    let call = |definition: usize| TemporalFormula::Call {
        definition,
        arguments: vec![],
        captures: vec![],
    };
    let definitions = (0..count)
        .map(|id| {
            let body = if id + 1 == count {
                TemporalFormula::Atom {
                    expression: truth(),
                }
            } else {
                call(id + 1)
            };
            Definition {
                recursive: false,
                id,
                parameter_count: 0,
                capture_count: 0,
                body_kind: BodyKind::Temporal,
                local_scope: 0,
                body: temporal_body(body),
            }
        })
        .collect();
    (call(0), definitions)
}

pub fn temporal_body(formula: TemporalFormula) -> rtlc::ir::DefinitionBody {
    rtlc::ir::DefinitionBody::Temporal(Box::new(formula))
}

pub fn program(kind: &str, size: usize) -> SafetyProgram {
    let mut next_steps = vec![Step::Assign {
        slot: 0,
        value: int(0),
    }];
    let (invariants, properties, definitions) = if kind == "temporal" {
        let (formula, definitions) = temporal(size);
        (
            vec![],
            vec![TemporalProperty {
                name: "Live".into(),
                formula,
            }],
            definitions,
        )
    } else if kind == "action" {
        let (steps, definitions) = steps(size);
        next_steps = steps;
        (vec![], vec![], definitions)
    } else {
        let (expression, definitions) = invariant(size, kind);
        (
            vec![Predicate {
                name: "Inv".into(),
                expression,
            }],
            vec![],
            definitions,
        )
    };
    SafetyProgram {
        format: "modelt.safety-program".into(),
        version: 2,
        name: "Stack".into(),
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
            steps: next_steps,
        }],
        invariants,
        assumptions: vec![],
        check_deadlock: false,
        symmetry: None,
        initial_properties: vec![],
        action_properties: vec![],
        properties,
        fairness: vec![],
        constraints: vec![],
        action_constraints: vec![],
        definitions: Some(definitions),
    }
}

pub fn bounds() -> SafetyBounds {
    SafetyBounds {
        max_depth: 10,
        max_states: 100,
        max_work: 1_000_000,
        max_temporal_nodes: Some(100_000),
    }
}

pub fn outcome(program: &SafetyProgram) -> String {
    match program.check(bounds()) {
        Ok(result) => format!(
            "{} reason={} states={} generated={} work={}",
            result.status,
            result.reason.as_deref().unwrap_or("-"),
            result.states,
            result.generated,
            result.work,
        ),
        Err(error) => format!("error {}: {}", error.code, error.message),
    }
}

pub fn on_stack(bytes: usize, program: SafetyProgram) -> String {
    std::thread::Builder::new()
        .stack_size(bytes)
        .spawn(move || {
            let result = outcome(&program);
            std::mem::forget(program);
            result
        })
        .expect("spawn")
        .join()
        .expect("join")
}

pub fn closed_function_references(padding: usize, body_levels: usize) -> SafetyProgram {
    let negated = |levels: usize, inner: Expression| {
        (0..levels).fold(inner, |inner, _| Expression::Neg {
            argument: Box::new(inner),
        })
    };
    let chunks = body_levels.div_ceil(PER_DEFINITION).max(1);
    let mut definitions: Vec<Definition> = (0..chunks)
        .map(|chunk| {
            let levels = if chunk + 1 == chunks {
                body_levels - PER_DEFINITION * (chunks - 1)
            } else {
                PER_DEFINITION
            };
            let inner = if chunk + 1 == chunks {
                Expression::Parameter { slot: 0 }
            } else {
                Expression::Call {
                    definition: chunk + 2,
                    arguments: vec![Expression::Parameter { slot: 0 }],
                    captures: vec![],
                }
            };
            parametrized(chunk + 1, 1, 0, negated(levels, inner))
        })
        .collect();
    let body = Expression::Call {
        definition: 1,
        arguments: vec![Expression::Bound { slot: 0 }],
        captures: vec![],
    };
    let head = definition(
        0,
        1,
        Expression::Function {
            bounds: vec![Binding {
                tuple_size: None,
                slot: 0,
                domain: Domain::Set {
                    values: vec![int(1)],
                },
            }],
            body: Box::new(body),
        },
    );
    let reference = || Expression::At {
        target: Box::new(call(0)),
        key: Box::new(int(1)),
    };
    let expected = if body_levels.is_multiple_of(2) { 1 } else { -1 };
    let zero = |value: Expression| Expression::Eq {
        left: Box::new(value),
        right: Box::new(int(expected)),
    };
    let first_pad = definitions.len() + 1;
    let pads: Vec<Definition> = (0..padding)
        .map(|pad| {
            let inner = if pad + 1 == padding {
                reference()
            } else {
                call(first_pad + pad + 1)
            };
            definition(first_pad + pad, 0, inner)
        })
        .collect();
    let padded = if padding == 0 {
        reference()
    } else {
        call(first_pad)
    };
    let mut program = program("function", 1);
    program.invariants = vec![Predicate {
        name: "Inv".into(),
        expression: Expression::And {
            left: Box::new(zero(reference())),
            right: Box::new(zero(padded)),
        },
    }];
    definitions.insert(0, head);
    definitions.extend(pads);
    program.definitions = Some(definitions);
    program
}

#[derive(Clone, Copy, Debug)]
pub enum ClosedCaller {
    Nullary,
    Operator,
    Root,
}

pub const CLOSED_CALLERS: [ClosedCaller; 3] = [
    ClosedCaller::Nullary,
    ClosedCaller::Operator,
    ClosedCaller::Root,
];
pub const OUTSIDE_RECURSION_WRAPPING: usize = 40;
const CLOSED_BODY_DEPTH: usize = 220;
const RECURSION_BODY_DEPTH: usize = 100;
const CLOSED_FIRST: usize = 1;

fn closed_chain(depth: usize) -> Vec<Definition> {
    let count = depth.div_ceil(PER_DEFINITION).max(1);
    (0..count)
        .map(|index| {
            let body = if index + 1 == count {
                negated(depth - PER_DEFINITION * index, int(1))
            } else {
                negated(PER_DEFINITION, call(CLOSED_FIRST + index + 1))
            };
            definition(CLOSED_FIRST + index, 0, body)
        })
        .collect()
}

fn closed_reference(wrapping: usize) -> Expression {
    let sign = if wrapping.is_multiple_of(2) { 1 } else { -1 };
    Expression::Eq {
        left: Box::new(negated(wrapping, call(CLOSED_FIRST))),
        right: Box::new(int(sign)),
    }
}

pub fn closed_head_reads(lazy: bool, warm: Option<usize>, padding: usize) -> SafetyProgram {
    let head = if lazy {
        Expression::Function {
            bounds: vec![Binding {
                tuple_size: None,
                slot: 0,
                domain: Domain::Set {
                    values: vec![call(CLOSED_FIRST)],
                },
            }],
            body: Box::new(Expression::Bound { slot: 0 }),
        }
    } else {
        Expression::Append {
            left: Box::new(Expression::Tuple { values: vec![] }),
            right: Box::new(call(CLOSED_FIRST)),
        }
    };
    let reference = |padding: usize| Expression::Eq {
        left: Box::new(negated(
            padding,
            Expression::At {
                target: Box::new(call(0)),
                key: Box::new(int(1)),
            },
        )),
        right: Box::new(int(if padding.is_multiple_of(2) { 1 } else { -1 })),
    };
    let checks = Expression::And {
        left: Box::new(warm.map_or_else(unreferenced_truth, reference)),
        right: Box::new(reference(padding)),
    };
    let mut definitions = vec![definition(0, usize::from(lazy), head)];
    definitions.extend(closed_chain(CLOSED_BODY_DEPTH));
    invariant_program(checks, definitions)
}

#[derive(Clone, Copy)]
pub enum ForwardedHeadDepth {
    Domain,
    Body,
}

pub fn forwarded_head_reads(
    depth: ForwardedHeadDepth,
    same_head: bool,
    padding: usize,
) -> SafetyProgram {
    let mut definitions = closed_chain(108);
    definitions[0].recursive = true;
    let shallow = definitions.len() + 1;
    let (domain, body) = match depth {
        ForwardedHeadDepth::Domain => (call(CLOSED_FIRST), int(1)),
        ForwardedHeadDepth::Body => (call(shallow), call(CLOSED_FIRST)),
    };
    let function = Expression::Function {
        bounds: vec![Binding {
            tuple_size: None,
            slot: 0,
            domain: Domain::Set {
                values: vec![domain],
            },
        }],
        body: Box::new(body),
    };
    definitions.insert(0, definition(0, 1, function.clone()));
    definitions.push(definition(shallow, 0, int(1)));
    let cold_head = definitions.len();
    definitions.push(definition(cold_head, 1, function));
    let capture = definitions.len();
    definitions.push(Definition {
        capture_count: 1,
        ..definition(capture, 0, reference(Passing::Capture))
    });
    let forward = definitions.len();
    definitions.push(parametrized(
        forward,
        1,
        0,
        forwarding_call("capture", capture, parameter()),
    ));

    let check = |padding: usize, value| Expression::Eq {
        left: Box::new(negated(padding, value)),
        right: Box::new(int(if padding.is_multiple_of(2) { 1 } else { -1 })),
    };
    let target = call_with(forward, call(if same_head { 0 } else { cold_head }));
    let probe = match depth {
        ForwardedHeadDepth::Domain => domain_size(target),
        ForwardedHeadDepth::Body => Expression::At {
            target: Box::new(target),
            key: Box::new(int(1)),
        },
    };
    invariant_program(
        Expression::And {
            left: Box::new(check(8, domain_size(call(0)))),
            right: Box::new(check(padding, probe)),
        },
        definitions,
    )
}

fn unreferenced_truth() -> Expression {
    Expression::Eq {
        left: Box::new(int(1)),
        right: Box::new(int(1)),
    }
}

pub fn invariant_program(expression: Expression, definitions: Vec<Definition>) -> SafetyProgram {
    let mut program = program("call", 1);
    program.invariants = vec![Predicate {
        name: "Inv".into(),
        expression: Expression::And {
            left: Box::new(Expression::Eq {
                left: Box::new(x()),
                right: Box::new(int(0)),
            }),
            right: Box::new(expression),
        },
    }];
    program.definitions = Some(definitions);
    program
}

pub fn recursive_head_references(warm: bool, body_levels: usize) -> SafetyProgram {
    let chunks = body_levels.div_ceil(PER_DEFINITION).max(1);
    let chain = (0..chunks).map(|chunk| {
        let levels = if chunk + 1 == chunks {
            body_levels - PER_DEFINITION * (chunks - 1)
        } else {
            PER_DEFINITION
        };
        let inner = if chunk + 1 == chunks {
            Expression::Parameter { slot: 0 }
        } else {
            Expression::Call {
                definition: chunk + 4,
                arguments: vec![Expression::Parameter { slot: 0 }],
                captures: vec![],
            }
        };
        let body = (0..levels).fold(inner, |inner, _| Expression::Neg {
            argument: Box::new(inner),
        });
        parametrized(chunk + 3, 1, 0, body)
    });
    let recursive = |id: usize, local_scope: usize, body: Expression| Definition {
        recursive: true,
        ..definition(id, local_scope, body)
    };
    let select = |consequent: Expression, again: usize| Expression::If {
        condition: Box::new(truth()),
        consequent: Box::new(consequent),
        alternative: Box::new(call(again)),
    };
    let function = Expression::Function {
        bounds: vec![Binding {
            tuple_size: None,
            slot: 0,
            domain: Domain::Set {
                values: vec![int(1)],
            },
        }],
        body: Box::new(Expression::Call {
            definition: 3,
            arguments: vec![Expression::Bound { slot: 0 }],
            captures: vec![],
        }),
    };
    let keys = Expression::Eq {
        left: Box::new(Expression::Domain {
            argument: Box::new(call(0)),
        }),
        right: Box::new(singleton(int(1))),
    };
    let mut definitions = vec![
        definition(0, 0, call(1)),
        recursive(1, 1, select(function, 1)),
        recursive(2, 0, select(keys, 2)),
    ];
    definitions.extend(chain);
    let expected = if body_levels.is_multiple_of(2) { 1 } else { -1 };
    let selected = Expression::Eq {
        left: Box::new(Expression::At {
            target: Box::new(call(0)),
            key: Box::new(int(1)),
        }),
        right: Box::new(int(expected)),
    };
    let mut program = program("function", 1);
    program.invariants = vec![Predicate {
        name: "Inv".into(),
        expression: if warm {
            Expression::And {
                left: Box::new(call(2)),
                right: Box::new(selected),
            }
        } else {
            selected
        },
    }];
    program.definitions = Some(definitions);
    program
}

pub fn domain_head_references(warm: bool, padding: usize) -> SafetyProgram {
    let function = Expression::Function {
        bounds: vec![Binding {
            tuple_size: None,
            slot: 0,
            domain: Domain::Set {
                values: vec![int(1)],
            },
        }],
        body: Box::new(int(0)),
    };
    let reference = || Expression::Eq {
        left: Box::new(Expression::Domain {
            argument: Box::new(call(0)),
        }),
        right: Box::new(singleton(int(1))),
    };
    let mut definitions = vec![definition(0, 1, function)];
    definitions.extend((0..padding).map(|pad| {
        let inner = if pad + 1 == padding {
            reference()
        } else {
            call(pad + 2)
        };
        definition(pad + 1, 0, inner)
    }));
    let padded = if padding == 0 { reference() } else { call(1) };
    let mut program = program("function", 1);
    program.invariants.clear();
    if warm {
        program.invariants.push(Predicate {
            name: "Warm".into(),
            expression: reference(),
        });
    }
    program.invariants.push(Predicate {
        name: "Inv".into(),
        expression: padded,
    });
    program.definitions = Some(definitions);
    program
}

pub fn closed_reads(caller: ClosedCaller, first: Option<usize>, second: usize) -> SafetyProgram {
    let reads = Expression::And {
        left: Box::new(first.map_or_else(unreferenced_truth, closed_reference)),
        right: Box::new(closed_reference(second)),
    };
    let (reader, invariant) = match caller {
        ClosedCaller::Nullary => (definition(0, 0, reads), call(0)),
        ClosedCaller::Operator => (parametrized(0, 1, 0, reads), call_with(0, int(1))),
        ClosedCaller::Root => (definition(0, 0, truth()), reads),
    };
    let mut definitions = vec![reader];
    definitions.extend(closed_chain(CLOSED_BODY_DEPTH));
    invariant_program(invariant, definitions)
}

pub fn closed_inside_recursion(levels: i32, outside: Option<usize>) -> SafetyProgram {
    let recursion = Definition {
        recursive: true,
        id: 0,
        parameter_count: 1,
        capture_count: 0,
        body_kind: BodyKind::Expression,
        local_scope: 0,
        body: Expression::If {
            condition: Box::new(Expression::Eq {
                left: Box::new(parameter()),
                right: Box::new(int(0)),
            }),
            consequent: Box::new(closed_reference(0)),
            alternative: Box::new(call_with(
                0,
                Expression::Sub {
                    left: Box::new(parameter()),
                    right: Box::new(int(1)),
                },
            )),
        }
        .into(),
    };
    let mut definitions = vec![recursion];
    definitions.extend(closed_chain(RECURSION_BODY_DEPTH));
    let invariant = Expression::And {
        left: Box::new(outside.map_or_else(unreferenced_truth, closed_reference)),
        right: Box::new(call_with(0, int(levels))),
    };
    invariant_program(invariant, definitions)
}
