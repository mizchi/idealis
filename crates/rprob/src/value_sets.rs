//! Sets of the values that an expression builds from integers a step
//! computes (#428). A value has a code only while its parts are in their
//! domains; one without a code is held by its parts until it is stored.
use crate::{
    compile::{Environment, Escape, IntegerOperand, Integers, Predicate, Term},
    gathered::Rows,
    indexed, indexed_sets,
    sequences::{self, Item},
    values,
};
use idealis_syntax::Compare;
use std::collections::BTreeSet;

pub(crate) enum Expression {
    /// Stored values, a bit for each.
    Bits(Term),
    /// Stored values that are numbered.
    Numbered(Box<indexed_sets::Expression>),
    /// One value, or none.
    Built(Term),
    /// The elements of a sequence, or the one at an index.
    Items(
        sequences::Encoding,
        Box<sequences::Expression>,
        Option<crate::compile::Number>,
    ),
    Part(Box<Self>, Part),
    /// Integers, as items of a sort's coding.
    Integers(Box<IntegerOperand>, Integers),
    /// The values whose condition holds.
    Select(Box<(Self, Predicate)>),
    /// The values in the rows of some keys, and the keys of the rows, or of
    /// those that hold one of some values (#467).
    Gathered(Box<(Rows, Self)>),
    Keys(Box<Rows>, Option<Box<Self>>),
    /// Some values, and those that the rows lead to from them (#469).
    Reached(Box<(Rows, Self)>),
    Set(indexed_sets::Operation, Box<Self>, Box<Self>),
    If(Box<Predicate>, Box<Self>, Box<Self>),
}

/// A field of a record, or the payload of one case of a variant.
pub(crate) struct Part {
    /// The tagged bits of the case, and none for a record.
    pub(crate) case: u64,
    pub(crate) index: usize,
    pub(crate) stored: Projection,
}

pub(crate) enum Projection {
    Bits(Vec<(u64, u64)>),
    Numbered(indexed::Projection),
}

impl Part {
    pub(crate) fn of(&self, value: &Item) -> Option<Item> {
        match value {
            Item::Built(built) => {
                (built.case == self.case).then(|| built.parts[self.index].clone())
            }
            Item::Code(code) => {
                let part = match &self.stored {
                    Projection::Bits(mapping) => values::project(*code, mapping),
                    Projection::Numbered(projection) => projection.evaluate(*code),
                };
                (part != 0).then_some(Item::Code(part))
            }
            Item::Outside(_) => unreachable!("a part of an integer"),
        }
    }
}

