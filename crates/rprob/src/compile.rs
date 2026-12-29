use crate::{
    Action, ActionGroup, BitmapLayout, Check, Compiled, Initial, InitialSearch,
    ParameterizedAction, Toggle, Unsupported, WordTest, WordUpdate, bits,
    gathered::{Rows, Write},
    graph::Edges,
    indexed, indexed_rows, indexed_sets,
    loops::{Frame, Loop, Visits},
    paths,
    sequences::{self, Item},
    set_rows, sparse, temporal, value_sets, values,
};
use idealis_syntax::{
    Arith, Case, Compare, Expr, Extremum, Formula, Int, IntCompare, Limit, Model, Mult, Phase,
    Quantifier, SetOp, Shape, Steps, ValueType, Variant,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod gathered;
mod graphs;
mod loops;
mod numbered;
mod reach;
mod rows;
mod sets;

/// The two ways in which a model needs more bits than a word has.
pub(crate) const CROWDED_ATOMS: &str = "more than 64 atoms in the universe";
pub(crate) const CROWDED_PAIRS: &str =
    "binary expressions require more than 64 distinct ordered pairs";
const MAX_ACTION_PARAMETERS: usize = 128;
/// The variable that compares a set with a range (#267).
const RANGE_MEMBER: &str = "range member";
const RANGE_OUTSIDE: &str = "a range may hold integers outside the integer scope";
/// The atom a `choose` tests for membership (#320); no model can name it.
const CHOSEN_ELEMENT: &str = "chosen element";
/// rprob has no evaluation error, so it lowers `choose` only where an
/// empty set cannot occur (#320).
const CHOOSE_MAY_BE_EMPTY: &str = "choose from a set not shown nonempty: an empty set is an evaluation error, which rprob cannot report";

fn indexed_expression() -> Unsupported {
    Unsupported::new("indexed values require scalar slots and supported scalar expressions")
}

#[derive(Clone, Copy)]
enum Width {
    Empty,
    Unary,
    Binary,
}

impl Width {
    fn common(self, other: Self) -> Result<Self, Unsupported> {
        use Width::{Binary, Empty, Unary};
        match (self, other) {
            (Empty, width) | (width, Empty) => Ok(width),
            (Unary, Unary) => Ok(Unary),
            (Binary, Binary) => Ok(Binary),
            _ => Err(Unsupported::new("mixed-arity set operation")),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Config(usize),
    State(usize),
}

#[derive(Clone, Copy)]
pub(crate) struct Environment<'a> {
    pub(crate) config: &'a [u64],
    pub(crate) before: &'a [u64],
    pub(crate) after: &'a [u64],
    pub(crate) arguments: &'a [u64],
    /// What the expressions around this one have computed, the last first.
    pub(crate) locals: Option<&'a Frame<'a>>,
}

pub(crate) enum Term {
    Const(u64),
    Config(usize),
    Before(usize),
    After(usize),
    Argument(usize),
    /// What the expression around this one has computed, that many before
    /// the last.
    Local(usize),
    Loop(Box<Loop>),
    Binary(fn(u64, u64) -> u64, Box<Term>, Box<Term>),
    Sparse(Box<sparse::Operation>, Box<Term>, Box<Term>),
    Closure {
        edges: Box<Term>,
        compose: Vec<sparse::Operation>,
    },
    ReachableFrom {
        roots: Box<Term>,
        edges: Box<Term>,
        image: Option<Box<sparse::Operation>>,
    },
    If(Box<Predicate>, Box<Term>, Box<Term>),
    Select(Vec<(u64, Predicate)>),
    Mask {
        input: Box<Term>,
        keep: u64,
        add: u64,
    },
    Row {
        matrix: Box<Term>,
        shift: usize,
    },
    EncodeInteger(Box<IntegerOperand>, Integers),
    /// An integer in a model without a scope for them, which stores none.
    Integer(Box<Number>),
    /// Integers as atoms, to be keys of rows. An integer without an atom is
    /// the key of no row, and `true` refuses it where a row is stored.
    KeyIntegers(Box<IntegerOperand>, Integers, bool),
    /// A stored integer in the coding of another sort that has it as well.
    Recode(Box<Term>, Integers, Integers),
    /// An integer field that may miss its sort's bits, which the mask holds,
    /// and what missing them means (#385).
    Within(Box<Term>, u64, Escape),
    WriteProduct(Box<RowProduct>),
    Record(Arc<values::RecordLayout>, Vec<Term>),
    Indexed(Arc<indexed::Layout>, Vec<Term>),
    Variant(Arc<values::CaseLayout>, Box<Term>),
    Sequence(sequences::Encoding, Box<sequences::Expression>),
    SequenceElements(sequences::Encoding, Box<sequences::Expression>),
    SequenceIndex(sequences::Encoding, Box<sequences::Expression>, Box<Number>),
    Field(Box<Term>, Vec<(u64, u64)>),
    IndexedField(Box<Term>, indexed::Projection),
    IndexedRows(
        Arc<indexed_rows::Layout>,
        indexed_rows::Operation,
        Box<Term>,
        Box<Term>,
    ),
    IndexedRow(Arc<indexed_rows::Layout>, Box<Term>, Box<Term>),
    IndexedKeys(Arc<indexed_rows::Layout>, Box<Term>),
    /// The atoms in the rows of some keys, or, for `false`, the keys whose
    /// row has one of some atoms.
    RowAtoms(Arc<indexed_rows::Layout>, Box<Term>, Box<Term>, bool),
    /// The digit of a value that has an atom.
    RowDigit(Arc<indexed_rows::Layout>, Box<Term>),
    /// The numbers of the rows of a relation.
    PackRows(Arc<indexed_rows::Layout>, Box<Edges>),
    /// `PackRows` of a relation of sets with bits of its own (#457).
    PackSets(Arc<set_rows::Layout>, Box<Edges>),
    /// The same for rows of numbered values, which are gathered (#498).
    PackCodes(Arc<indexed_rows::Layout>, Box<Write>),
    /// The values of some keys of a relation, or, for `false`, the keys that
    /// have one of some values.
    Image(Box<Edges>, Box<Term>, bool),
    /// The atoms that a path from some atoms leads to, with those.
    Reach(Box<Edges>, Box<Term>),
    EdgeKeys(Box<Edges>),
    /// A relation with a bit for each pair: the bit, the key and the value.
    Pairs(Box<Edges>, Vec<(u64, u64, u64)>),
    /// The keys whose number is one of some integers.
    KeysOf(
        Arc<indexed_rows::Layout>,
        Box<Term>,
        Box<IntegerOperand>,
        Integers,
    ),
    /// Values read from those that an expression builds (#428).
    Values(Box<value_sets::Expression>),
    /// The number of the only one of such values, for a slot that holds one.
    OnlyValue(Box<value_sets::Expression>),
}

pub(crate) struct RowProduct {
    keys: Term,
    value: Term,
    columns: u64,
    product: Option<sparse::Operation>,
}

impl Term {
    fn mask(input: Self, keep: u64, add: u64) -> Self {
        Self::Mask {
            input: Box::new(input),
            keep,
            add,
        }
    }

    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Const(_) | Self::Config(_) | Self::Argument(_) | Self::Local(_) => false,
            Self::Loop(steps) => steps.reads_state(),
            Self::Before(_) | Self::After(_) => true,
            Self::Binary(_, left, right) | Self::Sparse(_, left, right) => {
                left.reads_state() || right.reads_state()
            }
            Self::Closure { edges, .. } => edges.reads_state(),
            Self::ReachableFrom { roots, edges, .. } => roots.reads_state() || edges.reads_state(),
            Self::If(condition, yes, no) => {
                condition.reads_state() || yes.reads_state() || no.reads_state()
            }
            Self::Select(choices) => choices.iter().any(|(_, predicate)| predicate.reads_state()),
            Self::Mask { input, .. } => input.reads_state(),
            Self::Row { matrix, .. } => matrix.reads_state(),
            Self::EncodeInteger(operand, _) | Self::KeyIntegers(operand, ..) => {
                operand.reads_state()
            }
            Self::Recode(value, ..) => value.reads_state(),
            Self::Integer(number) => number.reads_state(),
            Self::Within(value, ..) => value.reads_state(),
            Self::WriteProduct(row) => row.keys.reads_state() || row.value.reads_state(),
            Self::Record(_, fields) | Self::Indexed(_, fields) => {
                fields.iter().any(Self::reads_state)
            }
            Self::Variant(_, value) | Self::Field(value, _) | Self::IndexedField(value, _) => {
                value.reads_state()
            }
            Self::Sequence(_, seq) | Self::SequenceElements(_, seq) => seq.reads_state(),
            Self::SequenceIndex(_, seq, index) => seq.reads_state() || index.reads_state(),
            Self::IndexedRows(_, _, left, right) | Self::IndexedRow(_, left, right) => {
                left.reads_state() || right.reads_state()
            }
            Self::RowAtoms(_, rows, set, _) => rows.reads_state() || set.reads_state(),
            Self::IndexedKeys(_, rows) | Self::RowDigit(_, rows) => rows.reads_state(),
            Self::Image(edges, set, _) | Self::Reach(edges, set) => {
                edges.reads_state() || set.reads_state()
            }
            Self::PackRows(_, edges)
            | Self::PackSets(_, edges)
            | Self::EdgeKeys(edges)
            | Self::Pairs(edges, _) => edges.reads_state(),
            Self::PackCodes(_, write) => write.rows.reads_state(),
            Self::KeysOf(_, rows, values, _) => rows.reads_state() || values.reads_state(),
            Self::Values(set) | Self::OnlyValue(set) => set.reads_state(),
        }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>) -> u64 {
        match self {
            Self::Const(value) => *value,
            Self::Config(index) => env.config[*index],
            Self::Before(index) => env.before[*index],
            Self::After(index) => env.after[*index],
            Self::Argument(index) => env.arguments[*index],
            Self::Local(up) => (env.local(*up).code()).expect("a value that has a code"),
            Self::Loop(steps) => (steps.evaluate(env).code()).expect("a value that has a code"),
            Self::Binary(op, left, right) => op(left.evaluate(env), right.evaluate(env)),
            Self::Sparse(op, left, right) => op.evaluate(left.evaluate(env), right.evaluate(env)),
            Self::Closure { edges, compose } => closure(edges.evaluate(env), compose),
            Self::ReachableFrom {
                roots,
                edges,
                image,
            } => reachable_from(roots.evaluate(env), edges.evaluate(env), image.as_deref()),
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.evaluate(env)
            }
            Self::Select(choices) => choices
                .iter()
                .filter(|(_, predicate)| predicate.evaluate(env))
                .fold(0, |value, (atom, _)| value | atom),
            Self::Mask { input, keep, add } => (input.evaluate(env) & keep) | add,
            Self::Row { matrix, shift } => (matrix.evaluate(env) >> shift) & 0xff,
            Self::EncodeInteger(..)
            | Self::Integer(_)
            | Self::Within(..)
            | Self::WriteProduct(_) => {
                unreachable!("computed storage requires checked evaluation")
            }
            Self::KeyIntegers(operand, integers, _) => operand.evaluate(env, *integers).bits,
            Self::Recode(value, own, integers) => match value.evaluate(env) {
                0 => 0,
                code => integers.code(own.decode(code)).unwrap_or(0),
            },
            Self::Record(layout, fields) => layout
                .encode(fields.iter().map(|field| Some(field.evaluate(env))))
                .expect("ordinary record terms have in-scope fields"),
            Self::Indexed(layout, fields) => layout
                .encode(fields.iter().map(|field| Some(field.evaluate(env))))
                .expect("indexed value operands stay in scope"),
            Self::Variant(case, value) => case
                .encode(value.evaluate(env))
                .expect("ordinary variant terms have an in-scope payload"),
            Self::Sequence(layout, seq) => layout
                .encode(&seq.evaluate(env, layout))
                .expect("ordinary sequence terms fit the declared length"),
            Self::SequenceElements(layout, seq) => seq
                .evaluate(env, layout)
                .into_iter()
                .filter_map(|item| item.code())
                .fold(0, |mask, bit| mask | bit),
            Self::SequenceIndex(layout, seq, index) => {
                let index = usize::try_from(index.evaluate(env)).ok();
                index
                    .and_then(|index| seq.evaluate(env, layout).get(index)?.code())
                    .unwrap_or(0)
            }
            Self::Field(value, mapping) => values::project(value.evaluate(env), mapping),
            Self::IndexedField(value, projection) => projection.evaluate(value.evaluate(env)),
            Self::IndexedRows(layout, op, left, right) => {
                layout.evaluate(*op, left.evaluate(env), right.evaluate(env))
            }
            Self::IndexedRow(layout, rows, key) => {
                layout.row(rows.evaluate(env), key.evaluate(env))
            }
            Self::IndexedKeys(layout, rows) => layout.keys(rows.evaluate(env)),
            Self::RowAtoms(layout, rows, set, forward) => {
                let (rows, set) = (rows.evaluate(env), set.evaluate(env));
                if *forward {
                    layout.image(rows, set)
                } else {
                    layout.preimage(rows, set)
                }
            }
            Self::RowDigit(layout, value) => layout
                .digit_of(value.evaluate(env))
                .expect("a row that is not stored takes one value"),
            Self::PackRows(..) | Self::PackSets(..) | Self::PackCodes(..) => {
                unreachable!("rows of a relation require checked evaluation")
            }
            Self::Image(edges, set, forward) => {
                let set = set.evaluate(env);
                if *forward {
                    edges.image(env, set)
                } else {
                    edges.preimage(env, set)
                }
            }
            Self::Reach(edges, roots) => edges.evaluate(env).reach(roots.evaluate(env)),
            Self::EdgeKeys(edges) => edges.evaluate(env).keys(),
            Self::Pairs(edges, entries) => edges.evaluate(env).pairs(entries),
            Self::KeysOf(layout, rows, values, own) => layout
                .values(rows.evaluate(env))
                .filter(|&(_, code)| values.holds(env, own.decode(code), *own))
                .fold(0, |keys, (key, _)| keys | key),
            Self::Values(set) => (set.store(env)).expect("atoms read from values have a code"),
            Self::OnlyValue(set) => (set.store_one(env)).expect("a value that is read has a code"),
        }
    }

    /// The value an assignment stores, or why no bit holds it.
    pub(crate) fn evaluate_write(&self, env: Environment<'_>) -> Result<u64, Escape> {
        match self {
            Self::EncodeInteger(operand, integers) => match operand.as_ref() {
                IntegerOperand::Scalar(number) => {
                    (integers.code(number.evaluate(env))).ok_or(integers.escape())
                }
                operand => operand.evaluate(env, *integers).store(*integers),
            },
            Self::KeyIntegers(operand, integers, true) => {
                let keys = operand.evaluate(env, *integers);
                (keys.outside.is_empty())
                    .then_some(keys.bits)
                    .ok_or(Escape::Declaration)
            }
            Self::Within(value, mask, escape) => match value.evaluate_write(env) {
                Ok(value) if value & !mask == 0 => Ok(value),
                _ => Err(*escape),
            },
            Self::Record(layout, fields) => layout
                .encode(fields.iter().map(|field| field.evaluate_write(env).ok()))
                .ok_or_else(|| Escape::of(fields, env)),
            Self::Indexed(layout, fields) => layout
                .encode(fields.iter().map(|field| field.evaluate_write(env).ok()))
                .ok_or_else(|| Escape::of(fields, env)),
            Self::IndexedRows(layout, op, left, right) => {
                let left = left.evaluate_write(env);
                let product = matches!(op, indexed_rows::Operation::Product);
                if product && left == Ok(0) {
                    return Ok(0);
                }
                let right = right.evaluate_write(env);
                if product && right == Ok(0) {
                    return Ok(0);
                }
                let (left, right) = Escape::both(left, right)?;
                (layout.store(*op, left, right)).ok_or(Escape::Declaration)
            }
            Self::RowDigit(layout, value) => {
                (layout.digit_of(value.evaluate_write(env)?)).ok_or(Escape::Declaration)
            }
            Self::PackRows(layout, edges) => {
                (layout.pack(&edges.store(env)?)).ok_or(Escape::Declaration)
            }
            Self::PackCodes(layout, write) => {
                (layout.pack_codes(&write.pairs(env)?)).ok_or(Escape::Declaration)
            }
            Self::PackSets(layout, edges) => match edges.word(env, layout) {
                Some(word) => Ok(word),
                None => (layout.pack(&edges.store(env)?)).ok_or(Escape::Declaration),
            },
            Self::Pairs(edges, entries) => {
                let graph = edges.store(env)?;
                let pairs = graph.pairs(entries);
                match pairs.count_ones() as usize == graph.len() {
                    true => Ok(pairs),
                    false => Err(Escape::Declaration),
                }
            }
            Self::Variant(case, value) => {
                case.encode(value.evaluate_write(env)?).ok_or(Escape::Scope)
            }
            Self::Sequence(layout, seq) => layout.store(&seq.evaluate(env, layout)),
            Self::Values(set) => set.store(env),
            Self::OnlyValue(set) => set.store_one(env),
            Self::Local(_) | Self::Loop(_) => {
                let value = self.evaluate_item(env);
                (value.code()).ok_or_else(|| value.escape().unwrap_or(Escape::Scope))
            }
            Self::WriteProduct(row) => {
                let keys = row.keys.evaluate_write(env);
                if keys == Ok(0) {
                    return Ok(0);
                }
                let values = match row.value.evaluate_write(env) {
                    Ok(0) => return Ok(0),
                    // A negative integer of the scope has a bit, but not as a
                    // `Nat`.
                    Ok(values) if values & !row.columns != 0 => Err(Escape::Scope),
                    values => values,
                };
                let (keys, values) = Escape::both(keys, values)?;
                Ok(match &row.product {
                    Some(op) => op.evaluate(keys, values),
                    None => bits::product(keys, values),
                })
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.evaluate_write(env)
            }
            // Computed products appear here only under a union or as the
            // replacement rows of an override. Their new tuples survive.
            Self::Binary(op, left, right) => {
                let (left, right) =
                    Escape::both(left.evaluate_write(env), right.evaluate_write(env))?;
                Ok(op(left, right))
            }
            Self::Sparse(op, left, right) => {
                let (left, right) =
                    Escape::both(left.evaluate_write(env), right.evaluate_write(env))?;
                Ok(op.evaluate(left, right))
            }
            _ => Ok(self.evaluate(env)),
        }
    }

    /// The one value of an expression that builds it, with a code or not.
    pub(crate) fn evaluate_item(&self, env: Environment<'_>) -> Item {
        let parts = |parts: &[Self]| -> Vec<_> {
            parts.iter().map(|part| part.evaluate_item(env)).collect()
        };
        match self {
            Self::EncodeInteger(operand, integers) => {
                if let IntegerOperand::Scalar(number) = operand.as_ref() {
                    return integers.item(number.evaluate(env));
                }
                operand.evaluate(env, *integers).item(*integers)
            }
            Self::Integer(number) => Item::Outside(number.evaluate(env)),
            Self::Local(up) => env.local(*up).clone(),
            Self::Loop(steps) => steps.evaluate(env),
            Self::Within(value, ..) => value.evaluate_item(env),
            Self::Record(layout, fields) => {
                let parts = parts(fields);
                let code = layout.encode(parts.iter().map(Item::code));
                Item::new(code, 0, parts, || Escape::of(fields, env))
            }
            Self::Indexed(layout, fields) => {
                let parts = parts(fields);
                let code = layout.encode(parts.iter().map(Item::code));
                Item::new(code, 0, parts, || match layout.count() {
                    // It has no code at all, and is not stored.
                    None => Escape::Scope,
                    Some(_) => Escape::of(fields, env),
                })
            }
            Self::Variant(case, value) => {
                let payload = value.evaluate_item(env);
                let code = payload.code().and_then(|payload| case.encode(payload));
                let escape = payload.escape().unwrap_or(Escape::Scope);
                Item::new(code, case.mask, vec![payload], || escape)
            }
            Self::Sequence(layout, seq) => {
                let items = seq.evaluate(env, layout);
                let stored = layout.store(&items);
                Item::new(stored.ok(), 0, items, || stored.unwrap_err())
            }
            Self::Values(set) | Self::OnlyValue(set) => {
                let first = set.evaluate(env).into_iter().next();
                first.unwrap_or(Item::Code(0))
            }
            Self::If(condition, yes, no) => {
                let branch = if condition.evaluate(env) { yes } else { no };
                branch.evaluate_item(env)
            }
            _ => match (self.evaluate_write(env), self) {
                (Ok(code), _) => Item::Code(code),
                // Rows of one key that meet: one of them, as for integers
                // (#421).
                (Err(_), Self::Binary(_, left, right)) => {
                    match (left.evaluate_item(env), right.evaluate_item(env)) {
                        (Item::Code(0), value) | (value, Item::Code(0)) => value,
                        (left, right) => left.min(right),
                    }
                }
                (Err(_), _) => unreachable!("a value that is read as a whole has a code"),
            },
        }
    }
}

/// Why a computed value has no bit. A value that does both leaves the scope,
/// as the other checkers decide the scope first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Escape {
    /// The value breaks the declaration: a field of a range sort holds an
    /// integer outside its range (#385), or a relation of numbered values
    /// has a key with two values or outside its sort (#427).
    Declaration,
    /// An integer or a length leaves the scope.
    Scope,
    /// The same of a key, whose relation may have values of a range sort, for
    /// which `Scope` is a broken declaration (#498).
    Key,
}

impl Escape {
    fn of(fields: &[Term], env: Environment<'_>) -> Self {
        fields
            .iter()
            .filter_map(|field| field.evaluate_write(env).err())
            .max()
            .unwrap_or(Self::Scope)
    }

    pub(crate) fn both<T>(left: Result<T, Self>, right: Result<T, Self>) -> Result<(T, T), Self> {
        match (left, right) {
            (Ok(left), Ok(right)) => Ok((left, right)),
            (Err(left), Err(right)) => Err(left.max(right)),
            (Err(escape), Ok(_)) | (Ok(_), Err(escape)) => Err(escape),
        }
    }
}

/// Whether a set has as many elements as `mult` allows, or none.
fn counted(mult: Option<Mult>, count: usize) -> bool {
    match mult {
        None => count == 0,
        Some(Mult::One) => count == 1,
        Some(Mult::Lone) => count <= 1,
        Some(Mult::Some) => count > 0,
        Some(Mult::Set) => true,
    }
}

fn closure(mut edges: u64, compose: &[sparse::Operation]) -> u64 {
    for step in compose {
        edges |= step.evaluate(edges, edges);
    }
    loop {
        let joined = if let Some(last) = compose.last() {
            last.evaluate(edges, edges)
        } else {
            bits::compose(edges, edges)
        };
        let expanded = edges | joined;
        if expanded == edges {
            return edges;
        }
        edges = expanded;
    }
}

fn reachable_from(mut reached: u64, edges: u64, image: Option<&sparse::Operation>) -> u64 {
    let mut frontier = reached;
    while frontier != 0 {
        let next = match image {
            Some(op) => op.evaluate(frontier, edges),
            None => bits::image(frontier, edges),
        };
        frontier = next & !reached;
        reached |= frontier;
    }
    reached
}

/// How integers are stored: an atom each, or a number (#450).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Integers {
    low: i64,
    count: u32,
    coding: Coding,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coding {
    /// Consecutive atoms from this one.
    Bits(u32),
    /// One plus the distance from the lowest, and 0 for no integer. An
    /// integer that the sort lacks breaks a range sort's declaration, and
    /// leaves the scope otherwise.
    Numbers { range: bool },
}

impl Integers {
    fn place(self, value: i64) -> Option<u32> {
        let offset = u32::try_from(value.checked_sub(self.low)?).ok()?;
        (offset < self.count).then_some(offset)
    }

    /// Whether it has every integer of `low..=high`.
    fn covers(self, low: i64, high: i64) -> bool {
        low > high || self.place(low).is_some() && self.place(high).is_some()
    }

    /// The atom of an integer, which a number is not.
    fn bit(self, value: i64) -> Option<u64> {
        match self.coding {
            Coding::Bits(first) => Some(1 << (first + self.place(value)?)),
            Coding::Numbers { .. } => None,
        }
    }

    /// What a slot that holds the integer stores.
    fn code(self, value: i64) -> Option<u64> {
        match self.coding {
            Coding::Bits(_) => self.bit(value),
            Coding::Numbers { .. } => Some(u64::from(self.place(value)?) + 1),
        }
    }

    /// An integer of this coding in another one.
    pub(crate) fn recoded(self, value: Item, other: Self) -> Item {
        match value {
            Item::Code(code) => other.item(self.decode(code)),
            Item::Outside(value) => other.item(value),
            Item::Built(_) => unreachable!("a value that is no integer"),
        }
    }

    fn item(self, value: i64) -> Item {
        (self.code(value)).map_or(Item::Outside(value), Item::Code)
    }

    /// The integer of a code, and one that the sort lacks for none.
    pub(crate) fn decode(self, code: u64) -> i64 {
        match self.coding {
            Coding::Bits(first) => self.low + i64::from(code.trailing_zeros() - first),
            Coding::Numbers { .. } => self.low + code as i64 - 1,
        }
    }

    fn contains_bit(self, bit: u64) -> bool {
        matches!(self.coding, Coding::Bits(first)
            if (first..first + self.count).contains(&bit.trailing_zeros()))
    }

    pub(crate) fn values(self) -> std::ops::Range<i64> {
        self.low..self.low + i64::from(self.count)
    }

    fn numbered(self) -> bool {
        matches!(self.coding, Coding::Numbers { .. })
    }

    fn escape(self) -> Escape {
        match self.coding {
            Coding::Numbers { range: true } => Escape::Declaration,
            _ => Escape::Scope,
        }
    }
}

