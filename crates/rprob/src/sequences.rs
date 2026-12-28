use crate::compile::{Environment, Escape, IntegerOperand, Integers, Number, Predicate, Term};
use crate::{indexed, indexed_sets, value_sets};
use idealis_syntax::{Compare, Expr, Formula, Int, Model, Mult, Shape};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One value that an expression builds, such as an element of a sequence.
/// Only a value with a code can be stored; the others may still be removed
/// before a set or a sequence is stored, counted, or compared (#426, #428).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Item {
    Code(u64),
    /// An integer outside `scope Int`.
    Outside(i64),
    /// A record, a variant or a sequence that has no code.
    Built(Box<Built>),
}

/// The parts of a value without a code. A value has a code if its parts
/// allow one, so two values are equal where their parts are.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Built {
    /// `CaseLayout::mask` of the case of a variant, and none for other values.
    pub(crate) case: u64,
    pub(crate) parts: Vec<Item>,
    /// Why the value has no code, which its parts decide.
    pub(crate) escape: Escape,
}

impl Item {
    /// The value of `code`, or the one of its parts if there is none.
    pub(crate) fn new(
        code: Option<u64>,
        case: u64,
        parts: Vec<Self>,
        escape: impl FnOnce() -> Escape,
    ) -> Self {
        match code {
            Some(code) => Self::Code(code),
            None => Self::Built(Box::new(Built {
                case,
                parts,
                escape: escape(),
            })),
        }
    }

    pub(crate) fn code(&self) -> Option<u64> {
        match self {
            Self::Code(code) => Some(*code),
            Self::Outside(_) | Self::Built(_) => None,
        }
    }

