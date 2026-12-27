//! Relations between atoms, computed row by row (#458). A pair needs no bit
//! of its own here, so the number of pairs has no limit.
use crate::{
    compile::{Environment, Escape, Predicate, Term},
    gathered::Write,
    indexed_rows, set_rows, values,
};
use idealis_syntax::Compare;
use std::sync::Arc;

/// The values of each key, by the place of the key's bit.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Graph([u64; 64]);

impl Graph {
    pub(crate) fn empty() -> Self {
        Self([0; 64])
    }

    /// Every pair of a key and a value.
    fn product(mut keys: u64, values: u64) -> Self {
        let mut graph = Self::empty();
        while keys != 0 {
            graph.insert(keys, values);
            keys &= keys - 1;
        }
        graph
    }

    pub(crate) fn insert(&mut self, key: u64, values: u64) {
        self.0[key.trailing_zeros() as usize] |= values;
    }

    /// Each key that has a value, and its values.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        let rows = self.0.iter().enumerate();
        rows.filter(|(_, values)| **values != 0)
            .map(|(place, values)| (1 << place, *values))
    }

    pub(crate) fn keys(&self) -> u64 {
        self.rows().fold(0, |keys, (key, _)| keys | key)
    }

    pub(crate) fn len(&self) -> usize {
        self.0.iter().map(|row| row.count_ones() as usize).sum()
    }

    /// The values of some keys.
    pub(crate) fn image(&self, mut keys: u64) -> u64 {
        let mut values = 0;
        while keys != 0 {
            values |= self.0[keys.trailing_zeros() as usize];
            keys &= keys - 1;
        }
        values
    }

    /// The keys that have one of some values.
    pub(crate) fn preimage(&self, values: u64) -> u64 {
        self.rows()
            .filter(|(_, row)| row & values != 0)
            .fold(0, |keys, (key, _)| keys | key)
    }

    /// The bits of the pairs, given the bit, the key and the value of each.
    pub(crate) fn pairs(&self, entries: &[(u64, u64, u64)]) -> u64 {
        (entries.iter())
            .filter(|(_, key, value)| self.image(*key) & value != 0)
            .fold(0, |pairs, (bit, ..)| pairs | bit)
    }

    /// The atoms that a path from `reached` leads to, `reached` included.
    pub(crate) fn reach(&self, mut reached: u64) -> u64 {
        let mut frontier = reached;
        while frontier != 0 {
            frontier = self.image(frontier) & !reached;
            reached |= frontier;
        }
        reached
    }

    pub(crate) fn map(&self, row: impl Fn(u64, u64) -> u64) -> Self {
        let mut graph = Self::empty();
        for (key, values) in self.rows() {
            graph.insert(key, row(key, values));
        }
        graph
    }

    pub(crate) fn zip(mut self, other: &Self, row: fn(u64, u64) -> u64) -> Self {
        for (own, other) in self.0.iter_mut().zip(&other.0) {
            *own = row(*own, *other);
        }
        self
    }

    pub(crate) fn contains(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(&other.0)
            .all(|(own, row)| row & !own == 0)
    }
}

/// How two relations make one.
#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Union,
    Difference,
    Intersection,
    Override,
    /// The pairs `a -> c` of an `a -> b` and a `b -> c`.
    Compose,
}

impl Operation {
    pub(crate) fn evaluate(self, left: Graph, right: &Graph) -> Graph {
        match self {
            Self::Union => left.zip(right, |a, b| a | b),
            Self::Difference => left.zip(right, |a, b| a & !b),
            Self::Intersection => left.zip(right, |a, b| a & b),
            Self::Override => left.zip(right, |a, b| if b == 0 { a } else { b }),
            Self::Compose => left.map(|_, values| right.image(values)),
        }
    }
}

/// An expression for a relation between atoms.
pub(crate) enum Edges {
    /// The words of a relation whose rows are numbers.
    Words(Vec<(Arc<indexed_rows::Layout>, Term)>),
    /// The words of a relation of sets with bits of its own (#457).
    Sets(Vec<(Arc<set_rows::Layout>, Term)>),
    /// A relation with a bit for each pair: the bit, the key and the value.
    Bits(Term, Vec<(u64, u64, u64)>),
    /// The values of single keys.
    Rows(Vec<(u64, Term)>),
    /// Every pair of a key and a value.
    Product(Term, Term),
    WithoutKeys(Box<Edges>, Term),
    /// A field of each value: the value and what its field holds.
    Field(Box<Edges>, Vec<(u64, u64)>),
    Closure(Box<Edges>),
    If(Box<Predicate>, Box<Edges>, Box<Edges>),
    Both(Operation, Box<Edges>, Box<Edges>),
    /// Rows that are gathered one by one, and only stored: a key or a value of
    /// theirs may have no atom (#498).
    Gathered(Box<Write>),
}

