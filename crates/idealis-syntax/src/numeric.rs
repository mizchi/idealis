//! Arithmetic is exact for admitted models. The finite enumeration scope
//! bounds inputs to operations; intermediate expressions have their own limit.
use crate::{
    Action, Arith, Error, Expr, Fold, Formula, Int, Limit, Limits, Model, Mult, SetOp, Shape,
    ValueType,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::rc::Rc;

pub(crate) fn validate_predicate(model: &Model, formula: &Formula) -> Result<(), Error> {
    Arithmetic::new(model, i64::MIN..=i64::MAX).formula(formula)
}

pub(crate) fn validate_binding(model: &Model, expression: &Expr) -> Result<(), Error> {
    Arithmetic::new(model, i64::MIN..=i64::MAX).expression(expression)
}

/// The range of one integer expression read outside any binder, where a
/// name ranges over the integer scope; `None` past the `i64` range. A
/// checker whose bound variables stay within the scope can use it to tell
/// whether a value may leave the scope (#267).
pub fn integer_bounds(model: &Model, expression: &Expr) -> Option<(i128, i128)> {
    Arithmetic::new(model, i64::MIN..=i64::MAX)
        .bounds(expression)
        .ok()
}

/// The range of the integers a set expression may hold, read like
/// `integer_bounds`: `Some(None)` when it holds no integer, `None` past the
/// `i64` range. A checker can tell whether a parameter's domain stays in
/// the integer scope with it (#321).
pub fn integer_element_bounds(model: &Model, set: &Expr) -> Option<Option<(i128, i128)>> {
    Arithmetic::new(model, i64::MIN..=i64::MAX)
        .element_bounds(set)
        .ok()
}

/// `integer_element_bounds` for a parameter's domain, where each parameter
/// before it, `(name, sort, domain)`, ranges over its own domain, or else
/// over its sort: a range sort between its ends and any other within the
/// scope (#321).
pub fn parameter_element_bounds(
    model: &Model,
    earlier: &[(&str, &str, Option<&Expr>)],
    domain: &Expr,
) -> Option<Option<(i128, i128)>> {
    let mut arithmetic = Arithmetic::new(model, i64::MIN..=i64::MAX);
    for (name, sort, domain) in earlier {
        let range = match (domain, model.range(sort)) {
            (Some(domain), _) if model.sort_atoms(sort).is_none() => {
                arithmetic.element_bounds(domain).ok()?
            }
            (_, Some(range)) => {
                let (low, _) = arithmetic.bounds(&range.low).ok()?;
                let (_, high) = arithmetic.bounds(&range.high).ok()?;
                Some((low, high))
            }
            _ => None,
        };
        arithmetic.bound.push(((*name).to_owned(), range));
    }
    arithmetic.element_bounds(domain).ok()
}

/// What the names that the folds around an expression bind may hold, for a
/// checker that keeps their steps apart instead of writing them out (#460).
#[derive(Clone, Default)]
pub struct Steps {
    bound: Vec<(String, Option<Range>)>,
    lengths: Vec<(String, Long)>,
}

/// What a value may hold that a fold binds or gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holding {
    /// The integers in it.
    pub integers: Option<(i128, i128)>,
    /// At most how long it is, where it is a sequence.
    pub length: i128,
}

impl Steps {
    fn arithmetic<'a>(&self, model: &'a Model) -> Arithmetic<'a> {
        Arithmetic {
            bound: self.bound.clone(),
            lengths: self.lengths.clone(),
            ..Arithmetic::new(model, i64::MIN..=i64::MAX)
        }
    }

    /// `integer_bounds` of an expression that reads the names.
    pub fn integer_bounds(&self, model: &Model, expression: &Expr) -> Option<(i128, i128)> {
        self.arithmetic(model).bounds(expression).ok()
    }

    /// `fold_steps` of a fold that reads the names.
    pub fn fold_steps(&self, model: &Model, fold: &Fold) -> Option<usize> {
        let steps = self.arithmetic(model).fold_steps(fold).ok()?;
        usize::try_from(steps).ok()
    }

    /// What the body of a fold of single values reads.
    pub fn inside(&self, model: &Model, fold: &Fold) -> Option<Self> {
        let body = self.arithmetic(model).body(fold).ok()?;
        Some(Self {
            bound: body.bound,
            lengths: body.lengths,
        })
    }

    /// What the body of a quantifier, `sum`, `select` or map reads, whose
    /// variable may be outside the scope where its domain is computed (#461).
    pub fn binder(
        &self,
        model: &Model,
        (name, sort): (&str, &str),
        domain: Option<&Expr>,
    ) -> Option<Self> {
        let body = self.arithmetic(model).binder(name, sort, domain).ok()?;
        Some(Self {
            bound: body.bound,
            lengths: body.lengths,
        })
    }

    /// What one of the names holds.
    pub fn name(&self, name: &str) -> Option<Holding> {
        let (_, integers) = self.bound.iter().rev().find(|(own, _)| own == name)?;
        let (_, long) = self.lengths.iter().rev().find(|(own, _)| own == name)?;
        Some(Holding {
            integers: *integers,
            length: long.length,
        })
    }

    /// What a fold of single values gives.
    pub fn result(&self, model: &Model, fold: &Fold) -> Option<Holding> {
        let steps = self.arithmetic(model).steps(fold).ok()?;
        Some(Holding {
            integers: steps.1.values,
            length: steps.1.length.length,
        })
    }
}

/// How many values the binders around an expression draw from their domains,
/// for a checker that bounds its work before it starts (#501).
pub struct Draws<'a>(Arithmetic<'a>);

impl<'a> Draws<'a> {
    pub fn new(model: &'a Model) -> Self {
        Self(Arithmetic {
            trusts_declarations: true,
            ..Arithmetic::new(model, i64::MIN..=i64::MAX)
        })
    }

    /// At most how many values the variable of a quantifier, `sum`, `select`
    /// or map takes from `domain`, where that bounds them, and what its body
    /// reads.
    pub fn binder(&self, (name, sort): (&str, &str), domain: &Expr) -> (Option<u128>, Self) {
        match self.0.drawing(name, sort, domain) {
            Ok((most, inside)) => (u128::try_from(most).ok(), Self(inside)),
            Err(_) => (None, self.unbounded(name)),
        }
    }

    /// What the body of a binder without a domain reads.
    pub fn whole(&self, (name, sort): (&str, &str)) -> Self {
        (self.0.binder(name, sort, None)).map_or_else(|_| self.unbounded(name), Self)
    }

    /// At most how many elements a fold visits, and what its body reads.
    pub fn fold(&self, fold: &Fold) -> (Option<u128>, Self) {
        let steps = self.0.fold_steps(fold).ok();
        let body = (self.0.body(fold)).unwrap_or_else(|_| self.unbounded(&fold.element).0);
        (
            steps.and_then(|steps| u128::try_from(steps).ok()),
            Self(body),
        )
    }

    /// The same names and one of which nothing is known.
    fn unbounded(&self, name: &str) -> Self {
        let mut inside = self.0.clone();
        let length = Long::any(stored_length(inside.model));
        inside.bound.push((name.to_owned(), None));
        inside.lengths.push((name.to_owned(), length));
        Self(inside)
    }
}