pub(crate) enum Number {
    Literal(i64),
    Count(Term),
    CountIntegers(Box<IntegerOperand>, Integers),
    CountIndexed(Box<indexed_sets::Expression>),
    CountEdges(Box<Edges>),
    CountGathered(Box<Rows>),
    CountValues(Box<value_sets::Expression>),
    SequenceLength(sequences::Encoding, Box<sequences::Expression>),
    Stored(Box<Term>, Integers),
    /// An integer that a fold computes, which may have no code.
    Computed(Box<Term>, Option<Integers>),
    /// The sum over values that are visited one by one (#461).
    Sum(Box<(value_sets::Expression, Number)>),
    /// The least or the greatest of some integers. Rows with one key hold
    /// more than one only in a step that breaks a declaration, which the
    /// reference evaluator computes on with the least (#421).
    Extreme(Extremum, Box<IntegerOperand>, Integers),
    Arithmetic(Arith, Box<Number>, Box<Number>),
    If(Box<Predicate>, Box<Number>, Box<Number>),
}

impl Number {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Literal(_) => false,
            Self::Count(term) => term.reads_state(),
            Self::CountIntegers(operand, _) | Self::Extreme(_, operand, _) => operand.reads_state(),
            Self::CountIndexed(set) => set.reads_state(),
            Self::CountEdges(edges) => edges.reads_state(),
            Self::CountGathered(rows) => rows.reads_state(),
            Self::CountValues(set) => set.reads_state(),
            Self::Stored(term, _) | Self::Computed(term, _) => term.reads_state(),
            Self::Sum(parts) => parts.0.reads_state() || parts.1.reads_state(),
            Self::SequenceLength(_, seq) => seq.reads_state(),
            Self::Arithmetic(_, left, right) => left.reads_state() || right.reads_state(),
            Self::If(condition, yes, no) => {
                condition.reads_state() || yes.reads_state() || no.reads_state()
            }
        }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>) -> i64 {
        match self {
            Self::Literal(value) => *value,
            Self::Count(term) => i64::from(term.evaluate(env).count_ones()),
            Self::CountIntegers(operand, integers) => operand.evaluate(env, *integers).len() as i64,
            Self::CountIndexed(set) => set.evaluate(env).len() as i64,
            Self::CountEdges(edges) => edges.len(env) as i64,
            Self::CountGathered(rows) => rows.len(env) as i64,
            Self::CountValues(set) => set.evaluate(env).len() as i64,
            Self::Stored(term, integers) => integers.decode(term.evaluate(env)),
            Self::Computed(term, integers) => {
                let value = |item: &Item| match (item, integers) {
                    (Item::Outside(value), _) => *value,
                    (Item::Code(code), Some(integers)) => integers.decode(*code),
                    _ => unreachable!("an integer"),
                };
                match term.as_ref() {
                    Term::Local(up) => value(env.local(*up)),
                    term => value(&term.evaluate_item(env)),
                }
            }
            Self::Sum(parts) => {
                let (values, number) = parts.as_ref();
                let each = |value| env.with(value, |inside| number.evaluate(inside));
                values.each(env).map(each).sum()
            }
            Self::Extreme(extremum, operand, integers) => {
                let value = operand.evaluate(env, *integers);
                (value.extreme(*extremum, *integers)).unwrap_or_else(|| integers.decode(0))
            }
            Self::SequenceLength(layout, seq) => seq.length(env, layout) as i64,
            Self::Arithmetic(op, left, right) => {
                let (left, right) = (left.evaluate(env), right.evaluate(env));
                // The checked rmodel bounds every intermediate arithmetic operation.
                match op {
                    Arith::Add => left + right,
                    Arith::Sub => left - right,
                    Arith::Mul => left * right,
                    // The checked divisor is positive, so these round down.
                    Arith::Div => left.div_euclid(right),
                    Arith::Mod => left.rem_euclid(right),
                }
            }
            Self::If(condition, yes, no) => {
                let selected = if condition.evaluate(env) { yes } else { no };
                selected.evaluate(env)
            }
        }
    }
}

pub(crate) enum Predicate {
    Constant(bool),
    MaskedEqual {
        input: Term,
        mask: u64,
        expected: u64,
        negated: bool,
    },
    Compare(Compare, bool, Term, Term),
    SingletonIn(Term, Term, bool),
    IndexedRowsIn(Arc<indexed_rows::Layout>, Term, Term),
    Edges(Compare, Box<Edges>, Box<Edges>),
    /// Whether a relation has as many pairs as `Mult` allows, or none.
    EdgeCount(Option<Mult>, Box<Edges>),
    /// Rows that a `map` gathers, and how many pairs they have (#467).
    Gathered(Compare, Box<Rows>, Box<Rows>),
    GatheredCount(Option<Mult>, Box<Rows>),
    SequenceCompare(Compare, Box<sequences::Operand>, Box<sequences::Operand>),
    Ints(IntCompare, Number, Number),
    IntegerSets(Compare, Box<IntegerOperand>, Box<IntegerOperand>, Integers),
    IntegerMultiplicity(Mult, Box<IntegerOperand>, Integers),
    IndexedSets(
        Compare,
        Box<indexed_sets::Expression>,
        Box<indexed_sets::Expression>,
    ),
    IndexedMultiplicity(Option<Mult>, Box<indexed_sets::Expression>),
    Values(
        Compare,
        Box<value_sets::Expression>,
        Box<value_sets::Expression>,
    ),
    /// How many values there are, and none for an empty set.
    ValueMultiplicity(Option<Mult>, Box<value_sets::Expression>),
    /// Whether a value has the tag of these tagged bits.
    ValueTag(Box<value_sets::Expression>, u64),
    Mult(Mult, Term),
    Empty(Term),
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
    Implies(Box<Self>, Box<Self>),
    /// Whether every one of the values, or some, holds, where they are
    /// visited one by one (#461).
    Visited(Quantifier, Box<(value_sets::Expression, Self)>),
}

impl Predicate {
    fn all(mut parts: Vec<Self>) -> Self {
        if parts.len() == 1 {
            parts.pop().expect("one part")
        } else {
            Self::All(parts)
        }
    }

    fn compare(op: Compare, same_width: bool, left: Term, right: Term) -> Self {
        let negated = matches!(op, Compare::NotIn | Compare::NotEqual);
        let subset = matches!(op, Compare::In | Compare::NotIn);
        let masked = |input, mask, expected| Self::MaskedEqual {
            input,
            mask,
            expected,
            negated,
        };
        match (left, right) {
            (Term::Const(a), Term::Const(b)) => Self::Constant(compare(op, same_width, a, b)),
            (Term::Const(a), right) if subset => {
                if same_width {
                    masked(right, a, a)
                } else {
                    Self::Constant((a == 0) != negated)
                }
            }
            (left, Term::Const(b)) if subset => {
                masked(left, if same_width { !b } else { u64::MAX }, 0)
            }
            (Term::Const(c), input) | (input, Term::Const(c)) => {
                if same_width || c == 0 {
                    masked(input, u64::MAX, c)
                } else {
                    Self::Constant(negated)
                }
            }
            (left, right) => Self::Compare(op, same_width, left, right),
        }
    }

    fn word_test(&self) -> Option<WordTest> {
        let Self::MaskedEqual {
            input,
            mask,
            expected,
            negated,
        } = self
        else {
            return None;
        };
        let (mask, expected) = match input {
            Term::Before(0) => (*mask, *expected),
            Term::Row { matrix, shift }
                if matches!(**matrix, Term::Before(0)) && *expected <= 0xff =>
            {
                ((mask & 0xff) << shift, expected << shift)
            }
            _ => return None,
        };
        Some(WordTest {
            mask,
            expected,
            negated: *negated,
        })
    }

    fn fixed_values(&self, bind: &mut impl FnMut(Slot, Option<u64>, u64)) {
        let (term, value) = match self {
            Self::All(parts) => {
                for part in parts {
                    part.fixed_values(bind);
                }
                return;
            }
            Self::Empty(term) => (term, 0),
            Self::MaskedEqual {
                input,
                mask: u64::MAX,
                expected,
                negated: false,
            } => (input, *expected),
            _ => return,
        };
        match term {
            Term::Before(index) => bind(Slot::State(*index), None, value),
            Term::Config(index) => bind(Slot::Config(*index), None, value),
            Term::IndexedRow(_, rows, key) => match (rows.as_ref(), key.as_ref()) {
                (Term::Before(index), Term::Const(key)) => {
                    bind(Slot::State(*index), Some(*key), value);
                }
                (Term::Config(index), Term::Const(key)) => {
                    bind(Slot::Config(*index), Some(*key), value);
                }
                _ => {}
            },
            // The atoms of the row of one key.
            Term::RowAtoms(layout, rows, key, true) => {
                let (Term::Const(key), Some(digit)) = (key.as_ref(), layout.digit_of(value)) else {
                    return;
                };
                match rows.as_ref() {
                    _ if !key.is_power_of_two() => {}
                    Term::Before(index) => bind(Slot::State(*index), Some(*key), digit),
                    Term::Config(index) => bind(Slot::Config(*index), Some(*key), digit),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Constant(_) => false,
            Self::MaskedEqual { input, .. } | Self::Mult(_, input) | Self::Empty(input) => {
                input.reads_state()
            }
            Self::Compare(_, _, left, right)
            | Self::SingletonIn(left, right, _)
            | Self::IndexedRowsIn(_, left, right) => left.reads_state() || right.reads_state(),
            Self::Edges(_, left, right) => left.reads_state() || right.reads_state(),
            Self::EdgeCount(_, edges) => edges.reads_state(),
            Self::Gathered(_, left, right) => left.reads_state() || right.reads_state(),
            Self::GatheredCount(_, rows) => rows.reads_state(),
            Self::SequenceCompare(_, left, right) => left.reads_state() || right.reads_state(),
            Self::Ints(_, left, right) => left.reads_state() || right.reads_state(),
            Self::IntegerSets(_, left, right, _) => left.reads_state() || right.reads_state(),
            Self::IntegerMultiplicity(_, operand, _) => operand.reads_state(),
            Self::IndexedSets(_, left, right) => left.reads_state() || right.reads_state(),
            Self::IndexedMultiplicity(_, set) => set.reads_state(),
            Self::Values(_, left, right) => left.reads_state() || right.reads_state(),
            Self::ValueMultiplicity(_, set) | Self::ValueTag(set, _) => set.reads_state(),
            Self::Not(inner) => inner.reads_state(),
            Self::All(parts) | Self::Any(parts) => parts.iter().any(Self::reads_state),
            Self::Visited(_, parts) => parts.0.reads_state() || parts.1.reads_state(),
            Self::Implies(left, right) => left.reads_state() || right.reads_state(),
        }
    }

    pub(crate) fn evaluate(&self, env: Environment<'_>) -> bool {
        match self {
            Self::Constant(value) => *value,
            Self::MaskedEqual {
                input,
                mask,
                expected,
                negated,
            } => ((input.evaluate(env) & mask) == *expected) != *negated,
            Self::Compare(op, same_width, left, right) => {
                compare(*op, *same_width, left.evaluate(env), right.evaluate(env))
            }
            Self::SingletonIn(left, right, negated) => {
                let left = left.evaluate(env);
                (left == 0 || left == right.evaluate(env)) != *negated
            }
            Self::IndexedRowsIn(layout, left, right) => {
                layout.contains(left.evaluate(env), right.evaluate(env))
            }
            Self::Edges(op, left, right) => left.compare(*op, right, env),
            Self::EdgeCount(mult, edges) => counted(*mult, edges.len(env)),
            Self::Gathered(op, left, right) => left.compare(*op, right, env),
            Self::GatheredCount(mult, rows) => counted(*mult, rows.len(env)),
            Self::SequenceCompare(op, left, right) => left.compare(*op, right, env),
            Self::Ints(op, left, right) => {
                compare_integers(*op, left.evaluate(env), right.evaluate(env))
            }
            Self::IntegerSets(op, left, right, integers) => match (op, left.as_ref()) {
                (Compare::In | Compare::NotIn, IntegerOperand::Scalar(number)) => {
                    let holds = right.holds(env, number.evaluate(env), *integers);
                    holds != (*op == Compare::NotIn)
                }
                _ => left
                    .evaluate(env, *integers)
                    .compare(*op, &right.evaluate(env, *integers)),
            },
            Self::IntegerMultiplicity(mult, operand, integers) => {
                let count = operand.evaluate(env, *integers).len();
                match mult {
                    Mult::Set => true,
                    Mult::Some => count > 0,
                    Mult::One => count == 1,
                    Mult::Lone => count <= 1,
                }
            }
            Self::Mult(mult, term) => bits::admits(*mult, term.evaluate(env)),
            Self::IndexedSets(op, left, right) => left.compare(*op, right, env),
            Self::IndexedMultiplicity(mult, set) => counted(*mult, set.evaluate(env).len()),
            Self::Values(op, left, right) => left.compare(*op, right, env),
            Self::ValueMultiplicity(mult, set) => counted(*mult, set.evaluate(env).len()),
            Self::ValueTag(set, case) => set.tagged(*case, env),
            Self::Empty(term) => term.evaluate(env) == 0,
            Self::Not(inner) => !inner.evaluate(env),
            Self::All(parts) => parts.iter().all(|part| part.evaluate(env)),
            Self::Any(parts) => parts.iter().any(|part| part.evaluate(env)),
            Self::Visited(kind, parts) => {
                let (values, test) = parts.as_ref();
                let mut values = values.each(env);
                let mut holds = |value| env.with(value, |inside| test.evaluate(inside));
                match kind {
                    Quantifier::All => values.all(holds),
                    Quantifier::Some => values.any(&mut holds),
                }
            }
            Self::Implies(left, right) => !left.evaluate(env) || right.evaluate(env),
        }
    }
}

pub(crate) enum IntegerOperand {
    Bits(Term),
    /// The integers that a slot stores, or a row, in their own coding.
    Stored(Term, Integers),
    /// The numbers of several rows.
    Rows(Box<indexed_sets::Expression>, Integers),
    Scalar(Number),
    /// Every integer between two.
    Range(Box<Number>, Box<Number>),
    /// The integers whose condition holds.
    Select(Vec<(i64, Predicate)>),
    /// The least or the greatest of a set, and none of an empty one.
    Extreme(Extremum, Box<IntegerOperand>),
    If(Box<Predicate>, Box<IntegerOperand>, Box<IntegerOperand>),
    Set(IntegerSetOp, Box<IntegerOperand>, Box<IntegerOperand>),
    /// The integers that a value holds which an expression builds: those of
    /// a sequence (#426), or of a field (#428).
    Values(Box<value_sets::Expression>, Integers),
}

#[derive(Clone, Copy)]
pub(crate) enum IntegerSetOp {
    Union,
    Difference,
    Intersection,
}

impl IntegerSetOp {
    fn from_set_op(op: SetOp) -> Option<Self> {
        Some(match op {
            SetOp::Union | SetOp::SetUnion => Self::Union,
            SetOp::Difference | SetOp::SetDifference => Self::Difference,
            SetOp::Intersection => Self::Intersection,
            _ => return None,
        })
    }
}

/// Some integers: those that have an atom, and the others.
#[derive(Default)]
pub(crate) struct IntegerValue {
    bits: u64,
    outside: BTreeSet<i64>,
}

impl IntegerValue {
    fn bits(bits: u64) -> Self {
        Self {
            bits,
            outside: BTreeSet::new(),
        }
    }

    fn insert(&mut self, value: i64, integers: Integers) {
        match integers.bit(value) {
            Some(bit) => self.bits |= bit,
            None => {
                self.outside.insert(value);
            }
        }
    }

    fn extreme(&self, extremum: Extremum, integers: Integers) -> Option<i64> {
        let (bit, outside) = match extremum {
            Extremum::Min => (self.bits.isolate_lowest_one(), self.outside.first()),
            Extremum::Max => (self.bits.isolate_highest_one(), self.outside.last()),
        };
        let bit = (bit != 0).then(|| integers.decode(bit));
        let both = bit.into_iter().chain(outside.copied());
        match extremum {
            Extremum::Min => both.min(),
            Extremum::Max => both.max(),
        }
    }

    /// The least integer: the only one but in a step that breaks a
    /// declaration (#421).
    fn item(&self, integers: Integers) -> Item {
        match self.extreme(Extremum::Min, integers) {
            Some(value) => integers.item(value),
            None => Item::Code(0),
        }
    }

    pub(crate) fn items(self, integers: Integers) -> impl Iterator<Item = Item> {
        let mut bits = self.bits;
        let stored = std::iter::from_fn(move || {
            let bit = bits.isolate_lowest_one();
            bits ^= bit;
            (bit != 0).then_some(Item::Code(bit))
        });
        let outside = self.outside.into_iter();
        stored.chain(outside.map(move |value| integers.item(value)))
    }

    /// Whether an element of a sequence is one of the integers, which were
    /// evaluated for the coding of its elements.
    pub(crate) fn holds(&self, item: &Item, elements: Integers) -> bool {
        match item {
            Item::Code(code) if elements.numbered() => {
                self.outside.contains(&elements.decode(*code))
            }
            Item::Code(code) => code & self.bits != 0,
            Item::Outside(value) => self.outside.contains(value),
            Item::Built(_) => unreachable!("an integer has no parts"),
        }
    }

    /// What an assignment stores, or why nothing holds it.
    fn store(&self, integers: Integers) -> Result<u64, Escape> {
        if !integers.numbered() {
            return if self.outside.is_empty() {
                Ok(self.bits)
            } else {
                Err(Escape::Scope)
            };
        }
        let mut codes = self.outside.iter().map(|&value| integers.code(value));
        if codes.clone().any(|code| code.is_none()) {
            return Err(integers.escape());
        }
        match (codes.next().flatten(), codes.next()) {
            (code, None) => Ok(code.unwrap_or(0)),
            // One slot takes one number.
            _ => Err(Escape::Declaration),
        }
    }

    fn len(&self) -> usize {
        self.bits.count_ones() as usize + self.outside.len()
    }

    fn compare(&self, op: Compare, right: &Self) -> bool {
        match op {
            Compare::In => self.bits & !right.bits == 0 && self.outside.is_subset(&right.outside),
            Compare::NotIn => {
                self.bits & !right.bits != 0 || !self.outside.is_subset(&right.outside)
            }
            Compare::Equal => self.bits == right.bits && self.outside == right.outside,
            Compare::NotEqual => self.bits != right.bits || self.outside != right.outside,
        }
    }

    fn combine(mut self, op: IntegerSetOp, right: Self) -> Self {
        match op {
            IntegerSetOp::Union => {
                self.bits |= right.bits;
                self.outside.extend(right.outside);
            }
            IntegerSetOp::Difference => {
                self.bits &= !right.bits;
                self.outside.retain(|value| !right.outside.contains(value));
            }
            IntegerSetOp::Intersection => {
                self.bits &= right.bits;
                self.outside.retain(|value| right.outside.contains(value));
            }
        }
        self
    }
}

impl IntegerOperand {
    pub(crate) fn reads_state(&self) -> bool {
        match self {
            Self::Bits(term) | Self::Stored(term, _) => term.reads_state(),
            Self::Rows(rows, _) => rows.reads_state(),
            Self::Scalar(number) => number.reads_state(),
            Self::Range(low, high) => low.reads_state() || high.reads_state(),
            Self::Select(choices) => choices.iter().any(|(_, chosen)| chosen.reads_state()),
            Self::Extreme(_, set) => set.reads_state(),
            Self::If(guard, yes, no) => {
                guard.reads_state() || yes.reads_state() || no.reads_state()
            }
            Self::Set(_, left, right) => left.reads_state() || right.reads_state(),
            Self::Values(set, _) => set.reads_state(),
        }
    }

    /// The integers, those with an atom of `integers` as bits.
    pub(crate) fn evaluate(&self, env: Environment<'_>, integers: Integers) -> IntegerValue {
        let mut value = IntegerValue::default();
        match self {
            Self::Bits(term) => IntegerValue::bits(term.evaluate(env)),
            Self::Stored(term, own) => {
                let mut code = term.evaluate(env);
                if own.numbered() {
                    if code != 0 {
                        value.insert(own.decode(code), integers);
                    }
                } else if *own == integers {
                    value.bits = code;
                } else {
                    while code != 0 {
                        let bit = code.isolate_lowest_one();
                        value.insert(own.decode(bit), integers);
                        code ^= bit;
                    }
                }
                value
            }
            Self::Rows(rows, own) => {
                for code in rows.evaluate(env) {
                    value.insert(own.decode(code), integers);
                }
                value
            }
            Self::Range(low, high) => {
                for integer in low.evaluate(env)..=high.evaluate(env) {
                    value.insert(integer, integers);
                }
                value
            }
            Self::Select(choices) => {
                for (integer, chosen) in choices {
                    if chosen.evaluate(env) {
                        value.insert(*integer, integers);
                    }
                }
                value
            }
            Self::Extreme(extremum, set) => {
                let set = set.evaluate(env, integers);
                if let Some(integer) = set.extreme(*extremum, integers) {
                    value.insert(integer, integers);
                }
                value
            }
            Self::Scalar(number) => {
                value.insert(number.evaluate(env), integers);
                value
            }
            Self::If(guard, yes, no) => {
                let branch = if guard.evaluate(env) { yes } else { no };
                branch.evaluate(env, integers)
            }
            Self::Set(op, left, right) => left
                .evaluate(env, integers)
                .combine(*op, right.evaluate(env, integers)),
            Self::Values(set, own) => {
                for item in set.evaluate(env) {
                    match item {
                        Item::Code(code) if *own == integers && !own.numbered() => {
                            value.bits |= code;
                        }
                        Item::Code(0) => {}
                        Item::Code(code) => value.insert(own.decode(code), integers),
                        Item::Outside(integer) => value.insert(integer, integers),
                        Item::Built(_) => unreachable!("an integer has no parts"),
                    }
                }
                value
            }
        }
    }

    /// Whether an integer is one of these.
    fn holds(&self, env: Environment<'_>, value: i64, integers: Integers) -> bool {
        match self {
            Self::Stored(term, own) => (own.code(value)).is_some_and(|code| match own.coding {
                Coding::Bits(_) => term.evaluate(env) & code != 0,
                Coding::Numbers { .. } => term.evaluate(env) == code,
            }),
            Self::Rows(rows, own) => (own.code(value))
                .is_some_and(|code| rows.evaluate(env).binary_search(&code).is_ok()),
            Self::Scalar(number) => number.evaluate(env) == value,
            Self::Range(low, high) => low.evaluate(env) <= value && value <= high.evaluate(env),
            Self::Select(choices) => choices
                .iter()
                .any(|(integer, chosen)| *integer == value && chosen.evaluate(env)),
            Self::If(guard, yes, no) => {
                let branch = if guard.evaluate(env) { yes } else { no };
                branch.holds(env, value, integers)
            }
            Self::Set(op, left, right) => {
                let left = left.holds(env, value, integers);
                match op {
                    IntegerSetOp::Union => left || right.holds(env, value, integers),
                    IntegerSetOp::Difference => left && !right.holds(env, value, integers),
                    IntegerSetOp::Intersection => left && right.holds(env, value, integers),
                }
            }
            Self::Bits(_) | Self::Extreme(..) | Self::Values(..) => {
                let set = self.evaluate(env, integers);
                (integers.bit(value))
                    .map_or_else(|| set.outside.contains(&value), |bit| set.bits & bit != 0)
            }
        }
    }
}

fn compare_integers(op: IntCompare, a: i64, b: i64) -> bool {
    match op {
        IntCompare::Less => a < b,
        IntCompare::LessEqual => a <= b,
        IntCompare::Greater => a > b,
        IntCompare::GreaterEqual => a >= b,
        IntCompare::Equal => a == b,
        IntCompare::NotEqual => a != b,
    }
}

fn compare(op: Compare, same_width: bool, a: u64, b: u64) -> bool {
    match op {
        Compare::In => a == 0 || (same_width && a & !b == 0),
        Compare::NotIn => a != 0 && (!same_width || a & !b != 0),
        Compare::Equal => a == b && (a == 0 || same_width),
        Compare::NotEqual => a != b || (a != 0 && !same_width),
    }
}

#[derive(Clone, PartialEq)]
enum Binding {
    /// An atom of a sort.
    Constant { atom: u64, sort: String },
    /// An integer that is a number, not an atom.
    Integer(i64),
    Parameter {
        index: usize,
        sort: String,
        support: u64,
    },
}

impl Binding {
    fn atom(atom: u64, sort: &str) -> Self {
        Self::Constant {
            atom,
            sort: sort.to_owned(),
        }
    }
}

type Bindings = BTreeMap<String, Binding>;

struct Compiler<'m> {
    model: &'m Model,
    sorts: BTreeMap<&'m str, Vec<u64>>,
    // Valid codes are a subset of the raw representation. Raw codes let
    // writes preserve an invalid value for Declarations and its witness.
    refined: BTreeMap<&'m str, Arc<[u64]>>,
    members: BTreeMap<&'m str, u64>,
    slots: BTreeMap<&'m str, (Slot, Width, u64)>,
    nodes: Cell<usize>,
    atom_count: usize,
    sparse: Option<RefCell<sparse::Tuples>>,
    /// Whether integers are numbers, since the scope's outnumber the atoms
    /// (#450). A range sort that needs atoms still has them.
    numbered: bool,
    /// Whether relations with one atom for each key have numbers as rows,
    /// since the pairs outnumber the bits of a word (#455).
    packed: bool,
    /// Whether relations of sets have words of their own as well, instead of
    /// a bit for each pair of the model (#457).
    spread: bool,
    /// The integers that have an atom: all of the scope unless `numbered`.
    integers: Option<Integers>,
    numeric_slots: BTreeSet<&'m str>,
    numeric_rows: BTreeMap<&'m str, u64>,
    records: values::Records<'m>,
    cases: values::Cases<'m>,
    sequences: BTreeMap<&'m str, Arc<sequences::Layout>>,
    indexed: BTreeMap<&'m str, Arc<indexed::Layout>>,
    /// The words of each relation whose rows are numbers.
    indexed_rows: BTreeMap<&'m str, Vec<Arc<indexed_rows::Layout>>>,
    /// The words of each relation of sets with bits of its own.
    set_rows: BTreeMap<&'m str, Vec<Arc<set_rows::Layout>>>,
    value_slots: BTreeSet<&'m str>,
    value_rows: BTreeMap<&'m str, u64>,
    // Values that facts (config pins among them) fix for `rel`s; they
    // narrow the estimate of a range's ends.
    pinned: BTreeMap<&'m str, std::borrow::Cow<'m, Expr>>,
    /// What the folds around the expression bind, the innermost last.
    locals: RefCell<Vec<loops::Local<'m>>>,
    steps: RefCell<Steps>,
    /// What each fold gives, by the name of its accumulator, which is its own.
    results: RefCell<BTreeMap<String, loops::Held<'m>>>,
    /// The last answers about the rows of a relation that its digits may not
    /// hold, inside the binders around the expression.
    scattered: RefCell<Vec<rows::Scattered>>,
    /// Whether a sequence that an element is added to counts as a value without
    /// a code (#504).
    lengthening: Cell<bool>,
}

impl<'m> Compiler<'m> {
    fn new(model: &'m Model, budget: InitialBudget, storage: Storage) -> Result<Self, Unsupported> {
        let refusal = match Self::with_atoms(model, budget, storage, true) {
            Err(refusal) if refusal.lacks_bits && budget == InitialBudget::Narrowed => refusal,
            compiler => return compiler,
        };
        // The variants that are stored nowhere can do without the atoms that
        // the other types lack (#502).
        let stored = stored_sorts(model);
        let mut variants = model.variants.iter();
        if variants.all(|variant| stored.contains(variant.name.as_str())) {
            return Err(refusal);
        }
        Self::with_atoms(model, budget, storage, false).map_err(|error| refusal.or(error))
    }