impl Edges {
    pub(crate) fn evaluate(&self, env: Environment<'_>) -> Graph {
        let mut graph = Graph::empty();
        match self {
            Self::Words(words) => {
                for (layout, rows) in words {
                    for (key, atom) in layout.pairs(rows.evaluate(env)) {
                        graph.insert(key, atom);
                    }
                }
            }
            Self::Sets(words) => {
                for (layout, rows) in words {
                    for (key, values) in layout.rows(rows.evaluate(env)) {
                        graph.insert(key, values);
                    }
                }
            }
            Self::Bits(pairs, entries) => {
                let pairs = pairs.evaluate(env);
                for &(_, key, value) in entries.iter().filter(|(bit, ..)| pairs & bit != 0) {
                    graph.insert(key, value);
                }
            }
            Self::Rows(rows) => {
                for (key, values) in rows {
                    graph.insert(*key, values.evaluate(env));
                }
            }
            Self::Product(keys, values) => {
                return Graph::product(keys.evaluate(env), values.evaluate(env));
            }
            Self::WithoutKeys(edges, keys) => {
                let keys = keys.evaluate(env);
                let kept = |key, values| if key & keys == 0 { values } else { 0 };
                return edges.evaluate(env).map(kept);
            }
            Self::Field(edges, fields) => {
                return edges
                    .evaluate(env)
                    .map(|_, values| values::project(values, fields));
            }
            Self::Closure(edges) => {
                let edges = edges.evaluate(env);
                return edges.map(|_, values| edges.reach(values));
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                return branch.evaluate(env);
            }
            Self::Both(operation, left, right) => {
                return operation.evaluate(left.evaluate(env), &right.evaluate(env));
            }
            Self::Gathered(_) => unreachable!("rows that are only stored"),
        }
        graph
    }

    /// The values of some keys, without the rows of the others where the
    /// form allows.
    pub(crate) fn image(&self, env: Environment<'_>, keys: u64) -> u64 {
        match self {
            Self::Words(words) => words.iter().fold(0, |values, (layout, rows)| {
                values | layout.image(rows.evaluate(env), keys)
            }),
            Self::Sets(words) => words.iter().fold(0, |values, (layout, rows)| {
                values | layout.image(rows.evaluate(env), keys)
            }),
            Self::WithoutKeys(edges, removed) => edges.image(env, keys & !removed.evaluate(env)),
            Self::Field(edges, fields) => values::project(edges.image(env, keys), fields),
            Self::Closure(edges) => {
                let edges = edges.evaluate(env);
                edges.reach(edges.image(keys))
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.image(env, keys)
            }
            Self::Both(Operation::Union, left, right) => {
                left.image(env, keys) | right.image(env, keys)
            }
            Self::Both(Operation::Compose, left, right) => right.image(env, left.image(env, keys)),
            _ => self.evaluate(env).image(keys),
        }
    }

    /// The keys that have one of some values.
    pub(crate) fn preimage(&self, env: Environment<'_>, values: u64) -> u64 {
        match self {
            Self::Words(words) => words.iter().fold(0, |keys, (layout, rows)| {
                keys | layout.preimage(rows.evaluate(env), values)
            }),
            Self::Sets(words) => words.iter().fold(0, |keys, (layout, rows)| {
                keys | layout.preimage(rows.evaluate(env), values)
            }),
            Self::Both(Operation::Compose, left, right) => {
                left.preimage(env, right.preimage(env, values))
            }
            _ => self.evaluate(env).preimage(values),
        }
    }

    /// The number of pairs.
    pub(crate) fn len(&self, env: Environment<'_>) -> usize {
        match self {
            Self::Sets(words) => (words.iter())
                .map(|(_, rows)| rows.evaluate(env).count_ones() as usize)
                .sum(),
            _ => self.evaluate(env).len(),
        }
    }

    /// The rows that an assignment stores, or why a key or a value that it
    /// computes has no atom.
    pub(crate) fn store(&self, env: Environment<'_>) -> Result<Graph, Escape> {
        Ok(match self {
            Self::Rows(rows) => {
                let mut graph = Graph::empty();
                let mut escape = None;
                for (key, values) in rows {
                    match values.evaluate_write(env) {
                        Ok(values) => graph.insert(*key, values),
                        Err(found) => escape = escape.max(Some(found)),
                    }
                }
                return escape.map_or(Ok(graph), Err);
            }
            Self::Product(keys, values) => {
                let (keys, values) = (keys.evaluate_write(env), values.evaluate_write(env));
                if keys == Ok(0) || values == Ok(0) {
                    return Ok(Graph::empty());
                }
                let (keys, values) = Escape::both(keys, values)?;
                Graph::product(keys, values)
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                return branch.store(env);
            }
            Self::Both(Operation::Union, left, right) => {
                let (left, right) = Escape::both(left.store(env), right.store(env))?;
                Operation::Union.evaluate(left, &right)
            }
            Self::Both(Operation::Override, left, right) => {
                Operation::Override.evaluate(left.evaluate(env), &right.store(env)?)
            }
            Self::Gathered(write) => return write.graph(env),
            _ => self.evaluate(env),
        })
    }