/// The integers that an operation may give, whose operands are in two ranges.
pub fn operation_bounds(
    model: &Model,
    op: Arith,
    (a, b): (i128, i128),
    (right, (c, d)): (&Expr, (i128, i128)),
) -> (i128, i128) {
    match op {
        Arith::Add => (a + c, b + d),
        Arith::Sub => (a - d, b - c),
        Arith::Mul => {
            let values = [a * c, a * d, b * c, b * d];
            (*values.iter().min().unwrap(), *values.iter().max().unwrap())
        }
        // A const has no value yet before a config is chosen; any
        // positive divisor moves a quotient toward 0 or -1.
        Arith::Div => match model.divisor(right) {
            Some(k) if k > 0 => (a.div_euclid(k.into()), b.div_euclid(k.into())),
            _ => (a.min(0), b.max(0)),
        },
        Arith::Mod => match model.divisor(right) {
            Some(k) if 0 <= a && b < k.into() => (a, b),
            Some(k) if k > 0 => (0, i128::from(k) - 1),
            _ => (0, (d - 1).max(0)),
        },
    }
}

/// At most how many elements a fold visits, read like `integer_bounds`:
/// an end that reads an accumulator outside the scope, or a sequence longer
/// than its declared maximum, may visit more (#386).
pub fn fold_steps(model: &Model, fold: &Fold) -> Option<usize> {
    let steps = Arithmetic::new(model, i64::MIN..=i64::MAX).fold_steps(fold);
    usize::try_from(steps.ok()?).ok()
}

pub fn validate(model: &Model, limits: RangeInclusive<i64>) -> Result<(), Error> {
    validate_named(model, limits).map_err(|(_, error)| error)
}

/// `validate`, with the name of the declaration that an error is in, unless
/// it is in a fact, in `init` or in the scope.
pub(crate) fn validate_named(
    model: &Model,
    limits: RangeInclusive<i64>,
) -> Result<(), (Option<&str>, Error)> {
    let check = Arithmetic::new(model, limits);
    if let Some((lo, hi)) = model.scope.ints {
        (check.require((i128::from(lo), i128::from(hi)), "integer scope"))
            .map_err(|error| (None, error))?;
    }
    check.model_expressions()
}

/// Every const that divides is fixed to a positive integer (#384), in a
/// model whose consts are pinned. The error names the const.
pub(crate) fn validate_divisors(model: &Model) -> Result<(), (String, Error)> {
    let bad = BadDivisor::default();
    let mut check = Arithmetic::new(model, i64::MIN..=i64::MAX);
    check.divisors = Some(&bad);
    let walked = check.model_expressions();
    if let Some((name, value)) = bad.take() {
        let found = value.map_or_else(
            || "is not fixed by integer literals, consts and arithmetic".to_owned(),
            |value| format!("is {value}"),
        );
        let error = Error::kind(format!(
            "the divisor {name} {found}; / and % need a positive divisor"
        ));
        return Err((name, error));
    }
    walked.map_err(|(name, error)| (name.unwrap_or_default().to_owned(), error))
}

type Range = (i128, i128);

/// What the accumulator of a fold may hold after any of its steps.
#[derive(Clone, PartialEq)]
struct Held {
    /// The integers in the keys of a relation (#440).
    keys: Option<Range>,
    /// The integers in one value, or in the values of a relation or a set.
    values: Option<Range>,
    /// The lengths of the sequences in it.
    length: Long,
    /// The rows of a relation or a set.
    rows: i128,
}

/// At most how long a stored sequence is.
fn stored_length(model: &Model) -> i128 {
    let longest = model.sequences.iter().map(|sequence| sequence.max).max();
    longest.unwrap_or(0) as i128
}

/// At most how long the sequences are that a value is or holds. Those of a
/// set or a relation are the longest in any of its rows.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Long {
    /// The length of the value, where it is a sequence.
    length: i128,
    /// The value of a field, the payload of a case, and under `ITEM` any
    /// item of a sequence. Each has lengths of its own: a step of a fold may
    /// make one field longer for each item in another one.
    parts: BTreeMap<String, Long>,
    /// Every length in a part that `parts` does not name.
    rest: i128,
}

/// The items of a sequence, which no field or case is named.
const ITEM: &str = "[]";

impl Long {
    /// A value of which no more is known than the longest sequence in it.
    fn any(length: i128) -> Self {
        Self {
            length,
            parts: BTreeMap::new(),
            rest: length,
        }
    }

    fn part(&self, name: &str) -> Self {
        (self.parts.get(name).cloned()).unwrap_or_else(|| Self::any(self.rest))
    }

    /// The longer of the two in each place.
    fn or(self, other: Self) -> Self {
        if self == other {
            return self;
        }
        let names: BTreeSet<_> = self.parts.keys().chain(other.parts.keys()).collect();
        let parts = (names.into_iter())
            .map(|name| (name.clone(), self.part(name).or(other.part(name))))
            .collect();
        Self {
            length: self.length.max(other.length),
            parts,
            rest: self.rest.max(other.rest),
        }
    }

    /// The parts of a value, by their names; it has no others.
    fn of(parts: impl IntoIterator<Item = (String, Self)>) -> Self {
        let parts = parts
            .into_iter()
            .filter(|(_, part)| *part != Self::default());
        Self {
            length: 0,
            parts: parts.collect(),
            rest: 0,
        }
    }
}

/// The integers that two ranges have in common.
fn common(left: Option<Range>, right: Option<Range>) -> Option<Range> {
    let ((a, b), (c, d)) = left.zip(right)?;
    (a.max(c) <= b.min(d)).then_some((a.max(c), b.min(d)))
}

/// The smallest range that holds both.
fn hull(a: Option<Range>, b: Option<Range>) -> Option<Range> {
    match (a, b) {
        (Some((a, b)), Some((c, d))) => Some((a.min(c), b.max(d))),
        (one, None) | (None, one) => one,
    }
}

/// More rows than any checker lists.
const MANY: i128 = i64::MAX as i128;

/// Whether a relation surely is the same for every value of a variable.
fn does_not_read(relation: &Expr, variable: &str) -> bool {
    match relation {
        Expr::None => true,
        Expr::Name(name) => name != variable,
        Expr::At(_, inner) | Expr::Closure(inner) | Expr::Keys(inner) | Expr::Field(inner, _) => {
            does_not_read(inner, variable)
        }
        Expr::Binary(_, left, right) => {
            does_not_read(left, variable) && does_not_read(right, variable)
        }
        Expr::Map(own, _, keys, body) => {
            does_not_read(keys, variable) && (own == variable || does_not_read(body, variable))
        }
        _ => false,
    }
}

fn times(a: i128, b: i128) -> i128 {
    a.saturating_mul(b).min(MANY)
}

/// What one variable around a fold may hold: the range in `bound`, the
/// length in `lengths`, and the keys and the rows in `carried`.
type Around = (
    Option<Option<Range>>,
    Option<Long>,
    Option<(Option<Range>, i128)>,
);

/// A fold, by its address, with what each variable that it names may hold.
type Asked = (*const Fold, Vec<Around>);

/// The answers of `Arithmetic::steps`. The range, the length and the rows of
/// one fold are asked for one after another, and again by every step of a
/// fold around it, so without these the work doubles at each level.
#[derive(Default)]
struct Folds {
    /// The names written in each fold.
    names: BTreeMap<*const Fold, Option<Rc<Vec<String>>>>,
    answers: BTreeMap<Asked, Rc<(Held, Held)>>,
}

/// The first const that divides without a positive value, with its value.
type BadDivisor = RefCell<Option<(String, Option<i64>)>>;

/// At most how many rows a relation has, and how many keys and values are in
/// them. The rows of a set are its values, and it has no keys.
#[derive(Clone, Copy)]
struct Extent {
    rows: i128,
    keys: Option<i128>,
    values: i128,
}

