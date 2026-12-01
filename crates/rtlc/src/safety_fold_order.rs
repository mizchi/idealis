use crate::ir::{Branch, Definition, DefinitionBody, Expression, Step};
use std::collections::HashMap;

const CALL_NESTING_LIMIT: usize = 64;
const SUMMARIES_PER_DEFINITION: usize = 4;
const SUMMARIES_SLACK: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OrderIndependence {
    Dependent,
    Constant,
    Union,
    Selector,
    Reset,
    Aggregate,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Reference {
    Bound(usize),
    Parameter(usize),
    Capture(usize),
}

impl Reference {
    pub(crate) fn is(self, expression: &Expression) -> bool {
        match (self, expression) {
            (Self::Bound(slot), Expression::Bound { slot: found })
            | (Self::Parameter(slot), Expression::Parameter { slot: found })
            | (Self::Capture(slot), Expression::Capture { slot: found }) => slot == *found,
            _ => false,
        }
    }
}

pub(crate) fn mentions(expression: &Expression, references: &[Reference]) -> bool {
    if references.iter().any(|reference| reference.is(expression)) {
        return true;
    }
    match expression {
        Expression::Enabled {
            branches,
            subscript,
        } => {
            branches
                .iter()
                .any(|branch| branch_mentions(branch, references))
                || subscript
                    .as_deref()
                    .is_some_and(|subscript| mentions(subscript, references))
        }
        Expression::Frame {
            arguments,
            captures,
            ..
        } => arguments
            .iter()
            .chain(captures)
            .any(|child| mentions(child, references)),
        _ => expression
            .children()
            .into_iter()
            .any(|child| mentions(child, references)),
    }
}

fn branch_mentions(branch: &Branch, references: &[Reference]) -> bool {
    branch.steps.iter().any(|step| match step {
        Step::Guard { expression }
        | Step::Assign {
            value: expression, ..
        } => mentions(expression, references),
        Step::Bind { domain, .. } | Step::Choose { domain, .. } => domain
            .children()
            .into_iter()
            .any(|child| mentions(child, references)),
        Step::Call {
            arguments,
            captures,
            ..
        }
        | Step::Frame {
            arguments,
            captures,
            ..
        } => arguments
            .iter()
            .chain(captures)
            .any(|child| mentions(child, references)),
    })
}

fn is_union(expression: &Expression, accumulator: Reference) -> bool {
    match expression {
        Expression::UnmatchedCase { .. } => true,
        Expression::Cup { left, right } => {
            (accumulator.is(left) && !mentions(right, &[accumulator]))
                || (accumulator.is(right) && !mentions(left, &[accumulator]))
        }
        Expression::If {
            condition,
            consequent,
            alternative,
        } => {
            !mentions(condition, &[accumulator])
                && is_union(consequent, accumulator)
                && is_union(alternative, accumulator)
        }
        _ => accumulator.is(expression),
    }
}

pub(crate) fn callee_references(
    arguments: &[Expression],
    captures: &[Expression],
    references: &[Reference],
) -> Option<Vec<Reference>> {
    let mut callee = Vec::new();
    for (index, argument) in arguments.iter().enumerate() {
        if references.iter().any(|reference| reference.is(argument)) {
            callee.push(Reference::Parameter(index));
        } else if mentions(argument, references) {
            return None;
        }
    }
    for (index, capture) in captures.iter().enumerate() {
        if references.iter().any(|reference| reference.is(capture)) {
            callee.push(Reference::Capture(index));
        } else if mentions(capture, references) {
            return None;
        }
    }
    Some(callee)
}

#[derive(Clone, Copy, Default)]
struct Leaves {
    kept: bool,
    selected: bool,
    nesting: usize,
}

impl Leaves {
    fn join(&mut self, other: Self) {
        self.kept |= other.kept;
        self.selected |= other.selected;
        self.nesting = self.nesting.max(other.nesting);
    }
}

struct SelectorWalk<'a> {
    definitions: &'a [Definition],
    summaries: HashMap<(usize, Vec<Reference>), Option<Leaves>>,
    capacity: usize,
}

impl SelectorWalk<'_> {
    fn walk(
        &mut self,
        expression: &Expression,
        references: &[Reference],
        depth: usize,
    ) -> Option<Leaves> {
        let mut leaves = Leaves::default();
        let mut node = expression;
        loop {
            if references.iter().any(|reference| reference.is(node)) {
                leaves.kept = true;
                return Some(leaves);
            }
            match node {
                Expression::If {
                    condition,
                    consequent,
                    alternative,
                } => {
                    if mentions(condition, references) {
                        return None;
                    }
                    leaves.join(self.walk(consequent, references, depth)?);
                    node = alternative;
                }
                Expression::UnmatchedCase { .. } => return Some(leaves),
                Expression::Call {
                    definition,
                    arguments,
                    captures,
                } if mentions(node, references) => {
                    let callee = callee_references(arguments, captures, references)?;
                    let inner = self.summary(*definition, callee, depth + 1)?;
                    leaves.join(Leaves {
                        nesting: inner.nesting + 1,
                        ..inner
                    });
                    return (leaves.nesting <= CALL_NESTING_LIMIT).then_some(leaves);
                }
                _ if !mentions(node, references) => {
                    leaves.selected = true;
                    return Some(leaves);
                }
                _ => return None,
            }
        }
    }

    fn summary(
        &mut self,
        definition: usize,
        references: Vec<Reference>,
        depth: usize,
    ) -> Option<Leaves> {
        if depth > CALL_NESTING_LIMIT {
            return None;
        }
        let key = (definition, references);
        if let Some(found) = self.summaries.get(&key) {
            return *found;
        }
        if self.summaries.len() >= self.capacity {
            return None;
        }
        self.summaries.insert(key.clone(), None);
        let Some(Definition {
            recursive: false,
            body: DefinitionBody::Expression(body),
            ..
        }) = self.definitions.get(definition)
        else {
            return None;
        };
        let leaves = self.walk(body, &key.1, depth);
        self.summaries.insert(key, leaves);
        leaves
    }
}