    /// Why the value cannot be stored.
    pub(crate) fn escape(&self) -> Option<Escape> {
        match self {
            Self::Code(_) => None,
            Self::Outside(_) => Some(Escape::Scope),
            Self::Built(built) => Some(built.escape),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Encoding {
    Bits(Arc<Layout>),
    Ordinal(Arc<indexed::Layout>),
}

impl Encoding {
    /// The coding of elements that are numbers (#450).
    pub(crate) fn element_integers(&self) -> Option<Integers> {
        match self {
            Self::Bits(_) => None,
            Self::Ordinal(layout) => layout.sequence_element()?.0.integers(),
        }
    }

    pub(crate) fn max(&self) -> usize {
        match self {
            Self::Bits(layout) => layout.max,
            Self::Ordinal(layout) => layout.sequence_element().expect("sequence layout").1,
        }
    }

    pub(crate) fn encode(&self, items: &[Item]) -> Option<u64> {
        match self {
            Self::Bits(layout) => layout.encode(items),
            Self::Ordinal(layout) => layout.encode(items.iter().map(|item| item.code())),
        }
    }

    /// The code an assignment stores, or why none holds the sequence.
    pub(crate) fn store(&self, items: &[Item]) -> Result<u64, Escape> {
        if items.len() > self.max() {
            return Err(Escape::Scope);
        }
        self.encode(items).ok_or_else(|| {
            let missing = items.iter().filter_map(Item::escape);
            missing.max().unwrap_or(Escape::Scope)
        })
    }

    fn decode(&self, code: u64) -> Vec<Item> {
        match self {
            Self::Bits(layout) => layout.items(code, Item::Code),
            Self::Ordinal(layout) => layout.sequence_items(code, Item::Code),
        }
    }

    pub(crate) fn element_mask(&self) -> Option<u64> {
        match self {
            Self::Bits(layout) => Some(layout.elements.iter().fold(0, |mask, bit| mask | bit)),
            Self::Ordinal(layout) => layout
                .sequence_element()
                .expect("sequence layout")
                .0
                .bit_mask(),
        }
    }
}

/// Bits are ordered by length, then lexicographically by the element domain.
pub(crate) struct Layout {
    pub(crate) values: Vec<u64>,
    pub(crate) elements: Vec<u64>,
    pub(crate) max: usize,
    pub(crate) literals: Option<Vec<Vec<u64>>>,
}

impl Layout {
    /// The number of sequences, or none where it exceeds a word.
    pub(crate) fn count(elements: usize, max: usize) -> Option<usize> {
        let (mut count, mut block) = (1usize, 1usize);
        for _ in 0..max {
            block = block.checked_mul(elements)?;
            count = count.checked_add(block)?;
        }
        Some(count)
    }

    pub(crate) fn decode(&self, bit: u64) -> Vec<u64> {
        self.items(bit, |code| code)
    }

    fn items<T: Clone>(&self, bit: u64, item: impl Fn(u64) -> T) -> Vec<T> {
        let mut rank = (bit.trailing_zeros() - self.values[0].trailing_zeros()) as usize;
        if let Some(literals) = &self.literals {
            return literals[rank].iter().map(|&code| item(code)).collect();
        }
        let base = self.elements.len();
        let length = (0..=self.max)
            .find(|&length| {
                let block = base.pow(length as u32);
                if rank < block {
                    true
                } else {
                    rank -= block;
                    false
                }
            })
            .expect("stored bit is a sequence in its domain");
        let mut items = vec![item(0); length];
        for element in items.iter_mut().rev() {
            *element = item(self.elements[rank % base]);
            rank /= base;
        }
        items
    }

    pub(crate) fn encode(&self, elements: &[Item]) -> Option<u64> {
        if elements.len() > self.max {
            return None;
        }
        if let Some(literals) = &self.literals {
            let codes = || elements.iter().map(|element| element.code());
            return literals
                .iter()
                .position(|value| value.iter().copied().map(Some).eq(codes()))
                .map(|index| self.values[index]);
        }
        let base = self.elements.len();
        let rank = elements.iter().try_fold(0, |rank, element| {
            let code = element.code()?;
            let index = self.elements.iter().position(|&item| item == code)?;
            Some(rank * base + index)
        })?;
        self.values
            .get(
                rank + (0..elements.len())
                    .map(|n| base.pow(n as u32))
                    .sum::<usize>(),
            )
            .copied()
    }

    pub(crate) fn mask(&self) -> u64 {
        self.values.iter().fold(0, |mask, bit| mask | bit)
    }
}

/// Prove that all stored values of the sort come from a closed set of literals.
/// The validated model has one namespace and cannot name a value sort as a set.
pub(crate) fn closed_literals(
    model: &Model,
    sort: &str,
    members: &BTreeMap<&str, u64>,
    elements: &[u64],
) -> Option<Vec<Vec<u64>>> {
    let mut slots = BTreeSet::new();
    for relation in &model.relations {
        match &relation.shape {
            Shape::Unary { sig, mult } if sig == sort => {
                if !relation.var || *mult != Mult::One {
                    return None;
                }
                slots.insert(relation.name.as_str());
            }
            Shape::Binary { from, to, .. } if from == sort || to == sort => return None,
            _ => {}
        }
    }
    if slots.is_empty()
        || model
            .records
            .iter()
            .any(|record| record.fields.iter().any(|(_, ty)| ty == sort))
        || model.variants.iter().any(|variant| {
            variant
                .cases
                .iter()
                .any(|case| case.payload.as_deref() == Some(sort))
        })
        || model
            .sequences
            .iter()
            .any(|sequence| sequence.element == sort)
        || !slots.iter().all(|slot| {
            model
                .init
                .iter()
                .any(|part| initial_literal(part, slot, sort))
        })
    {
        return None;
    }
    let mut domain = LiteralDomain {
        sort,
        members,
        elements,
        values: BTreeSet::new(),
    };
    for action in &model.actions {
        if action.params.iter().any(|(_, ty)| ty == sort)
            || !action.guards.iter().all(|guard| domain.formula(guard))
            || !action.assignments.iter().all(|(slot, value)| {
                (!slots.contains(slot.as_str()) || closed_write(value, &slots, sort))
                    && domain.expression(value)
            })
        {
            return None;
        }
    }
    let properties = model
        .facts
        .iter()
        .chain(&model.init)
        .chain(model.checks.iter().flat_map(|check| check.formulas()))
        .chain(model.transitions.iter().flat_map(|check| &check.formulas))
        .chain(
            model
                .temporal
                .iter()
                .flat_map(|check| std::iter::once(&check.formula).chain(&check.trigger)),
        );
    if model
        .temporal
        .iter()
        .any(|check| check.params.iter().any(|(_, ty)| ty == sort))
        || !properties
            .into_iter()
            .all(|formula| domain.formula(formula))
        || !model
            .derivations
            .iter()
            .all(|(_, value)| domain.expression(value))
    {
        return None;
    }
    let mut values: Vec<_> = domain.values.into_iter().collect();
    values.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    Some(values)
}

fn initial_literal(formula: &Formula, slot: &str, sort: &str) -> bool {
    let binds = |name: &Expr, value: &Expr| {
        matches!(name, Expr::Name(name) if name == slot)
            && matches!(value, Expr::Sequence(ty, _) if ty == sort)
    };
    match formula {
        Formula::Compare(Compare::Equal, left, right) => binds(left, right) || binds(right, left),
        Formula::And(parts) => parts.iter().any(|part| initial_literal(part, slot, sort)),
        _ => false,
    }
}

fn closed_write(value: &Expr, slots: &BTreeSet<&str>, sort: &str) -> bool {
    match value {
        Expr::Name(name) => slots.contains(name.as_str()),
        Expr::Sequence(ty, _) => ty == sort,
        Expr::If(_, yes, no) => closed_write(yes, slots, sort) && closed_write(no, slots, sort),
        _ => false,
    }
}

struct LiteralDomain<'a> {
    sort: &'a str,
    members: &'a BTreeMap<&'a str, u64>,
    elements: &'a [u64],
    values: BTreeSet<Vec<u64>>,
}

impl LiteralDomain<'_> {
    fn expression(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Name(name) => name != self.sort,
            Expr::None | Expr::Literal(_) => true,
            Expr::Sequence(ty, items) if ty == self.sort => {
                let Some(value) = items
                    .iter()
                    .map(|item| {
                        let Expr::Name(name) = item else { return None };
                        self.members
                            .get(name.as_str())
                            .copied()
                            .filter(|bit| self.elements.contains(bit))
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    return false;
                };
                self.values.insert(value);
                self.values.len() <= 64
            }
            Expr::Sequence(_, items) | Expr::Record(_, items) => {
                items.iter().all(|item| self.expression(item))
            }
            Expr::Binary(_, a, b)
            | Expr::Arith(_, a, b)
            | Expr::Range(a, b)
            | Expr::ReachableFrom(a, b)
            | Expr::Index(a, b) => self.expression(a) && self.expression(b),
            Expr::If(condition, yes, no) => {
                self.formula(condition) && self.expression(yes) && self.expression(no)
            }
            Expr::Select(_, ty, domain, condition) => {
                ty != self.sort
                    && domain
                        .as_deref()
                        .is_none_or(|domain| self.expression(domain))
                    && self.formula(condition)
            }
            Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Fold(fold) => {
                fold.accumulator_sort != self.sort
                    && fold.element_sort != self.sort
                    && self.expression(&fold.domain)
                    && self.expression(&fold.init)
                    && self.expression(&fold.body)
            }
            Expr::Sum(_, _, domain, body) | Expr::Map(_, _, domain, body) => {
                self.expression(domain) && self.expression(body)
            }
            Expr::Count(value)
            | Expr::Extremum(_, value)
            | Expr::Choose(_, _, value)
            | Expr::Field(value, _)
            | Expr::Keys(value)
            | Expr::Closure(value)
            | Expr::Length(value)
            | Expr::Elements(value)
            | Expr::Payload(value, _)
            | Expr::At(_, value) => self.expression(value),
            Expr::Variant(_, value) => value.as_deref().is_none_or(|value| self.expression(value)),
            // These operations can construct values absent from the literal domain.
            Expr::Append(..)
            | Expr::Tail(..)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..) => false,
        }
    }

