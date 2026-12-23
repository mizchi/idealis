//! Arithmetic is exact for admitted models. The finite enumeration scope
//! bounds inputs to operations; intermediate expressions have their own limit.
use crate::{Arith, Error, Expr, Fold, Formula, Int, Model, SetOp};
use std::cell::RefCell;
use std::ops::RangeInclusive;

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

/// At most how many elements a fold visits, read like `integer_bounds`:
/// an end that reads an accumulator outside the scope, or a sequence longer
/// than its declared maximum, may visit more (#386).
pub fn fold_steps(model: &Model, fold: &Fold) -> Option<usize> {
    let steps = Arithmetic::new(model, i64::MIN..=i64::MAX).fold_steps(fold);
    usize::try_from(steps.ok()?).ok()
}

pub fn validate(model: &Model, limits: RangeInclusive<i64>) -> Result<(), Error> {
    let check = Arithmetic::new(model, limits);
    if let Some((lo, hi)) = model.scope.ints {
        check.require((i128::from(lo), i128::from(hi)), "integer scope")?;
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
    walked.map_err(|error| (String::new(), error))
}

type Range = (i128, i128);

/// At most how long a stored sequence is.
const STORED_LENGTH: i128 = crate::structured::MAX_SEQUENCE_LENGTH as i128;

/// The smallest range that holds both.
fn hull(a: Option<Range>, b: Option<Range>) -> Option<Range> {
    match (a, b) {
        (Some((a, b)), Some((c, d))) => Some((a.min(c), b.max(d))),
        (one, None) | (None, one) => one,
    }
}

/// The first const that divides without a positive value, with its value.
type BadDivisor = RefCell<Option<(String, Option<i64>)>>;

struct Arithmetic<'a> {
    model: &'a Model,
    limits: RangeInclusive<i64>,
    /// Variables bound by an explicit domain, innermost last, with the
    /// range of the integers in that domain's elements (the elements, or
    /// the fields and payloads of values). `None` is a variable that
    /// ranges over the scope and hides an outer one of the same name.
    bound: Vec<(String, Option<Range>)>,
    /// The same variables, with the length of the longest sequence each may
    /// hold. Only a fold's accumulator outgrows a stored sequence (#386).
    lengths: Vec<(String, i128)>,
    /// Where `validate_divisors` collects its finding; the other walks run
    /// before a config pins the consts and do not look.
    divisors: Option<&'a BadDivisor>,
}

impl<'a> Arithmetic<'a> {
    fn new(model: &'a Model, limits: RangeInclusive<i64>) -> Self {
        Self {
            model,
            limits,
            bound: Vec::new(),
            lengths: Vec::new(),
            divisors: None,
        }
    }

    fn model_expressions(&self) -> Result<(), Error> {
        for formula in self
            .model
            .facts
            .iter()
            .chain(&self.model.init)
            .chain(self.model.checks.iter().map(|check| &check.formula))
            .chain(self.model.temporal.iter().flat_map(|check| {
                std::iter::once(&check.formula)
                    .chain(&check.trigger)
                    .chain(check.until.as_ref().map(|until| &until.hold))
            }))
            .chain((self.model.transitions.iter()).flat_map(|check| &check.formulas))
        {
            self.formula(formula)?;
        }
        for action in &self.model.actions {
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
        }
        Ok(())
    }