    /// `every_variant` gives atoms to the values of a variant that is stored
    /// nowhere as well, where these are enough.
    fn with_atoms(
        model: &'m Model,
        budget: InitialBudget,
        storage: Storage,
        every_variant: bool,
    ) -> Result<Self, Unsupported> {
        let Storage {
            numbered,
            packed,
            spread,
        } = storage;
        // A parameter ranges over the scope's integers here, with its domain
        // as a guard (#321); a member outside the scope would be dropped.
        if let Some(reason) = idealis_semantics::parameter_domain_outside_scope(model) {
            return Err(Unsupported::new(reason));
        }
        let mut compiler = Self {
            model,
            sorts: BTreeMap::new(),
            refined: BTreeMap::new(),
            members: BTreeMap::new(),
            slots: BTreeMap::new(),
            nodes: Cell::new(0),
            atom_count: 0,
            sparse: None,
            numbered,
            packed,
            spread,
            integers: None,
            numeric_slots: BTreeSet::new(),
            numeric_rows: BTreeMap::new(),
            records: BTreeMap::new(),
            cases: BTreeMap::new(),
            sequences: BTreeMap::new(),
            indexed: BTreeMap::new(),
            indexed_rows: BTreeMap::new(),
            set_rows: BTreeMap::new(),
            value_slots: BTreeSet::new(),
            value_rows: BTreeMap::new(),
            pinned: idealis_semantics::fixed_initial_values(model)
                .into_iter()
                .filter(|(name, _)| model.relation(name).is_some_and(|r| !r.var))
                .collect(),
            locals: RefCell::default(),
            steps: RefCell::default(),
            results: RefCell::default(),
            scattered: RefCell::default(),
            lengthening: Cell::new(false),
        };
        for name in &model.sigs {
            let atoms = compiler.allocate(model.scope.sizes[name])?;
            // Named members are the sig's first atoms (#276).
            if let Some(members) = model.sig_members.get(name) {
                compiler.members.extend(
                    members
                        .iter()
                        .map(String::as_str)
                        .zip(atoms.iter().copied()),
                );
            }
            compiler.sorts.insert(name, atoms);
        }
        for (name, members) in &model.enums {
            let atoms = compiler.allocate(members.len())?;
            compiler.members.extend(
                members
                    .iter()
                    .map(String::as_str)
                    .zip(atoms.iter().copied()),
            );
            compiler.sorts.insert(name, atoms);
        }
        for (name, children) in &model.sums {
            let atoms = children
                .iter()
                .flat_map(|child| compiler.sorts[child.as_str()].iter().copied())
                .collect();
            compiler.sorts.insert(name, atoms);
        }
        if numbered {
            compiler.number_integers()?;
        } else if let Some((low, high)) = model.scope.ints {
            let first = compiler.atom_count as u32;
            let atoms = compiler.allocate((high - low + 1) as usize)?;
            compiler.integers = Some(Integers {
                low,
                count: atoms.len() as u32,
                coding: Coding::Bits(first),
            });
            let naturals = (low..=high)
                .zip(atoms.iter().copied())
                .filter_map(|(value, atom)| (value >= 0).then_some(atom))
                .collect();
            compiler.sorts.insert("Int", atoms);
            compiler.sorts.insert("Nat", naturals);
        }
        // A range sort's atoms are the scope's integer bits from its first
        // to its last integer, refined like a data type so that storing
        // another integer breaks the declaration (#271). Its integers need
        // bits, so the range lies in the scope.
        for range in &model.ranges {
            if compiler.numbers(&range.name).is_some() {
                continue;
            }
            let (low, high) = model
                .range_bounds(&range.name)
                .expect("a checked model fixes its range ends");
            let integers = compiler
                .integers
                .filter(|integers| {
                    low > high
                        || integers.bit(low).is_some() && integers.bit(high).is_some()
                })
                .ok_or_else(|| {
                    Unsupported::new(format!(
                        "entity {} = {low}..{high} leaves the scope Int: rprob stores integers as bits of the scope",
                        range.name
                    ))
                })?;
            let atoms: Vec<u64> = (low..=high)
                .filter_map(|value| integers.bit(value))
                .collect();
            compiler.sorts.insert(&range.name, atoms.clone());
            compiler.refined.insert(&range.name, atoms.into());
        }
        let stored = stored_sorts(model);
        for ty in model
            .value_types_in_dependency_order()
            .map_err(|error| Unsupported::new(error.message))?
        {
            match ty {
                ValueType::Record(spec) => {
                    let fields = spec
                        .fields
                        .iter()
                        .map(|(_, sort)| compiler.value_domain(sort))
                        .collect::<Result<Vec<_>, _>>()?;
                    let count = fields
                        .iter()
                        .try_fold(1usize, |count, field| count.checked_mul(field.count()?));
                    if budget == InitialBudget::Narrowed
                        && (count.is_none_or(|count| count > 64 - compiler.atom_count)
                            || fields
                                .iter()
                                .any(|field| matches!(field, indexed::Field::Indexed(_))))
                    {
                        let fields = spec
                            .fields
                            .iter()
                            .map(|(name, _)| name.clone())
                            .zip(fields)
                            .collect();
                        let layout = indexed::Layout::record(spec.name.clone(), fields);
                        compiler.indexed.insert(&spec.name, Arc::new(layout));
                        continue;
                    }
                    let values =
                        compiler.allocate(count.ok_or_else(|| compiler.uncounted(&spec.name))?)?;
                    let fields = fields
                        .into_iter()
                        .map(|field| {
                            let indexed::Field::Bits(bits) = field else {
                                unreachable!("indexed record fields use indexed storage");
                            };
                            bits
                        })
                        .collect();
                    compiler.sorts.insert(&spec.name, values.clone());
                    compiler.records.insert(
                        &spec.name,
                        (spec, Arc::new(values::RecordLayout { values, fields })),
                    );
                }
                ValueType::Variant(spec) => {
                    let start = compiler.atom_count;
                    if budget != InitialBudget::Narrowed || stored.contains(spec.name.as_str()) {
                        compiler.tag_values(spec)?;
                    } else if !every_variant || compiler.tag_values(spec).is_err() {
                        compiler.atom_count = start;
                        compiler.number_cases(spec);
                    }
                }
                ValueType::Sequence(spec) => {
                    if let Some(element) = compiler.indexed.get(spec.element.as_str()) {
                        let element = indexed::Field::Indexed(Arc::clone(element));
                        let layout = indexed::Layout::sequence(element, spec.max);
                        compiler.indexed.insert(&spec.name, Arc::new(layout));
                        continue;
                    }
                    let elements = compiler.sort(&spec.element)?.to_vec();
                    let count = sequences::Layout::count(elements.len(), spec.max);
                    let numbered = budget == InitialBudget::Narrowed
                        && count.is_none_or(|count| count > 64 - compiler.atom_count);
                    let literals = if numbered {
                        sequences::closed_literals(model, &spec.name, &compiler.members, &elements)
                    } else {
                        None
                    };
                    if numbered && literals.is_none() {
                        let elements = indexed::Field::Bits(elements);
                        let layout = indexed::Layout::sequence(elements, spec.max);
                        compiler.indexed.insert(&spec.name, Arc::new(layout));
                        continue;
                    }
                    let count = match &literals {
                        Some(literals) => literals.len(),
                        None => count.ok_or_else(|| compiler.uncounted(&spec.name))?,
                    };
                    let values = compiler.allocate(count)?;
                    compiler.sorts.insert(&spec.name, values.clone());
                    compiler.sequences.insert(
                        &spec.name,
                        Arc::new(sequences::Layout {
                            values,
                            elements,
                            max: spec.max,
                            literals,
                        }),
                    );
                }
            }
        }
        if model.has_refinements() {
            compiler.refine_domains()?;
        }
        if compiler.atom_count > bits::ROW {
            compiler.sparse = Some(RefCell::default());
        }
        Ok(compiler)
    }

    /// Leaves negative integers out of the rows of relations to `Nat` (#506).
    /// Such an integer of the scope has an atom, and a pair with a key once an
    /// expression gives it one, so all of them are read before.
    fn bound_naturals(&self, state: &mut [bits::Domain]) -> Result<(), Unsupported> {
        let Some(layout) = &self.sparse else {
            return Ok(());
        };
        for relation in &self.model.relations {
            let Shape::Binary { to, .. } = &relation.shape else {
                continue;
            };
            if to == idealis_syntax::NAT
                && let Some(&(Slot::State(slot), ..)) = self.slots.get(relation.name.as_str())
                && let Some(mask) = &mut state[slot].integer_mask
            {
                let naturals = self.sort(to)?.iter().fold(0, |mask, bit| mask | bit);
                *mask &= layout.borrow().ending_in(naturals);
            }
        }
        Ok(())
    }

    /// Gives an atom to each case of a variant with each of its payloads.
    fn tag_values(&mut self, spec: &'m Variant) -> Result<(), Unsupported> {
        let mut domain = Vec::new();
        for case in &spec.cases {
            let payloads = (self.payload_atoms(case)).map_err(|error| error.of(&spec.name))?;
            let values = self.allocate(payloads.as_ref().map_or(1, Vec::len))?;
            let layout = values::CaseLayout {
                mask: values.iter().fold(0, |mask, bit| mask | bit),
                numeric: matches!(case.payload.as_deref(), Some("Int" | "Nat")),
                payloads: (values.iter().copied())
                    .zip(payloads.unwrap_or_default())
                    .collect(),
            };
            self.cases.insert(&case.tag, Arc::new(layout));
            domain.extend(values);
        }
        self.sorts.insert(&spec.name, domain);
        Ok(())
    }

    /// The atoms of a payload, or none for a case without one.
    fn payload_atoms(&self, case: &Case) -> Result<Option<Vec<u64>>, Unsupported> {
        let Some(sort) = case.payload.as_deref() else {
            return Ok(None);
        };
        self.require_atom_each(sort, &format!("the payload of {}", case.tag))?;
        Ok(Some(self.sort(sort)?.to_vec()))
    }

    /// Tells the cases of a variant that is stored nowhere apart without an
    /// atom for each value, which is held by its case and its payload (#502).
    fn number_cases(&mut self, spec: &'m Variant) {
        for (case, mask) in spec.cases.iter().zip(1..) {
            let layout = values::CaseLayout {
                mask,
                numeric: false,
                payloads: Vec::new(),
            };
            self.cases.insert(&case.tag, Arc::new(layout));
        }
        (self.indexed).insert(&spec.name, Arc::new(indexed::Layout::variant()));
    }

    fn refine_domains(&mut self) -> Result<(), Unsupported> {
        let stored = stored_sorts(self.model);
        for ty in self
            .model
            .value_types_in_dependency_order()
            .map_err(|error| Unsupported::new(error.message))?
        {
            let affected = match ty {
                ValueType::Record(record) => {
                    !record.refinements.is_empty()
                        || record
                            .fields
                            .iter()
                            .any(|(_, sort)| self.refined.contains_key(sort.as_str()))
                }
                ValueType::Sequence(seq) => self.refined.contains_key(seq.element.as_str()),
                ValueType::Variant(variant) => variant.cases.iter().any(|case| {
                    case.payload
                        .as_deref()
                        .is_some_and(|sort| self.refined.contains_key(sort))
                }),
            };
            if !affected {
                continue;
            }
            let name = ty.name();
            let valid = if let Some(layout) = self.indexed.get(name) {
                // Only a value that is stored breaks its declaration, so those
                // of a sort that is stored nowhere are not listed.
                let Some(count) = layout.count().filter(|_| stored.contains(name)) else {
                    continue;
                };
                self.spend_nodes(count)?;
                (1..=count as u64)
                    .filter(|&code| self.refinement_holds(ty, code))
                    .collect()
            } else {
                let raw = self.raw_sort(name)?;
                self.spend_nodes(raw.len())?;
                raw.iter()
                    .copied()
                    .filter(|&code| self.refinement_holds(ty, code))
                    .collect::<Vec<_>>()
            };
            self.refined.insert(name, valid.into());
        }
        Ok(())
    }

    fn refinement_holds(&self, ty: ValueType<'_>, code: u64) -> bool {
        let accepts = |sort, code| {
            self.refined
                .get(sort)
                .is_none_or(|allowed| allowed.binary_search(&code).is_ok())
        };
        match ty {
            ValueType::Record(record) => {
                record.fields.iter().enumerate().all(|(index, (_, sort))| {
                    accepts(
                        sort.as_str(),
                        self.record_field_code(&record.name, code, index),
                    )
                }) && record.refinements.iter().all(|clause| {
                    clause.holds(|path| {
                        let mut record = record;
                        let mut code = code;
                        let mut sort = "";
                        for field in path {
                            let index = record
                                .fields
                                .iter()
                                .position(|(name, _)| name == field)
                                .expect("checked refinement path");
                            code = self.record_field_code(&record.name, code, index);
                            sort = &record.fields[index].1;
                            if let Some(nested) = self.model.record(sort) {
                                record = nested;
                            }
                        }
                        self.coding(sort)
                            .expect("numeric refinement field")
                            .decode(code)
                    })
                })
            }
            ValueType::Sequence(seq) => {
                let values = if let Some(layout) = self.indexed.get(seq.name.as_str()) {
                    layout.sequence_codes(code)
                } else {
                    self.sequences[seq.name.as_str()].decode(code)
                };
                values
                    .into_iter()
                    .all(|value| accepts(seq.element.as_str(), value))
            }
            ValueType::Variant(variant) => variant.cases.iter().any(|case| {
                let layout = &self.cases[case.tag.as_str()];
                layout.mask & code != 0
                    && case.payload.as_deref().is_none_or(|sort| {
                        let (_, value) = layout
                            .payloads
                            .iter()
                            .find(|&&(tagged, _)| tagged == code)
                            .expect("case owns value code");
                        accepts(sort, *value)
                    })
            }),
        }
    }

    fn record_field_code(&self, sort: &str, code: u64, field: usize) -> u64 {
        if let Some(layout) = self.indexed.get(sort) {
            return layout.record_field(code, field);
        }
        let (_, layout) = &self.records[sort];
        let rank = layout.values.binary_search(&code).expect("raw record code");
        layout.field(rank, field)
    }

    fn allocate(&mut self, count: usize) -> Result<Vec<u64>, Unsupported> {
        let start = self.atom_count;
        let end = start
            .checked_add(count)
            .filter(|&end| end <= 64)
            .ok_or_else(|| Unsupported::lacking_bits(CROWDED_ATOMS))?;
        self.atom_count = end;
        Ok((start..end).map(|atom| 1 << atom).collect())
    }

    fn spend(&self) -> Result<(), Unsupported> {
        self.spend_nodes(1)
    }

    fn spend_nodes(&self, count: usize) -> Result<(), Unsupported> {
        let used = self.nodes.get();
        if count > self.model.limits.get(Limit::Lowering) - used {
            return Err(Unsupported::over_limit(format!(
                "parameter and quantifier expansion exceeds the lowering limit{}",
                self.model.limits.allowing_more(Limit::Lowering)
            )));
        }
        self.nodes.set(used + count);
        Ok(())
    }

    fn sort(&self, name: &str) -> Result<&[u64], Unsupported> {
        let raw = self.raw_sort(name)?;
        Ok(self.refined.get(name).map_or(raw, AsRef::as_ref))
    }

    fn raw_sort(&self, name: &str) -> Result<&[u64], Unsupported> {
        self.sorts.get(name).map(Vec::as_slice).ok_or_else(|| {
            if self.indexed.contains_key(name) {
                indexed_expression()
            } else {
                Unsupported::new(format!("unsupported sort {name}"))
            }
        })
    }

    /// Whether the values of a sort have no code each, as they are too many.
    /// They are held by their parts (#462).
    fn lacks_codes(&self, sort: &str) -> bool {
        (self.indexed.get(sort)).is_some_and(|layout| layout.count().is_none())
    }

    /// Whether an expression gives values of such a sort.
    fn has_no_code(&self, expression: &Expr) -> bool {
        (self.indexed.values()).any(|layout| layout.count().is_none())
            && (self.value_sort(expression)).is_some_and(|sort| self.lacks_codes(sort))
    }

    /// The number of values of a sort that need a code each.
    fn counted(&self, sort: &str, layout: &indexed::Layout) -> Result<usize, Unsupported> {
        layout.count().ok_or_else(|| self.uncounted(sort))
    }

    /// The refusal of a use that needs a code for each value of a sort.
    fn uncounted(&self, sort: &str) -> Unsupported {
        if let Some(variant) = self.model.variant(sort) {
            let refusals = variant.cases.iter().map(|case| self.payload_atoms(case));
            let refusal = refusals.filter_map(Result::err).next();
            let refusal = refusal.unwrap_or_else(|| Unsupported::lacking_bits(CROWDED_ATOMS));
            return refusal.of(sort);
        }
        let kind = match self.model.record(sort) {
            Some(_) => "data",
            None => "sequence",
        };
        Unsupported::new(format!(
            "{kind} {sort} exceeds the finite value limit: rprob stores the values of a type \
             only where they are fewer than 2^64"
        ))
    }

    fn value_domain(&self, name: &str) -> Result<indexed::Field, Unsupported> {
        if let Some(layout) = self.indexed.get(name) {
            Ok(indexed::Field::Indexed(Arc::clone(layout)))
        } else {
            Ok(indexed::Field::Bits(self.sort(name)?.to_vec()))
        }
    }

    fn single_key(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::Fold(_) => true,
            Expr::Name(name) => {
                bound.contains_key(name)
                    || self.members.contains_key(name.as_str())
                    || self.held(expr).is_some()
                    || self.model.relation(name).is_some_and(|rel| {
                        matches!(
                            rel.shape,
                            Shape::Unary {
                                mult: Mult::One | Mult::Lone,
                                ..
                            }
                        )
                    })
            }
            Expr::None | Expr::Literal(_) => true,
            Expr::At(_, inner) => self.single_key(inner, bound),
            Expr::If(_, yes, no) => self.single_key(yes, bound) && self.single_key(no, bound),
            _ => false,
        }
    }