    fn formula(&mut self, formula: &Formula) -> bool {
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, a, b) => self.expression(a) && self.expression(b),
            Formula::Ints(_, a, b) => [a, b].into_iter().all(|operand| match operand {
                Int::Literal(_) => true,
                Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                    self.expression(value)
                }
            }),
            Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                self.expression(value)
            }
            Formula::Not(inner) => self.formula(inner),
            Formula::And(parts) => parts.iter().all(|part| self.formula(part)),
            Formula::Or(a, b) | Formula::Implies(a, b) => self.formula(a) && self.formula(b),
            Formula::Quantified(_, _, ty, domain, body) => {
                ty != self.sort
                    && domain
                        .as_deref()
                        .is_none_or(|domain| self.expression(domain))
                    && self.formula(body)
            }
        }
    }
}

pub(crate) enum Expression {
    Stored(Term),
    /// A sequence that may have no code, which a fold computes (#460).
    Computed(Term),
    Literal(Vec<Term>),
    Append(Box<Self>, Term),
    Tail(Box<Self>),
    Take(Box<Self>, Number),
    RemoveAt(Box<Self>, Number),
    RemoveAll(Box<Self>, Term),
    /// Without the integers of a set that the state gives (#426). The last
    /// is the coding of the elements.
    RemoveIntegers(Box<Self>, Box<IntegerOperand>, Integers),
    RemoveIndexed(Box<Self>, Box<indexed_sets::Expression>),
    /// Without the values of a set that the state gives (#428).
    RemoveValues(Box<Self>, Box<value_sets::Expression>),
    If(Predicate, Box<Self>, Box<Self>),
}

