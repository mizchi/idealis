//! The integers that a set may hold, as its form shows (#493, #496).
use super::*;

/// The least and the greatest integer that a set may hold. The first is above
/// the second where it holds none.
#[derive(Clone, Copy)]
pub(super) struct Reach(i128, i128);

impl Reach {
    const NONE: Self = Self(i128::MAX, i128::MIN);
    const ANY: Self = Self(i128::MIN, i128::MAX);

    /// From the least and the greatest of some integers, or none.
    pub(super) fn of(integers: Option<(i128, i128)>) -> Self {
        integers.map_or(Self::NONE, |(low, high)| Self(low, high))
    }

    /// The integers of either set.
    fn or(self, other: Self) -> Self {
        Self(self.0.min(other.0), self.1.max(other.1))
    }

    /// The integers of both sets.
    pub(super) fn and(self, other: Self) -> Self {
        Self(self.0.max(other.0), self.1.min(other.1))
    }

    /// The least and the greatest, where both are known.
    fn ends(self) -> Option<(i128, i128)> {
        let known = self.0 <= self.1 && self.0 != i128::MIN && self.1 != i128::MAX;
        known.then_some((self.0, self.1))
    }

    pub(super) fn holds(self, value: i64) -> bool {
        (self.0..=self.1).contains(&value.into())
    }

    /// Whether every integer is one of these.
    pub(super) fn is_within(self, own: std::ops::Range<i64>) -> bool {
        self.0 > self.1 || i128::from(own.start) <= self.0 && self.1 < i128::from(own.end)
    }
}