fn is_selector(body: &Expression, references: &[Reference], definitions: &[Definition]) -> bool {
    SelectorWalk {
        definitions,
        summaries: HashMap::new(),
        capacity: SUMMARIES_PER_DEFINITION * definitions.len() + SUMMARIES_SLACK,
    }
    .walk(body, references, 0)
    .is_some_and(|leaves| leaves.kept && leaves.selected)
}

pub(crate) enum Aggregate<'a> {
    Count {
        guard: &'a Expression,
        amount: i32,
    },
    Boolean {
        and: bool,
        term: &'a Expression,
    },
    Extremum {
        maximum: bool,
        guard: Option<&'a Expression>,
        score: &'a Expression,
    },
}

fn without_boolean_identity(mut expression: &Expression) -> &Expression {
    loop {
        expression = match expression {
            Expression::And { left, right }
                if matches!(
                    left.as_ref(),
                    Expression::Literal {
                        value: crate::ir::Scalar::Bool(true)
                    }
                ) =>
            {
                right
            }
            Expression::Or { left, right }
                if matches!(
                    left.as_ref(),
                    Expression::Literal {
                        value: crate::ir::Scalar::Bool(false)
                    }
                ) =>
            {
                right
            }
            _ => return expression,
        };
    }
}

pub(crate) fn aggregate(body: &Expression, accumulator: Reference) -> Option<Aggregate<'_>> {
    let independent = |expression| !mentions(expression, &[accumulator]);
    // Only Boolean aggregates preserve the operand checks of TRUE /\ and FALSE \/.
    let boolean_body = without_boolean_identity(body);
    if let Expression::And { left, right } | Expression::Or { left, right } = boolean_body
        && accumulator.is(without_boolean_identity(left))
        && independent(right)
    {
        return Some(Aggregate::Boolean {
            and: matches!(boolean_body, Expression::And { .. }),
            term: right,
        });
    }
    match body {
        Expression::If {
            condition,
            consequent,
            alternative,
        } if accumulator.is(alternative) => {
            if independent(condition)
                && let Expression::Add { left, right } = consequent.as_ref()
                && accumulator.is(left)
                && let Expression::Literal {
                    value: crate::ir::Scalar::Int(amount),
                } = right.as_ref()
            {
                return Some(Aggregate::Count {
                    guard: condition,
                    amount: *amount,
                });
            }
            let (guard, comparison) = match condition.as_ref() {
                Expression::And { left, right } if independent(left) => {
                    (Some(left.as_ref()), right.as_ref())
                }
                comparison => (None, comparison),
            };
            let (maximum, score, previous) = match comparison {
                Expression::Gt { left, right } => (true, left, right),
                Expression::Lt { left, right } => (false, left, right),
                _ => return None,
            };
            (accumulator.is(previous) && independent(score) && score == consequent).then_some(
                Aggregate::Extremum {
                    maximum,
                    guard,
                    score,
                },
            )
        }
        _ => None,
    }
}

pub(crate) fn classify(
    accumulator: usize,
    body: &Expression,
    definitions: &[Definition],
) -> OrderIndependence {
    let (callee, accumulator, element) = match body {
        Expression::Call {
            definition,
            arguments,
            captures,
        } => {
            let slots = [
                Reference::Bound(accumulator),
                Reference::Bound(accumulator + 1),
            ];
            let Some(Definition {
                body: DefinitionBody::Expression(callee),
                ..
            }) = definitions.get(*definition)
            else {
                return OrderIndependence::Dependent;
            };
            if !arguments
                .iter()
                .chain(captures)
                .any(|operand| mentions(operand, &slots))
            {
                return OrderIndependence::Constant;
            }
            let canonical = matches!(
                arguments.as_slice(),
                [
                    Expression::Bound { slot: first },
                    Expression::Bound { slot: second },
                ] if *first == accumulator && *second == accumulator + 1
            ) && !captures.iter().any(|capture| mentions(capture, &slots));
            if !canonical {
                let selector = mentions(body, &slots[1..])
                    && callee_references(arguments, captures, &slots[..1])
                        .is_some_and(|references| is_selector(callee, &references, definitions));
                return if selector {
                    OrderIndependence::Selector
                } else {
                    OrderIndependence::Dependent
                };
            }
            (callee, Reference::Parameter(0), Reference::Parameter(1))
        }
        _ => (
            body,
            Reference::Bound(accumulator),
            Reference::Bound(accumulator + 1),
        ),
    };
    if !mentions(callee, &[element]) {
        OrderIndependence::Constant
    } else if is_union(callee, accumulator) {
        OrderIndependence::Union
    } else if aggregate(callee, accumulator).is_some() {
        OrderIndependence::Aggregate
    } else if !mentions(callee, &[accumulator]) {
        OrderIndependence::Reset
    } else if is_selector(callee, &[accumulator], definitions) {
        OrderIndependence::Selector
    } else {
        OrderIndependence::Dependent
    }
}
