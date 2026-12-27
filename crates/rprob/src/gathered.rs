//! Rows that a `map` gathers from keys without an atom each (#467). They are
//! computed key by key when they are read, and neither a key nor a value needs
//! a code.
use crate::{
    compile::{Environment, Integers, Predicate},
    indexed_sets::Operation,
    sequences::Item,
    value_sets::{Expression as Values, Part},
};
use idealis_syntax::Compare;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) enum Rows {
    Empty,
    /// What the second gives for each value of the first, which it reads. The
    /// keys are given in another coding of integers.
    Map(Box<(Values, Values)>, Option<(Integers, Integers)>),
    Product(Box<(Values, Values)>),
    WithoutKeys(Box<(Self, Values)>),
    /// The rows of the second in place of those of the first.
    Override(Box<(Self, Self)>),
    /// From the keys of the first to the values of the second.
    Join(Box<(Self, Self)>),
    Set(Operation, Box<(Self, Self)>),
    If(Box<(Predicate, Self, Self)>),
    /// The rows with a part of each value (#469). Integers are given in another
    /// coding.
    Part(Box<Self>, Part, Option<(Integers, Integers)>),
    /// From each key to what the rows lead to in any number of steps.
    Closure(Box<Self>),
}

/// The values of each key that has any.
type Table = BTreeMap<Item, BTreeSet<Item>>;

/// An integer in the second coding, or any value as it is.
fn recoded(value: Item, coding: &Option<(Integers, Integers)>) -> Item {
    match coding {
        Some((own, common)) => own.recoded(value, *common),
        None => value,
    }
}

/// What the rows lead to from some keys, in one step or more.
fn reached<'a>(table: &'a Table, keys: impl Iterator<Item = &'a Item>) -> BTreeSet<Item> {
    let mut found = BTreeSet::new();
    let mut open: Vec<_> = keys.collect();
    while let Some(key) = open.pop() {
        for value in table.get(key).into_iter().flatten() {
            if found.insert(value.clone()) {
                open.push(value);
            }
        }
    }
    found
}

impl Rows {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Empty => false,
            Self::Map(parts, _) | Self::Product(parts) => {
                parts.0.reads_state() || parts.1.reads_state()
            }
            Self::WithoutKeys(parts) => parts.0.reads_state() || parts.1.reads_state(),
            Self::Override(parts) | Self::Join(parts) | Self::Set(_, parts) => {
                parts.0.reads_state() || parts.1.reads_state()
            }
            Self::If(parts) => {
                parts.0.reads_state() || parts.1.reads_state() || parts.2.reads_state()
            }
            Self::Part(rows, ..) | Self::Closure(rows) => rows.reads_state(),
        }
    }

    /// The rows, or those of `among` only.
    fn evaluate(&self, env: Environment<'_>, among: Option<&BTreeSet<Item>>) -> Table {
        let asked = |key: &Item| among.is_none_or(|among| among.contains(key));
        let mut table = match self {
            Self::Empty => Table::new(),
            Self::Map(parts, coding) => {
                let (domain, values) = parts.as_ref();
                let row = |value: Item| {
                    let key = recoded(value.clone(), coding);
                    asked(&key).then(|| (key, env.with(value, |inside| values.evaluate(inside))))
                };
                domain.each(env).filter_map(row).collect()
            }
            Self::Product(parts) => {
                let values = parts.1.evaluate(env);
                let keys = parts.0.each(env).filter(asked);
                keys.map(|key| (key, values.clone())).collect()
            }
            Self::WithoutKeys(parts) => {
                let (mut table, removed) = (parts.0.evaluate(env, among), parts.1.evaluate(env));
                table.retain(|key, _| !removed.contains(key));
                table
            }
            Self::Override(parts) => {
                let mut table = parts.0.evaluate(env, among);
                table.extend(parts.1.evaluate(env, among));
                table
            }
            Self::Join(parts) => {
                let mut table = parts.0.evaluate(env, among);
                let followed: BTreeSet<_> = table.values().flatten().cloned().collect();
                let others = parts.1.evaluate(env, Some(&followed));
                for values in table.values_mut() {
                    let reached = values.iter().filter_map(|value| others.get(value));
                    *values = reached.flatten().cloned().collect();
                }
                table
            }
            Self::Set(op, parts) => {
                let mut table = parts.0.evaluate(env, among);
                let mut others = parts.1.evaluate(env, among);
                match op {
                    Operation::Union => {
                        for (key, values) in others {
                            table.entry(key).or_default().extend(values);
                        }
                    }
                    Operation::Difference | Operation::Intersection => {
                        let both = matches!(op, Operation::Intersection);
                        for (key, values) in &mut table {
                            let other = others.remove(key).unwrap_or_default();
                            values.retain(|value| other.contains(value) == both);
                        }
                    }
                }
                table
            }
            Self::If(parts) => {
                let (test, yes, no) = parts.as_ref();
                let branch = if test.evaluate(env) { yes } else { no };
                branch.evaluate(env, among)
            }
            Self::Part(rows, part, coding) => {
                let mut table = rows.evaluate(env, among);
                for values in table.values_mut() {
                    let parts = values.iter().filter_map(|value| part.of(value));
                    *values = parts.map(|part| recoded(part, coding)).collect();
                }
                table
            }
            Self::Closure(rows) => {
                let table = rows.evaluate(env, None);
                let keys = table.keys().filter(|key| asked(key));
                (keys.map(|key| (key.clone(), reached(&table, std::iter::once(key))))).collect()
            }
        };
        table.retain(|_, values| !values.is_empty());
        table
    }

    /// `keys.rows`.
    pub(crate) fn values_of(&self, env: Environment<'_>, keys: &Values) -> BTreeSet<Item> {
        let rows = self.evaluate(env, Some(&keys.evaluate(env)));
        rows.into_values().flatten().collect()
    }

    /// `reachableFrom(roots, rows)`: the roots, and what the rows lead to from
    /// them (#469).
    pub(crate) fn reachable(&self, env: Environment<'_>, roots: &Values) -> BTreeSet<Item> {
        let mut roots = roots.evaluate(env);
        if !roots.is_empty() {
            let further = reached(&self.evaluate(env, None), roots.iter());
            roots.extend(further);
        }
        roots
    }

    /// `keys(rows)`, or `rows.values`.
    pub(crate) fn keys(&self, env: Environment<'_>, values: Option<&Values>) -> BTreeSet<Item> {
        let rows = self.evaluate(env, None);
        let Some(values) = values else {
            return rows.into_keys().collect();
        };
        let values = values.evaluate(env);
        let holds = |(key, row): (Item, BTreeSet<Item>)| (!row.is_disjoint(&values)).then_some(key);
        rows.into_iter().filter_map(holds).collect()
    }

    /// How many pairs there are.
    pub(crate) fn len(&self, env: Environment<'_>) -> usize {
        self.evaluate(env, None).values().map(BTreeSet::len).sum()
    }

    pub(crate) fn compare(&self, op: Compare, right: &Self, env: Environment<'_>) -> bool {
        let (left, right) = (self.evaluate(env, None), right.evaluate(env, None));
        let within = || {
            left.iter().all(|(key, values)| {
                (right.get(key)).is_some_and(|others| values.is_subset(others))
            })
        };
        match op {
            Compare::Equal => left == right,
            Compare::NotEqual => left != right,
            Compare::In => within(),
            Compare::NotIn => !within(),
        }
    }
}