impl Compiler<'_> {
    /// The integers of a sort, or any where it is another one.
    fn reach_of_sort(&self, sort: &str) -> Reach {
        let own = match (self.model.range_bounds(sort), self.model.scope.ints) {
            (Some(own), _) => Some(own),
            (None, Some((low, high))) if sort == idealis_syntax::NAT => Some((low.max(0), high)),
            (None, own) => own.filter(|_| self.model.is_integer_sort(sort)),
        };
        own.map_or(Reach::ANY, |(low, high)| Reach(low.into(), high.into()))
    }

    /// The atoms among some that a set may hold.
    pub(super) fn integers_in(&self, reach: Reach, mut atoms: Vec<u64>) -> Vec<u64> {
        if let Some(own) = self.integers {
            atoms.retain(|atom| reach.holds(own.decode(*atom)));
        }
        atoms
    }

    /// Why a field cannot hold a variable that may be outside its range sort.
    pub(super) fn outside_field(
        &self,
        record: &str,
        (field, sort): &(String, String),
        value: &Expr,
        bound: &Bindings,
    ) -> Option<Unsupported> {
        let (Expr::Name(name), Some((low, high))) = (value, self.model.range_bounds(sort)) else {
            return None;
        };
        let variable = bound.contains_key(name) || self.is_local(name);
        if !variable || self.reach(value, bound).is_within(low..high + 1) {
            return None;
        }
        let reason = format!(
            "cannot prove {record}.{field} stays in range outside a record assignment: {name} may be outside {sort}"
        );
        Some(Unsupported {
            leaves_field: Some(name.clone()),
            ..Unsupported::new(reason)
        })
    }

    /// Unrolls a binder, or visits the values of its domain where its variable
    /// may be outside the sort of a field that is given it.
    pub(super) fn or_visiting<T>(
        &self,
        name: &str,
        unrolled: impl FnOnce() -> Result<T, Unsupported>,
        visited: impl FnOnce() -> Result<T, Unsupported>,
    ) -> Result<T, Unsupported> {
        unrolled().or_else(|error| match error.leaves_field.as_deref() {
            Some(own) if own == name => visited().map_err(|_| error),
            _ => Err(error),
        })
    }

    /// Visits the values of a domain, or unrolls the binder where its body is
    /// not read for a value that may have no code and the domain holds none.
    pub(super) fn or_unrolling<T>(
        &self,
        sort: &str,
        domain: Option<&Expr>,
        visited: impl FnOnce() -> Result<T, Unsupported>,
        unrolled: impl FnOnce() -> Result<T, Unsupported>,
    ) -> Result<T, Unsupported> {
        visited().or_else(|error| match domain {
            Some(domain) if self.model.is_integer_sort(sort) && !self.leaves_sort(sort, domain) => {
                unrolled().map_err(|_| error)
            }
            _ => Err(error),
        })
    }

    /// Whether the integers of a domain are listed one by one, as those that a
    /// step computes are, rather than asked for among the values of its sort.
    pub(super) fn lists_integers(&self, sort: &str, domain: &Expr) -> bool {
        self.leaves_sort(sort, domain) || self.computed_integers(domain) && !self.is_empty(domain)
    }

    /// Whether the form of a set of integers shows that it holds none.
    pub(super) fn is_empty(&self, set: &Expr) -> bool {
        let reach = self.reach(set, &Bindings::new());
        reach.0 > reach.1
    }

    /// Whether a domain may hold integers that are not of its sort. A binder
    /// that is unrolled over the sort would leave these out.
    pub(super) fn leaves_sort(&self, sort: &str, domain: &Expr) -> bool {
        // The names that are bound around a domain are not looked up, so the
        // answer is the same wherever it is asked for.
        let reach = self.reach(domain, &Bindings::new());
        match (reach.ends(), self.reach_of_sort(sort).ends()) {
            (Some(_), Some((low, high))) => !(low <= reach.0 && reach.1 <= high),
            _ if reach.0 > reach.1 => false,
            _ => self.computed_integers(domain),
        }
    }

    /// The integers that the variable of a binder may be.
    pub(super) fn reach_of(&self, sort: &str, domain: Option<&Expr>, bound: &Bindings) -> Reach {
        match domain {
            Some(_) if !self.model.is_integer_sort(sort) => Reach::ANY,
            Some(domain) => self.reach(domain, bound),
            None => self.reach_of_sort(sort),
        }
    }

    /// The integers that a set may hold. What is stored has the sort that its
    /// declaration gives, and what is computed may leave it.
    pub(super) fn reach(&self, set: &Expr, bound: &Bindings) -> Reach {
        if let Some(value) = self.fixed_number(set, bound) {
            return Reach(value.into(), value.into());
        }
        if let Some(held) = self.held(set)
            && self.model.is_integer_sort(held.sort)
        {
            return held.reach;
        }
        let reach = |set: &Expr| self.reach(set, bound);
        match set {
            Expr::None => Reach::NONE,
            Expr::At(_, inner) | Expr::Choose(_, _, inner) | Expr::Extremum(_, inner) => {
                reach(inner)
            }
            Expr::Count(_) | Expr::Length(_) | Expr::Sum(..) => self.bounded(set),
            Expr::Arith(op, left, right) => {
                let (left, given) = (
                    self.reach_of_integer(left, bound),
                    self.reach_of_integer(right, bound),
                );
                match (left.ends(), given.ends()) {
                    (Some(left), Some(given)) => Reach::of(Some(idealis_syntax::operation_bounds(
                        self.model,
                        *op,
                        left,
                        (right, given),
                    )))
                    // The model is refused where a result may be another one.
                    .and(Reach(i64::MIN.into(), i64::MAX.into())),
                    _ => self.bounded(set),
                }
            }
            Expr::If(_, left, right) => reach(left).or(reach(right)),
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                reach(left).or(reach(right))
            }
            Expr::Binary(SetOp::Difference | SetOp::SetDifference, left, _) => reach(left),
            Expr::Binary(SetOp::Intersection, left, right) => reach(left).and(reach(right)),
            Expr::Select(_, sort, domain, _) => self.reach_of(sort, domain.as_deref(), bound),
            Expr::Range(low, high) => {
                let ends = self.range_ends(low, high, bound);
                ends.map_or(Reach::ANY, |ends| Reach::of(Some(ends)))
            }
            Expr::Keys(rows) => self.reach_of_rows(rows, None, bound).0,
            Expr::ReachableFrom(roots, rows) => {
                reach(roots).or(self.reach_of_rows(rows, None, bound).1)
            }
            Expr::Binary(SetOp::Join, left, right) => {
                match (
                    self.is_relation(left, bound),
                    self.is_relation(right, bound),
                ) {
                    (false, true) => self.reach_of_rows(right, None, bound).1,
                    (true, false) => self.reach_of_rows(left, None, bound).0,
                    _ => Reach::ANY,
                }
            }
            _ if self.is_stored(set, bound) => {
                (self.sort_of(set, bound)).map_or(Reach::ANY, |sort| self.reach_of_sort(sort))
            }
            Expr::Elements(seq) | Expr::Index(seq, _) => self.reach_of_items(seq, bound),
            Expr::Field(value, field) => self.reach_of_field(value, field, bound),
            _ => Reach::ANY,
        }
    }

    /// The integers that an expression of one integer may be.
    pub(super) fn reach_of_integer(&self, expr: &Expr, bound: &Bindings) -> Reach {
        let reach = self.reach(expr, bound);
        match expr {
            Expr::Arith(..) => reach,
            _ => reach.and(self.bounded(expr)),
        }
    }

    /// `reach_of_integer` where a value has any integer of the scope that no
    /// binder gives it.
    fn bounded(&self, expr: &Expr) -> Reach {
        let bounds = (self.steps.borrow()).integer_bounds(self.model, expr);
        bounds.map_or(Reach::ANY, |bounds| Reach::of(Some(bounds)))
    }

    /// The least and the greatest integer that `low..high` may hold, estimated
    /// with the values that facts fix for `rel`s.
    pub(super) fn range_ends(
        &self,
        low: &Expr,
        high: &Expr,
        bound: &Bindings,
    ) -> Option<(i128, i128)> {
        let ends = |end: &Expr| {
            let end = idealis_semantics::with_fixed_values(end, &self.pinned);
            self.reach_of_integer(&end, bound).ends()
        };
        Some((ends(low)?.0, ends(high)?.1))
    }

    /// The integers in a sequence.
    fn reach_of_items(&self, seq: &Expr, bound: &Bindings) -> Reach {
        let reach = |seq: &Expr| self.reach_of_items(seq, bound);
        match seq {
            Expr::Sequence(_, items) => (items.iter())
                .map(|item| self.reach(item, bound))
                .fold(Reach::NONE, Reach::or),
            Expr::Append(seq, item) => reach(seq).or(self.reach(item, bound)),
            Expr::At(_, seq)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => reach(seq),
            Expr::If(_, left, right) => reach(left).or(reach(right)),
            _ if self.is_stored(seq, bound) => (self.sort_of(seq, bound))
                .and_then(|sort| self.model.sequence(sort))
                .map_or(Reach::ANY, |own| self.reach_of_sort(&own.element)),
            _ => Reach::ANY,
        }
    }

    /// The integers in a field of values.
    fn reach_of_field(&self, value: &Expr, field: &str, bound: &Bindings) -> Reach {
        let reach = |value: &Expr| self.reach_of_field(value, field, bound);
        match value {
            Expr::None => Reach::NONE,
            Expr::At(_, inner) => reach(inner),
            Expr::If(_, left, right)
            | Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                reach(left).or(reach(right))
            }
            Expr::Record(name, items) => (self.model.record(name))
                .and_then(|own| own.fields.iter().position(|(name, _)| name == field))
                .map_or(Reach::ANY, |index| self.reach(&items[index], bound)),
            _ if self.is_stored(value, bound) => (self.sort_of(value, bound))
                .and_then(|sort| self.field_sort(sort, field))
                .map_or(Reach::ANY, |sort| self.reach_of_sort(sort)),
            _ => Reach::ANY,
        }
    }

    /// The integers among the keys of rows, and among their values or a field
    /// of these.
    fn reach_of_rows(&self, rows: &Expr, field: Option<&str>, bound: &Bindings) -> (Reach, Reach) {
        let of = |rows: &Expr| self.reach_of_rows(rows, field, bound);
        let both = |left: &Expr, right: &Expr, joined: fn(Reach, Reach) -> Reach| {
            let (left, right) = (of(left), of(right));
            (joined(left.0, right.0), joined(left.1, right.1))
        };
        let values = |value: &Expr, bound: &Bindings| match field {
            Some(field) => self.reach_of_field(value, field, bound),
            None => self.reach(value, bound),
        };
        match rows {
            Expr::None => (Reach::NONE, Reach::NONE),
            Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Binary(SetOp::WithoutKeys | SetOp::Difference, inner, _) => of(inner),
            Expr::If(_, left, right)
            | Expr::Binary(SetOp::Union | SetOp::Override, left, right) => {
                both(left, right, Reach::or)
            }
            Expr::Binary(SetOp::Intersection, left, right) => both(left, right, Reach::and),
            Expr::Binary(SetOp::Product, keys, value) => {
                (self.reach(keys, bound), values(value, bound))
            }
            Expr::Binary(SetOp::Join, left, right) => {
                (self.reach_of_rows(left, None, bound).0, of(right).1)
            }
            Expr::Map(name, sort, keys, body) => {
                let body = self.visiting((name, sort), Some(keys), bound, |bound| {
                    Ok(values(body, bound))
                });
                (
                    self.reach_of(sort, Some(keys), bound),
                    body.unwrap_or(Reach::ANY),
                )
            }
            Expr::Field(inner, own) => {
                let (keys, values) = self.reach_of_rows(inner, Some(own), bound);
                // A field of what a field holds is not followed.
                (keys, if field.is_none() { values } else { Reach::ANY })
            }
            Expr::Name(name) => match self.model.relation(name).map(|own| &own.shape) {
                Some(Shape::Binary { from, to, .. }) => {
                    let to = match field {
                        Some(field) => self.field_sort(to, field),
                        None => Some(to.as_str()),
                    };
                    (
                        self.reach_of_sort(from),
                        to.map_or(Reach::ANY, |to| self.reach_of_sort(to)),
                    )
                }
                _ => (Reach::ANY, Reach::ANY),
            },
            _ => (Reach::ANY, Reach::ANY),
        }
    }

    /// Whether an expression gives only parts of what a state or a
    /// configuration stores, or values of a sort.
    fn is_stored(&self, expr: &Expr, bound: &Bindings) -> bool {
        let stored = |expr: &Expr| self.is_stored(expr, bound);
        match expr {
            Expr::Name(_) => (self.held(expr)).is_none_or(|held| !held.open && !self.is_long(held)),
            Expr::At(_, inner)
            | Expr::Choose(_, _, inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::Index(inner, _)
            | Expr::Elements(inner)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::Keys(inner)
            | Expr::Binary(
                SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys,
                inner,
                _,
            ) => stored(inner),
            Expr::Select(_, _, domain, _) => domain.as_deref().is_none_or(stored),
            Expr::If(_, left, right)
            | Expr::Binary(
                SetOp::Union | SetOp::SetUnion | SetOp::Override | SetOp::Intersection,
                left,
                right,
            ) => stored(left) && stored(right),
            Expr::Binary(SetOp::Join, left, right) => [left, right]
                .into_iter()
                .all(|side| !self.is_relation(side, bound) || stored(side)),
            _ => false,
        }
    }
}