    /// The check of a binder's body. The fallback scope does not bound a
    /// variable drawn from an explicit domain such as `{9223372036854775807}`,
    /// whose elements the reference evaluator binds as written.
    fn binder(&self, name: &str, sort: &str, domain: Option<&Expr>) -> Result<Self, Error> {
        let range = match domain {
            // A record of atoms holds no integer (#385).
            Some(domain)
                if self.model.sort_atoms(sort).is_none() && !self.model.is_finite_record(sort) =>
            {
                self.element_bounds(domain)?
            }
            _ => None,
        };
        let mut bound = self.bound.clone();
        bound.push((name.to_owned(), range));
        let mut lengths = self.lengths.clone();
        lengths.push((
            name.to_owned(),
            domain.map_or(STORED_LENGTH, |domain| self.longest(domain)),
        ));
        Ok(Self {
            model: self.model,
            limits: self.limits.clone(),
            bound,
            lengths,
            divisors: self.divisors,
        })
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
                match (self.element_bounds(left)?, self.element_bounds(right)?) {
                    (Some((a, b)), Some((c, d))) if a.max(c) <= b.min(d) => {
                        Some((a.max(c), b.min(d)))
                    }
                    _ => None,
                }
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
            Expr::Fold(fold) => self.fold(fold)?.1,
            // The items of a computed sequence are not bound by the scope.
            Expr::Elements(seq) => self.element_bounds(seq)?,
            // One integer, or a stored set whose integers are in the scope.
            _ => Some(self.bounds(domain)?),
        })
    }

    /// The check of a fold's body, with `acc` in the range the steps before
    /// the last give it, the range every step gives it, and the length of
    /// the longest sequence any step gives it (#386).
    fn fold(&self, fold: &Fold) -> Result<(Self, Option<Range>, i128), Error> {
        let mut step = self.binder(&fold.element, &fold.element_sort, Some(&fold.domain))?;
        let mut range = self.element_bounds(&fold.init)?;
        let mut length = self.longest(&fold.init);
        step.bound.push((fold.accumulator.clone(), range));
        step.lengths.push((fold.accumulator.clone(), length));
        // The last step reads what the steps before it may give.
        for _ in 0..self.fold_steps(fold)? {
            step.bound.last_mut().expect("the accumulator").1 = range;
            step.lengths.last_mut().expect("the accumulator").1 = length;
            let next = hull(range, step.element_bounds(&fold.body)?);
            let longer = length.max(step.longest(&fold.body));
            if next == range && longer == length {
                break;
            }
            (range, length) = (next, longer);
        }
        Ok((step, range, length))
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

    /// At most how many distinct values a set expression of `sort` holds.
    /// A stored set holds values in the scope; a computed element may not.
    fn distinct_bound(&self, domain: &Expr, sort: &str) -> i128 {
        match domain {
            Expr::None => 0,
            Expr::At(_, inner) | Expr::Select(_, _, Some(inner), _) => {
                self.distinct_bound(inner, sort)
            }
            Expr::SetLiteral(items) => items.len() as i128,
            Expr::Range(low, high) => self.range_size(low, high).unwrap_or(i128::MAX),
            Expr::If(_, yes, no) => self
                .distinct_bound(yes, sort)
                .max(self.distinct_bound(no, sort)),
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                self.distinct_bound(left, sort) + self.distinct_bound(right, sort)
            }
            Expr::Binary(SetOp::Difference | SetOp::SetDifference, left, _) => {
                self.distinct_bound(left, sort)
            }
            Expr::Binary(SetOp::Intersection, left, right) => self
                .distinct_bound(left, sort)
                .min(self.distinct_bound(right, sort)),
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Extremum(..)
            | Expr::Choose(..)
            | Expr::Sum(..)
            | Expr::Fold(..)
            | Expr::Length(_)
            | Expr::Record(..)
            | Expr::Variant(..)
            | Expr::Sequence(..) => 1,
            _ => self.value_count(sort),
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

    fn cardinality_bound(&self, expression: &Expr) -> i128 {
        const MAX: i128 = i64::MAX as i128;
        match expression {
            Expr::None => 0,
            Expr::Name(_) => {
                // Updates can count over more atoms than Alloy's formula limit.
                // A binary relation has at most one value per atom or two atom columns.
                let atoms = self.population().clamp(20, MAX);
                (atoms * atoms).min(MAX)
            }
            Expr::At(_, expr) => self.cardinality_bound(expr),
            Expr::Field(receiver, _) | Expr::Keys(receiver) => self.cardinality_bound(receiver),
            Expr::If(_, yes, no) => self.cardinality_bound(yes).max(self.cardinality_bound(no)),
            Expr::Elements(seq) => self.length_bound(seq),
            Expr::ReachableFrom(..) | Expr::Select(_, _, None, _) => self.population(),
            Expr::Select(_, _, Some(domain), _) => self.cardinality_bound(domain),
            // Each key of the domain has at most the body's rows.
            Expr::Map(_, _, domain, body) => self
                .cardinality_bound(domain)
                .saturating_mul(self.cardinality_bound(body))
                .min(MAX),
            Expr::SetLiteral(items) => items.len() as i128,
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Range(low, high) => self.range_size(low, high).map_or(MAX, |size| size.min(MAX)),
            Expr::Closure(_) => self.population().pow(2).min(MAX),
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Extremum(..)
            | Expr::Choose(..)
            | Expr::Sum(..)
            | Expr::Fold(..)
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
            | Expr::Payload(..) => 1,
            Expr::Binary(op, left, right) => {
                let l = self.cardinality_bound(left);
                let r = self.cardinality_bound(right);
                match op {
                    SetOp::Union | SetOp::SetUnion | SetOp::Override => (l + r).min(MAX),
                    SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys => l,
                    SetOp::Intersection => l.min(r),
                    SetOp::Product | SetOp::Join => (l * r).min(MAX),
                    SetOp::Multiply | SetOp::Divide | SetOp::Remainder => {
                        unreachable!("rewritten by the type checker")
                    }
                }
            }
        }
    }

    /// At most how many keys a relation has, or values a variable without a
    /// domain ranges over: the atoms, or the records of a key sort (#385).
    fn population(&self) -> i128 {
        let atoms = crate::syntax::atoms(self.model) as i128;
        let records = self.model.records.iter();
        records
            .filter(|record| self.model.is_record_key(&record.name))
            .map(|record| self.value_count(&record.name))
            .fold(atoms, i128::max)
            // `pow(2)` stays within `i128`.
            .min(i64::MAX.into())
    }

    /// How many values a value or integer sort has in the scope (#242).
    fn value_count(&self, sort: &str) -> i128 {
        if let (true, Some((low, high))) =
            (crate::syntax::numeric_sort(sort), self.model.scope.ints)
        {
            let low = if sort == crate::NAT { low.max(0) } else { low };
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
        match self.projected(expr) {
            Expr::Sequence(_, items) => items.len() as i128,
            Expr::Append(seq, _) => 1 + self.length_bound(seq),
            Expr::Tail(seq) => (self.length_bound(seq) - 1).max(0),
            Expr::Take(seq, _) | Expr::RemoveAt(seq, _) | Expr::RemoveAll(seq, _) => {
                self.length_bound(seq)
            }
            Expr::If(_, yes, no) => self.length_bound(yes).max(self.length_bound(no)),
            other => self.longest(other),
        }
    }

    /// At most how long a sequence is that the value of `expr` is or holds.
    fn longest(&self, expr: &Expr) -> i128 {
        let each = |parts: &[Expr]| parts.iter().map(|part| self.longest(part)).max();
        match self.projected(expr) {
            Expr::Name(name) => self
                .lengths
                .iter()
                .rev()
                .find_map(|(bound, length)| (bound == name).then_some(*length))
                .unwrap_or(STORED_LENGTH),
            Expr::Sequence(_, items) => each(items).unwrap_or(0).max(items.len() as i128),
            Expr::Append(seq, item) => (1 + self.longest(seq)).max(self.longest(item)),
            // A fold that is refused is refused where it is checked.
            Expr::Fold(fold) => self
                .fold(fold)
                .map_or(STORED_LENGTH, |(_, _, length)| length),
            Expr::Record(_, fields) => each(fields).unwrap_or(0),
            Expr::Variant(_, Some(inner))
            | Expr::Field(inner, _)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::Index(inner, _)
            | Expr::Elements(inner)
            | Expr::Choose(_, _, inner)
            | Expr::Select(_, _, Some(inner), _) => self.longest(inner),
            Expr::If(_, left, right)
            | Expr::Binary(_, left, right)
            | Expr::Map(_, _, left, right) => self.longest(left).max(self.longest(right)),
            _ => self
                .lengths
                .iter()
                .map(|(_, length)| *length)
                .fold(STORED_LENGTH, i128::max),
        }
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
            Expr::Arith(op, left, right) => {
                let (a, b) = self.bounds(left)?;
                let (c, d) = self.bounds(right)?;
                match op {
                    Arith::Add => (a + c, b + d),
                    Arith::Sub => (a - d, b - c),
                    Arith::Mul => {
                        let values = [a * c, a * d, b * c, b * d];
                        (*values.iter().min().unwrap(), *values.iter().max().unwrap())
                    }
                    // A const has no value yet before a config is chosen; any
                    // positive divisor moves a quotient toward 0 or -1.
                    Arith::Div => match self.model.divisor(right) {
                        Some(k) if k > 0 => (a.div_euclid(k.into()), b.div_euclid(k.into())),
                        _ => (a.min(0), b.max(0)),
                    },
                    Arith::Mod => match self.model.divisor(right) {
                        Some(k) if 0 <= a && b < k.into() => (a, b),
                        Some(k) if k > 0 => (0, i128::from(k) - 1),
                        _ => (0, (d - 1).max(0)),
                    },
                }
            }
            // Between none and every atom of the sort is bound, and each
            // binding adds a value in the body's range.
            Expr::Sum(name, sort, domain, body) => {
                let (lo, hi) = self.binder(name, sort, Some(domain))?.bounds(body)?;
                let bindings = match self.model.sort_atoms(sort) {
                    Some(atoms) => atoms.len() as i128,
                    None => {
                        let distinct = self.distinct_bound(domain, sort);
                        match self.element_bounds(domain)? {
                            Some((low, high)) if crate::syntax::numeric_sort(sort) => {
                                distinct.min(high - low + 1)
                            }
                            Some(_) => distinct,
                            None => 0,
                        }
                    }
                };
                ((bindings * lo).min(0), (bindings * hi).max(0))
            }
            Expr::Fold(fold) => self.fold(fold)?.1.unwrap_or((0, 0)),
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
                if self.fold_steps(fold)? > i128::from(crate::syntax::MAX_FOLD_STEPS) {
                    return Err(Error::kind(format!(
                        "fold may visit more than {} elements",
                        crate::syntax::MAX_FOLD_STEPS
                    )));
                }
                let (step, ..) = self.fold(fold)?;
                step.expression(&fold.body)?;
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
                if self.range_size(low, high)? > i128::from(crate::syntax::MAX_INT_SCOPE) {
                    return Err(Error::kind(format!(
                        "a range may hold more than {} integers",
                        crate::syntax::MAX_INT_SCOPE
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