    fn indexed_relation(&self, expr: &Expr) -> Option<&'m idealis_syntax::Relation> {
        if self.indexed_rows.is_empty() {
            return None;
        }
        match expr {
            Expr::Name(name) if self.indexed_rows.contains_key(name.as_str()) => {
                self.model.relation(name)
            }
            Expr::At(_, expr) | Expr::Binary(SetOp::WithoutKeys, expr, _) => {
                self.indexed_relation(expr)
            }
            Expr::Binary(
                SetOp::Union | SetOp::Override | SetOp::Difference | SetOp::Intersection,
                left,
                right,
            )
            | Expr::If(_, left, right) => self
                .indexed_relation(left)
                .or_else(|| self.indexed_relation(right)),
            _ => None,
        }
    }

    fn indexed_sort(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        if self.indexed.is_empty() {
            return None;
        }
        if let Some(held) = self.held(expr) {
            return self.indexed.contains_key(held.sort).then_some(held.sort);
        }
        let sort: &str = match expr {
            Expr::Name(name) => match bound.get(name) {
                Some(Binding::Parameter { sort, .. }) => sort,
                Some(Binding::Constant { .. } | Binding::Integer(_)) => return None,
                None => match &self.model.relation(name)?.shape {
                    Shape::Unary { sig, .. } => sig,
                    Shape::Binary { .. } => return None,
                },
            },
            Expr::Record(sort, _) | Expr::Sequence(sort, _) => sort,
            Expr::Variant(..) => self.value_sort(expr)?,
            Expr::At(_, inner) => return self.indexed_sort(inner, bound),
            Expr::Append(seq, _)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => {
                // The row of a key may be a value that has no code (#468).
                return (self.indexed_sort(seq, bound)).or_else(|| self.gathered_index(seq, bound));
            }
            Expr::Index(seq, _) => &self.model.sequence(self.indexed_sort(seq, bound)?)?.element,
            Expr::Binary(SetOp::Join, _, rows) if self.gathers(rows, bound) => return None,
            Expr::Binary(SetOp::Join, keys, rows) if self.single_key(keys, bound) => {
                let relation = self.indexed_relation(rows)?;
                let Shape::Binary { to, .. } = &relation.shape else {
                    return None;
                };
                to
            }
            Expr::Field(receiver, field) => {
                let record = self.model.record(self.indexed_sort(receiver, bound)?)?;
                &record.fields.iter().find(|(name, _)| name == field)?.1
            }
            Expr::Payload(receiver, tag) => {
                self.indexed_sort(receiver, bound)?;
                self.payload_sort(tag)?
            }
            Expr::If(_, yes, no) => {
                return self
                    .indexed_sort(yes, bound)
                    .or_else(|| self.indexed_sort(no, bound));
            }
            _ => return None,
        };
        self.indexed.get_key_value(sort).map(|(&key, _)| key)
    }

    fn indexed_element_sort(&self, seq: &Expr, bound: &Bindings) -> Option<&'m str> {
        self.indexed_element(self.indexed_sort(seq, bound)?)
    }

    /// The sort of the elements that a sequence holds by their codes.
    fn numbered_elements(&self, sequence: &sequences::Encoding) -> Option<&'m str> {
        let sequences::Encoding::Ordinal(layout) = sequence else {
            return None;
        };
        let own = (self.indexed.iter()).find(|(_, own)| Arc::ptr_eq(own, layout));
        self.indexed_element(own?.0)
    }

    fn indexed_element(&self, sequence: &str) -> Option<&'m str> {
        let sequence = self.model.sequence(sequence)?;
        self.indexed
            .get_key_value(sequence.element.as_str())
            .map(|(&name, _)| name)
    }

    fn indexed_set_sort(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        if self.indexed.is_empty() {
            return None;
        }
        match expr {
            Expr::Name(_) => self.whole_sort(expr, bound),
            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..)
                if self.reads_gathered(expr, bound) =>
            {
                self.gathered_index(expr, bound)
            }
            Expr::Elements(seq) => self.indexed_element_sort(seq, bound),
            // What a relation leads to is a relation, not a set.
            Expr::Binary(SetOp::Join, keys, _) if self.is_relation(keys, bound) => None,
            Expr::Binary(SetOp::Join, keys, rows)
                if self.is_relation(rows, bound)
                    && let Some((through, rows)) = rows::composed(rows) =>
            {
                let keys = Expr::Binary(SetOp::Join, keys.clone(), Box::new(through));
                let read = Expr::Binary(SetOp::Join, Box::new(keys), Box::new(rows));
                self.indexed_set_sort(&read, bound)
            }
            Expr::Binary(SetOp::Join, keys, rows) if !self.single_key(keys, bound) => {
                let Shape::Binary { to, .. } = &self.indexed_relation(rows)?.shape else {
                    return None;
                };
                self.indexed.contains_key(to.as_str()).then_some(to)
            }
            // A field of each value in a set (#469).
            Expr::Field(receiver, field) => {
                let sort = self.field_sort(self.indexed_set_sort(receiver, bound)?, field)?;
                self.indexed.contains_key(sort).then_some(sort)
            }
            Expr::At(_, inner) => self.indexed_set_sort(inner, bound),
            Expr::If(_, a, b) => self
                .indexed_set_sort(a, bound)
                .or_else(|| self.indexed_set_sort(b, bound)),
            Expr::Binary(op, a, b) if indexed_sets::Operation::from_op(*op).is_some() => self
                .indexed_set_sort(a, bound)
                .or_else(|| self.indexed_set_sort(b, bound))
                .or_else(|| self.indexed_sort(a, bound))
                .or_else(|| self.indexed_sort(b, bound)),
            _ => None,
        }
    }

    fn indexed_set(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Box<indexed_sets::Expression>, Unsupported> {
        use indexed_sets::Expression as Set;
        self.spend()?;
        Ok(Box::new(match expr {
            Expr::At(phase, inner) => {
                return self.indexed_set(sort, inner, bound, *phase == Phase::After);
            }
            Expr::Elements(seq) if self.indexed_element_sort(seq, bound) == Some(sort) => {
                let (layout, seq, _) = self.sequence_expression(seq, bound, after, false)?;
                Set::Elements(layout, Box::new(seq))
            }
            Expr::Binary(SetOp::Join, keys, rows)
                if self.indexed_set_sort(expr, bound) == Some(sort) =>
            {
                self.coded_rows(keys, rows, bound, after)?
            }
            Expr::Binary(op, a, b) if let Some(op) = indexed_sets::Operation::from_op(*op) => {
                Set::Set(
                    op,
                    self.indexed_set(sort, a, bound, after)?,
                    self.indexed_set(sort, b, bound, after)?,
                )
            }
            Expr::If(condition, yes, no) => Set::If(
                Box::new(self.predicate(condition, bound, after)?),
                self.indexed_set(sort, yes, bound, after)?,
                self.indexed_set(sort, no, bound, after)?,
            ),
            Expr::Field(receiver, _) if self.indexed_set_sort(expr, bound) == Some(sort) => {
                Set::Values(Box::new(self.value_part(expr, receiver, bound, after)?))
            }
            _ if self.whole_sort(expr, bound) == Some(sort) => self.every_value(sort)?,
            _ if let Some(values) = self.gathered_set(expr, bound, after)? => {
                Set::Values(Box::new(values))
            }
            _ => Set::Singleton(self.indexed_term(sort, expr, bound, after, false)?),
        }))
    }

    fn indexed_term(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        if let Some(integers) = self.numbers(sort) {
            return self.integer_code(integers, expr, bound, after, write);
        }
        self.indexed_value(sort, expr, bound, after, write)
    }

    fn indexed_value(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        self.spend()?;
        if self.held(expr).is_some_and(|held| held.sort == sort) {
            return self.held_term(expr, bound, after, write);
        }
        if !write && self.lacks_codes(sort) {
            return Err(self.uncounted(sort));
        }
        if self.sequence_operation(expr) && self.indexed_sort(expr, bound) == Some(sort) {
            let (layout, seq, len) = self.sequence_expression(expr, bound, after, write)?;
            if !write && len > layout.max() {
                return Err(Unsupported::too_long());
            }
            return Ok(Term::Sequence(layout, Box::new(seq)));
        }
        let fields = match expr {
            Expr::None => return Ok(Term::Const(0)),
            _ if write
                && (self.reads_computed(expr)
                    || matches!(expr, Expr::Select(..)) && self.computed_value(expr)
                    || self.reads_gathered(expr, bound)) =>
            {
                return Ok(Term::OnlyValue(self.value_set(expr, bound, after)?));
            }
            Expr::Name(name) if self.indexed_sort(expr, bound) == Some(sort) => {
                if let Some(Binding::Parameter { index, .. }) = bound.get(name) {
                    return Ok(Term::Argument(*index));
                }
                return Ok(match self.slots[name.as_str()].0 {
                    Slot::Config(index) => Term::Config(index),
                    Slot::State(index) if after => Term::After(index),
                    Slot::State(index) => Term::Before(index),
                });
            }
            Expr::At(phase, inner) => {
                return self.indexed_term(sort, inner, bound, *phase == Phase::After, write);
            }
            Expr::Index(seq, index) if self.indexed_sort(expr, bound) == Some(sort) => {
                let (layout, seq, _) = self.sequence_expression(seq, bound, after, false)?;
                return Ok(Term::SequenceIndex(
                    layout,
                    Box::new(seq),
                    Box::new(self.scalar(index, bound, after)?),
                ));
            }
            Expr::Binary(SetOp::Join, keys, rows)
                if self.indexed_sort(expr, bound) == Some(sort) =>
            {
                return self.coded_row(keys, rows, bound, after);
            }
            Expr::Field(receiver, field) if self.indexed_sort(expr, bound) == Some(sort) => {
                return self
                    .indexed_projection(receiver, field, bound, after)
                    .map(|(term, _)| term);
            }
            Expr::If(condition, yes, no) => {
                return Ok(Term::If(
                    Box::new(self.predicate(condition, bound, after)?),
                    Box::new(self.indexed_term(sort, yes, bound, after, write)?),
                    Box::new(self.indexed_term(sort, no, bound, after, write)?),
                ));
            }
            Expr::Record(name, values) if name == sort => {
                let spec = self.model.record(name).ok_or_else(indexed_expression)?;
                values
                    .iter()
                    .zip(&spec.fields)
                    .map(|(value, field)| {
                        let term = self.indexed_field(&field.1, value, bound, after, write);
                        term.map_err(|error| {
                            let outside = self.outside_field(name, field, value, bound);
                            outside.filter(|_| !write).unwrap_or(error)
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?
            }
            Expr::Sequence(name, values) if name == sort => {
                let spec = self.model.sequence(name).ok_or_else(indexed_expression)?;
                values
                    .iter()
                    .map(|value| self.indexed_field(&spec.element, value, bound, after, write))
                    .collect::<Result<Vec<_>, _>>()?
            }
            Expr::Variant(tag, payload) if self.value_sort(expr) == Some(sort) => {
                let payload = match payload {
                    Some(payload) => {
                        let sort = self.payload_sort(tag).ok_or_else(indexed_expression)?;
                        self.indexed_field(sort, payload, bound, after, write)?
                    }
                    // The same in each value of the case.
                    None => Term::Const(0),
                };
                let case = Arc::clone(&self.cases[tag.as_str()]);
                return Ok(Term::Variant(case, Box::new(payload)));
            }
            _ => return Err(indexed_expression()),
        };
        let layout = &self.indexed[sort];
        if layout.count().is_some() && fields.iter().all(|term| matches!(term, Term::Const(_))) {
            let code = layout
                .encode(fields.iter().map(|term| match term {
                    Term::Const(value) => Some(*value),
                    _ => unreachable!("constant fields"),
                }))
                .ok_or_else(indexed_expression)?;
            return Ok(Term::Const(code));
        }
        Ok(Term::Indexed(Arc::clone(layout), fields))
    }

    fn indexed_field(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        if self.indexed.contains_key(sort) {
            return self.indexed_term(sort, expr, bound, after, write);
        }
        if write {
            return self.field_write(sort, expr, bound, after);
        }
        if let Some(atom) = self.atom_in_field(sort, expr, bound, after)? {
            return Ok(atom);
        }
        let (_, term, support) = self.lower_term(expr, bound, after)?;
        let mask = self.sort(sort)?.iter().fold(0, |mask, &bit| mask | bit);
        // What selects an integer may have any of the scope, but not the one
        // that it selects (#500).
        if support & !mask != 0 && !self.stays_in_field(sort, expr, bound) {
            return Err(indexed_expression());
        }
        Ok(term)
    }

    /// Refuses a sort that has numbers instead of an atom each, since the
    /// other sorts leave too few atoms, where `uses` needs one for each.
    fn require_atom_each(&self, sort: &str, uses: &str) -> Result<(), Unsupported> {
        let Some(layout) = self.indexed.get(sort) else {
            return Ok(());
        };
        Err(Unsupported::lacking_bits(format!(
            "{uses} needs an atom for each of the {} values of {sort}, and rprob has 64 atoms for \
             all sorts",
            self.counted(sort, layout)?
        )))
    }

    /// `require_atom_each` for the keys and the elements of a set.
    fn require_atoms(&self, shape: &Shape) -> Result<(), Unsupported> {
        let (values, mult) = match shape {
            Shape::Unary { sig, mult } => (sig, mult),
            Shape::Binary { from, to, mult } => {
                self.require_atom_each(from, &format!("a relation from {from}"))?;
                (to, mult)
            }
        };
        match mult {
            Mult::One | Mult::Lone => Ok(()),
            Mult::Set | Mult::Some => self.require_atom_each(values, &format!("a set of {values}")),
        }
    }

    fn domain(&self, shape: &Shape) -> Result<bits::Domain, Unsupported> {
        self.require_atoms(shape)?;
        let domain = match shape {
            Shape::Unary { sig, mult } => {
                if let Some(layout) = self.indexed.get(sig.as_str()) {
                    return Ok(bits::Domain {
                        mult: *mult,
                        rows: None,
                        row_width: 0,
                        pairs: 0,
                        tuples: Vec::new(),
                        integer_mask: None,
                        ordinal_count: Some(self.counted(sig, layout)?),
                        refinement: self
                            .refined
                            .get(sig.as_str())
                            .cloned()
                            .map(bits::Refinement::Ordinals),
                        range: false,
                    });
                }
                let tuples = self.sort(sig)?.to_vec();
                let range = self.model.range(sig).is_some();
                // A range sort's integers lie in the scope: an integer of the
                // scope outside the range breaks the refinement (#271).
                let integer_mask = if range {
                    Some(self.integer_atoms()?.iter().fold(0, |mask, bit| mask | bit))
                } else {
                    matches!(sig.as_str(), "Int" | "Nat")
                        .then(|| tuples.iter().fold(0, |mask, bit| mask | bit))
                };
                let valid_bits = self
                    .refined
                    .contains_key(sig.as_str())
                    .then(|| tuples.iter().fold(0, |mask, bit| mask | bit));
                bits::Domain {
                    mult: *mult,
                    rows: None,
                    refinement: valid_bits.map(bits::Refinement::Bits),
                    row_width: 0,
                    pairs: tuples.len(),
                    tuples,
                    integer_mask,
                    ordinal_count: None,
                    range,
                }
            }
            Shape::Binary { from, to, mult } => {
                let numeric = matches!(to.as_str(), "Int" | "Nat");
                let value_sort = to;
                let keys = self.model.range(from).is_some();
                let range = keys || self.model.range(to).is_some();
                // Every integer of the scope has a row and a column, so that
                // a stored integer outside the range, as a key or a value,
                // reaches the refinement (#271).
                let integers = if range {
                    self.integer_atoms()?
                } else {
                    Vec::new()
                };
                // A record key may break its `where` (#385): its row reaches
                // the refinement like an integer outside a range.
                let refined_keys = !keys && self.refined.contains_key(from.as_str());
                let extra_rows = if keys {
                    integers.clone()
                } else if refined_keys {
                    self.raw_sort(from)?.to_vec()
                } else {
                    Vec::new()
                };
                let columns = if self.model.range(to).is_some() {
                    integers
                } else {
                    Vec::new()
                };
                let refined = keys || refined_keys || self.refined.contains_key(to.as_str());
                let from = self.sort(from)?;
                let to = self.sort(to)?;
                let (tuples, rows) = if let Some(layout) = &self.sparse {
                    let mut layout = layout.borrow_mut();
                    let mut tuples = Vec::new();
                    let mut rows = Vec::new();
                    for &row in from {
                        let mut mask = 0;
                        for &column in to {
                            let bit = layout.insert(row, column)?;
                            tuples.push(bit);
                            mask |= bit;
                        }
                        for &column in &columns {
                            layout.insert(row, column)?;
                        }
                        rows.push(mask);
                    }
                    (tuples, bits::Rows::Sparse(rows))
                } else {
                    let tuples = from
                        .iter()
                        .flat_map(|row| {
                            let shift = bits::ROW * row.trailing_zeros() as usize;
                            to.iter().map(move |col| col << shift)
                        })
                        .collect();
                    (
                        tuples,
                        bits::Rows::Dense(from.iter().fold(0, |mask, atom| mask | atom)),
                    )
                };
                let choices = to.len() + usize::from(*mult == Mult::Lone);
                if matches!(mult, Mult::One | Mult::Lone)
                    && choices.checked_pow(from.len() as u32).is_none()
                {
                    return Err(Unsupported::new(
                        "a function's candidate count exceeds the index range",
                    ));
                }
                let integer_mask = if self.sparse.is_some() && (range || numeric && refined_keys) {
                    // A sparse bit is a pair of atoms of the scope; an integer
                    // outside the scope has no bit and the write is invalid.
                    // Allocating every pair of integers instead would exceed
                    // the 64 pairs for a key of a range sort.
                    Some(u64::MAX)
                } else if range || numeric && refined_keys {
                    // Rows and columns a stored range atom may take: each of
                    // the scope's integers when the side is a range sort.
                    let all_rows: Vec<u64> = from.iter().chain(&extra_rows).copied().collect();
                    let all_columns = to.iter().chain(&columns).fold(0, |mask, bit| mask | bit);
                    Some(all_rows.iter().fold(0, |mask, row| {
                        mask | all_columns << (bits::ROW * row.trailing_zeros() as usize)
                    }))
                } else {
                    numeric.then(|| tuples.iter().fold(0, |mask, tuple| mask | tuple))
                };
                let valid_bits = refined.then(|| tuples.iter().fold(0, |mask, tuple| mask | tuple));
                bits::Domain {
                    mult: *mult,
                    rows: Some(rows),
                    refinement: valid_bits.map(bits::Refinement::Bits),
                    row_width: to.len(),
                    pairs: tuples.len(),
                    tuples,
                    integer_mask,
                    ordinal_count: None,
                    // Only a computed value may lack a bit; a key has one.
                    range: self.model.range(value_sort).is_some(),
                }
            }
        };
        Ok(domain)
    }

    fn term(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Width, Term), Unsupported> {
        let (width, term, _) = self.lower_term(expr, bound, after)?;
        Ok((width, term))
    }

    // The third component bounds the bits that a sparse operand may contain.
    // Binary operations allocate new pair bits only from those input supports.
    fn lower_term(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        self.spend()?;
        if self.is_number(expr, bound) {
            return Err(Unsupported::new(numbered::NOT_ATOMS));
        }
        if self.reads_gathered(expr, bound) {
            return self.gathered_atoms(expr, bound, after);
        }
        if let Some(keys) = self.keys_of_numbers(expr, bound, after)? {
            return Ok(keys);
        }
        if let Expr::Keys(rows) = expr
            && let Some((keys, support)) = self.keys_of_rows(rows, bound, after)?
        {
            return Ok((Width::Unary, keys, support));
        }
        let explained = |error| match expr {
            Expr::Keys(rows) | Expr::Binary(SetOp::Join, rows, _) => {
                self.explained(rows, bound, error)
            }
            _ => error,
        };
        let read = self.wide_term(expr, bound, after, false);
        if let Some(read) = read.map_err(explained)? {
            return Ok(read);
        }
        let follows = match expr {
            Expr::Keys(_) | Expr::ReachableFrom(..) => true,
            Expr::Binary(SetOp::Join, ..) => !self.is_relation(expr, bound),
            _ => false,
        };
        self.or_by_rows(
            follows,
            || self.lower_pairs(expr, bound, after),
            || self.wide_term(expr, bound, after, true),
        )
        .map_err(explained)
    }

    /// `lower_term` with a bit for each pair of a relation.
    fn lower_pairs(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        if let Some(held) = self.held(expr) {
            if self.indexed.contains_key(held.sort) {
                return Err(indexed_expression());
            }
            let atoms = if self.model.is_integer_sort(held.sort) {
                self.integers_in(held.reach, self.integer_atoms()?)
            } else {
                self.raw_sort(held.sort)?.to_vec()
            };
            let support = atoms.iter().fold(0, |mask, atom| mask | atom);
            let term = self.held_term(expr, bound, after, false)?;
            return Ok((Width::Unary, term, support));
        }
        match expr {
            Expr::None => Ok((Width::Empty, Term::Const(0), 0)),
            Expr::Literal(value) => {
                let bit = self
                    .integers
                    .and_then(|integers| integers.bit(*value))
                    .ok_or_else(|| {
                        Unsupported::new(
                            "integer literal in a set expression is outside the finite scope",
                        )
                    })?;
                Ok((Width::Unary, Term::Const(bit), bit))
            }
            Expr::Name(name) => {
                if let Some(binding) = bound.get(name) {
                    return match binding {
                        Binding::Constant { atom, .. } => {
                            Ok((Width::Unary, Term::Const(*atom), *atom))
                        }
                        Binding::Parameter { index, support, .. }
                            if self.indexed_sort(expr, bound).is_none() =>
                        {
                            Ok((Width::Unary, Term::Argument(*index), *support))
                        }
                        Binding::Parameter { .. } => Err(indexed_expression()),
                        Binding::Integer(_) => unreachable!("a number, not an atom"),
                    };
                }
                if let Some(&(slot, width, support)) = self.slots.get(name.as_str()) {
                    if self.indexed_sort(expr, bound).is_some() {
                        return Err(indexed_expression());
                    }
                    if self.indexed_rows.contains_key(name.as_str())
                        || self.set_rows.contains_key(name.as_str())
                    {
                        return Err(indexed_expression());
                    }
                    let read = match slot {
                        Slot::Config(index) => Term::Config(index),
                        Slot::State(index) if after => Term::After(index),
                        Slot::State(index) => Term::Before(index),
                    };
                    return Ok((width, read, support));
                }
                let value = match self.members.get(name.as_str()) {
                    Some(&value) => value,
                    None => self.sort(name)?.iter().fold(0, |mask, atom| mask | atom),
                };
                Ok((Width::Unary, Term::Const(value), value))
            }
            Expr::If(condition, yes, no) => {
                let condition = self.predicate(condition, bound, after)?;
                let (left, yes, yes_support) = self.lower_term(yes, bound, after)?;
                let (right, no, no_support) = self.lower_term(no, bound, after)?;
                Ok((
                    left.common(right)?,
                    Term::If(Box::new(condition), Box::new(yes), Box::new(no)),
                    yes_support | no_support,
                ))
            }
            Expr::Select(name, sort, domain, predicate) => {
                let domain = domain.as_deref();
                self.enumerable_domain(name, sort, domain)?;
                let atoms = self.atoms(sort, domain, bound)?;
                let support = atoms.iter().fold(0, |mask, atom| mask | atom);
                let unrolled = || {
                    let mut nested = bound.clone();
                    let choices = (atoms.iter()).map(|&atom| {
                        nested.insert(name.clone(), Binding::atom(atom, sort));
                        let chosen = self.predicate(predicate, &nested, after)?;
                        let chosen = match self.member(name, domain, &nested, after)? {
                            Some(member) => Predicate::all(vec![member, chosen]),
                            None => chosen,
                        };
                        Ok((atom, chosen))
                    });
                    Ok(Term::Select(choices.collect::<Result<_, _>>()?))
                };
                let term = self.or_visiting(name, unrolled, || {
                    let chosen = self.chosen((name, sort), domain, predicate, bound, after)?;
                    Ok(Term::Values(Box::new(chosen)))
                })?;
                Ok((Width::Unary, term, support))
            }
            // Unrolled over the sort's atoms (#318): each atom in the domain
            // adds its rows `k -> e`, any other atom adds none.
            Expr::Map(name, sort, domain, body) => {
                self.enumerable_domain(name, sort, Some(domain))?;
                let key = Expr::Name(name.clone());
                let row = Expr::If(
                    Box::new(Formula::Compare(
                        Compare::In,
                        key.clone(),
                        domain.as_ref().clone(),
                    )),
                    Box::new(Expr::Binary(SetOp::Product, Box::new(key), body.clone())),
                    Box::new(Expr::None),
                );
                let mut nested = bound.clone();
                let mut rows = (Width::Empty, Term::Const(0), 0);
                for atom in self.atoms(sort, Some(domain), bound)? {
                    nested.insert(name.clone(), Binding::atom(atom, sort));
                    let (width, term, support) = self.lower_term(&row, &nested, after)?;
                    let term = match (rows.1, term) {
                        (Term::Const(a), Term::Const(b)) => Term::Const(a | b),
                        (Term::Const(bits), input) | (input, Term::Const(bits)) => {
                            Term::mask(input, u64::MAX, bits)
                        }
                        (left, right) => {
                            Term::Binary(|a, b| a | b, Box::new(left), Box::new(right))
                        }
                    };
                    rows = (rows.0.common(width)?, term, rows.2 | support);
                }
                Ok(rows)
            }
            Expr::Range(low, high) => {
                if !self.range_within(low, high, bound) {
                    return Err(Unsupported::new(RANGE_OUTSIDE));
                }
                self.atoms_of(IntegerOperand::Range(
                    Box::new(self.scalar(low, bound, after)?),
                    Box::new(self.scalar(high, bound, after)?),
                ))
            }
            // The least integer is `min`; the least atom is the first of
            // the sort in the set, with no earlier atom in it (#320).
            Expr::Choose(_, false, _) => Err(Unsupported::new(CHOOSE_MAY_BE_EMPTY)),
            Expr::Choose(sort, true, set) if self.model.is_integer_sort(sort) => {
                self.lower_term(&Expr::Extremum(Extremum::Min, set.clone()), bound, after)
            }
            Expr::Choose(_, true, set) if self.computed_value(set) => Err(Unsupported::new(
                "the set of choose may hold values outside the scope",
            )),
            Expr::Choose(sort, true, set) => {
                let member = Formula::Compare(
                    Compare::In,
                    Expr::Name(CHOSEN_ELEMENT.to_owned()),
                    set.as_ref().clone(),
                );
                let atoms = self.sort(sort)?;
                let inside = |atom: u64| {
                    let mut nested = bound.clone();
                    nested.insert(CHOSEN_ELEMENT.to_owned(), Binding::atom(atom, sort));
                    self.predicate(&member, &nested, after)
                };
                let choices = atoms
                    .iter()
                    .enumerate()
                    .map(|(index, &atom)| {
                        let earlier = atoms[..index]
                            .iter()
                            .map(|&other| inside(other))
                            .collect::<Result<_, Unsupported>>()?;
                        let chosen = Predicate::all(vec![
                            inside(atom)?,
                            Predicate::Not(Box::new(Predicate::Any(earlier))),
                        ]);
                        Ok((atom, chosen))
                    })
                    .collect::<Result<_, Unsupported>>()?;
                let support = atoms.iter().fold(0, |mask, atom| mask | atom);
                Ok((Width::Unary, Term::Select(choices), support))
            }
            Expr::Extremum(extremum, set) => {
                if self.integers.is_none() {
                    return Err(Unsupported::new(
                        "without scope Int, max and min choose only among single integers",
                    ));
                }
                if self.computed_integers(set) {
                    return Err(Unsupported::new(
                        "the set of max or min may hold integers outside the integer scope",
                    ));
                }
                let set = self.integer_operand(set, bound, after)?;
                self.atoms_of(IntegerOperand::Extreme(*extremum, set))
            }
            Expr::At(phase, child) => self.lower_term(child, bound, *phase == Phase::After),
            Expr::Sequence(..)
            | Expr::Append(..)
            | Expr::Tail(..)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..) => self.sequence_term(expr, bound, after, false),
            Expr::Elements(seq) | Expr::Index(seq, _) => {
                let computed = self.holds_atoms(seq) && self.computed_value(seq);
                let (layout, seq, _) = self.sequence_expression(seq, bound, after, computed)?;
                let support = layout.element_mask().ok_or_else(indexed_expression)?;
                let term = match expr {
                    Expr::Index(_, index) => Term::SequenceIndex(
                        layout,
                        Box::new(seq),
                        Box::new(self.scalar(index, bound, after)?),
                    ),
                    _ => Term::SequenceElements(layout, Box::new(seq)),
                };
                Ok((Width::Unary, term, support))
            }
            Expr::Record(name, fields) => self.record_term(name, fields, bound, after, false),
            // An atom has a code, though the value it is a part of has none.
            Expr::Field(receiver, _) | Expr::Payload(receiver, _)
                if self.computed_value(receiver)
                    && let Some(sort) = self.value_sort(expr)
                    && !self.model.is_value(sort)
                    && !self.model.is_integer_sort(sort) =>
            {
                let support = self.sort(sort)?.iter().fold(0, |mask, atom| mask | atom);
                let set = self.value_set(expr, bound, after)?;
                Ok((Width::Unary, Term::Values(set), support))
            }
            Expr::Field(..) if let Some(support) = self.atoms_of_parts(expr, bound) => {
                let set = self.value_set(expr, bound, after)?;
                Ok((Width::Unary, Term::Values(set), support))
            }
            Expr::Field(receiver, field) => self.project_field(receiver, field, bound, after),
            Expr::Variant(tag, payload) => {
                self.variant_term(tag, payload.as_deref(), bound, after, false)
            }
            Expr::Payload(receiver, tag) => {
                let case = &self.cases[tag.as_str()];
                let (_, term, support) = self.lower_term(receiver, bound, after)?;
                if let Term::Const(bits) = term
                    && let value = values::project(bits, &case.payloads)
                    && value != 0
                {
                    return Ok((Width::Unary, Term::Const(value), value));
                }
                // A value that is known to be of another case is read in a
                // branch that is not taken, but has the form of one that is.
                let support = match values::project(support, &case.payloads) {
                    0 => values::project(case.mask, &case.payloads),
                    support => support,
                };
                self.spend_nodes(case.payloads.len())?;
                Ok((
                    Width::Unary,
                    Term::Field(Box::new(term), case.payloads.clone()),
                    support,
                ))
            }
            Expr::Keys(relation) => {
                let (_, relation, support) = self.lower_term(relation, bound, after)?;
                if let Some(layout) = &self.sparse {
                    let project = layout.borrow().preimage(support, u64::MAX);
                    let keys = project.evaluate(support, u64::MAX);
                    if let Term::Const(relation) = relation {
                        let value = project.evaluate(relation, u64::MAX);
                        return Ok((Width::Unary, Term::Const(value), value));
                    }
                    self.spend_nodes(project.rule_count())?;
                    return Ok((
                        Width::Unary,
                        Term::Sparse(
                            Box::new(project),
                            Box::new(relation),
                            Box::new(Term::Const(u64::MAX)),
                        ),
                        keys,
                    ));
                }
                const COLUMNS: u64 = (1 << bits::ROW) - 1;
                let term = match relation {
                    Term::Const(value) => Term::Const(bits::preimage(value, COLUMNS)),
                    input => Term::Binary(
                        bits::preimage,
                        Box::new(input),
                        Box::new(Term::Const(COLUMNS)),
                    ),
                };
                Ok((Width::Unary, term, 0))
            }
            Expr::Closure(edges) => {
                let (_, edges, mut support) = self.lower_term(edges, bound, after)?;
                let mut compose = Vec::new();
                if let Some(layout) = &self.sparse {
                    let mut layout = layout.borrow_mut();
                    // Each step can introduce new ordered pairs into the shared
                    // layout. The final step covers every possible result pair.
                    loop {
                        let step = layout.compose(support, support)?;
                        self.spend_nodes(step.rule_count())?;
                        let expanded = support | step.evaluate(support, support);
                        compose.push(step);
                        if expanded == support {
                            break;
                        }
                        support = expanded;
                    }
                }
                let term = match edges {
                    Term::Const(value) => {
                        let value = closure(value, &compose);
                        return Ok((Width::Binary, Term::Const(value), value));
                    }
                    edges => Term::Closure {
                        edges: Box::new(edges),
                        compose,
                    },
                };
                Ok((Width::Binary, term, support))
            }
            Expr::ReachableFrom(roots, edges) => {
                let (width, roots, root_bits) = self.lower_term(roots, bound, after)?;
                let (_, edges, edge_bits) = self.lower_term(edges, bound, after)?;
                if matches!(roots, Term::Const(0)) || matches!(edges, Term::Const(0)) {
                    return Ok((width, roots, root_bits));
                }
                let image = self
                    .sparse
                    .as_ref()
                    .map(|tuples| tuples.borrow().image(u64::MAX, edge_bits));
                let support = if let Some(image) = &image {
                    self.spend_nodes(image.rule_count())?;
                    reachable_from(root_bits, edge_bits, Some(image))
                } else {
                    0
                };
                let term = match (roots, edges) {
                    (Term::Const(roots), Term::Const(edges)) => {
                        let value = reachable_from(roots, edges, image.as_ref());
                        return Ok((Width::Unary, Term::Const(value), value));
                    }
                    (roots, edges) => Term::ReachableFrom {
                        roots: Box::new(roots),
                        edges: Box::new(edges),
                        image: image.map(Box::new),
                    },
                };
                Ok((Width::Unary, term, support))
            }
            Expr::Binary(op, left, right) => {
                let read = |side: &Expr, keys: bool| {
                    if keys {
                        self.lower_keys(side, bound, after, false)
                    } else {
                        self.lower_term(side, bound, after)
                    }
                };
                let (left_width, left, a) = read(left, *op == SetOp::Join)?;
                let removed = matches!(op, SetOp::Join | SetOp::WithoutKeys);
                let (right_width, right, b) = read(right, removed)?;
                use Width::{Binary, Empty, Unary};
                let (width, operation): (Width, fn(u64, u64) -> u64) = match op {
                    SetOp::Union | SetOp::SetUnion => {
                        (left_width.common(right_width)?, |a, b| a | b)
                    }
                    SetOp::Override => (Binary, bits::override_rows),
                    SetOp::WithoutKeys => (Binary, bits::without_keys),
                    SetOp::Difference | SetOp::SetDifference => {
                        (left_width.common(right_width)?, |a, b| a & !b)
                    }
                    SetOp::Intersection => (left_width.common(right_width)?, |a, b| a & b),
                    SetOp::Product => {
                        if matches!(left_width, Empty) || matches!(right_width, Empty) {
                            return Ok((Empty, Term::Const(0), 0));
                        }
                        if matches!(left_width, Binary) || matches!(right_width, Binary) {
                            return Err(Unsupported::new("a product would exceed arity two"));
                        }
                        (Binary, bits::product)
                    }
                    SetOp::Join => match (left_width, right_width) {
                        (Empty, _) | (_, Empty) => return Ok((Empty, Term::Const(0), 0)),
                        (Unary, Binary) => (Unary, bits::image),
                        (Binary, Unary) => (Unary, bits::preimage),
                        (Binary, Binary) => (Binary, bits::compose),
                        (Unary, Unary) => return Err(Unsupported::new("join of two unary sets")),
                    },
                    SetOp::Multiply | SetOp::Divide | SetOp::Remainder => {
                        return Err(Unsupported::new("integer multiplication or division"));
                    }
                };
                if let Some(layout) = &self.sparse
                    && matches!(
                        op,
                        SetOp::Product | SetOp::Join | SetOp::Override | SetOp::WithoutKeys
                    )
                {
                    let mut layout = layout.borrow_mut();
                    let sparse = match op {
                        SetOp::Product => layout.product(a, b)?,
                        SetOp::Override => layout.override_rows(a, b),
                        SetOp::WithoutKeys => layout.without_keys(a, b),
                        SetOp::Join => match (left_width, right_width) {
                            (Unary, Binary) => layout.image(a, b),
                            (Binary, Unary) => layout.preimage(a, b),
                            (Binary, Binary) => layout.compose(a, b)?,
                            _ => unreachable!("checked join arity"),
                        },
                        _ => unreachable!("checked sparse operator"),
                    };
                    let support = match op {
                        SetOp::Override => a | b,
                        SetOp::WithoutKeys => a,
                        _ => sparse.evaluate(a, b),
                    };
                    let term = match (left, right) {
                        (Term::Const(a), Term::Const(b)) => {
                            let value = sparse.evaluate(a, b);
                            return Ok((width, Term::Const(value), value));
                        }
                        (left, right) => {
                            self.spend_nodes(sparse.rule_count())?;
                            Term::Sparse(Box::new(sparse), Box::new(left), Box::new(right))
                        }
                    };
                    return Ok((width, term, support));
                }
                let term = match (op, left, right) {
                    (_, Term::Const(a), Term::Const(b)) => Term::Const(operation(a, b)),
                    (SetOp::Union | SetOp::SetUnion, Term::Const(bits), input)
                    | (SetOp::Union | SetOp::SetUnion, input, Term::Const(bits)) => {
                        Term::mask(input, u64::MAX, bits)
                    }
                    (SetOp::Intersection, Term::Const(bits), input)
                    | (SetOp::Intersection, input, Term::Const(bits)) => Term::mask(input, bits, 0),
                    (SetOp::Difference | SetOp::SetDifference, input, Term::Const(bits)) => {
                        Term::mask(input, !bits, 0)
                    }
                    (SetOp::Join, Term::Const(atom), matrix)
                        if matches!((left_width, right_width), (Unary, Binary))
                            && atom.is_power_of_two() =>
                    {
                        Term::Row {
                            matrix: Box::new(matrix),
                            shift: bits::ROW * atom.trailing_zeros() as usize,
                        }
                    }
                    (_, left, right) => Term::Binary(operation, Box::new(left), Box::new(right)),
                };
                let support = match &term {
                    Term::Const(value) => *value,
                    _ => match op {
                        SetOp::Union | SetOp::SetUnion | SetOp::Override => a | b,
                        SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys => a,
                        SetOp::Intersection => a & b,
                        // In the dense layout no operator consults the support.
                        SetOp::Product
                        | SetOp::Join
                        | SetOp::Multiply
                        | SetOp::Divide
                        | SetOp::Remainder => 0,
                    },
                };
                Ok((width, term, support))
            }
            _ => Err(Unsupported::new(
                "a value expression is outside the finite atom fragment",
            )),
        }
    }

    /// A sequence that an expression builds, and its greatest length.
    /// `computed` allows elements that may have no code: a value that the
    /// step computes from the state, which is encoded when it is stored.
    fn sequence_expression(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        computed: bool,
    ) -> Result<(sequences::Encoding, sequences::Expression, usize), Unsupported> {
        use sequences::Expression as Seq;
        self.spend()?;
        let indexed = self
            .indexed_sort(expr, bound)
            .filter(|sort| self.model.sequence(sort).is_some());
        if let Some(held) = self.held(expr) {
            let layout = match (indexed, self.sequences.get(held.sort)) {
                (Some(sort), _) => sequences::Encoding::Ordinal(Arc::clone(&self.indexed[sort])),
                (None, Some(layout)) => sequences::Encoding::Bits(Arc::clone(layout)),
                (None, None) => return Err(Unsupported::new("expected a sequence")),
            };
            if held.open && !computed {
                return Err(Unsupported::new(loops::MAY_LEAVE));
            }
            let term = self.held_term(expr, bound, after, true)?;
            return Ok((layout, Seq::Computed(term), held.length));
        }
        match expr {
            Expr::At(phase, inner) => {
                self.sequence_expression(inner, bound, *phase == Phase::After, computed)
            }
            Expr::Sequence(name, items) => {
                let codec = if let Some(sort) = indexed {
                    sequences::Encoding::Ordinal(Arc::clone(&self.indexed[sort]))
                } else {
                    sequences::Encoding::Bits(Arc::clone(&self.sequences[name.as_str()]))
                };
                let values = items
                    .iter()
                    .map(|item| self.sequence_element(&codec, item, bound, after, computed))
                    .collect::<Result<_, _>>()?;
                Ok((codec, Seq::Literal(values), items.len()))
            }
            Expr::If(condition, yes, no) => {
                let (layout, yes, yes_len) =
                    self.sequence_expression(yes, bound, after, computed)?;
                let (_, no, no_len) = self.sequence_expression(no, bound, after, computed)?;
                Ok((
                    layout,
                    Seq::If(
                        self.predicate(condition, bound, after)?,
                        Box::new(yes),
                        Box::new(no),
                    ),
                    yes_len.max(no_len),
                ))
            }
            Expr::Append(seq, _)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => {
                let (layout, seq, len) = self.sequence_expression(seq, bound, after, computed)?;
                let seq = Box::new(seq);
                let (seq, len) = match expr {
                    Expr::Append(_, item) => (
                        Seq::Append(
                            seq,
                            self.sequence_element(&layout, item, bound, after, computed)?,
                        ),
                        len + 1,
                    ),
                    Expr::Tail(_) => (Seq::Tail(seq), len.saturating_sub(1)),
                    Expr::Take(_, count) => {
                        let count = self.scalar(count, bound, after)?;
                        let len = match count {
                            Number::Literal(n) => n.clamp(0, len as i64) as usize,
                            _ => len,
                        };
                        (Seq::Take(seq, count), len)
                    }
                    Expr::RemoveAt(_, index) => {
                        (Seq::RemoveAt(seq, self.scalar(index, bound, after)?), len)
                    }
                    Expr::RemoveAll(_, excluded) => {
                        let numbered = self.numbered_elements(&layout);
                        let updated = if self.computed_value(excluded) {
                            Seq::RemoveValues(seq, self.value_set(excluded, bound, after)?)
                        } else if let Some(sort) = numbered
                            && let Some(integers) = self.numbers(sort)
                        {
                            let excluded = self.integer_operand(excluded, bound, after)?;
                            Seq::RemoveIntegers(seq, excluded, integers)
                        } else if let Some(sort) = numbered {
                            Seq::RemoveIndexed(seq, self.indexed_set(sort, excluded, bound, after)?)
                        } else if let Some(integers) = self.integers
                            && self.computed_integers(excluded)
                        {
                            let excluded = self.integer_operand(excluded, bound, after)?;
                            Seq::RemoveIntegers(seq, excluded, integers)
                        } else {
                            Seq::RemoveAll(seq, self.term(excluded, bound, after)?.1)
                        };
                        (updated, len)
                    }
                    _ => unreachable!("matched a sequence operation"),
                };
                Ok((layout, seq, len))
            }
            // A part of a value that may have no code, as a fold gives it, or
            // the row of a key (#468).
            _ if computed
                && let Some(sort) = match self.reads_computed(expr) {
                    true => self.value_sort(expr),
                    false => self.gathered_sort(expr, bound),
                } =>
            {
                let layout = match (self.indexed.get(sort), self.sequences.get(sort)) {
                    (Some(layout), _) => sequences::Encoding::Ordinal(Arc::clone(layout)),
                    (None, Some(layout)) => sequences::Encoding::Bits(Arc::clone(layout)),
                    (None, None) => return Err(Unsupported::new("expected a sequence")),
                };
                let length = Expr::Length(Box::new(expr.clone()));
                let most = (self.steps.borrow())
                    .integer_bounds(self.model, &length)
                    .and_then(|(_, most)| usize::try_from(most).ok());
                let value = Term::Values(self.value_set(expr, bound, after)?);
                Ok((layout, Seq::Computed(value), most.unwrap_or(usize::MAX)))
            }
            _ if let Some(sort) = indexed => {
                let layout = sequences::Encoding::Ordinal(Arc::clone(&self.indexed[sort]));
                let max = layout.max();
                Ok((
                    layout,
                    Seq::Stored(self.indexed_term(sort, expr, bound, after, false)?),
                    max,
                ))
            }
            _ => {
                let (_, term, support) = self.lower_term(expr, bound, after)?;
                let sort = match expr {
                    Expr::Name(name) if !bound.contains_key(name) => self
                        .model
                        .relation(name)
                        .and_then(|relation| match &relation.shape {
                            Shape::Unary { sig, .. } => Some(sig.as_str()),
                            _ => None,
                        }),
                    Expr::Binary(SetOp::Join, _, relation)
                        if let Expr::Name(name) = relation.as_ref() =>
                    {
                        self.model
                            .relation(name)
                            .and_then(|relation| match &relation.shape {
                                Shape::Binary { to, .. } => Some(to.as_str()),
                                _ => None,
                            })
                    }
                    _ => None,
                };
                let layout = sort
                    .and_then(|sort| self.sequences.get(sort))
                    .or_else(|| {
                        let mut layouts = self
                            .sequences
                            .values()
                            .filter(|layout| support & !layout.mask() == 0);
                        let layout = layouts.next()?;
                        layouts.next().is_none().then_some(layout)
                    })
                    .ok_or_else(|| {
                        Unsupported::new("cannot identify the sequence domain of an operand")
                    })?;
                Ok((
                    sequences::Encoding::Bits(Arc::clone(layout)),
                    Seq::Stored(term),
                    layout.max,
                ))
            }
        }
    }

    fn sequence_element(
        &self,
        layout: &sequences::Encoding,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        computed: bool,
    ) -> Result<Term, Unsupported> {
        if layout.element_mask().is_some() {
            if computed {
                return self.value_write(expr, true, bound, after);
            }
            return self.term(expr, bound, after).map(|(_, term)| term);
        }
        if matches!(expr, Expr::None) {
            return Ok(Term::Const(0));
        }
        if let Some(integers) = layout.element_integers() {
            return self.integer_code(integers, expr, bound, after, computed);
        }
        let sort = self
            .indexed_sort(expr, bound)
            .ok_or_else(indexed_expression)?;
        self.indexed_term(sort, expr, bound, after, computed)
    }

    fn sequence_term(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        let (layout, seq, len) = self.sequence_expression(expr, bound, after, write)?;
        let sequences::Encoding::Bits(bits) = &layout else {
            return Err(indexed_expression());
        };
        if !write && len > bits.max {
            return Err(Unsupported::too_long());
        }
        if let sequences::Expression::Literal(items) = &seq
            && let Some(items) = items
                .iter()
                .map(|item| match item {
                    Term::Const(value) => Some(Item::Code(*value)),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
            && let Some(bit) = layout.encode(&items)
        {
            return Ok((Width::Unary, Term::Const(bit), bit));
        }
        let support = bits.mask();
        Ok((Width::Unary, Term::Sequence(layout, Box::new(seq)), support))
    }

    fn sequence_operand(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Box<sequences::Operand>, Unsupported> {
        let computed = self.computed_value(expr);
        if computed || self.sequence_operation(expr) {
            let (layout, seq, _) = self.sequence_expression(expr, bound, after, computed)?;
            Ok(Box::new(sequences::Operand::Computed(
                layout,
                Box::new(seq),
            )))
        } else if let Some(sort) = self.indexed_sort(expr, bound) {
            Ok(Box::new(sequences::Operand::Indexed(
                self.indexed_term(sort, expr, bound, after, false)?,
            )))
        } else {
            let (width, term) = self.term(expr, bound, after)?;
            if matches!(width, Width::Binary) {
                return Err(Unsupported::new("expected a unary sequence comparison"));
            }
            Ok(Box::new(sequences::Operand::Encoded(term)))
        }
    }

    fn record_term(
        &self,
        name: &str,
        fields: &[Expr],
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        let (spec, layout) = self
            .records
            .get(name)
            .ok_or_else(|| Unsupported::new(format!("unsupported record {name}")))?;
        let mut terms = Vec::with_capacity(fields.len());
        for (index, (expr, (field, sort))) in fields.iter().zip(&spec.fields).enumerate() {
            let term = if write {
                self.field_write(sort, expr, bound, after)?
            } else if let Some(atom) = self.atom_in_field(sort, expr, bound, after)? {
                atom
            } else if let Some(outside) = self.outside_field(name, &spec.fields[index], expr, bound)
            {
                return Err(outside);
            } else if self.computed_value(expr)
                || !matches!(expr, Expr::Literal(_)) && self.lacks_atom(expr, bound)
            {
                return Err(Unsupported::new(format!(
                    "a computed {name}.{field} is supported only in a value an assignment stores"
                )));
            } else {
                let (_, term, support) = self.lower_term(expr, bound, after)?;
                let domain = layout.fields[index].iter().fold(0, |mask, bit| mask | bit);
                if support == 0 || support & !domain != 0 && !self.stays_in_field(sort, expr, bound)
                {
                    return Err(Unsupported::new(format!(
                        "cannot prove {name}.{field} stays in range outside a record assignment"
                    )));
                }
                term
            };
            terms.push(term);
        }
        if terms.iter().all(|term| matches!(term, Term::Const(_)))
            && let Some(bit) = layout.encode(terms.iter().map(|term| {
                let Term::Const(value) = term else {
                    unreachable!("checked constant")
                };
                Some(*value)
            }))
        {
            return Ok((Width::Unary, Term::Const(bit), bit));
        }
        let support = layout.values.iter().fold(0, |mask, bit| mask | bit);
        Ok((
            Width::Unary,
            Term::Record(Arc::clone(layout), terms),
            support,
        ))
    }

    fn variant_term(
        &self,
        tag: &str,
        payload: Option<&Expr>,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        let case = &self.cases[tag];
        let Some(payload) = payload else {
            return Ok((Width::Unary, Term::Const(case.mask), case.mask));
        };
        let term = if write {
            self.value_write(payload, case.numeric, bound, after)?
        } else if self.computed_value(payload)
            || !matches!(payload, Expr::Literal(_)) && self.lacks_atom(payload, bound)
        {
            return Err(Unsupported::new(format!(
                "a computed {tag} payload is supported only in a value an assignment stores"
            )));
        } else {
            let (_, term, support) = self.lower_term(payload, bound, after)?;
            let domain = case.payloads.iter().fold(0, |mask, &(_, bit)| mask | bit);
            if support & !domain != 0 {
                return Err(Unsupported::new(format!(
                    "cannot prove {tag} payload stays in range outside an assignment"
                )));
            }
            term
        };
        if let Term::Const(payload) = term
            && let Some(bit) = case.encode(payload)
        {
            return Ok((Width::Unary, Term::Const(bit), bit));
        }
        Ok((
            Width::Unary,
            Term::Variant(Arc::clone(case), Box::new(term)),
            case.mask,
        ))
    }

    /// A record's field as an assignment stores it.
    fn field_write(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        let term = self.value_write(expr, self.model.is_integer_sort(sort), bound, after)?;
        let escape = if self.model.range(sort).is_some() {
            Escape::Declaration
        } else if sort == idealis_syntax::NAT {
            // A negative integer of the scope has a bit, but not as a Nat.
            Escape::Scope
        } else {
            return Ok(term);
        };
        let mask = self.sort(sort)?.iter().fold(0, |mask, bit| mask | bit);
        Ok(match term {
            Term::Const(value) if value & !mask == 0 => term,
            term => Term::Within(Box::new(term), mask, escape),
        })
    }

    fn value_write(
        &self,
        expr: &Expr,
        integer: bool,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        self.spend()?;
        if self.held(expr).is_some() && !self.holds_integer(expr) {
            return self.held_term(expr, bound, after, true);
        }
        match expr {
            Expr::Record(name, fields) => Ok(self.record_term(name, fields, bound, after, true)?.1),
            Expr::Variant(tag, payload) => Ok(self
                .variant_term(tag, payload.as_deref(), bound, after, true)?
                .1),
            Expr::Sequence(..)
            | Expr::Append(..)
            | Expr::Tail(..)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..) => Ok(self.sequence_term(expr, bound, after, true)?.1),
            Expr::If(guard, yes, no) => Ok(Term::If(
                Box::new(self.predicate(guard, bound, after)?),
                Box::new(self.value_write(yes, integer, bound, after)?),
                Box::new(self.value_write(no, integer, bound, after)?),
            )),
            // One integer is stored, though rows that meet hold several.
            Expr::Binary(SetOp::Union | SetOp::SetUnion, ..)
                if integer
                    && self.lacks_atom(expr, bound)
                    && let Some(integers) = self.integers =>
            {
                let least = self.scalar(expr, bound, after)?;
                Ok(Term::EncodeInteger(
                    Box::new(IntegerOperand::Scalar(least)),
                    integers,
                ))
            }
            // Every value of a union is stored, so a computed payload that
            // leaves the scope exits it (issue #243).
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right)
                if self.computed_value(left) || self.computed_value(right) =>
            {
                Ok(Term::Binary(
                    |a, b| a | b,
                    Box::new(self.value_write(left, integer, bound, after)?),
                    Box::new(self.value_write(right, integer, bound, after)?),
                ))
            }
            _ if integer
                && self.lacks_atom(expr, bound)
                && let Some(integers) = self.integers =>
            {
                Ok(Term::EncodeInteger(
                    self.integer_operand(expr, bound, after)?,
                    integers,
                ))
            }
            // A value that a difference or an intersection drops is not
            // stored, so it may leave the scope (#428).
            _ if self.computed_value(expr) => Ok(Term::Values(self.value_set(expr, bound, after)?)),
            _ => Ok(self.term(expr, bound, after)?.1),
        }
    }

    fn indexed_projection(
        &self,
        receiver: &Expr,
        field: &str,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Term, Option<u64>), Unsupported> {
        let sort = self
            .indexed_sort(receiver, bound)
            .ok_or_else(indexed_expression)?;
        let (projection, support) = self.indexed[sort]
            .project(field)
            .ok_or_else(indexed_expression)?;
        let value = self.indexed_term(sort, receiver, bound, after, false)?;
        let term = match value {
            Term::Const(value) => Term::Const(projection.evaluate(value)),
            value => Term::IndexedField(Box::new(value), projection),
        };
        Ok((term, support))
    }

    /// The records with a field, and what it holds in each.
    fn field_atoms(&self, field: &str) -> Vec<(u64, u64)> {
        self.records
            .values()
            .flat_map(|(spec, layout)| {
                let index = spec.fields.iter().position(|(name, _)| name == field);
                layout
                    .values
                    .iter()
                    .copied()
                    .enumerate()
                    .filter_map(move |(rank, record)| {
                        index.map(|index| (record, layout.field(rank, index)))
                    })
            })
            .collect()
    }

    fn project_field(
        &self,
        receiver: &Expr,
        field: &str,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        if self.indexed_sort(receiver, bound).is_some() {
            let (term, support) = self.indexed_projection(receiver, field, bound, after)?;
            return Ok((Width::Unary, term, support.ok_or_else(indexed_expression)?));
        }
        let (width, term, support) = self.lower_term(receiver, bound, after)?;
        if matches!(width, Width::Empty) || matches!(term, Term::Const(0)) {
            return Ok((width, Term::Const(0), 0));
        }
        let support = if support == 0 && self.sparse.is_none() {
            u64::MAX
        } else {
            support
        };
        let fields = self.field_atoms(field);
        let mapping = match width {
            Width::Unary => fields,
            Width::Binary if let Some(sparse) = &self.sparse => {
                sparse.borrow_mut().project(support, &fields)?
            }
            Width::Binary => (0..bits::ROW)
                .flat_map(|row| {
                    let shift = row * bits::ROW;
                    fields
                        .iter()
                        .map(move |(record, value)| (record << shift, value << shift))
                })
                .collect(),
            Width::Empty => unreachable!("handled empty receiver"),
        };
        self.spend_nodes(mapping.len())?;
        if let Term::Const(value) = term {
            let value = values::project(value, &mapping);
            return Ok((width, Term::Const(value), value));
        }
        let support = values::project(support, &mapping);
        Ok((width, Term::Field(Box::new(term), mapping), support))
    }

    fn number(&self, int: &Int, bound: &Bindings, after: bool) -> Result<Number, Unsupported> {
        match int {
            Int::Literal(value) => Ok(Number::Literal(*value)),
            Int::Count(expr) => self.count(expr, bound, after),
            Int::Value(expr) | Int::LocatedValue(expr, _) => self.scalar(expr, bound, after),
        }
    }

    // Keep the bit-set path for comparisons entirely inside the stored
    // universe, including constant equality used to bind initial states.
    fn computed_integers(&self, expression: &Expr) -> bool {
        if let Some(held) = self.held(expression) {
            return held.open && self.model.is_integer_sort(held.sort);
        }
        match expression {
            Expr::Count(_) | Expr::Length(_) | Expr::Arith(..) | Expr::Sum(..) => true,
            Expr::Extremum(_, set) | Expr::Choose(_, _, set) => self.computed_integers(set),
            Expr::Literal(value) => {
                (self.model.scope.ints).is_some_and(|(low, high)| !(low..=high).contains(value))
            }
            // The names that are bound around a range are not looked up, so
            // the answer is the same wherever it is asked for.
            Expr::Range(low, high) => {
                self.integers.is_some() && !self.range_within(low, high, &Bindings::new())
            }
            Expr::At(_, inner) => self.computed_integers(inner),
            Expr::If(_, yes, no) => self.computed_integers(yes) || self.computed_integers(no),
            Expr::Binary(op, left, right) if IntegerSetOp::from_set_op(*op).is_some() => {
                self.computed_integers(left) || self.computed_integers(right)
            }
            Expr::Elements(seq) | Expr::Index(seq, _) => self.computed_items(seq),
            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..) => {
                self.gathers_integers(expression)
            }
            Expr::Select(name, sort, domain, _) => {
                self.model.is_integer_sort(sort) && self.is_visited(name, sort, domain.as_deref())
            }
            Expr::Field(receiver, _) | Expr::Payload(receiver, _) => {
                self.computed_value(receiver)
                    && (self.value_sort(expression))
                        .is_some_and(|sort| self.model.is_integer_sort(sort))
            }
            _ => false,
        }
    }

    /// Whether a sequence holds integers computed from state.
    fn computed_items(&self, sequence: &Expr) -> bool {
        let of_integers = |sort: &str| {
            let element = self.model.sequence(sort).map(|own| &own.element);
            element.is_some_and(|sort| self.model.is_integer_sort(sort))
        };
        if let Some(held) = self.held(sequence) {
            return held.open && of_integers(held.sort);
        }
        match sequence {
            Expr::Sequence(_, items) => items.iter().any(|item| self.computed_integers(item)),
            Expr::Append(seq, item) => {
                self.computed_items(seq)
                    || self.computed_integers(item)
                    || self.lengthening.get() && self.value_sort(sequence).is_some_and(of_integers)
            }
            Expr::At(_, seq)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => self.computed_items(seq),
            Expr::If(_, yes, no) => self.computed_items(yes) || self.computed_items(no),
            // The row of a key, or a part of such a value (#468).
            _ => {
                self.computed_value(sequence) && self.value_sort(sequence).is_some_and(of_integers)
            }
        }
    }

    /// Whether an expression gives records, variants or sequences that may
    /// hold an integer computed from state.
    fn computed_value(&self, expression: &Expr) -> bool {
        if let Some(held) = self.held(expression) {
            return held.open && !self.model.is_integer_sort(held.sort) || self.is_long(held);
        }
        if self.has_no_code(expression) {
            return true;
        }
        match expression {
            Expr::Variant(_, Some(payload)) => {
                self.computed_integers(payload) || self.computed_value(payload)
            }
            Expr::Record(name, items) => {
                let fields = self.model.record(name).map(|own| &own.fields);
                items.iter().enumerate().any(|(index, item)| {
                    self.computed_integers(item)
                        || self.computed_value(item)
                        || fields.is_some_and(|fields| self.leaves_range(&fields[index].1, item))
                })
            }
            Expr::Sequence(_, items) => items
                .iter()
                .any(|item| self.computed_integers(item) || self.computed_value(item)),
            Expr::Append(seq, item) => {
                self.lengthening.get()
                    || self.computed_value(seq)
                    || self.computed_integers(item)
                    || self.computed_value(item)
            }
            Expr::At(_, inner)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _) => self.computed_value(inner),
            Expr::If(_, yes, no) => self.computed_value(yes) || self.computed_value(no),
            Expr::Binary(op, left, right) if indexed_sets::Operation::from_op(*op).is_some() => {
                self.computed_value(left) || self.computed_value(right)
            }
            Expr::Elements(seq) | Expr::Index(seq, _) => {
                self.computed_value(seq) && !self.computed_items(seq) && !self.holds_atoms(seq)
            }
            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..) => {
                self.gathers_values(expression)
            }
            Expr::Select(name, sort, domain, _) => {
                !self.model.is_integer_sort(sort) && self.is_visited(name, sort, domain.as_deref())
            }
            Expr::Field(receiver, _) | Expr::Payload(receiver, _) => {
                self.computed_value(receiver)
                    && (self.value_sort(expression)).is_some_and(|sort| {
                        self.model.is_value(sort) && !self.model.is_integer_sort(sort)
                    })
            }
            _ => false,
        }
    }

    /// Whether an integer of the scope may be outside the range sort of the
    /// field that it is given to (#461).
    fn leaves_range(&self, sort: &str, item: &Expr) -> bool {
        let Some((low, high)) = self.model.range_bounds(sort) else {
            return false;
        };
        if let Some(held) = self.held(item) {
            return !held.reach.is_within(low..high + 1);
        }
        match item {
            // As in `leaves_sort`, the names bound around it are not looked up.
            Expr::Extremum(..) | Expr::Choose(..) => {
                return !(self.reach(item, &Bindings::new())).is_within(low..high + 1);
            }
            Expr::If(_, yes, no) => {
                return self.leaves_range(sort, yes) || self.leaves_range(sort, no);
            }
            _ => {}
        }
        let known = matches!(item, Expr::Literal(_))
            || (self.value_sort(item)).is_some_and(|own| own != sort);
        known
            && (self.steps.borrow().integer_bounds(self.model, item))
                .is_none_or(|(least, most)| least < i128::from(low) || i128::from(high) < most)
    }

    /// Whether the elements of a sequence are atoms. Each has a code, though
    /// the sequence may have none.
    fn holds_atoms(&self, sequence: &Expr) -> bool {
        (self.value_sort(sequence))
            .and_then(|sort| self.model.sequence(sort))
            .is_some_and(|own| {
                !self.model.is_value(&own.element) && !self.model.is_integer_sort(&own.element)
            })
    }

    /// Whether an expression takes a value out of one that holds computed
    /// integers, rather than building it.
    fn reads_computed(&self, expression: &Expr) -> bool {
        matches!(
            expression,
            Expr::Index(..) | Expr::Field(..) | Expr::Payload(..)
        ) && self.computed_value(expression)
    }

    /// The sort of the values that an expression holding computed integers
    /// gives, or none where its form does not name it.
    fn value_sort(&self, expression: &Expr) -> Option<&'m str> {
        if let Some(held) = self.held(expression) {
            return Some(held.sort);
        }
        match expression {
            Expr::Record(name, _) => Some(self.model.record(name)?.name.as_str()),
            Expr::Sequence(name, _) => Some(self.model.sequence(name)?.name.as_str()),
            Expr::Variant(tag, _) => {
                let variant = (self.model.variants.iter())
                    .find(|variant| variant.cases.iter().any(|case| case.tag == *tag))?;
                Some(variant.name.as_str())
            }
            Expr::Name(name) => match &self.model.relation(name)?.shape {
                Shape::Unary { sig, .. } => Some(sig),
                Shape::Binary { .. } => None,
            },
            Expr::At(_, inner)
            | Expr::Append(inner, _)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _) => self.value_sort(inner),
            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..) => {
                self.declared_sort(self.sort_of(expression, &Bindings::new())?)
            }
            Expr::Select(_, sort, ..) => self.declared_sort(sort),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.value_sort(left).or_else(|| self.value_sort(right))
            }
            Expr::Elements(seq) | Expr::Index(seq, _) => {
                Some(self.model.sequence(self.value_sort(seq)?)?.element.as_str())
            }
            Expr::Field(receiver, field) => {
                let record = self.model.record(self.value_sort(receiver)?)?;
                let (_, sort) = record.fields.iter().find(|(name, _)| name == field)?;
                Some(sort)
            }
            Expr::Payload(_, tag) => self.payload_sort(tag),
            _ => None,
        }
    }

    fn payload_sort(&self, tag: &str) -> Option<&'m str> {
        let mut cases = (self.model.variants.iter()).flat_map(|variant| &variant.cases);
        cases.find(|case| case.tag == tag)?.payload.as_deref()
    }

    /// The values of an expression that may hold computed integers, and of
    /// one that is combined or compared with it.
    fn value_set(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Box<value_sets::Expression>, Unsupported> {
        use value_sets::Expression as Set;
        self.spend()?;
        if let Some(set) = self.gathered_set(expr, bound, after)? {
            return Ok(Box::new(set));
        }
        let stored = || {
            let numbered = self.indexed_set_sort(expr, bound);
            Ok(match numbered.or_else(|| self.indexed_sort(expr, bound)) {
                Some(sort) => Set::Numbered(self.indexed_set(sort, expr, bound, after)?),
                None => {
                    let (width, term) = self.term(expr, bound, after)?;
                    if matches!(width, Width::Binary) {
                        return Err(Unsupported::new("expected a set of values"));
                    }
                    Set::Bits(term)
                }
            })
        };
        Ok(Box::new(match expr {
            Expr::At(phase, inner) => {
                return self.value_set(inner, bound, *phase == Phase::After);
            }
            Expr::If(condition, yes, no) => Set::If(
                Box::new(self.predicate(condition, bound, after)?),
                self.value_set(yes, bound, after)?,
                self.value_set(no, bound, after)?,
            ),
            _ if self.computed_value(expr)
                || self.sequence_operation(expr)
                || self.lengthens(expr) =>
            {
                match expr {
                    Expr::Binary(op, left, right)
                        if let Some(op) = indexed_sets::Operation::from_op(*op) =>
                    {
                        Set::Set(
                            op,
                            self.value_set(left, bound, after)?,
                            self.value_set(right, bound, after)?,
                        )
                    }
                    Expr::Elements(seq) | Expr::Index(seq, _) => {
                        self.sequence_items(expr, seq, bound, after)?
                    }
                    Expr::Field(receiver, _) | Expr::Payload(receiver, _) => {
                        self.value_part(expr, receiver, bound, after)?
                    }
                    Expr::Select(name, sort, domain, condition) => {
                        let domain = domain.as_deref();
                        self.selected((name, sort), domain, condition, bound, after)?
                    }
                    _ => match self.indexed_sort(expr, bound) {
                        Some(sort) => {
                            Set::Built(self.indexed_term(sort, expr, bound, after, true)?)
                        }
                        // Rows that are gathered for other values of what is
                        // bound (#468).
                        None if matches!(
                            expr,
                            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..)
                        ) =>
                        {
                            stored()?
                        }
                        None => Set::Built(self.value_write(expr, false, bound, after)?),
                    },
                }
            }
            // A part that is an atom or an integer.
            Expr::Field(receiver, _) | Expr::Payload(receiver, _)
                if self.computed_value(receiver)
                    || self.indexed_set_sort(receiver, bound).is_some() =>
            {
                self.value_part(expr, receiver, bound, after)?
            }
            _ => stored()?,
        }))
    }

    /// The elements of a sequence, or the one that `expr` reads.
    fn sequence_items(
        &self,
        expr: &Expr,
        seq: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        let (layout, seq, _) = self.sequence_expression(seq, bound, after, true)?;
        let index = match expr {
            Expr::Index(_, index) => Some(self.scalar(index, bound, after)?),
            _ => None,
        };
        Ok(value_sets::Expression::Items(layout, Box::new(seq), index))
    }

    /// The atoms that a field may be of each value in a set, where the values
    /// have codes and no atoms (#469).
    fn atoms_of_parts(&self, expr: &Expr, bound: &Bindings) -> Option<u64> {
        let Expr::Field(receiver, field) = expr else {
            return None;
        };
        let sort = self.field_sort(self.indexed_set_sort(receiver, bound)?, field)?;
        if self.indexed.contains_key(sort) {
            return None;
        }
        let atoms = self.sort(sort).ok()?;
        Some(atoms.iter().fold(0, |mask, atom| mask | atom))
    }

    /// A field of the records of a sort.
    fn field_part(&self, sort: &str, field: &str) -> Result<value_sets::Part, Unsupported> {
        use value_sets::Projection;
        let record = self.model.record(sort).ok_or_else(indexed_expression)?;
        let index = record.field_index(field).ok_or_else(indexed_expression)?;
        let stored = if let Some(layout) = self.indexed.get(sort) {
            let (projection, _) = layout.project(field).ok_or_else(indexed_expression)?;
            Projection::Numbered(projection)
        } else {
            let (_, layout) = &self.records[sort];
            let parts = layout.values.iter().enumerate();
            Projection::Bits(
                parts
                    .map(|(rank, &value)| (value, layout.field(rank, index)))
                    .collect(),
            )
        };
        Ok(value_sets::Part {
            case: 0,
            index,
            stored,
        })
    }

    /// A field or a payload of values that hold computed integers.
    fn value_part(
        &self,
        expr: &Expr,
        receiver: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        use value_sets::Projection;
        let part = match expr {
            Expr::Payload(_, tag) => {
                let case = &self.cases[tag.as_str()];
                value_sets::Part {
                    case: case.mask,
                    index: 0,
                    stored: Projection::Bits(case.payloads.clone()),
                }
            }
            Expr::Field(_, field) => {
                let sort = (self.value_sort(receiver))
                    .or_else(|| self.sort_of(receiver, bound))
                    .ok_or_else(indexed_expression)?;
                self.field_part(sort, field)?
            }
            _ => return Err(indexed_expression()),
        };
        if let Projection::Bits(mapping) = &part.stored {
            self.spend_nodes(mapping.len())?;
        }
        let receiver = self.value_set(receiver, bound, after)?;
        Ok(value_sets::Expression::Part(receiver, part))
    }

    fn count(
        &self,
        expression: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Number, Unsupported> {
        self.or_by_rows(
            self.is_relation(expression, bound),
            || self.count_pairs(expression, bound, after),
            || {
                let edges = self.wide_edges(expression, bound, after, true)?;
                Ok(edges.map(|(edges, _)| Number::CountEdges(edges)))
            },
        )
        .map_err(|error| self.explained(expression, bound, error))
    }

    fn count_pairs(
        &self,
        expression: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Number, Unsupported> {
        if let Some(count) = self.gathered_count(expression, bound, after)? {
            Ok(count)
        } else if self.is_number(expression, bound)
            && let Some(integers) = self.integers
        {
            let values = self.integer_operand(expression, bound, after)?;
            Ok(Number::CountIntegers(values, integers))
        } else if let Some((keys, _)) = self.keys_of_rows(expression, bound, after)? {
            Ok(Number::Count(keys))
        } else if let Some((edges, _)) = self.wide_edges(expression, bound, after, false)? {
            Ok(Number::CountEdges(edges))
        } else if self.computed_value(expression) {
            Ok(Number::CountValues(
                self.value_set(expression, bound, after)?,
            ))
        } else if let Some(sort) = self
            .indexed_set_sort(expression, bound)
            .or_else(|| self.indexed_sort(expression, bound))
        {
            Ok(Number::CountIndexed(
                self.indexed_set(sort, expression, bound, after)?,
            ))
        } else if let Some(integers) = self.integers
            && self.computed_integers(expression)
        {
            Ok(Number::CountIntegers(
                self.integer_operand(expression, bound, after)?,
                integers,
            ))
        } else {
            Ok(Number::Count(self.term(expression, bound, after)?.1))
        }
    }

    fn scalar(&self, expr: &Expr, bound: &Bindings, after: bool) -> Result<Number, Unsupported> {
        self.spend()?;
        if let Some(held) = self.held(expr)
            && self.model.is_integer_sort(held.sort)
        {
            let term = self.held_term(expr, bound, after, true)?;
            return Ok(Number::Computed(Box::new(term), self.coding(held.sort)));
        }
        if let Some(number) = self.numbered_scalar(expr, bound, after)? {
            return Ok(number);
        }
        Ok(match expr {
            Expr::Literal(value) => Number::Literal(*value),
            Expr::Count(value) => self.count(value, bound, after)?,
            Expr::Length(seq) => {
                let (layout, seq, _) = self.sequence_expression(seq, bound, after, true)?;
                Number::SequenceLength(layout, Box::new(seq))
            }
            Expr::At(phase, inner) => return self.scalar(inner, bound, *phase == Phase::After),
            Expr::Arith(op, left, right) => Number::Arithmetic(
                *op,
                Box::new(self.scalar(left, bound, after)?),
                Box::new(self.scalar(right, bound, after)?),
            ),
            Expr::If(condition, yes, no) => Number::If(
                Box::new(self.predicate(condition, bound, after)?),
                Box::new(self.scalar(yes, bound, after)?),
                Box::new(self.scalar(no, bound, after)?),
            ),
            Expr::Sum(name, sort, domain, body) => {
                let visited = || {
                    let values = self.visited(sort, Some(domain), bound, after)?;
                    let number = self.visiting((name, sort), Some(domain), bound, |bound| {
                        self.scalar(body, bound, after)
                    })?;
                    Ok(Number::Sum(Box::new((values, number))))
                };
                // Unrolled over the sort's atoms (plan 0166): an atom in the
                // domain adds the body's value, any other atom adds 0.
                let unrolled = || {
                    self.enumerable_domain(name, sort, Some(domain))?;
                    let member = Formula::Compare(
                        Compare::In,
                        Expr::Name(name.clone()),
                        domain.as_ref().clone(),
                    );
                    let mut nested = bound.clone();
                    let mut total = Number::Literal(0);
                    for atom in self.elements(sort, Some(domain), bound)? {
                        nested.insert(name.clone(), atom);
                        let term = Number::If(
                            Box::new(self.predicate(&member, &nested, after)?),
                            Box::new(self.scalar(body, &nested, after)?),
                            Box::new(Number::Literal(0)),
                        );
                        total = Number::Arithmetic(Arith::Add, Box::new(total), Box::new(term));
                    }
                    Ok(total)
                };
                if self.is_visited(name, sort, Some(domain)) {
                    self.or_unrolling(sort, Some(domain), visited, unrolled)?
                } else {
                    self.or_visiting(name, unrolled, visited)?
                }
            }
            Expr::Name(name) if let Some(integers) = self.integers => {
                if let Some(Binding::Constant { atom: bit, .. }) = bound.get(name)
                    && integers.contains_bit(*bit)
                {
                    Number::Literal(integers.decode(*bit))
                } else if self.numeric_slots.contains(name.as_str())
                    || matches!(bound.get(name), Some(Binding::Parameter { sort, .. }) if self.model.is_integer_sort(sort))
                {
                    Number::Stored(Box::new(self.term(expr, bound, after)?.1), integers)
                } else {
                    return Err(Unsupported::new("expected a scalar integer expression"));
                }
            }
            Expr::Extremum(extremum, set) if let Some(items) = self.one_integers(set) => {
                return self.scalar(&Self::extremum_choice(*extremum, items), bound, after);
            }
            Expr::Extremum(extremum, set)
                if let Some(integers) = self.integers
                    && self.computed_integers(set) =>
            {
                Number::Extreme(
                    *extremum,
                    self.integer_operand(set, bound, after)?,
                    integers,
                )
            }
            Expr::Choose(_, false, _) => return Err(Unsupported::new(CHOOSE_MAY_BE_EMPTY)),
            Expr::Choose(_, true, set) if let Some(integers) = self.integers => Number::Extreme(
                Extremum::Min,
                self.integer_operand(set, bound, after)?,
                integers,
            ),
            Expr::Index(..) | Expr::Field(..) | Expr::Payload(..)
                if let Some(integers) = self.integers
                    && self.computed_integers(expr) =>
            {
                Number::Extreme(
                    Extremum::Min,
                    self.integer_operand(expr, bound, after)?,
                    integers,
                )
            }
            Expr::Binary(SetOp::Join, ..)
            | Expr::Field(..)
            | Expr::Payload(..)
            | Expr::Index(..)
            | Expr::Extremum(..)
                if let Some(integers) = self.integers =>
            {
                Number::Stored(Box::new(self.term(expr, bound, after)?.1), integers)
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion, ..)
                if let Some(integers) = self.integers =>
            {
                Number::Extreme(
                    Extremum::Min,
                    self.integer_operand(expr, bound, after)?,
                    integers,
                )
            }
            // The row of a key without one, as an empty stored row is read.
            Expr::None if let Some(integers) = self.integers => {
                Number::Stored(Box::new(Term::Const(0)), integers)
            }
            _ => return Err(Unsupported::new("expected a scalar integer expression")),
        })
    }

    fn integer_operand(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Box<IntegerOperand>, Unsupported> {
        if self.numbered {
            return self.numbered_operand(expr, bound, after).map(Box::new);
        }
        let own = self.integers.ok_or_else(indexed_expression)?;
        let operand = if self.computed_integers(expr) {
            self.spend()?;
            if let Some(set) = self.gathered_integers(expr, bound, after)? {
                return Ok(Box::new(set));
            }
            match expr {
                Expr::At(phase, inner) => {
                    return self.integer_operand(inner, bound, *phase == Phase::After);
                }
                Expr::If(guard, yes, no) => IntegerOperand::If(
                    Box::new(self.predicate(guard, bound, after)?),
                    self.integer_operand(yes, bound, after)?,
                    self.integer_operand(no, bound, after)?,
                ),
                Expr::Binary(op, left, right) if let Some(op) = IntegerSetOp::from_set_op(*op) => {
                    IntegerOperand::Set(
                        op,
                        self.integer_operand(left, bound, after)?,
                        self.integer_operand(right, bound, after)?,
                    )
                }
                Expr::Elements(seq) | Expr::Index(seq, _) => {
                    let items = self.sequence_items(expr, seq, bound, after)?;
                    IntegerOperand::Values(Box::new(items), own)
                }
                Expr::Field(receiver, _) | Expr::Payload(receiver, _) => {
                    let part = self.value_part(expr, receiver, bound, after)?;
                    IntegerOperand::Values(Box::new(part), own)
                }
                Expr::Select(name, sort, domain, condition) => {
                    let domain = domain.as_deref();
                    let visited = || {
                        let chosen =
                            self.selected((name, sort), domain, condition, bound, after)?;
                        Ok(IntegerOperand::Values(Box::new(chosen), own))
                    };
                    self.or_unrolling(sort, domain, visited, || {
                        Ok(IntegerOperand::Bits(self.term(expr, bound, after)?.1))
                    })?
                }
                Expr::Range(low, high) => IntegerOperand::Range(
                    Box::new(self.scalar(low, bound, after)?),
                    Box::new(self.scalar(high, bound, after)?),
                ),
                Expr::Extremum(extremum, set) if self.one_integers(set).is_none() => {
                    IntegerOperand::Extreme(*extremum, self.integer_operand(set, bound, after)?)
                }
                Expr::Choose(_, false, _) => return Err(Unsupported::new(CHOOSE_MAY_BE_EMPTY)),
                Expr::Choose(_, true, set) => {
                    IntegerOperand::Extreme(Extremum::Min, self.integer_operand(set, bound, after)?)
                }
                _ => IntegerOperand::Scalar(self.scalar(expr, bound, after)?),
            }
        } else {
            let (width, term) = self.term(expr, bound, after)?;
            if matches!(width, Width::Binary) {
                return Err(Unsupported::new("expected a set of integers"));
            }
            IntegerOperand::Bits(term)
        };
        Ok(Box::new(operand))
    }

    fn predicate(
        &self,
        formula: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<Predicate, Unsupported> {
        self.or_by_rows(
            self.tests_relation(formula, bound),
            || self.or_without_codes(|| self.test(formula, bound, after)),
            || self.wide_test(formula, bound, after),
        )
        .map_err(|error| match formula {
            Formula::Mult(_, term) | Formula::Empty(term) => self.explained(term, bound, error),
            Formula::Compare(_, left, right) => {
                let error = self.explained(left, bound, error);
                self.explained(right, bound, error)
            }
            _ => error,
        })
    }

    fn test(
        &self,
        formula: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<Predicate, Unsupported> {
        self.spend()?;
        if let Some(test) = self.gathered_test(formula, bound, after)? {
            return Ok(test);
        }
        if let Some(test) = self.numbered_test(formula, bound, after)? {
            return Ok(test);
        }
        let pred = match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(op @ (Compare::In | Compare::NotIn), element, range)
                if let Some(member) = self.range_membership(element, range) =>
            {
                let member = self.predicate(&member, bound, after)?;
                if *op == Compare::NotIn {
                    Predicate::Not(Box::new(member))
                } else {
                    member
                }
            }
            Formula::Compare(op, left, right) => {
                if let Some(test) = self.compare_rows(*op, left, right, bound, after)? {
                    return Ok(test);
                }
                if let Some(test) = self.compare_edges(*op, left, right, bound, after, false)? {
                    return Ok(test);
                }
                // The path of a sequence operation below compares elements
                // too, but reads only stored values on the other side, and no
                // set of them.
                let sides = [left, right];
                let whole = |side: &&Expr| {
                    self.sequence_operation(side)
                        || !self.computed_value(side)
                            && self.indexed_set_sort(side, bound).is_none()
                };
                if sides.iter().any(|side| self.computed_value(side))
                    && !(sides.iter().any(|side| self.sequence_operation(side))
                        && sides.iter().all(whole))
                {
                    return Ok(Predicate::Values(
                        *op,
                        self.value_set(left, bound, after)?,
                        self.value_set(right, bound, after)?,
                    ));
                }
                if let Some(sort) = self
                    .indexed_set_sort(left, bound)
                    .or_else(|| self.indexed_set_sort(right, bound))
                {
                    return Ok(Predicate::IndexedSets(
                        *op,
                        self.indexed_set(sort, left, bound, after)?,
                        self.indexed_set(sort, right, bound, after)?,
                    ));
                }
                if sides.iter().any(|side| self.sequence_operation(side)) {
                    return Ok(Predicate::SequenceCompare(
                        *op,
                        self.sequence_operand(left, bound, after)?,
                        self.sequence_operand(right, bound, after)?,
                    ));
                }
                if let Some(sort) = self
                    .indexed_sort(left, bound)
                    .or_else(|| self.indexed_sort(right, bound))
                {
                    let left = self.indexed_term(sort, left, bound, after, false)?;
                    let right = self.indexed_term(sort, right, bound, after, false)?;
                    return Ok(match op {
                        Compare::Equal | Compare::NotEqual => {
                            Predicate::compare(*op, true, left, right)
                        }
                        Compare::In | Compare::NotIn => {
                            Predicate::SingletonIn(left, right, *op == Compare::NotIn)
                        }
                    });
                }
                // Without scope Int the only integers are counts, and `max`
                // or `min` among single integers is one of them (#267), as
                // is what a fold computes from them.
                if self.integers.is_none()
                    && [left, right].into_iter().any(|side| {
                        matches!(side, Expr::Extremum(..))
                            || self.holds_integer(side)
                            || matches!(side, Expr::At(_, inner) if matches!(inner.as_ref(), Expr::Extremum(..)))
                    })
                    && self.one_integer(left)
                    && self.one_integer(right)
                {
                    let comparison = match op {
                        Compare::Equal | Compare::In => IntCompare::Equal,
                        Compare::NotEqual | Compare::NotIn => IntCompare::NotEqual,
                    };
                    return Ok(Predicate::Ints(
                        comparison,
                        self.scalar(left, bound, after)?,
                        self.scalar(right, bound, after)?,
                    ));
                }
                if let (Some((left, left_after)), Some((right, right_after))) =
                    (counted_set(left, after), counted_set(right, after))
                {
                    // Cardinalities are singleton integers. Their containment
                    // and equality comparisons have the same truth value.
                    let comparison = match op {
                        Compare::Equal | Compare::In => IntCompare::Equal,
                        Compare::NotEqual | Compare::NotIn => IntCompare::NotEqual,
                    };
                    return Ok(Predicate::Ints(
                        comparison,
                        self.count(left, bound, left_after)?,
                        self.count(right, bound, right_after)?,
                    ));
                }
                if let Some(integers) = self.integers
                    && (self.computed_integers(left) || self.computed_integers(right))
                {
                    return Ok(Predicate::IntegerSets(
                        *op,
                        self.integer_operand(left, bound, after)?,
                        self.integer_operand(right, bound, after)?,
                        integers,
                    ));
                }
                let (lw, left) = self.term(left, bound, after)?;
                let (rw, right) = self.term(right, bound, after)?;
                let same_width = matches!(
                    (lw, rw),
                    (Width::Unary, Width::Unary) | (Width::Binary, Width::Binary)
                );
                Predicate::compare(*op, same_width, left, right)
            }
            Formula::Ints(op, left, right) => Predicate::Ints(
                *op,
                self.number(left, bound, after)?,
                self.number(right, bound, after)?,
            ),
            Formula::Mult(mult, term)
                if let Some(integers) = self.integers
                    && self.computed_integers(term) =>
            {
                Predicate::IntegerMultiplicity(
                    *mult,
                    self.integer_operand(term, bound, after)?,
                    integers,
                )
            }
            Formula::Empty(term)
                if let Some(integers) = self.integers
                    && self.computed_integers(term) =>
            {
                Predicate::Not(Box::new(Predicate::IntegerMultiplicity(
                    Mult::Some,
                    self.integer_operand(term, bound, after)?,
                    integers,
                )))
            }
            Formula::Mult(mult, term) if self.computed_value(term) => {
                Predicate::ValueMultiplicity(Some(*mult), self.value_set(term, bound, after)?)
            }
            Formula::Empty(term) if self.computed_value(term) => {
                Predicate::ValueMultiplicity(None, self.value_set(term, bound, after)?)
            }
            Formula::HasTag(value, tag) if self.computed_value(value) => Predicate::ValueTag(
                self.value_set(value, bound, after)?,
                self.cases[tag.as_str()].mask,
            ),
            Formula::Mult(mult, term) => {
                if let Some((keys, _)) = self.keys_of_rows(term, bound, after)? {
                    Predicate::Mult(*mult, keys)
                } else if let Some((edges, _)) = self.wide_edges(term, bound, after, false)? {
                    Predicate::EdgeCount(Some(*mult), edges)
                } else if let Some(sort) = self.indexed_set_sort(term, bound) {
                    Predicate::IndexedMultiplicity(
                        Some(*mult),
                        self.indexed_set(sort, term, bound, after)?,
                    )
                } else if let Some(sort) = self.indexed_sort(term, bound) {
                    let term = self.indexed_term(sort, term, bound, after, false)?;
                    match mult {
                        Mult::One | Mult::Some => Predicate::Not(Box::new(Predicate::Empty(term))),
                        Mult::Set | Mult::Lone => Predicate::Constant(true),
                    }
                } else {
                    Predicate::Mult(*mult, self.term(term, bound, after)?.1)
                }
            }
            Formula::Empty(term) => {
                if let Some(words) = self.read_words(term, bound, after)? {
                    let empty = words.into_iter().map(|(_, rows)| Predicate::Empty(rows));
                    return Ok(Predicate::all(empty.collect()));
                }
                if let Some((edges, _)) = self.wide_edges(term, bound, after, false)? {
                    return Ok(Predicate::EdgeCount(None, edges));
                }
                if let Some(sort) = self.indexed_set_sort(term, bound) {
                    return Ok(Predicate::IndexedMultiplicity(
                        None,
                        self.indexed_set(sort, term, bound, after)?,
                    ));
                }
                Predicate::Empty(if let Some(sort) = self.indexed_sort(term, bound) {
                    self.indexed_term(sort, term, bound, after, false)?
                } else {
                    self.term(term, bound, after)?.1
                })
            }
            Formula::Not(inner) => Predicate::Not(Box::new(self.predicate(inner, bound, after)?)),
            Formula::And(parts) => self.conjunction(parts, bound, after)?,
            Formula::Or(left, right) => Predicate::Any(vec![
                self.predicate(left, bound, after)?,
                self.predicate(right, bound, after)?,
            ]),
            Formula::Implies(left, right) => Predicate::Implies(
                Box::new(self.predicate(left, bound, after)?),
                Box::new(self.predicate(right, bound, after)?),
            ),
            Formula::Quantified(kind, name, sort, domain, body) => {
                let domain = domain.as_deref();
                let visited = |domain: Option<&Expr>| {
                    let values = self.visited(sort, domain, bound, after)?;
                    let test = self.visiting((name, sort), domain, bound, |bound| {
                        self.predicate(body, bound, after)
                    })?;
                    Ok(Predicate::Visited(*kind, Box::new((values, test))))
                };
                let unrolled = || {
                    self.enumerable_domain(name, sort, domain)?;
                    let mut nested = bound.clone();
                    let parts: Vec<_> = self
                        .elements(sort, domain, bound)?
                        .into_iter()
                        .map(|atom| {
                            nested.insert(name.clone(), atom);
                            let body = self.predicate(body, &nested, after)?;
                            // Unrolled over the sort (#242): an atom outside the
                            // domain satisfies `all` and fails `some`.
                            Ok(match self.member(name, domain, &nested, after)? {
                                None => body,
                                Some(member) => match kind {
                                    Quantifier::All => {
                                        Predicate::Implies(Box::new(member), Box::new(body))
                                    }
                                    Quantifier::Some => Predicate::all(vec![member, body]),
                                },
                            })
                        })
                        .collect::<Result<_, Unsupported>>()?;
                    Ok(match kind {
                        Quantifier::All => Predicate::all(parts),
                        Quantifier::Some => Predicate::Any(parts),
                    })
                };
                if self.is_visited(name, sort, domain) {
                    self.or_unrolling(sort, domain, || visited(domain), unrolled)?
                } else {
                    let whole = Expr::Name(sort.clone());
                    let every = domain.unwrap_or(&whole);
                    self.or_visiting(name, unrolled, || visited(Some(every)))?
                }
            }
            Formula::HasTag(value, tag) => {
                let (_, term) = self.term(value, bound, after)?;
                Predicate::compare(
                    Compare::NotEqual,
                    true,
                    Term::mask(term, self.cases[tag.as_str()].mask, 0),
                    Term::Const(0),
                )
            }
        };
        Ok(pred)
    }

    /// Binders are unrolled over the encoded sort and filtered by
    /// membership, which drops a domain's integers outside the scope. A
    /// domain that may compute such an integer is refused, not truncated.
    fn enumerable_domain(
        &self,
        name: &str,
        sort: &str,
        domain: Option<&Expr>,
    ) -> Result<(), Unsupported> {
        // Its name would be read as that of the binder around it.
        if self.is_local(name) {
            return Err(Unsupported::new(format!(
                "the domain of {name} may hold values outside the scope at another step of a fold"
            )));
        }
        if domain.is_some_and(|domain| self.computed_value(domain)) {
            return Err(Unsupported::new(format!(
                "the domain of {name} may hold values outside the scope"
            )));
        }
        if self.has_no_atoms(sort) {
            return Err(Unsupported::new(format!(
                "{name} cannot be unrolled: the values of {sort} are too many for an atom each"
            )));
        }
        if domain.is_some_and(|domain| self.may_be_too_long(name, sort, domain)) {
            return Err(Unsupported::new(format!(
                "the domain of {name} may hold a sequence longer than its sort allows"
            )));
        }
        if self.model.is_integer_sort(sort)
            && domain.is_some_and(|domain| self.leaves_sort(sort, domain))
        {
            return Err(Unsupported::new(format!(
                "the domain of {name} may hold integers outside the integer scope"
            )));
        }
        Ok(())
    }

    /// `element in low..high` as comparisons with the ends (#267), which
    /// hold for integers outside the scope as well. One integer is
    /// compared directly, and so are the ends of another range (#452); a
    /// stored set holds integers of the scope only, so each of its elements
    /// is compared. `None` for a set computed from state, whose integers may
    /// leave the scope.
    fn range_membership(&self, element: &Expr, range: &Expr) -> Option<Formula> {
        self.integers?;
        if let Some(inclusion) = range_inclusion(element, range) {
            return Some(inclusion);
        }
        let (low, high) = read_ends(range)?;
        let between = |value: Int| {
            Formula::And(vec![
                Formula::Ints(IntCompare::LessEqual, low.clone(), value.clone()),
                Formula::Ints(IntCompare::LessEqual, value, high.clone()),
            ])
        };
        if one_computed_integer(element) || self.holds_integer(element) {
            Some(between(Int::Value(element.clone())))
        } else if self.computed_integers(element) {
            None
        } else {
            // The synthetic name cannot be written in a model, so neither
            // the element nor the ends read it.
            let member = || Expr::Name(RANGE_MEMBER.to_owned());
            Some(Formula::Quantified(
                Quantifier::All,
                RANGE_MEMBER.to_owned(),
                idealis_syntax::INT.to_owned(),
                None,
                Box::new(Formula::Implies(
                    Box::new(Formula::Compare(Compare::In, member(), element.clone())),
                    Box::new(between(Int::Value(member()))),
                )),
            ))
        }
    }

    /// Whether every integer of `low..high` lies in the scope.
    fn range_within(&self, low: &Expr, high: &Expr, bound: &Bindings) -> bool {
        match (self.model.scope.ints, self.range_ends(low, high, bound)) {
            (Some((first, last)), Some((lowest, highest))) => {
                lowest >= i128::from(first) && highest <= i128::from(last)
            }
            _ => false,
        }
    }

    /// The atoms of integers of the scope. The set is computed once, where a
    /// selection would read it again for each integer (#503).
    fn atoms_of(&self, set: IntegerOperand) -> Result<(Width, Term, u64), Unsupported> {
        let own = self.integers.ok_or_else(indexed_expression)?;
        let support = self.integer_atoms()?.iter().fold(0, |mask, bit| mask | bit);
        let set = Term::KeyIntegers(Box::new(set), own, false);
        Ok((Width::Unary, set, support))
    }

    /// The elements of a set literal (a chain of unions) when each is one
    /// integer: a computed integer, a `one` integer relation, a bound
    /// variable, or the `max`/`min` of such a literal.
    fn one_integers<'e>(&self, set: &'e Expr) -> Option<Vec<&'e Expr>> {
        match set {
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                let mut items = self.one_integers(left)?;
                items.extend(self.one_integers(right)?);
                Some(items)
            }
            Expr::SetLiteral(items) => items
                .iter()
                .map(|item| self.one_integers(item))
                .collect::<Option<Vec<_>>>()
                .map(|items| items.concat()),
            item if self.one_integer(item) => Some(vec![item]),
            _ => None,
        }
    }

    fn one_integer(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Extremum(_, set) => self.one_integers(set).is_some(),
            Expr::At(_, inner) => self.one_integer(inner),
            Expr::If(_, yes, no) => self.one_integer(yes) && self.one_integer(no),
            // A name that is no relation is a bound variable or parameter,
            // which holds one integer here.
            Expr::Name(name) => self.model.relation(name).is_none_or(|relation| {
                self.numeric_slots.contains(name.as_str())
                    && matches!(
                        relation.shape,
                        Shape::Unary {
                            mult: Mult::One,
                            ..
                        }
                    )
            }),
            Expr::Fold(_) => self.holds_integer(expression),
            expression => one_computed_integer(expression),
        }
    }

    /// `max` or `min` of single integers as nested choices, so that
    /// integers outside the scope are compared rather than stored (#267).
    fn extremum_choice(extremum: Extremum, items: Vec<&Expr>) -> Expr {
        let wins = match extremum {
            Extremum::Max => IntCompare::Greater,
            Extremum::Min => IntCompare::Less,
        };
        items
            .into_iter()
            .cloned()
            .reduce(|best, item| {
                Expr::If(
                    Box::new(Formula::Ints(
                        wins,
                        Int::Value(item.clone()),
                        Int::Value(best.clone()),
                    )),
                    Box::new(item),
                    Box::new(best),
                )
            })
            .expect("a set literal has an element")
    }

    /// Whether the bound variable is in the set expression bounding it
    /// (#242); `None` when it ranges over its whole sort.
    fn member(
        &self,
        name: &str,
        domain: Option<&Expr>,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        domain
            .map(|domain| {
                let member =
                    Formula::Compare(Compare::In, Expr::Name(name.to_owned()), domain.clone());
                self.predicate(&member, bound, after)
            })
            .transpose()
    }

    fn computed_row(
        &self,
        expression: &Expr,
        bound: &Bindings,
        integers: Option<Integers>,
        columns: u64,
    ) -> Result<Option<(Term, u64)>, Unsupported> {
        let Expr::Binary(SetOp::Product, keys, value) = expression else {
            return Ok(None);
        };
        let value = match integers {
            Some(integers) if self.lacks_atom(value, bound) => {
                Term::EncodeInteger(self.integer_operand(value, bound, false)?, integers)
            }
            None if matches!(
                value.as_ref(),
                Expr::Record(..)
                    | Expr::Variant(..)
                    | Expr::If(..)
                    | Expr::Sequence(..)
                    | Expr::Append(..)
                    | Expr::Tail(..)
                    | Expr::Take(..)
                    | Expr::RemoveAt(..)
                    | Expr::RemoveAll(..)
                    | Expr::Fold(_)
                    | Expr::Name(_)
                    | Expr::Select(..)
            ) && match value.as_ref() {
                Expr::Name(_) => self.held(value).is_some(),
                Expr::Select(..) => self.computed_value(value),
                _ => true,
            } =>
            {
                self.value_write(value, false, bound, false)?
            }
            _ if self.is_number(keys, bound) => self.term(value, bound, false)?.1,
            _ => return Ok(None),
        };
        let (_, keys, key_support) = self.lower_keys(keys, bound, false, true)?;
        let (product, support) = if let Some(sparse) = &self.sparse {
            let operation = sparse.borrow_mut().product(key_support, columns)?;
            self.spend_nodes(operation.rule_count())?;
            let support = operation.evaluate(key_support, columns);
            (Some(operation), support)
        } else {
            (None, 0)
        };
        self.spend()?;
        Ok(Some((
            Term::WriteProduct(Box::new(RowProduct {
                keys,
                value,
                columns,
                product,
            })),
            support,
        )))
    }

    /// The rows an update stores, and the bits they may set. Rows whose
    /// values are computed may be joined with others by `+` and `++`, or
    /// come from a `map` over a sort, one row for each atom (#387).
    fn row_write(
        &self,
        value: &Expr,
        bound: &Bindings,
        integers: Option<Integers>,
        columns: u64,
    ) -> Result<(Term, u64), Unsupported> {
        self.spend()?;
        if let Some(row) = self.computed_row(value, bound, integers, columns)? {
            return Ok(row);
        }
        match value {
            Expr::Binary(op @ (SetOp::Union | SetOp::Override), left, right) => {
                // A row that is overridden is not stored, so its value may
                // leave the scope: the left of `++` is not a write.
                let (left, left_support) = if *op == SetOp::Union {
                    self.row_write(left, bound, integers, columns)?
                } else {
                    let (_, left, support) = self.lower_term(left, bound, false)?;
                    (left, support)
                };
                let (right, right_support) = self.row_write(right, bound, integers, columns)?;
                let (left, right) = (Box::new(left), Box::new(right));
                let support = left_support | right_support;
                if *op == SetOp::Union {
                    return Ok((Term::Binary(|a, b| a | b, left, right), support));
                }
                if let Some(sparse) = &self.sparse {
                    let operation = sparse.borrow().override_rows(left_support, right_support);
                    self.spend_nodes(operation.rule_count())?;
                    return Ok((Term::Sparse(Box::new(operation), left, right), support));
                }
                Ok((Term::Binary(bits::override_rows, left, right), support))
            }
            Expr::Map(name, sort, domain, body) if matches!(domain.as_ref(), Expr::Name(whole) if whole == sort) =>
            {
                self.enumerable_domain(name, sort, Some(domain))?;
                let row = Expr::Binary(
                    SetOp::Product,
                    Box::new(Expr::Name(name.clone())),
                    body.clone(),
                );
                let mut nested = bound.clone();
                let mut rows = (Term::Const(0), 0);
                for &atom in self.sort(sort)? {
                    nested.insert(name.clone(), Binding::atom(atom, sort));
                    let (term, support) = self.row_write(&row, &nested, integers, columns)?;
                    rows = (
                        Term::Binary(|a, b| a | b, Box::new(rows.0), Box::new(term)),
                        rows.1 | support,
                    );
                }
                Ok(rows)
            }
            _ => {
                let (_, term, support) = self.lower_term(value, bound, false)?;
                Ok((term, support))
            }
        }
    }

    /// What an assignment stores, by the slot of a state or a configuration.
    fn assignments(
        &self,
        name: &str,
        value: &Expr,
        bound: &Bindings,
    ) -> Result<Vec<(usize, Term)>, Unsupported> {
        self.or_without_codes(|| self.written(name, value, bound))
    }

    fn written(
        &self,
        name: &str,
        value: &Expr,
        bound: &Bindings,
    ) -> Result<Vec<(usize, Term)>, Unsupported> {
        let Some(&(Slot::State(first) | Slot::Config(first), ..)) = self.slots.get(name) else {
            return Err(Unsupported::new(format!("unknown state variable {name}")));
        };
        if self.indexed_rows.contains_key(name)
            && let Some(relation) = self.model.relation(name)
        {
            let words = self.stored_rows(relation, value, bound)?;
            return Ok((first..).zip(words).collect());
        }
        if self.set_rows.contains_key(name)
            && let Some(relation) = self.model.relation(name)
        {
            let words = self.stored_sets(relation, value, bound)?;
            return Ok((first..).zip(words).collect());
        }
        if !self.is_relation(value, bound) {
            return Ok(vec![(first, self.assignment(name, value, bound)?)]);
        }
        let saved = self.sparse.as_ref().map(|layout| layout.borrow().clone());
        let stored = self.assignment(name, value, bound).or_else(|error| {
            // The bits that it has taken are free again.
            if let (Some(layout), Some(saved)) = (&self.sparse, saved) {
                layout.replace(saved);
            }
            match self.wide_assignment(name, value, bound) {
                Ok(stored) => stored.ok_or(error),
                Err(later) => Err(error.or_other_way(later)),
            }
        });
        Ok(vec![(first, stored?)])
    }

    fn assignment(&self, name: &str, value: &Expr, bound: &Bindings) -> Result<Term, Unsupported> {
        if !self.indexed.is_empty()
            && let Some(relation) = self.model.relation(name)
            && let Shape::Unary { sig, .. } = &relation.shape
            && self.indexed.contains_key(sig.as_str())
        {
            return self.indexed_term(sig, value, bound, false, true);
        }
        if self.value_slots.contains(name) {
            return self.value_write(value, false, bound, false);
        }
        if let Some(integers) = self.integers
            && self.numeric_slots.contains(name)
            && self.lacks_atom(value, bound)
        {
            return Ok(Term::EncodeInteger(
                self.integer_operand(value, bound, false)?,
                integers,
            ));
        }
        let row = self
            .numeric_rows
            .get(name)
            .zip(self.integers)
            .map(|(&columns, integers)| (columns, Some(integers)))
            .or_else(|| self.value_rows.get(name).map(|&columns| (columns, None)));
        if let Some((columns, integers)) = row {
            self.spend()?;
            if let Expr::If(condition, yes, no) = value {
                return Ok(Term::If(
                    Box::new(self.predicate(condition, bound, false)?),
                    Box::new(self.assignment(name, yes, bound)?),
                    Box::new(self.assignment(name, no, bound)?),
                ));
            }
            return Ok(self.row_write(value, bound, integers, columns)?.0);
        }
        Ok(self.term(value, bound, false)?.1)
    }

    /// The relations of one kind that take their first value from a
    /// definition (#389), and the constraints to test: all but those a
    /// definition makes true, which this fragment may not express as a test.
    fn definitions(
        &self,
        variables: bool,
        domains: &[bits::Domain],
        budget: InitialBudget,
    ) -> Result<(crate::Definitions, Predicate), Unsupported> {
        let bound = Bindings::new();
        let test = |formulas: &[&Formula]| {
            (formulas.iter())
                .map(|formula| self.predicate(formula, &bound, false))
                .collect::<Result<Vec<_>, _>>()
                .map(Predicate::all)
        };
        let mut remaining = idealis_semantics::conjuncts(if variables {
            &self.model.init
        } else {
            &self.model.facts
        });
        let slot = |name: &str| {
            (self.slots.get(name)).map(|&(Slot::State(slot) | Slot::Config(slot), _, _)| slot)
        };
        // Closed values are not looked for among the candidates (#453). An
        // equation that gives one is true of it, and may be more than this
        // fragment can test (#500). The other forms are tested as well.
        let closed = idealis_semantics::fixed_initial_values(self.model);
        let gives = |part: &Formula, name: &str, value: &Expr| {
            let is_value =
                |given: &Expr| idealis_semantics::with_fixed_values(given, &closed) == *value;
            matches!(part, Formula::Compare(Compare::Equal, left, right)
                if matches!(left, Expr::Name(own) if own == name) && is_value(right)
                    || matches!(right, Expr::Name(own) if own == name) && is_value(left))
        };
        let mut definitions = Vec::new();
        for (name, value) in &closed {
            let own = (self.model.relation(name)).is_some_and(|relation| relation.var == variables);
            let Some(slot) = slot(name).filter(|_| own) else {
                continue;
            };
            let enumerable = domains[slot].is_enumerable(self.model.limits.get(Limit::Pairs));
            if enumerable && budget == InitialBudget::Comparable {
                continue;
            }
            // A value that this storage does not read is one for another, and
            // looking for it could use up any budget (#500).
            let values =
                (self.assignments(name, value, &bound)).map_err(|refusal| refusal.in_part(name))?;
            definitions.extend(values.into_iter().map(|(slot, value)| crate::Definition {
                slot,
                guard: Predicate::Constant(true),
                value,
            }));
            remaining.retain(|part| !gives(part, name, value));
        }
        for definition in idealis_semantics::initial_definitions(self.model, variables) {
            let Some(slot) = slot(definition.name) else {
                continue;
            };
            // The reference evaluator enumerates as many tuples when the
            // two compare the candidates they count.
            let enumerated = budget == InitialBudget::Comparable
                && !domains[slot].is_indexed()
                && domains[slot].tuples.len() <= self.model.limits.get(Limit::Pairs)
                && test(&definition.constraints).is_ok();
            if enumerated {
                continue;
            }
            remaining.retain(|part| {
                !(definition.constraints.iter()).any(|made| std::ptr::eq(*part, *made))
            });
            // A guard that an earlier definition makes true needs no test.
            let guards: Vec<_> = (definition.guards.iter().copied())
                .filter(|guard| remaining.iter().any(|part| std::ptr::eq(*part, *guard)))
                .collect();
            let mut guard = test(&guards)?;
            for (slot, value) in self.assignments(definition.name, &definition.value, &bound)? {
                definitions.push(crate::Definition { slot, guard, value });
                guard = Predicate::Constant(true);
            }
        }
        Ok((crate::Definitions(definitions), test(&remaining)?))
    }

    fn conjunction(
        &self,
        formulas: &[Formula],
        bound: &Bindings,
        after: bool,
    ) -> Result<Predicate, Unsupported> {
        let parts = formulas
            .iter()
            .map(|formula| self.predicate(formula, bound, after))
            .collect::<Result<_, _>>()?;
        Ok(if self.numbered {
            numbered::all(parts)
        } else {
            Predicate::all(parts)
        })
    }

    fn instances(
        &self,
        action: &idealis_syntax::Action,
        args: &[(String, String)],
        bound: &mut Bindings,
        instances: &mut Vec<Action>,
        transitions: &[(usize, &Formula)],
    ) -> Result<(), Unsupported> {
        self.spend()?;
        if let Some(((param, sort), remaining)) = args.split_first() {
            for atom in self.elements(sort, None, bound)? {
                bound.insert(param.clone(), atom);
                self.instances(action, remaining, bound, instances, transitions)?;
            }
            bound.remove(param);
            return Ok(());
        }
        let guard = self.conjunction(&action.guards, bound, false)?;
        // An argument outside its domain, which a number often is.
        if self.numbered && matches!(guard, Predicate::Constant(false)) {
            instances.push(Action::never());
            return Ok(());
        }
        instances.push(self.action(action, bound, transitions, guard)?);
        Ok(())
    }

    fn action(
        &self,
        action: &idealis_syntax::Action,
        bound: &Bindings,
        transitions: &[(usize, &Formula)],
        guard: Predicate,
    ) -> Result<Action, Unsupported> {
        let mut assignments = Vec::new();
        for (name, value) in &action.assignments {
            assignments.extend(self.assignments(name, value, bound)?);
        }
        // A word that no row of an update touches.
        assignments.retain(|(slot, term)| !matches!(term, Term::Before(own) if own == slot));
        Ok(Action {
            state_guard: guard.reads_state(),
            guard,
            assignments,
            word: None,
            transitions: transitions
                .iter()
                .map(|(index, formula)| Ok((*index, self.predicate(formula, bound, false)?)))
                .collect::<Result<_, Unsupported>>()?,
        })
    }

    /// The parameters as places of `Environment::arguments`, with the values
    /// of each in the order of its type.
    fn parameters(
        &self,
        params: &[(String, String)],
    ) -> Result<(Bindings, Vec<bits::Candidates>), Unsupported> {
        let mut bound = Bindings::new();
        let domains = params
            .iter()
            .enumerate()
            .map(|(index, (param, sort))| {
                let (domain, support) = if let Some(layout) = self.indexed.get(sort.as_str()) {
                    let count = self
                        .counted(sort, layout)
                        .map_err(|error| error.of(param))?;
                    (
                        self.refined
                            .get(sort.as_str())
                            .map_or(bits::Candidates::Ordinals { start: 1, count }, |valid| {
                                bits::Candidates::Table(valid.to_vec())
                            }),
                        0,
                    )
                } else {
                    let bits = self.sort(sort)?;
                    (
                        bits::Candidates::Table(bits.to_vec()),
                        bits.iter().fold(0, |mask, bit| mask | bit),
                    )
                };
                bound.insert(
                    param.clone(),
                    Binding::Parameter {
                        index,
                        sort: sort.clone(),
                        support,
                    },
                );
                Ok(domain)
            })
            .collect::<Result<Vec<_>, Unsupported>>()?;
        Ok((bound, domains))
    }

    fn parameterized_action(
        &self,
        action: &idealis_syntax::Action,
        transitions: &[(usize, &Formula)],
    ) -> Result<ParameterizedAction, Unsupported> {
        let (bound, domains) = self.parameters(&action.params)?;
        let count = candidate_product(&domains)
            .ok_or_else(|| Unsupported::new("argument binding count exceeds the index range"))?;
        let (before, after) = action.guard_parts();
        let compile_guards = |guards: Vec<&Formula>| {
            Ok::<_, Unsupported>(Predicate::all(
                guards
                    .into_iter()
                    .map(|guard| self.predicate(guard, &bound, false))
                    .collect::<Result<_, _>>()?,
            ))
        };
        let before_binding = compile_guards(before)?;
        let action = self.action(action, &bound, transitions, compile_guards(after)?)?;
        Ok(ParameterizedAction {
            before_binding,
            action,
            domains,
            count,
        })
    }

    fn goal(&self, check: &idealis_syntax::Check) -> Result<paths::Goal, Unsupported> {
        let (bound, domains) = self.parameters(&check.params)?;
        let read = |formula| self.predicate(formula, &bound, false);
        Ok(paths::Goal {
            condition: read(&check.formula)?,
            unless: check.unless.as_ref().map(read).transpose()?,
            domains,
        })
    }

    fn temporal_instances(
        &self,
        question: &idealis_syntax::TemporalCheck,
        params: &[(String, String)],
        bound: &mut Bindings,
        instances: &mut Vec<temporal::Goal>,
    ) -> Result<(), Unsupported> {
        self.spend()?;
        if let Some(((param, sort), remaining)) = params.split_first() {
            for atom in self.elements(sort, None, bound)? {
                bound.insert(param.clone(), atom);
                self.temporal_instances(question, remaining, bound, instances)?;
            }
            bound.remove(param);
        } else {
            let trigger = question
                .trigger
                .as_ref()
                .map(|formula| self.predicate(formula, bound, false))
                .transpose()?;
            let response = self.predicate(&question.formula, bound, false)?;
            let until = question
                .until
                .as_ref()
                .map(|until| Ok((self.predicate(&until.hold, bound, false)?, until.strong)))
                .transpose()?;
            instances.push(temporal::Goal {
                trigger,
                response,
                always: question.always,
                until,
            });
        }
        Ok(())
    }
}