impl Expression {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Stored(value) | Self::Computed(value) => value.reads_state(),
            Self::Literal(items) => items.iter().any(Term::reads_state),
            Self::Append(seq, value) | Self::RemoveAll(seq, value) => {
                seq.reads_state() || value.reads_state()
            }
            Self::RemoveIntegers(seq, values, _) => seq.reads_state() || values.reads_state(),
            Self::RemoveIndexed(seq, values) => seq.reads_state() || values.reads_state(),
            Self::RemoveValues(seq, values) => seq.reads_state() || values.reads_state(),
            Self::Tail(seq) => seq.reads_state(),
            Self::Take(seq, n) | Self::RemoveAt(seq, n) => seq.reads_state() || n.reads_state(),
            Self::If(condition, yes, no) => {
                condition.reads_state() || yes.reads_state() || no.reads_state()
            }
        }
    }

    pub(crate) fn length(&self, env: Environment<'_>, layout: &Encoding) -> usize {
        match self {
            Self::Literal(items) => items.len(),
            Self::Append(seq, _) => seq.length(env, layout) + 1,
            Self::Tail(seq) => seq.length(env, layout).saturating_sub(1),
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.length(env, layout)
            }
            _ => self.evaluate(env, layout).len(),
        }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>, layout: &Encoding) -> Vec<Item> {
        match self {
            Self::Stored(value) => layout.decode(value.evaluate(env)),
            Self::Computed(value) => match value.evaluate_item(env) {
                Item::Code(0) => Vec::new(),
                Item::Code(code) => layout.decode(code),
                Item::Built(built) => built.parts,
                Item::Outside(_) => unreachable!("an integer is no sequence"),
            },
            Self::Literal(items) => items.iter().map(|item| item.evaluate_item(env)).collect(),
            Self::Append(seq, value) => {
                let mut items = seq.evaluate(env, layout);
                items.push(value.evaluate_item(env));
                items
            }
            Self::Tail(seq) => {
                let mut items = seq.evaluate(env, layout);
                if !items.is_empty() {
                    items.remove(0);
                }
                items
            }
            Self::Take(seq, n) => {
                let mut items = seq.evaluate(env, layout);
                items.truncate(n.evaluate(env).clamp(0, items.len() as i64) as usize);
                items
            }
            Self::RemoveAt(seq, n) => {
                let mut items = seq.evaluate(env, layout);
                if let Ok(index) = usize::try_from(n.evaluate(env))
                    && index < items.len()
                {
                    items.remove(index);
                }
                items
            }
            Self::RemoveAll(seq, excluded) => {
                let mut items = seq.evaluate(env, layout);
                let excluded = excluded.evaluate(env);
                items.retain(|item| item.code().is_none_or(|code| code & excluded == 0));
                items
            }
            Self::RemoveIntegers(seq, excluded, integers) => {
                let mut items = seq.evaluate(env, layout);
                let excluded = excluded.evaluate(env, *integers);
                items.retain(|item| !excluded.holds(item, *integers));
                items
            }
            Self::RemoveValues(seq, excluded) => {
                let mut items = seq.evaluate(env, layout);
                let excluded = excluded.evaluate(env);
                items.retain(|item| !excluded.contains(item));
                items
            }
            Self::RemoveIndexed(seq, excluded) => {
                let mut items = seq.evaluate(env, layout);
                let excluded = excluded.evaluate(env);
                items.retain(|item| {
                    (item.code()).is_none_or(|code| excluded.binary_search(&code).is_err())
                });
                items
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.evaluate(env, layout)
            }
        }
    }
}