    /// `store` as a word of a relation of sets, or none where a pair may have
    /// no bit, or where the form needs whole rows.
    pub(crate) fn word(&self, env: Environment<'_>, layout: &Arc<set_rows::Layout>) -> Option<u64> {
        let word = |edges: &Self| edges.word(env, layout);
        Some(match self {
            Self::Sets(words) => match words.as_slice() {
                [(own, rows)] if Arc::ptr_eq(own, layout) => rows.evaluate(env),
                _ => return None,
            },
            Self::Rows(rows) => rows.iter().try_fold(0, |word, (key, values)| {
                let values = values.evaluate_write(env).ok()?;
                Some(word | layout.product(*key, values)?)
            })?,
            Self::Product(keys, values) => layout.product(
                keys.evaluate_write(env).ok()?,
                values.evaluate_write(env).ok()?,
            )?,
            Self::WithoutKeys(edges, keys) => layout.without(word(edges)?, keys.evaluate(env)),
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                word(branch)?
            }
            Self::Both(Operation::Union, left, right) => word(left)? | word(right)?,
            Self::Both(Operation::Difference, left, right) => word(left)? & !word(right)?,
            Self::Both(Operation::Intersection, left, right) => word(left)? & word(right)?,
            Self::Both(Operation::Override, left, right) => {
                let right = word(right)?;
                layout.without(word(left)?, layout.preimage(right, u64::MAX)) | right
            }
            _ => return None,
        })
    }

    /// The relation without rows that another word stores: their keys are
    /// among `all`, but not among `keys`.
    pub(crate) fn within(self, keys: u64, all: u64) -> Self {
        let elsewhere = |own: u64| own & keys == 0 && own & !all == 0;
        let boxed = |edges: Box<Self>| Box::new(edges.within(keys, all));
        let is_empty = |edges: &Self| matches!(edges, Self::Rows(rows) if rows.is_empty());
        match self {
            Self::Sets(mut words) => {
                words.retain(|(layout, _)| !elsewhere(layout.key_mask()));
                match words.is_empty() {
                    true => Self::Rows(Vec::new()),
                    false => Self::Sets(words),
                }
            }
            Self::Rows(mut rows) => {
                rows.retain(|(key, _)| !elsewhere(*key));
                Self::Rows(rows)
            }
            Self::Product(Term::Const(own), _) if elsewhere(own) => Self::Rows(Vec::new()),
            Self::WithoutKeys(edges, Term::Const(own)) if elsewhere(own) => edges.within(keys, all),
            Self::WithoutKeys(edges, removed) => Self::WithoutKeys(boxed(edges), removed),
            Self::Field(edges, fields) => Self::Field(boxed(edges), fields),
            Self::If(condition, yes, no) => Self::If(condition, boxed(yes), boxed(no)),
            Self::Both(Operation::Compose, left, right) => {
                Self::Both(Operation::Compose, boxed(left), right)
            }
            Self::Both(operation, left, right) => {
                let (left, right) = (boxed(left), boxed(right));
                match operation {
                    Operation::Union if is_empty(&left) => *right,
                    Operation::Union | Operation::Override | Operation::Difference
                        if is_empty(&right) =>
                    {
                        *left
                    }
                    _ => Self::Both(operation, left, right),
                }
            }
            edges => edges,
        }
    }

    pub(crate) fn compare(&self, op: Compare, right: &Self, env: Environment<'_>) -> bool {
        let (left, right) = (self.evaluate(env), right.evaluate(env));
        match op {
            Compare::Equal => left == right,
            Compare::NotEqual => left != right,
            Compare::In => right.contains(&left),
            Compare::NotIn => !right.contains(&left),
        }
    }

    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Words(words) => words.iter().any(|(_, rows)| rows.reads_state()),
            Self::Sets(words) => words.iter().any(|(_, rows)| rows.reads_state()),
            Self::Bits(pairs, _) => pairs.reads_state(),
            Self::Rows(rows) => rows.iter().any(|(_, values)| values.reads_state()),
            Self::Product(keys, values) => keys.reads_state() || values.reads_state(),
            Self::WithoutKeys(edges, keys) => edges.reads_state() || keys.reads_state(),
            Self::Field(edges, _) | Self::Closure(edges) => edges.reads_state(),
            Self::If(condition, yes, no) => {
                condition.reads_state() || yes.reads_state() || no.reads_state()
            }
            Self::Both(_, left, right) => left.reads_state() || right.reads_state(),
            Self::Gathered(write) => write.rows.reads_state(),
        }
    }
}