/// The sorts whose values a relation or an argument holds, with those of their
/// parts.
fn stored_sorts(model: &Model) -> BTreeSet<&str> {
    let mut pending = Vec::new();
    for relation in &model.relations {
        match &relation.shape {
            Shape::Unary { sig, .. } => pending.push(sig.as_str()),
            Shape::Binary { from, to, .. } => pending.extend([from.as_str(), to]),
        }
    }
    let params = (model.actions.iter().map(|action| &action.params))
        .chain(model.checks.iter().map(|check| &check.params))
        .chain(model.temporal.iter().map(|check| &check.params));
    pending.extend(params.flatten().map(|(_, sort)| sort.as_str()));
    let mut found = BTreeSet::new();
    while let Some(sort) = pending.pop() {
        if found.insert(sort)
            && let Some(ty) = model.value_type(sort)
        {
            pending.extend(ty.children());
        }
    }
    found
}

fn counted_set(mut expr: &Expr, mut after: bool) -> Option<(&Expr, bool)> {
    while let Expr::At(phase, child) = expr {
        after = *phase == Phase::After;
        expr = child;
    }
    match expr {
        Expr::Count(set) => Some((set, after)),
        _ => None,
    }
}

fn builds_sequence(mut expr: &Expr) -> bool {
    while let Expr::At(_, child) = expr {
        expr = child;
    }
    matches!(
        expr,
        Expr::Append(..)
            | Expr::Tail(..)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..)
    )
}