impl Expression {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Bits(term) | Self::Built(term) => term.reads_state(),
            Self::Numbered(set) => set.reads_state(),
            Self::Items(_, seq, index) => {
                seq.reads_state() || index.as_ref().is_some_and(|index| index.reads_state())
            }
            Self::Part(value, _) => value.reads_state(),
            Self::Integers(set, _) => set.reads_state(),
            Self::Select(parts) => parts.0.reads_state() || parts.1.reads_state(),
            Self::Gathered(parts) | Self::Reached(parts) => {
                parts.0.reads_state() || parts.1.reads_state()
            }
            Self::Keys(rows, values) => {
                rows.reads_state() || values.as_ref().is_some_and(|values| values.reads_state())
            }
            Self::Set(_, left, right) => left.reads_state() || right.reads_state(),
            Self::If(test, yes, no) => test.reads_state() || yes.reads_state() || no.reads_state(),
        }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>) -> BTreeSet<Item> {
        match self {
            Self::Bits(term) => {
                let mut bits = term.evaluate(env);
                let next = || {
                    let bit = bits.isolate_lowest_one();
                    bits ^= bit;
                    (bit != 0).then_some(Item::Code(bit))
                };
                std::iter::from_fn(next).collect()
            }
            Self::Numbered(set) => set.evaluate(env).into_iter().map(Item::Code).collect(),
            Self::Built(term) => {
                let value = term.evaluate_item(env);
                (value != Item::Code(0))
                    .then_some(value)
                    .into_iter()
                    .collect()
            }
            Self::Items(layout, seq, None) => seq.evaluate(env, layout).into_iter().collect(),
            Self::Items(layout, seq, Some(index)) => {
                let mut items = seq.evaluate(env, layout);
                (usize::try_from(index.evaluate(env)).ok())
                    .filter(|&index| index < items.len())
                    .map(|index| items.swap_remove(index))
                    .into_iter()
                    .collect()
            }
            Self::Part(value, part) => (value.evaluate(env).iter())
                .filter_map(|value| part.of(value))
                .collect(),
            Self::Integers(set, own) => set.evaluate(env, *own).items(*own).collect(),
            Self::Select(parts) => {
                let (values, condition) = parts.as_ref();
                (values.each(env))
                    .filter(|value| env.with(value.clone(), |inside| condition.evaluate(inside)))
                    .collect()
            }
            Self::Gathered(parts) => parts.0.values_of(env, &parts.1),
            Self::Keys(rows, values) => rows.keys(env, values.as_deref()),
            Self::Reached(parts) => parts.0.reachable(env, &parts.1),
            Self::Set(op, left, right) => {
                let (mut left, right) = (left.evaluate(env), right.evaluate(env));
                match op {
                    indexed_sets::Operation::Union => left.extend(right),
                    indexed_sets::Operation::Difference => {
                        left.retain(|value| !right.contains(value));
                    }
                    indexed_sets::Operation::Intersection => {
                        left.retain(|value| right.contains(value));
                    }
                }
                left
            }
            Self::If(test, yes, no) => {
                let branch = if test.evaluate(env) { yes } else { no };
                branch.evaluate(env)
            }
        }
    }

    /// The values one by one. Those of a whole sort are not collected first,
    /// as a binder inside another one visits them again and again (#466).
    pub(crate) fn each(&self, env: Environment<'_>) -> impl Iterator<Item = Item> + use<> {
        let every = match self {
            Self::Numbered(set) => set.every(),
            _ => None,
        };
        let others = every.is_none().then(|| self.evaluate(env));
        (every.into_iter().flatten().map(Item::Code)).chain(others.into_iter().flatten())
    }

    pub(crate) fn compare(&self, op: Compare, right: &Self, env: Environment<'_>) -> bool {
        let (left, right) = (self.evaluate(env), right.evaluate(env));
        match op {
            Compare::Equal => left == right,
            Compare::NotEqual => left != right,
            Compare::In => left.is_subset(&right),
            Compare::NotIn => !left.is_subset(&right),
        }
    }

    /// Whether a value has the tag of a case, given by its tagged bits.
    pub(crate) fn tagged(&self, case: u64, env: Environment<'_>) -> bool {
        self.evaluate(env).iter().any(|value| match value {
            Item::Code(code) => code & case != 0,
            Item::Built(built) => built.case == case,
            Item::Outside(_) => unreachable!("the tag of an integer"),
        })
    }

    /// The codes of the values, or why one has none.
    pub(crate) fn store(&self, env: Environment<'_>) -> Result<u64, Escape> {
        let values = self.evaluate(env);
        let missing = values.iter().filter_map(Item::escape).max();
        match missing {
            Some(escape) => Err(escape),
            None => Ok((values.iter().filter_map(Item::code)).fold(0, |bits, bit| bits | bit)),
        }
    }

    /// The number of the value, or 0 without one, for a slot that takes one
    /// number (#464).
    pub(crate) fn store_one(&self, env: Environment<'_>) -> Result<u64, Escape> {
        let values = self.evaluate(env);
        let missing = values.iter().filter_map(Item::escape).max();
        match (missing, values.len()) {
            (Some(escape), _) => Err(escape),
            (None, 0 | 1) => Ok(values.first().and_then(Item::code).unwrap_or(0)),
            (None, _) => Err(Escape::Declaration),
        }
    }
}