pub(crate) enum Operand {
    Encoded(Term),
    Indexed(Term),
    Computed(Encoding, Box<Expression>),
}

enum Value {
    Encoded(u64),
    Indexed(u64),
    /// A sequence that is too long, or has an element without a code.
    Unstored(Vec<Item>),
}

impl Operand {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Encoded(term) | Self::Indexed(term) => term.reads_state(),
            Self::Computed(_, seq) => seq.reads_state(),
        }
    }

    fn evaluate(&self, env: Environment<'_>) -> Value {
        match self {
            Self::Encoded(term) => Value::Encoded(term.evaluate(env)),
            Self::Indexed(term) => Value::Indexed(term.evaluate(env)),
            Self::Computed(layout, seq) => {
                let items = seq.evaluate(env, layout);
                match layout.encode(&items) {
                    Some(code) => match layout {
                        Encoding::Bits(_) => Value::Encoded(code),
                        Encoding::Ordinal(_) => Value::Indexed(code),
                    },
                    None => Value::Unstored(items),
                }
            }
        }
    }

    pub(crate) fn compare(
        &self,
        op: idealis_syntax::Compare,
        right: &Self,
        env: Environment<'_>,
    ) -> bool {
        use idealis_syntax::Compare::{In, NotEqual, NotIn};
        let subset = matches!(op, In | NotIn);
        let holds = match (self.evaluate(env), right.evaluate(env)) {
            (Value::Encoded(left), Value::Encoded(right)) if subset => left & !right == 0,
            (Value::Encoded(left), Value::Encoded(right)) => left == right,
            (Value::Indexed(left), Value::Indexed(right)) => left == right || (subset && left == 0),
            (Value::Unstored(left), Value::Unstored(right)) => left == right,
            (Value::Encoded(0) | Value::Indexed(0), Value::Unstored(_)) => subset,
            (Value::Encoded(0), Value::Indexed(right)) => subset || right == 0,
            (Value::Indexed(left), Value::Encoded(0)) => left == 0,
            _ => false,
        };
        holds != matches!(op, NotIn | NotEqual)
    }
}