fn word_update(action: &Action) -> Option<WordUpdate> {
    let [(0, term)] = action.assignments.as_slice() else {
        return None;
    };
    let (keep, add) = match term {
        Term::Const(value) => (0, *value),
        Term::Mask { input, keep, add } if matches!(**input, Term::Before(0)) => (*keep, *add),
        _ => return None,
    };
    let guard = if action.state_guard {
        Some(action.guard.word_test()?)
    } else {
        None
    };
    Some(WordUpdate { guard, keep, add })
}

fn toggle_group(instances: &[Action]) -> Option<Toggle> {
    let set = instances.first()?.word?.guard?.negated;
    let mut mask = 0;
    for action in instances {
        if !action.transitions.is_empty() {
            return None;
        }
        let WordUpdate { guard, keep, add } = action.word?;
        let WordTest {
            mask: bit,
            expected,
            negated,
        } = guard?;
        // Increasing one-hot masks keep the original instance order.
        if expected != bit || !bit.is_power_of_two() || bit <= mask || negated != set {
            return None;
        }
        if (keep, add) != if set { (u64::MAX, bit) } else { (!bit, 0) } {
            return None;
        }
        mask |= bit;
    }
    Some(Toggle { mask, set })
}

pub(crate) fn lower(model: &Model) -> Result<Compiled, Unsupported> {
    lower_impl::<false>(model, None, InitialBudget::Comparable, false).map(|(compiled, _)| compiled)
}