impl Extent {
    fn set(values: i128) -> Self {
        Self {
            rows: values,
            keys: None,
            values,
        }
    }

    fn rows(rows: i128, keys: i128, values: i128) -> Self {
        let rows = rows.min(times(keys, values));
        Self {
            rows,
            keys: Some(keys.min(rows)),
            values: values.min(rows),
        }
    }

    /// Two sets or two relations as one.
    fn with(self, other: Self, both: fn(i128, i128) -> i128) -> Self {
        let values = both(self.values, other.values);
        let rows = both(self.rows, other.rows);
        match (self.keys, other.keys) {
            (None, None) => Self::set(values),
            // `none` has no columns.
            (keys, others) => {
                Self::rows(rows, both(keys.unwrap_or(0), others.unwrap_or(0)), values)
            }
        }
    }

    /// The rows of one that end where those of the other start.
    fn join(self, other: Self) -> Self {
        let rows = times(self.rows, other.rows);
        match (self.keys, other.keys) {
            (Some(keys), Some(_)) => Self::rows(rows, keys, other.values),
            (Some(keys), None) => Self::set(rows.min(keys)),
            (None, Some(_)) => Self::set(rows.min(other.values)),
            (None, None) => Self::set(rows),
        }
    }
}

#[derive(Clone)]
struct Arithmetic<'a> {
    model: &'a Model,
    limits: RangeInclusive<i64>,
    /// Variables bound by an explicit domain, innermost last, with the
    /// range of the integers in that domain's elements (the elements, or
    /// the fields and payloads of values). `None` is a variable that
    /// ranges over the scope and hides an outer one of the same name.
    bound: Vec<(String, Option<Range>)>,
    /// The same variables, with the lengths of the sequences each may hold.
    /// Only a fold's accumulator outgrows a stored sequence (#386).
    lengths: Vec<(String, Long)>,
    /// The relations and sets that the folds around the expression carry
    /// (#440), with the integers in their keys, and the most rows of each. The
    /// integers in their values are in `bound`.
    carried: Vec<(String, Option<Range>, Extent)>,
    /// Where `validate_divisors` collects its finding; the other walks run
    /// before a config pins the consts and do not look.
    divisors: Option<&'a BadDivisor>,
    /// Whether a `one` or `lone` declaration bounds what is read from it. An
    /// update may break it, so this estimates work, and proves nothing.
    trusts_declarations: bool,
    folds: Rc<RefCell<Folds>>,
}

impl<'a> Arithmetic<'a> {
    fn new(model: &'a Model, limits: RangeInclusive<i64>) -> Self {
        Self {
            model,
            limits,
            bound: Vec::new(),
            lengths: Vec::new(),
            carried: Vec::new(),
            divisors: None,
            trusts_declarations: false,
            folds: Rc::default(),
        }
    }

    /// Every expression of the model. An error comes with the name of the
    /// property or behavior it is in.
    fn model_expressions(&self) -> Result<(), (Option<&'a str>, Error)> {
        let model = self.model;
        let unnamed = model.facts.iter().chain(&model.init);
        let checks = (model.checks.iter())
            .flat_map(|check| check.formulas().map(move |formula| (&check.name, formula)));
        let temporal = model.temporal.iter().flat_map(|check| {
            std::iter::once(&check.formula)
                .chain(&check.trigger)
                .chain(check.until.as_ref().map(|until| &until.hold))
                .map(move |formula| (&check.name, formula))
        });
        let transitions = (model.transitions.iter()).flat_map(|check| {
            check
                .formulas
                .iter()
                .map(move |formula| (&check.name, formula))
        });
        let named = checks.chain(temporal).chain(transitions);
        for (name, formula) in (unnamed.map(|formula| (None, formula)))
            .chain(named.map(|(name, formula)| (Some(name.as_str()), formula)))
        {
            self.formula(formula).map_err(|error| (name, error))?;
        }
        for action in &model.actions {
            self.action(action)
                .map_err(|error| (Some(action.name.as_str()), error))?;
        }
        Ok(())
    }

    fn action(&self, action: &Action) -> Result<(), Error> {
        for domain in action.domains.values() {
            self.expression(domain)?;
        }
        for guard in &action.guards {
            self.formula(guard)?;
        }
        for (_, value) in &action.assignments {
            self.expression(value)?;
        }
        if let Some(result) = &action.result {
            self.expression(&result.value)?;
        }
        Ok(())
    }

    /// The check of a binder's body. The fallback scope does not bound a
    /// variable drawn from an explicit domain such as `{9223372036854775807}`,
    /// whose elements the reference evaluator binds as written.
    fn binder(&self, name: &str, sort: &str, domain: Option<&Expr>) -> Result<Self, Error> {
        let length = domain.map_or_else(|| self.stored_lengths(sort), |set| self.lengths_in(set));
        self.bind(name, sort, domain, length)
    }

    /// `binder` where the sequences in the variable have the lengths `length`.
    fn bind(
        &self,
        name: &str,
        sort: &str,
        domain: Option<&Expr>,
        length: Long,
    ) -> Result<Self, Error> {
        let range = match domain {
            // A record of atoms holds no integer (#385), unless one of them is
            // of a range sort, which a computed record may leave (#461).
            Some(domain)
                if self.model.sort_atoms(sort).is_none()
                    && (!self.model.is_finite_record(sort) || self.model.holds_range(sort)) =>
            {
                self.element_bounds(domain)?
            }
            _ => None,
        };
        let mut inside = self.clone();
        inside.bound.push((name.to_owned(), range));
        inside.lengths.push((name.to_owned(), length));
        Ok(inside)
    }

    /// `binder` with at most how many values the variable takes.
    fn drawing(&self, name: &str, sort: &str, domain: &Expr) -> Result<(i128, Self), Error> {
        let (drawn, length) = self.drawn(domain);
        let inside = self.bind(name, sort, Some(domain), length.clone())?;
        let (_, range) = inside.bound.last().expect("the variable");
        let mut every = self.most(sort, *range, &length);
        if self.model.sort_atoms(sort).is_none() && self.is_stored(domain) {
            every = every.min(self.value_count(sort));
        }
        Ok((drawn.min(every), inside))
    }