pub(crate) fn lower_safety(model: &Model) -> Result<Compiled, Unsupported> {
    lower_impl::<false>(model, None, InitialBudget::Narrowed, false).map(|(compiled, _)| compiled)
}

pub(crate) fn lower_for_witness(
    model: &Model,
    force_argument_search: bool,
) -> Result<(Compiled, crate::witness::Layout<'_>), Unsupported> {
    lower_impl::<true>(model, None, InitialBudget::Narrowed, force_argument_search)
        .map(|(compiled, layout)| (compiled, layout.expect("requested layout")))
}

pub(crate) fn lower_temporal<'a>(
    model: &'a Model,
    question: &idealis_syntax::TemporalCheck,
) -> Result<(Compiled, crate::witness::Layout<'a>), Unsupported> {
    lower_impl::<true>(model, Some(question), InitialBudget::Narrowed, false)
        .map(|(compiled, layout)| (compiled, layout.expect("requested layout")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InitialBudget {
    Comparable,
    Narrowed,
}

fn candidate_product(candidates: &[bits::Candidates]) -> Option<usize> {
    if candidates.iter().any(|values| values.len() == 0) {
        Some(0)
    } else {
        candidates
            .iter()
            .try_fold(1usize, |count, values| count.checked_mul(values.len()))
    }
}

pub(crate) fn legal_candidate(domain: &bits::Domain, value: u64) -> bool {
    if domain.is_indexed() {
        return domain.admits(value);
    }
    let mask = domain.tuples.iter().fold(0, |mask, tuple| mask | tuple);
    value & !mask == 0 && domain.admits(value)
}

/// What a condition on the first state or the configuration fixes of a slot:
/// its word, or the codes of rows by key.
#[derive(Clone, Default)]
struct Fixed {
    word: Option<u64>,
    rows: Vec<(u64, u64)>,
}

impl Fixed {
    fn bind(&mut self, key: Option<u64>, value: u64) {
        match key {
            Some(key) => self.rows.push((key, value)),
            None => {
                self.word.get_or_insert(value);
            }
        }
    }
}

/// Refuses a set with too many values to try each, unless the constraints
/// give it one (#453).
fn require_first_values(
    compiler: &Compiler<'_>,
    variables: bool,
    domains: &[bits::Domain],
    fixed: &[Fixed],
    definitions: &crate::Definitions,
) -> Result<(), Unsupported> {
    let relations = (compiler.model.relations.iter()).filter(|relation| relation.var == variables);
    for relation in relations {
        let (Slot::State(slot) | Slot::Config(slot), ..) = compiler.slots[relation.name.as_str()];
        let domain = &domains[slot];
        let enumerable = domain.is_enumerable(compiler.model.limits.get(Limit::Pairs));
        if !enumerable && fixed[slot].word.is_none() && !definitions.defines(slot) {
            return Err(Unsupported::new(idealis_semantics::lacks_first_value(
                compiler.model,
                relation,
                domain.pairs,
            )));
        }
    }
    Ok(())
}

fn narrowed_candidates(domain: &bits::Domain, fixed: &Fixed) -> bits::Candidates {
    match fixed.word {
        Some(value) => bits::Candidates::Table(
            legal_candidate(domain, value)
                .then_some(value)
                .into_iter()
                .collect(),
        ),
        None => domain.candidates_with(&fixed.rows),
    }
}

fn initial_search(
    fixed: &[Fixed],
    state: &[bits::Domain],
    budget: InitialBudget,
    has_values: bool,
    definitions: &crate::Definitions,
    most: usize,
) -> Initial {
    // A constraint that is left may fix another value than the one that a
    // definition computes.
    let word = |(slot, fixed): (usize, &Fixed)| fixed.word.filter(|_| !definitions.defines(slot));
    if let Some(values) = (fixed.iter().enumerate().map(word)).collect::<Option<Vec<_>>>() {
        let initial = values
            .iter()
            .zip(state)
            .all(|(&value, domain)| legal_candidate(domain, value))
            .then_some(values);
        let count = if budget == InitialBudget::Comparable && !has_values {
            let candidates: Vec<_> = (state.iter())
                .filter(|domain| domain.is_enumerable(most))
                .map(bits::Domain::candidates)
                .collect();
            candidate_product(&candidates)
        } else {
            Some(usize::from(initial.is_some()))
        };
        return Initial {
            count,
            search: InitialSearch::Fixed(initial),
        };
    }
    let candidates: Vec<_> = state
        .iter()
        .zip(fixed)
        .enumerate()
        .map(|(slot, (domain, fixed))| {
            if definitions.defines(slot) {
                bits::Candidates::Table(vec![0])
            } else if budget == InitialBudget::Narrowed || !domain.is_enumerable(most) {
                narrowed_candidates(domain, fixed)
            } else {
                domain.candidates()
            }
        })
        .collect();
    Initial {
        count: candidate_product(&candidates),
        search: InitialSearch::Enumerated(candidates),
    }
}

fn lower_impl<'a, const TRACE: bool>(
    model: &'a Model,
    question: Option<&idealis_syntax::TemporalCheck>,
    initial_budget: InitialBudget,
    force_argument_search: bool,
) -> Result<(Compiled, Option<crate::witness::Layout<'a>>), Unsupported> {
    let lower = |storage| {
        lower_with::<TRACE>(
            model,
            question,
            initial_budget,
            force_argument_search,
            storage,
        )
    };
    // Another form may read an expression that the bits do not, not only a model
    // that they lack atoms for (#456). Where each refuses, the reason is that of
    // the bits, unless they only lack atoms.
    let mut refusal = match lower(Storage::default()) {
        Err(refusal) if initial_budget == InitialBudget::Narrowed => refusal,
        lowered => return lowered,
    };
    let has_sets = model.relations.iter().any(|relation| {
        let Shape::Binary { mult, .. } = &relation.shape else {
            return false;
        };
        matches!(mult, Mult::Set | Mult::Some)
    });
    for (numbered, packed, spread) in [
        (true, false, false),
        (false, true, false),
        (true, true, false),
        (false, true, true),
        (true, true, true),
    ] {
        if numbered && model.scope.ints.is_none() || spread && !has_sets {
            continue;
        }
        let storage = Storage {
            numbered,
            packed,
            spread,
        };
        match lower(storage) {
            Err(error) => refusal = refusal.or(error),
            lowered => return lowered,
        }
    }
    Err(refusal)
}

/// How a model is stored when the bits of a word do not have an atom for each
/// integer, or for each pair, or do not read an expression. The least of it
/// that is enough is used.
#[derive(Clone, Copy, Default)]
struct Storage {
    numbered: bool,
    packed: bool,
    spread: bool,
}

fn lower_with<'a, const TRACE: bool>(
    model: &'a Model,
    question: Option<&idealis_syntax::TemporalCheck>,
    initial_budget: InitialBudget,
    force_argument_search: bool,
    storage: Storage,
) -> Result<(Compiled, Option<crate::witness::Layout<'a>>), Unsupported> {
    let mut compiler = Compiler::new(model, initial_budget, storage)?;
    let mut config = Vec::new();
    let mut state = Vec::new();
    for relation in &model.relations {
        let slots = if relation.var {
            &mut state
        } else {
            &mut config
        };
        let slot = match relation.var {
            true => Slot::State(slots.len()),
            false => Slot::Config(slots.len()),
        };
        let words =
            (compiler.row_words(&relation.shape)).map_err(|error| error.of(&relation.name))?;
        if let Some(words) = words {
            slots.extend(words.iter().cloned().map(bits::Domain::rows));
            (compiler.slots).insert(&relation.name, (slot, Width::Binary, 0));
            compiler.indexed_rows.insert(&relation.name, words);
            continue;
        }
        if let Some(words) = compiler.set_words(&relation.shape)? {
            slots.extend(compiler.set_domains(&relation.shape, &words)?);
            (compiler.slots).insert(&relation.name, (slot, Width::Binary, 0));
            compiler.set_rows.insert(&relation.name, words);
            continue;
        }
        let taken = compiler.taken_pairs();
        let domain = (compiler.domain(&relation.shape))
            .map_err(|error| compiler.refused(relation, taken, error))?;
        if let Shape::Unary { sig, .. } = &relation.shape
            && (model.record(sig).is_some()
                || model.variant(sig).is_some()
                || model.sequence(sig).is_some())
        {
            compiler.value_slots.insert(&relation.name);
        }
        if let Shape::Binary { to, .. } = &relation.shape
            && (model.record(to).is_some()
                || model.variant(to).is_some()
                || model.sequence(to).is_some())
        {
            let columns = compiler
                .raw_sort(to)?
                .iter()
                .fold(0, |mask, bit| mask | bit);
            compiler.value_rows.insert(&relation.name, columns);
        }
        if domain.integer_mask.is_some() {
            if let Shape::Binary { to, .. } = &relation.shape {
                // The scope's integers, so that a computed row outside a
                // range sort reaches the refinement as a broken declaration.
                let columns = if model.range(to).is_some() {
                    compiler.integer_atoms()?
                } else {
                    compiler.sort(to)?.to_vec()
                };
                let columns = columns.iter().fold(0, |mask, bit| mask | bit);
                compiler.numeric_rows.insert(&relation.name, columns);
            } else {
                compiler.numeric_slots.insert(&relation.name);
            }
        }
        if let Shape::Unary { sig, .. } = &relation.shape
            && compiler.numbers(sig).is_some()
        {
            compiler.numeric_slots.insert(&relation.name);
        }
        let width = if domain.rows.is_some() {
            Width::Binary
        } else {
            Width::Unary
        };
        let support = domain.tuples.iter().fold(0, |mask, tuple| mask | tuple);
        slots.push(domain);
        compiler
            .slots
            .insert(&relation.name, (slot, width, support));
    }
    let mut scope = Bindings::new();
    let mut actions = Vec::new();
    let search_arguments = force_argument_search
        || model.actions.iter().any(|action| {
            action.params.iter().any(|(_, sort)| {
                compiler.indexed.contains_key(sort.as_str()) && compiler.numbers(sort).is_none()
            })
        });
    for action in &model.actions {
        if action.params.len() > MAX_ACTION_PARAMETERS {
            return Err(Unsupported::new(format!(
                "an action may have at most {MAX_ACTION_PARAMETERS} parameters"
            )));
        }
        let mut instances = Vec::new();
        let refused = |error: Unsupported| error.in_part(&action.name);
        let transitions: Vec<_> = model
            .transitions
            .iter()
            .enumerate()
            .filter(|(_, check)| !check.actions.is_empty())
            .filter_map(|(index, check)| Some((index, check.formula_on(&action.name)?)))
            .collect();
        if search_arguments {
            actions.push(ActionGroup {
                name: action.name.clone(),
                toggle: None,
                instances,
                parameterized: Some(
                    (compiler.parameterized_action(action, &transitions)).map_err(refused)?,
                ),
            });
            continue;
        }
        (compiler.instances(
            action,
            &action.params,
            &mut scope,
            &mut instances,
            &transitions,
        ))
        .map_err(refused)?;
        if let [domain] = state.as_slice()
            && domain.mult == Mult::Set
        {
            for action in &mut instances {
                action.word = word_update(action);
            }
        }
        actions.push(ActionGroup {
            name: action.name.clone(),
            toggle: toggle_group(&instances),
            instances,
            parameterized: None,
        });
    }
    let mut checks = Vec::new();
    let mut goal = None;
    for check in &model.checks {
        let refused = |error: Unsupported| error.in_part(&check.name);
        if paths::is_always_reachable(check) {
            goal = Some(compiler.goal(check).map_err(refused)?);
            continue;
        }
        checks.push(Check {
            name: check.name.clone(),
            expects_true: check.kind == idealis_syntax::CheckKind::Reachable,
            deadlock: check.kind == idealis_syntax::CheckKind::Deadlock,
            predicate: (compiler.predicate(&check.formula, &scope, false)).map_err(refused)?,
        });
    }
    let transitions = model
        .transitions
        .iter()
        .map(|check| check.name.clone())
        .collect();
    let global_transitions = model
        .transitions
        .iter()
        .enumerate()
        .filter(|(_, check)| check.actions.is_empty())
        .map(|(index, check)| {
            let predicate = compiler.predicate(&check.formulas[0], &scope, false);
            Ok((
                index,
                predicate.map_err(|error| error.in_part(&check.name))?,
            ))
        })
        .collect::<Result<_, Unsupported>>()?;
    let (state_definitions, init) = compiler.definitions(true, &state, initial_budget)?;
    let mut fixed = vec![Fixed::default(); state.len()];
    init.fixed_values(&mut |slot, key, value| {
        if let Slot::State(index) = slot {
            fixed[index].bind(key, value);
        }
    });
    require_first_values(&compiler, true, &state, &fixed, &state_definitions)?;
    let initial = initial_search(
        &fixed,
        &state,
        initial_budget,
        model.has_values(),
        &state_definitions,
        model.limits.get(Limit::Pairs),
    );
    let temporal = question
        .map(|question| {
            if question.params.len() > MAX_ACTION_PARAMETERS {
                return Err(Unsupported::new("too many temporal parameters"));
            }
            let mut goals = Vec::new();
            compiler.temporal_instances(question, &question.params, &mut scope, &mut goals)?;
            let mut fairness = Vec::new();
            for rule in question.fairness.as_ref().unwrap_or(&model.fairness) {
                let groups: Vec<_> = rule
                    .actions
                    .iter()
                    .map(|name| {
                        actions
                            .iter()
                            .position(|group| &group.name == name)
                            .expect("checked fairness action")
                    })
                    .collect();
                if let ([group], true) = (groups.as_slice(), rule.each) {
                    let action = &actions[*group];
                    let count = action
                        .parameterized
                        .as_ref()
                        .map_or(action.instances.len(), |plan| plan.count);
                    compiler.spend_nodes(count)?;
                    for instance in 0..count {
                        fairness.push(temporal::Rule {
                            kind: rule.kind,
                            members: vec![(*group, Some(instance))],
                        });
                    }
                } else {
                    // A group is one rule over the union of its members.
                    fairness.push(temporal::Rule {
                        kind: rule.kind,
                        members: groups.into_iter().map(|group| (group, None)).collect(),
                    });
                }
            }
            Ok(temporal::Question { goals, fairness })
        })
        .transpose()?;
    let (config_definitions, facts) = compiler.definitions(false, &config, initial_budget)?;
    let most = model.limits.get(Limit::Pairs);
    let mut fixed = vec![Fixed::default(); config.len()];
    facts.fixed_values(&mut |slot, key, value| {
        if let Slot::Config(index) = slot
            && (initial_budget == InitialBudget::Narrowed || !config[index].is_enumerable(most))
        {
            fixed[index].bind(key, value);
        }
    });
    require_first_values(&compiler, false, &config, &fixed, &config_definitions)?;
    let config_candidates = (config.iter().zip(&fixed).enumerate())
        .map(|(slot, (domain, fixed))| {
            if config_definitions.defines(slot) {
                bits::Candidates::Table(vec![0])
            } else {
                narrowed_candidates(domain, fixed)
            }
        })
        .collect();
    compiler.bound_naturals(&mut state)?;
    let compiled = Compiled {
        facts,
        init,
        initial,
        bitmap: match state.as_slice() {
            [only] if !only.is_indexed() => BitmapLayout::new(&only.tuples),
            _ => None,
        },
        state,
        config: config_candidates,
        config_domains: config,
        config_definitions,
        state_definitions,
        actions,
        checks,
        transitions,
        global_transitions,
        temporal,
        goal,
        // A row of a number may take a value that the number does not hold.
        // A pair of a relation computed by rows may have no bit.
        checked_storage: model.has_values() || !compiler.indexed_rows.is_empty() || storage.packed,
    };
    let layout = TRACE.then(|| crate::witness::Layout {
        integers: compiler
            .integers
            .into_iter()
            .flat_map(Integers::values)
            .collect(),
        sorts: compiler.sorts,
        refined: compiler.refined,
        sparse: compiler.sparse.map(RefCell::into_inner),
        records: compiler.records,
        cases: compiler.cases,
        sequences: compiler.sequences,
        indexed: compiler.indexed,
        indexed_rows: compiler.indexed_rows,
        set_rows: compiler.set_rows,
    });
    Ok((compiled, layout))
}

/// The phase and ends of `low..high`, possibly read in one phase.
fn range_operand(expression: &Expr) -> Option<(Option<Phase>, &Expr, &Expr)> {
    match expression {
        Expr::Range(low, high) => Some((None, low, high)),
        Expr::At(phase, inner) => match inner.as_ref() {
            Expr::Range(low, high) => Some((Some(*phase), low, high)),
            _ => None,
        },
        _ => None,
    }
}

/// The ends of a range, each read in the range's phase.
fn read_ends(expression: &Expr) -> Option<(Int, Int)> {
    let (phase, low, high) = range_operand(expression)?;
    let end = |end: &Expr| match phase {
        Some(phase) => Int::Value(Expr::At(phase, Box::new(end.clone()))),
        None => Int::Value(end.clone()),
    };
    Some((end(low), end(high)))
}

/// `inner in outer` for two ranges: the inner one is empty, or its ends lie
/// between the outer one's.
fn range_inclusion(inner: &Expr, outer: &Expr) -> Option<Formula> {
    let (low, high) = read_ends(inner)?;
    let (least, greatest) = read_ends(outer)?;
    Some(Formula::Implies(
        Box::new(Formula::Ints(
            IntCompare::LessEqual,
            low.clone(),
            high.clone(),
        )),
        Box::new(Formula::And(vec![
            Formula::Ints(IntCompare::LessEqual, least, low),
            Formula::Ints(IntCompare::LessEqual, high, greatest),
        ])),
    ))
}

/// Whether the expression computes exactly one integer, which may lie
/// outside the scope.
fn one_computed_integer(expression: &Expr) -> bool {
    match expression {
        Expr::Literal(_) | Expr::Count(_) | Expr::Length(_) | Expr::Arith(..) | Expr::Sum(..) => {
            true
        }
        Expr::At(_, inner) => one_computed_integer(inner),
        Expr::If(_, yes, no) => one_computed_integer(yes) && one_computed_integer(no),
        _ => false,
    }
}