    /// The range of the integers a set expression may hold, as elements or
    /// inside value elements; `None` when it holds none.
    fn element_bounds(&self, domain: &Expr) -> Result<Option<Range>, Error> {
        Ok(match domain {
            Expr::None => None,
            Expr::At(_, inner)
            | Expr::Select(_, _, Some(inner), _)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner) => self.element_bounds(inner)?,
            Expr::Range(low, high) => {
                let ((low, _), (_, high)) = (self.bounds(low)?, self.bounds(high)?);
                (low <= high).then_some((low, high))
            }
            Expr::SetLiteral(items) => {
                let mut range = None;
                for item in items {
                    range = hull(range, Some(self.bounds(item)?));
                }
                range
            }
            Expr::If(_, yes, no) => hull(self.element_bounds(yes)?, self.element_bounds(no)?),
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                hull(self.element_bounds(left)?, self.element_bounds(right)?)
            }
            Expr::Binary(SetOp::Difference | SetOp::SetDifference, left, _) => {
                self.element_bounds(left)?
            }
            Expr::Binary(SetOp::Intersection, left, right) => {
                common(self.element_bounds(left)?, self.element_bounds(right)?)
            }
            Expr::Record(_, items) | Expr::Sequence(_, items) => {
                let mut range = None;
                for item in items {
                    range = hull(range, self.element_bounds(item)?);
                }
                range
            }
            Expr::Variant(_, payload) => match payload {
                Some(payload) => self.element_bounds(payload)?,
                None => None,
            },
            Expr::Fold(fold) => self.steps(fold)?.1.values,
            Expr::Keys(relation) if self.carries(relation) => {
                self.columns(relation, (true, false))?.0
            }
            Expr::ReachableFrom(roots, rows) => hull(
                self.element_bounds(roots)?,
                self.columns(rows, (false, true))?.1,
            ),
            // The items of a computed sequence are not bound by the scope.
            Expr::Elements(seq)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => self.element_bounds(seq)?,
            Expr::Append(seq, item) => hull(self.element_bounds(seq)?, self.element_bounds(item)?),
            // One integer, a value that a record written here holds, or a
            // stored set whose integers are in the scope.
            _ => match self.projected(domain) {
                part if std::ptr::eq(part, domain) => Some(self.bounds(domain)?),
                part => self.element_bounds(part)?,
            },
        })
    }

    /// What a fold and the variables around it are known by in `folds`. The
    /// expressions that one `Arithmetic` reads stay where they are. `None`
    /// is a fold that nests too deeply to list its names.
    fn asked(&self, fold: &Fold) -> Option<Asked> {
        let names = (self.folds.borrow_mut().names)
            .entry(fold)
            .or_insert_with(|| {
                let names = crate::syntax::names_of(fold)?;
                Some(Rc::new(names.into_iter().collect()))
            })
            .clone()?;
        let around = names.iter().map(|name| {
            (
                (self.bound.iter().rev())
                    .find(|(bound, _)| bound == name)
                    .map(|(_, range)| *range),
                (self.lengths.iter().rev())
                    .find(|(bound, _)| bound == name)
                    .map(|(_, length)| length.clone()),
                (self.carried.iter().rev())
                    .find(|(bound, ..)| bound == name)
                    .map(|(_, keys, extent)| (*keys, extent.rows)),
            )
        });
        Some((fold, around.collect()))
    }

    /// The check of a fold's body, without `acc`.
    fn visiting(&self, fold: &Fold) -> Result<Self, Error> {
        let item = match fold.ends(self.model) {
            Some(_) => Long::default(),
            None => self.lengths_in(&fold.domain).part(ITEM),
        };
        self.bind(&fold.element, &fold.element_sort, Some(&fold.domain), item)
    }

    /// The check of a fold's body, with `acc` as the steps before the last
    /// give it (#386).
    fn body(&self, fold: &Fold) -> Result<Self, Error> {
        let outer = self.visiting(fold)?;
        Ok(outer.holding(fold, &self.steps(fold)?.0))
    }

    /// What `acc` may hold before the last step of a fold, and after any
    /// step (#386).
    fn steps(&self, fold: &Fold) -> Result<Rc<(Held, Held)>, Error> {
        let asked = self.asked(fold);
        if let Some(asked) = &asked
            && let Some(answer) = self.folds.borrow().answers.get(asked)
        {
            return Ok(Rc::clone(answer));
        }
        let outer = self.visiting(fold)?;
        let steps = self.fold_steps(fold)?;
        let most = self.model.limits.get(Limit::Fold);
        if steps > most as i128 {
            return Err(Error::kind(format!(
                "fold may visit more than {most} elements{}",
                Limits::allowing(Limit::Fold, steps as u128)
            )));
        }
        let mut held = self.held(fold, &fold.init)?;
        let mut before = held.clone();
        // The last step reads what the steps before it may give.
        for _ in 0..steps {
            before = held.clone();
            let next = outer.holding(fold, &held).held(fold, &fold.body)?;
            let next = Held {
                keys: hull(held.keys, next.keys),
                values: hull(held.values, next.values),
                length: held.length.clone().or(next.length),
                rows: held.rows.max(next.rows),
            };
            if next == held {
                break;
            }
            held = next;
        }
        let answer = Rc::new((before, held));
        if let Some(asked) = asked {
            (self.folds.borrow_mut().answers).insert(asked, Rc::clone(&answer));
        }
        Ok(answer)
    }

    /// The check of a fold's body where its accumulator holds `held`.
    fn holding(&self, fold: &Fold, held: &Held) -> Self {
        let name = &fold.accumulator;
        let mut step = self.clone();
        step.bound.push((name.clone(), held.values));
        step.lengths.push((name.clone(), held.length.clone()));
        if fold.carries_rows().is_some() {
            let extent = self.accumulated(fold, held);
            step.carried.push((name.clone(), held.keys, extent));
        }
        step
    }

    /// What `value` gives the accumulator of `fold`.
    fn held(&self, fold: &Fold, value: &Expr) -> Result<Held, Error> {
        // Only a sort with integers in it has a range, and a model without
        // them has no scope to read one from.
        let integers = |sort: &str| sort.is_empty() || !self.integer_sorts(sort).is_empty();
        let length = self.lengths_in(value);
        let Some(shape) = fold.carries_rows() else {
            let values = if integers(&fold.accumulator_sort) {
                self.element_bounds(value)?
            } else {
                None
            };
            return Ok(Held {
                keys: None,
                values,
                length,
                rows: 1,
            });
        };
        let (from, to) = match shape {
            Shape::Unary { sig, .. } => (None, sig),
            Shape::Binary { from, to, .. } => (Some(from), to),
        };
        let wanted = (from.is_some_and(|from| integers(from)), integers(to));
        let (keys, values) = self.columns(value, wanted)?;
        let one_each = matches!(
            shape,
            Shape::Binary {
                mult: Mult::One | Mult::Lone,
                ..
            }
        );
        let each = if one_each {
            1
        } else {
            self.most(to, values, &length)
        };
        let most = from.map_or(1, |from| self.most(from, keys, &length));
        Ok(Held {
            keys,
            values,
            length,
            rows: self.cardinality_bound(value).min(times(most, each)),
        })
    }

    /// The sorts of the integers that the values of a sort are made of.
    fn integer_sorts<'s>(&'s self, sort: &'s str) -> BTreeSet<&'s str> {
        let (mut found, mut seen) = (BTreeSet::new(), BTreeSet::new());
        let mut pending = vec![sort];
        while let Some(sort) = pending.pop() {
            if self.model.is_integer_sort(sort) {
                found.insert(sort);
            } else if seen.insert(sort)
                && let Some(ty) = self.model.value_type(sort)
            {
                pending.extend(ty.children());
            }
        }
        found
    }

    /// The range of the integers in the stored values of a sort.
    fn stored(&self, sort: &str) -> Option<Range> {
        (self.integer_sorts(sort).into_iter())
            .filter_map(|sort| self.model.range_bounds(sort).or(self.model.scope.ints))
            .map(|(low, high)| Some((low.into(), high.into())))
            .fold(None, hull)
    }

    /// At most how many values a sort has whose integers are in `range` and
    /// whose sequences are no longer than `long`.
    fn most(&self, sort: &str, range: Option<Range>, long: &Long) -> i128 {
        if self.model.is_integer_sort(sort) {
            return range.map_or(0, |(low, high)| (high - low + 1).min(MANY));
        }
        if let Some(atoms) = self.model.sort_atoms(sort) {
            return atoms.len() as i128;
        }
        let part = |name: &str, sort: &str| self.most(sort, range, &long.part(name));
        match self.model.value_type(sort) {
            None => MANY,
            Some(ValueType::Record(record)) => {
                let fields = record.fields.iter();
                fields.fold(1, |most, (field, sort)| times(most, part(field, sort)))
            }
            Some(ValueType::Variant(variant)) => (variant.cases.iter())
                .map(|case| {
                    let payload = case.payload.as_ref();
                    payload.map_or(1, |payload| part(&case.tag, payload))
                })
                .fold(0, i128::saturating_add)
                .min(MANY),
            // One of each length, or more than twice as many with each item.
            Some(ValueType::Sequence(sequence)) => match part(ITEM, &sequence.element) {
                0 => 1,
                1 => long.length.saturating_add(1).min(MANY),
                items => {
                    let (mut most, mut longest) = (1, 1);
                    for _ in 0..long.length.min(64) {
                        longest = times(longest, items);
                        most = longest.saturating_add(most).min(MANY);
                    }
                    most
                }
            },
        }
    }

    /// Whether a relation or a set is, or is built from, what a fold carries
    /// or a map or a product gathers: its integers may be outside the scope
    /// (#440, #467, #469).
    fn carries(&self, relation: &Expr) -> bool {
        match relation {
            Expr::Name(name) => self.carried.iter().any(|(carried, ..)| carried == name),
            Expr::Fold(fold) => fold.carries_rows().is_some(),
            Expr::Map(..) | Expr::Binary(SetOp::Product, ..) => true,
            Expr::At(_, inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Field(inner, _) => self.carries(inner),
            Expr::If(_, left, right)
            | Expr::Binary(_, left, right)
            | Expr::ReachableFrom(left, right) => self.carries(left) || self.carries(right),
            _ => false,
        }
    }

    /// Whether a relation gives the keys of `relation.set`, whose integers may
    /// be outside the scope.
    fn carries_keys(&self, relation: &Expr, values: &Expr) -> bool {
        self.carries(relation) && self.has_rows(relation) && !self.has_rows(values)
    }

    /// Whether an expression gives rows from a key to a value, and no set.
    fn has_rows(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Name(name) => match self.carried.iter().rev().find(|(own, ..)| own == name) {
                Some((.., extent)) => extent.keys.is_some(),
                None => (self.model.relation(name))
                    .is_some_and(|own| matches!(own.shape, Shape::Binary { .. })),
            },
            Expr::Fold(fold) => matches!(fold.carries_rows(), Some(Shape::Binary { .. })),
            Expr::Map(..)
            | Expr::Closure(_)
            | Expr::Binary(SetOp::Product | SetOp::Override | SetOp::WithoutKeys, ..) => true,
            Expr::At(_, inner) | Expr::Field(inner, _) => self.has_rows(inner),
            Expr::Binary(SetOp::Join, left, right) => self.has_rows(left) && self.has_rows(right),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.has_rows(left) || self.has_rows(right)
            }
            _ => false,
        }
    }

    /// The range of the integers in the keys of a relation, and in its
    /// values: those of a set are its elements. `wanted` says which of the
    /// two hold integers; the other is not read.
    fn columns(
        &self,
        relation: &Expr,
        wanted: (bool, bool),
    ) -> Result<(Option<Range>, Option<Range>), Error> {
        let both = |left: &Expr, right: &Expr| {
            let (left, right) = (self.columns(left, wanted)?, self.columns(right, wanted)?);
            Ok::<_, Error>((hull(left.0, right.0), hull(left.1, right.1)))
        };
        let read = |wanted: bool, value: &Expr| {
            if wanted {
                self.element_bounds(value)
            } else {
                Ok(None)
            }
        };
        Ok(match relation {
            Expr::None => (None, None),
            Expr::Name(name) => {
                if let Some((_, keys, ..)) =
                    (self.carried.iter().rev()).find(|(carried, ..)| carried == name)
                {
                    (*keys, self.bound_range(relation))
                } else if let Some(Shape::Binary { from, to, .. }) =
                    self.model.relation(name).map(|relation| &relation.shape)
                {
                    (self.stored(from), self.stored(to))
                } else {
                    (None, read(wanted.1, relation)?)
                }
            }
            Expr::At(_, inner) => self.columns(inner, wanted)?,
            Expr::Field(inner, _) if self.has_rows(inner) => self.columns(inner, wanted)?,
            Expr::If(_, left, right)
            | Expr::Binary(SetOp::Union | SetOp::SetUnion | SetOp::Override, left, right) => {
                both(left, right)?
            }
            Expr::Binary(SetOp::Intersection, left, right) => {
                let (left, right) = (self.columns(left, wanted)?, self.columns(right, wanted)?);
                (common(left.0, right.0), common(left.1, right.1))
            }
            Expr::Binary(
                SetOp::WithoutKeys | SetOp::Difference | SetOp::SetDifference,
                left,
                _,
            ) => self.columns(left, wanted)?,
            Expr::Binary(SetOp::Product, keys, values) => {
                (read(wanted.0, keys)?, read(wanted.1, values)?)
            }
            // `relation.set` is a set of keys.
            Expr::Binary(SetOp::Join, left, right)
                if self.has_rows(left) && !self.has_rows(right) =>
            {
                (None, self.columns(left, (wanted.1, false))?.0)
            }
            Expr::Binary(SetOp::Join, left, right) => (
                self.columns(left, (wanted.0, false))?.0,
                self.columns(right, (false, wanted.1))?.1,
            ),
            Expr::Map(name, sort, keys, body) => {
                let inside = self.binder(name, sort, Some(keys))?;
                let keys = inside.bound.last().and_then(|(_, range)| *range);
                let (_, values) = inside.columns(body, (false, wanted.1))?;
                (keys.filter(|_| wanted.0), values)
            }
            Expr::Closure(edges) => {
                let (from, to) = self.columns(edges, wanted)?;
                (hull(from, to), hull(from, to))
            }
            Expr::Fold(fold) if fold.carries_rows().is_some() => {
                let held = &self.steps(fold)?.1;
                (held.keys, held.values)
            }
            set => (None, read(wanted.1, set)?),
        })
    }

    /// At most how many elements a fold visits.
    fn fold_steps(&self, fold: &Fold) -> Result<i128, Error> {
        match fold.ends(self.model) {
            Some((low, high)) => self.range_size(low, high),
            None => Ok(self.length_bound(&fold.domain)),
        }
    }

    /// The range of a bound variable, or of a field, payload or item read
    /// from one.
    fn bound_range(&self, expression: &Expr) -> Option<Range> {
        match expression {
            Expr::Name(name) => self
                .bound
                .iter()
                .rev()
                .find(|(bound, _)| bound == name)
                .and_then(|(_, range)| *range),
            Expr::Field(receiver, _)
            | Expr::Payload(receiver, _)
            | Expr::Index(receiver, _)
            | Expr::At(_, receiver) => self.bound_range(receiver),
            _ => None,
        }
    }

    /// At most how many values a set expression holds, without a look at how
    /// many its sort has, and the lengths of the sequences in them. Computed
    /// values may be outside the scope, or longer than their sort allows.
    fn drawn(&self, domain: &Expr) -> (i128, Long) {
        let both = |left: &Expr, right: &Expr| {
            let ((l, left), (r, right)) = (self.drawn(left), self.drawn(right));
            (l, r, left.or(right))
        };
        match domain {
            Expr::At(_, inner) | Expr::Select(_, _, Some(inner), _) => self.drawn(inner),
            Expr::SetLiteral(items) => (items.len() as i128, self.any_of(items)),
            Expr::If(_, yes, no) => {
                let (yes, no, lengths) = both(yes, no);
                (yes.max(no), lengths)
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                let (left, right, lengths) = both(left, right);
                (left.saturating_add(right), lengths)
            }
            Expr::Binary(SetOp::Difference | SetOp::SetDifference, left, _) => self.drawn(left),
            Expr::Binary(SetOp::Intersection, left, right) => {
                let (left, right, lengths) = both(left, right);
                (left.min(right), lengths)
            }
            Expr::Elements(seq) => {
                let seq = self.lengths_in(seq);
                (seq.length, seq.part(ITEM))
            }
            // Each value has one field.
            Expr::Field(receiver, field) if !self.carries(receiver) => {
                let (most, lengths) = self.drawn(receiver);
                (most, lengths.part(field))
            }
            _ => (self.gathered(domain), self.lengths_in(domain)),
        }
    }

    /// `drawn` of an expression that is not made of other sets.
    fn gathered(&self, domain: &Expr) -> i128 {
        match domain {
            Expr::None => 0,
            Expr::Range(low, high) => self.range_size(low, high).unwrap_or(MANY),
            set if self.carries(set) => self.cardinality_bound(set),
            Expr::Name(name) if self.is_one_value(name) => 1,
            Expr::Name(_) | Expr::Binary(SetOp::Join, ..) if self.is_declared_one(domain) => 1,
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Extremum(..)
            | Expr::Choose(..)
            | Expr::Sum(..)
            | Expr::Fold(_)
            | Expr::Length(_)
            | Expr::Record(..)
            | Expr::Variant(..)
            | Expr::Sequence(..)
            | Expr::Append(..)
            | Expr::Tail(_)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..)
            | Expr::Index(..)
            | Expr::Payload(..) => 1,
            _ => MANY,
        }
    }

    /// Whether an expression reads one value by its declaration, where those
    /// are trusted: a `one` or `lone` variable, or a row of one key.
    fn is_declared_one(&self, expression: &Expr) -> bool {
        let one = |mult: &Mult| self.trusts_declarations && matches!(mult, Mult::One | Mult::Lone);
        match expression {
            Expr::At(_, inner) => self.is_declared_one(inner),
            Expr::Name(name) => match self.model.relation(name).map(|own| &own.shape) {
                Some(Shape::Unary { mult, .. }) => one(mult),
                Some(Shape::Binary { .. }) => false,
                None => self.is_one_value(name),
            },
            Expr::Binary(SetOp::Join, key, relation) => {
                let mut relation = &**relation;
                while let Expr::At(_, inner) = relation {
                    relation = inner;
                }
                let Expr::Name(name) = relation else {
                    return false;
                };
                match self.model.relation(name).map(|own| &own.shape) {
                    Some(Shape::Binary { mult, .. }) => one(mult) && self.is_declared_one(key),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether every value of an expression is one that a state or a config
    /// stores, or any of its sort, so none is outside the scope.
    fn is_stored(&self, expression: &Expr) -> bool {
        match expression {
            Expr::None | Expr::Select(_, _, None, _) => true,
            Expr::Name(name) => {
                !self.bound.iter().any(|(bound, _)| bound == name)
                    && !self.carried.iter().any(|(carried, ..)| carried == name)
            }
            Expr::At(_, inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::Elements(inner)
            | Expr::Index(inner, _)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::Select(_, _, Some(inner), _)
            | Expr::Choose(_, _, inner)
            | Expr::Binary(SetOp::Difference | SetOp::SetDifference, inner, _) => {
                self.is_stored(inner)
            }
            Expr::Binary(SetOp::Join, key, relation)
                if self.has_rows(relation) && !self.has_rows(key) =>
            {
                self.is_stored(relation)
            }
            Expr::If(_, left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Binary(
                SetOp::Union
                | SetOp::SetUnion
                | SetOp::Intersection
                | SetOp::Override
                | SetOp::WithoutKeys
                | SetOp::Join,
                left,
                right,
            ) => self.is_stored(left) && self.is_stored(right),
            _ => false,
        }
    }

    fn require(&self, (min, max): Range, subject: &str) -> Result<(), Error> {
        if min < i128::from(*self.limits.start()) || max > i128::from(*self.limits.end()) {
            return Err(Error::kind(format!(
                "{subject} may exceed the supported integer range {}..={}",
                self.limits.start(),
                self.limits.end()
            )));
        }
        Ok(())
    }

    /// A projection from a record literal can read an intermediate value
    /// that is not materialized in a state and is therefore not scope-bound.
    fn projected<'e>(&self, expression: &'e Expr) -> &'e Expr {
        if let Expr::At(_, inner) = expression {
            return self.projected(inner);
        }
        if let Expr::Field(receiver, field) = expression
            && let Expr::Record(name, fields) = self.projected(receiver)
            && let Some(record) = self.model.record(name)
            && let Some(index) = record.field_index(field)
        {
            return self.projected(&fields[index]);
        }
        expression
    }

    /// At most how many elements a set holds, or how many rows a relation.
    fn cardinality_bound(&self, expression: &Expr) -> i128 {
        self.extent(expression).rows.min(MANY)
    }

    /// The most that the sorts of its columns and its parts let a set or a
    /// relation hold.
    fn extent(&self, expression: &Expr) -> Extent {
        let of = |inner: &Expr| self.extent(inner);
        match expression {
            Expr::None => Extent::set(0),
            Expr::Name(name) => self.named(name),
            // Each value has one field.
            Expr::At(_, inner)
            | Expr::Field(inner, _)
            | Expr::Select(_, _, Some(inner), _)
            | Expr::Binary(
                SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys,
                inner,
                _,
            ) => of(inner),
            Expr::Keys(relation) => {
                let relation = of(relation);
                Extent::set(relation.keys.unwrap_or(relation.rows))
            }
            Expr::If(_, yes, no) => of(yes).with(of(no), i128::max),
            Expr::Binary(SetOp::Union | SetOp::SetUnion | SetOp::Override, left, right) => {
                of(left).with(of(right), i128::saturating_add)
            }
            Expr::Binary(SetOp::Intersection, left, right) => of(left).with(of(right), i128::min),
            Expr::Binary(SetOp::Product, keys, values) => {
                let (keys, values) = (of(keys).rows, of(values).rows);
                Extent::rows(times(keys, values), keys, values)
            }
            Expr::Binary(SetOp::Join, left, right) => of(left).join(of(right)),
            Expr::Binary(SetOp::Multiply | SetOp::Divide | SetOp::Remainder, ..) => {
                unreachable!("rewritten by the type checker")
            }
            Expr::Closure(edges) => {
                let edges = of(edges);
                let keys = edges.keys.unwrap_or(edges.rows);
                Extent::rows(MANY, keys, edges.values)
            }
            Expr::ReachableFrom(roots, edges) => {
                Extent::set(of(roots).values.saturating_add(of(edges).values))
            }
            Expr::Select(_, sort, None, _) => Extent::set(self.stored_count(sort)),
            // Each key of the domain has at most the body's rows.
            Expr::Map(name, _, domain, body) => {
                let keys = of(domain).values;
                let (each, values) = match &**body {
                    body if does_not_read(body, name) => {
                        let body = of(body);
                        (body.rows, body.values)
                    }
                    // The rows that every key reads are the same.
                    Expr::Binary(SetOp::Join, key, read) if does_not_read(read, name) => {
                        let read = of(read);
                        let values = read.keys.map_or(MANY, |_| read.values);
                        (of(key).join(read).rows, values)
                    }
                    body => (of(body).rows, MANY),
                };
                Extent::rows(times(keys, each), keys, values)
            }
            Expr::Elements(seq) => Extent::set(self.length_bound(seq)),
            Expr::SetLiteral(items) => Extent::set(items.len() as i128),
            Expr::Range(low, high) => Extent::set(self.range_size(low, high).unwrap_or(MANY)),
            // A fold that is refused is refused where it is checked.
            Expr::Fold(fold) => match self.steps(fold) {
                Ok(steps) => self.accumulated(fold, &steps.1),
                Err(_) if self.has_rows(expression) => Extent::rows(MANY, MANY, MANY),
                Err(_) => Extent::set(MANY),
            },
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Extremum(..)
            | Expr::Choose(..)
            | Expr::Sum(..)
            | Expr::Record(..)
            | Expr::Sequence(..)
            | Expr::Append(..)
            | Expr::Tail(_)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..)
            | Expr::Length(_)
            | Expr::Index(..)
            | Expr::Variant(..)
            | Expr::Payload(..) => Extent::set(1),
        }
    }

    /// `extent` of a name: what a fold carries, a relation, one value or a
    /// sort. No property reads a state that breaks a declaration.
    fn named(&self, name: &str) -> Extent {
        let mut carried = self.carried.iter().rev();
        if let Some((.., extent)) = carried.find(|(own, ..)| own == name) {
            return *extent;
        }
        let one = |mult: &Mult| matches!(mult, Mult::One | Mult::Lone);
        match self.model.relation(name).map(|relation| &relation.shape) {
            Some(Shape::Unary { mult, .. }) if one(mult) => Extent::set(1),
            Some(Shape::Unary { sig, .. }) => Extent::set(self.stored_count(sig)),
            Some(Shape::Binary { from, to, mult, .. }) => {
                let (keys, values) = (self.stored_count(from), self.stored_count(to));
                let rows = if one(mult) { keys } else { times(keys, values) };
                Extent::rows(rows, keys, values)
            }
            None if self.is_one_value(name) => Extent::set(1),
            None => Extent::set(self.stored_count(name)),
        }
    }

    /// `extent` of what a fold has accumulated.
    fn accumulated(&self, fold: &Fold, held: &Held) -> Extent {
        match fold.carries_rows() {
            Some(Shape::Binary { from, to, .. }) => Extent::rows(
                held.rows,
                self.most(from, held.keys, &held.length),
                self.most(to, held.values, &held.length),
            ),
            _ => Extent::set(held.rows),
        }
    }

    /// How many values a sort gives a variable or a column of a relation.
    fn stored_count(&self, sort: &str) -> i128 {
        self.most(sort, self.stored(sort), &self.stored_lengths(sort))
    }

    /// Whether a name is an argument, a bound variable, a member or a const,
    /// and no relation or sort.
    fn is_one_value(&self, name: &str) -> bool {
        self.model.relation(name).is_none()
            && self.model.sort_atoms(name).is_none()
            && !self.model.is_integer_sort(name)
            && !self.model.is_value(name)
    }

    /// How many values a value or integer sort has in the scope (#242).
    fn value_count(&self, sort: &str) -> i128 {
        if let (true, Some((low, high))) =
            (crate::syntax::numeric_sort(sort), self.model.scope.ints)
        {
            let low = if sort == crate::NAT { low.max(0) } else { low };
            return (i128::from(high) - i128::from(low) + 1).max(0);
        }
        if let Some((low, high)) = self.model.range_bounds(sort) {
            return (i128::from(high) - i128::from(low) + 1).max(0);
        }
        self.model
            .value_domains()
            .ok()
            .and_then(|domains| {
                domains
                    .iter()
                    .find(|domain| domain.kind.name() == sort)
                    .map(|domain| domain.size as i128)
            })
            .unwrap_or(crate::syntax::atoms(self.model) as i128)
    }

    /// At most how many integers `low..high` holds (#267).
    fn range_size(&self, low: &Expr, high: &Expr) -> Result<i128, Error> {
        let ((low, _), (_, high)) = (self.bounds(low)?, self.bounds(high)?);
        Ok((high - low + 1).max(0))
    }

    fn length_bound(&self, expr: &Expr) -> i128 {
        self.lengths_in(expr).length
    }

    /// The lengths of the sequences in the stored values of a sort.
    fn stored_lengths(&self, sort: &str) -> Long {
        match self.model.value_type(sort) {
            None => Long::default(),
            Some(ValueType::Sequence(sequence)) => Long {
                length: sequence.max as i128,
                ..Long::of([(ITEM.to_owned(), self.stored_lengths(&sequence.element))])
            },
            Some(ValueType::Record(record)) => Long::of(
                (record.fields.iter())
                    .map(|(field, sort)| (field.clone(), self.stored_lengths(sort))),
            ),
            Some(ValueType::Variant(variant)) => {
                Long::of(variant.cases.iter().filter_map(|case| {
                    let payload = case.payload.as_ref()?;
                    Some((case.tag.clone(), self.stored_lengths(payload)))
                }))
            }
        }
    }

    /// The lengths of the sequences that the value of `expr` is or holds.
    fn lengths_in(&self, expr: &Expr) -> Long {
        let unknown = || Long::any(stored_length(self.model));
        match self.projected(expr) {
            Expr::Name(name) => {
                if let Some((_, length)) =
                    (self.lengths.iter().rev()).find(|(bound, _)| bound == name)
                {
                    return length.clone();
                }
                match self.model.relation(name).map(|relation| &relation.shape) {
                    Some(Shape::Unary { sig, .. }) => self.stored_lengths(sig),
                    Some(Shape::Binary { from, to, .. }) => {
                        self.stored_lengths(from).or(self.stored_lengths(to))
                    }
                    None => unknown(),
                }
            }
            Expr::None
            | Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Length(_)
            | Expr::Range(..)
            | Expr::Variant(_, None) => Long::default(),
            Expr::Sequence(_, items) => Long {
                length: items.len() as i128,
                ..Long::of([(ITEM.to_owned(), self.any_of(items))])
            },
            Expr::Append(seq, item) => {
                let mut long = self.lengths_in(seq);
                long.length += 1;
                long.or(Long::of([(ITEM.to_owned(), self.lengths_in(item))]))
            }
            Expr::Tail(seq) => {
                let mut long = self.lengths_in(seq);
                long.length = (long.length - 1).max(0);
                long
            }
            // A count that is refused is refused where it is checked.
            Expr::Take(seq, count) => {
                let mut long = self.lengths_in(seq);
                let most = self
                    .bounds(count)
                    .map_or(i128::MAX, |(_, most)| most.max(0));
                long.length = long.length.min(most);
                long
            }
            Expr::Index(seq, _) | Expr::Elements(seq) => self.lengths_in(seq).part(ITEM),
            // A fold that is refused is refused where it is checked.
            Expr::Fold(fold) => {
                (self.steps(fold)).map_or_else(|_| unknown(), |s| s.1.length.clone())
            }
            Expr::Record(name, fields) => match self.model.record(name) {
                Some(record) => Long::of(
                    (record.fields.iter().zip(fields))
                        .map(|((field, _), value)| (field.clone(), self.lengths_in(value))),
                ),
                None => unknown(),
            },
            Expr::Variant(case, Some(payload)) => {
                Long::of([(case.clone(), self.lengths_in(payload))])
            }
            Expr::Field(inner, part) | Expr::Payload(inner, part) => {
                self.lengths_in(inner).part(part)
            }
            Expr::SetLiteral(items) => self.any_of(items),
            Expr::At(_, inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Extremum(_, inner)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::Choose(_, _, inner)
            | Expr::Select(_, _, Some(inner), _) => self.lengths_in(inner),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.lengths_in(left).or(self.lengths_in(right))
            }
            Expr::Map(name, sort, keys, body) => {
                let each = self.binder(name, sort, Some(keys));
                let values = each.map_or_else(|_| unknown(), |each| each.lengths_in(body));
                self.lengths_in(keys).or(values)
            }
            Expr::Select(_, sort, None, _) => self.stored_lengths(sort),
            _ => unknown(),
        }
    }

    fn any_of(&self, items: &[Expr]) -> Long {
        let lengths = items.iter().map(|item| self.lengths_in(item));
        lengths.reduce(Long::or).unwrap_or_default()
    }

    fn bounds(&self, expression: &Expr) -> Result<Range, Error> {
        let bounds = match self.projected(expression) {
            Expr::Literal(value) => (i128::from(*value), i128::from(*value)),
            Expr::Count(inner) => (0, self.cardinality_bound(inner)),
            Expr::Length(seq) => (0, self.length_bound(seq)),
            Expr::If(_, yes, no) => {
                let (a, b) = self.bounds(yes)?;
                let (c, d) = self.bounds(no)?;
                (a.min(c), b.max(d))
            }
            Expr::Arith(op, left, right) => operation_bounds(
                self.model,
                *op,
                self.bounds(left)?,
                (right, self.bounds(right)?),
            ),
            // Between none and all of the values are drawn, and each adds one
            // in the body's range.
            Expr::Sum(name, sort, domain, body) => {
                let (bindings, inside) = self.drawing(name, sort, domain)?;
                let (lo, hi) = inside.bounds(body)?;
                ((bindings * lo).min(0), (bindings * hi).max(0))
            }
            Expr::Fold(fold) => self.steps(fold)?.1.values.unwrap_or((0, 0)),
            Expr::Binary(SetOp::Join, keys, relation) if self.carries_keys(keys, relation) => {
                (self.columns(keys, (true, false))?.0).unwrap_or((0, 0))
            }
            Expr::Binary(SetOp::Join, _, relation) if self.carries(relation) => {
                (self.columns(relation, (false, true))?.1).unwrap_or((0, 0))
            }
            // An element of the set, or none.
            Expr::Extremum(_, set) | Expr::Choose(_, _, set) => {
                self.element_bounds(set)?.unwrap_or((0, 0))
            }
            expression if let Some(range) = self.bound_range(expression) => range,
            // A selector reads an integer inside its receiver, which may be
            // computed and outside the scope; a stored one is within it.
            Expr::Index(receiver, _) | Expr::Payload(receiver, _) | Expr::Field(receiver, _)
                if let Some(range) = self.element_bounds(receiver)? =>
            {
                range
            }
            _ => {
                let (lo, hi) = self.model.scope.ints.unwrap_or((i64::MIN, i64::MAX));
                (i128::from(lo), i128::from(hi))
            }
        };
        self.require(bounds, "integer arithmetic")?;
        Ok(bounds)
    }

    fn expression(&self, expression: &Expr) -> Result<(), Error> {
        match expression {
            Expr::Arith(Arith::Div | Arith::Mod, _, divisor)
                if let Some(found) = self.divisors
                    && let Expr::Name(name) = divisor.as_ref()
                    && let value = self.model.divisor(divisor)
                    && value.is_none_or(|value| value <= 0) =>
            {
                found.borrow_mut().get_or_insert((name.clone(), value));
            }
            Expr::Literal(value) => {
                self.require((i128::from(*value), i128::from(*value)), "integer literal")?;
            }
            Expr::If(condition, yes, no) => {
                self.formula(condition)?;
                self.expression(yes)?;
                self.expression(no)?;
            }
            Expr::Select(name, sort, domain, predicate) => {
                if let Some(domain) = domain {
                    self.expression(domain)?;
                }
                self.binder(name, sort, domain.as_deref())?
                    .formula(predicate)?;
            }
            Expr::SetLiteral(items) => {
                for item in items {
                    self.expression(item)?;
                }
            }
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Sum(name, sort, domain, body) => {
                self.expression(domain)?;
                self.binder(name, sort, Some(domain))?.expression(body)?;
                self.bounds(expression)?;
            }
            Expr::Map(name, sort, domain, body) => {
                self.expression(domain)?;
                self.binder(name, sort, Some(domain))?.expression(body)?;
            }
            Expr::Fold(fold) => {
                self.expression(&fold.domain)?;
                self.expression(&fold.init)?;
                self.body(fold)?.expression(&fold.body)?;
            }
            Expr::Arith(_, left, right) => {
                self.expression(left)?;
                self.expression(right)?;
                self.bounds(expression)?;
            }
            // Every checker that lists a range's elements (the reference
            // evaluator binds them one by one) stays within the size of
            // the widest integer scope.
            Expr::Range(low, high) => {
                self.expression(low)?;
                self.expression(high)?;
                let size = self.range_size(low, high)?;
                let most = self.model.limits.get(Limit::Integers);
                if size > most as i128 {
                    return Err(Error::kind(format!(
                        "a range may hold more than {most} integers{}",
                        Limits::allowing(Limit::Integers, size as u128)
                    )));
                }
            }
            Expr::Extremum(_, set) => {
                self.expression(set)?;
                self.bounds(expression)?;
            }
            Expr::Choose(sort, _, set) => {
                self.expression(set)?;
                if crate::syntax::numeric_sort(sort) {
                    self.bounds(expression)?;
                }
            }
            Expr::Binary(_, left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => {
                self.expression(left)?;
                self.expression(right)?;
            }
            Expr::Count(inner) => {
                self.expression(inner)?;
                self.require((0, self.cardinality_bound(inner)), "integer count")?;
            }
            Expr::Record(_, fields) | Expr::Sequence(_, fields) => {
                for field in fields {
                    self.expression(field)?;
                }
            }
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Variant(_, payload) => {
                if let Some(expr) = payload {
                    self.expression(expr)?;
                }
            }
            Expr::Tail(expr)
            | Expr::Keys(expr)
            | Expr::Closure(expr)
            | Expr::Length(expr)
            | Expr::Elements(expr)
            | Expr::Field(expr, _)
            | Expr::Payload(expr, _)
            | Expr::At(_, expr) => self.expression(expr)?,
            Expr::Name(_) | Expr::None => {}
        }
        Ok(())
    }

    fn integer(&self, integer: &Int) -> Result<(), Error> {
        match integer {
            Int::Literal(value) => {
                self.require((i128::from(*value), i128::from(*value)), "integer literal")
            }
            Int::Count(expr) => {
                self.expression(expr)?;
                self.require((0, self.cardinality_bound(expr)), "integer count")
            }
            Int::Value(expr) | Int::LocatedValue(expr, _) => self.expression(expr),
        }
    }

    fn formula(&self, formula: &Formula) -> Result<(), Error> {
        match formula {
            Formula::Compare(_, left, right) => {
                self.expression(left)?;
                self.expression(right)
            }
            Formula::BesideConnective(..) => {
                unreachable!("a comparison beside a connective is removed by type checking")
            }
            Formula::Ints(_, left, right) => {
                self.integer(left)?;
                self.integer(right)
            }
            Formula::Mult(_, expr) | Formula::Empty(expr) | Formula::HasTag(expr, _) => {
                self.expression(expr)
            }
            Formula::Not(body) => self.formula(body),
            Formula::Quantified(_, name, sort, domain, body) => {
                if let Some(domain) = domain {
                    self.expression(domain)?;
                }
                self.binder(name, sort, domain.as_deref())?.formula(body)
            }
            Formula::And(parts) => {
                for formula in parts {
                    self.formula(formula)?;
                }
                Ok(())
            }
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left)?;
                self.formula(right)
            }
        }
    }
}
