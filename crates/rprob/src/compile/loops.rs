//! Folds that are computed one step after another (#460), and the names
//! that they bind.
use super::reach::Reach;
use super::*;
use idealis_syntax::{Fold, Holding};

pub(super) const MAY_LEAVE: &str = "a value that a fold computes may leave its sort, which is supported only where it is stored, compared or counted";

/// What is known of a value that a fold binds or gives.
#[derive(Clone, Copy)]
pub(super) struct Held<'m> {
    pub(super) sort: &'m str,
    /// Whether the value, or a part of it, may have no code, because an
    /// integer or the length of a sequence in it may leave its sort, or
    /// because no value of its sort has one.
    pub(super) open: bool,
    /// The integers that it may be, where it is one.
    pub(super) reach: Reach,
    /// At most how long it is, where it is a sequence. One that is longer
    /// than its sort allows has no code either.
    pub(super) length: usize,
}

#[derive(Clone)]
pub(super) struct Local<'m> {
    name: String,
    held: Held<'m>,
}

impl<'m> Compiler<'m> {
    /// What an expression holds that is a fold, or a name that one binds.
    pub(super) fn held(&self, expr: &Expr) -> Option<Held<'m>> {
        match expr {
            Expr::Name(name) => {
                let locals = self.locals.borrow();
                let local = locals.iter().rev().find(|local| local.name == *name)?;
                Some(local.held)
            }
            Expr::Fold(fold) => {
                if let Some(held) = self.results.borrow().get(&fold.accumulator) {
                    return Some(*held);
                }
                let fold = self.pinned_ends(fold);
                let sort = self.declared_sort(&fold.accumulator_sort)?;
                let result = self.steps.borrow().result(self.model, &fold)?;
                let held = self.holding(sort, result);
                (self.results.borrow_mut()).insert(fold.accumulator, held);
                Some(held)
            }
            _ => None,
        }
    }

    pub(super) fn holds_integer(&self, expr: &Expr) -> bool {
        (self.held(expr)).is_some_and(|held| self.model.is_integer_sort(held.sort))
    }

    /// Whether an expression builds a sequence, which may be too long.
    pub(super) fn sequence_operation(&self, expr: &Expr) -> bool {
        let mut inner = expr;
        while let Expr::At(_, child) = inner {
            inner = child;
        }
        builds_sequence(inner)
            || (self.held(inner)).is_some_and(|held| self.model.sequence(held.sort).is_some())
    }

    pub(super) fn declared_sort(&self, sort: &str) -> Option<&'m str> {
        if sort == idealis_syntax::INT {
            return Some(idealis_syntax::INT);
        }
        (self.sorts.get_key_value(sort).map(|(own, _)| *own))
            .or_else(|| self.indexed.get_key_value(sort).map(|(own, _)| *own))
    }

    fn holding(&self, sort: &'m str, holding: Holding) -> Held<'m> {
        let within = |sort: &str| {
            let own = match (self.model.range_bounds(sort), self.model.scope.ints) {
                (Some(own), _) => own,
                (None, Some((low, high))) if sort == idealis_syntax::NAT => (low.max(0), high),
                (None, Some(own)) => own,
                (None, None) => return false,
            };
            (holding.integers)
                .is_none_or(|(low, high)| i128::from(own.0) <= low && high <= i128::from(own.1))
        };
        let open = if self.model.is_integer_sort(sort) {
            // Every integer of the scope has a code, or those of its sort.
            match self.numbers(sort) {
                Some(_) => !within(sort),
                None => !within(idealis_syntax::INT),
            }
        } else {
            let (mut pending, mut seen) = (vec![sort], BTreeSet::new());
            let mut open = false;
            while let Some(part) = pending.pop() {
                if self.model.is_integer_sort(part) {
                    open |= !within(part);
                } else if seen.insert(part)
                    && let Some(ty) = self.model.value_type(part)
                {
                    open |= part != sort && self.model.sequence(part).is_some();
                    open |= self.lacks_codes(part);
                    pending.extend(ty.children());
                }
            }
            open
        };
        Held {
            sort,
            open,
            reach: Reach::of(holding.integers),
            length: usize::try_from(holding.length).unwrap_or(usize::MAX),
        }
    }

    /// The value of a fold, or of a name that one binds. `write` allows one
    /// that has no code.
    pub(super) fn held_term(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        let held = self.held(expr).ok_or_else(indexed_expression)?;
        if !write && (held.open || self.is_long(held)) {
            return Err(Unsupported::new(MAY_LEAVE));
        }
        match expr {
            Expr::Fold(fold) => self.steps_of(fold, held, bound, after),
            Expr::Name(name) => {
                let locals = self.locals.borrow();
                let up = locals.iter().rev().position(|local| local.name == *name);
                up.map(Term::Local).ok_or_else(indexed_expression)
            }
            _ => Err(indexed_expression()),
        }
    }

    pub(super) fn is_local(&self, name: &str) -> bool {
        (self.locals.borrow().iter()).any(|local| local.name == name)
    }

    /// Whether a binder visits the values of its domain one by one (#461),
    /// since they may have no code to unroll it over, or have no atom each
    /// (#465). A copy of a binder, inside another one that does, visits them as
    /// well.
    pub(super) fn is_visited(&self, name: &str, sort: &str, domain: Option<&Expr>) -> bool {
        self.has_no_atoms(sort)
            || domain.is_some_and(|domain| {
                self.is_local(name)
                    || self.computed_value(domain)
                    || self.model.is_integer_sort(sort) && self.lists_integers(sort, domain)
                    || self.may_be_too_long(name, sort, domain)
            })
    }

    /// Whether the values of a sort are numbered, with no atom each to unroll
    /// a binder over. Integers are unrolled over their range.
    pub(super) fn has_no_atoms(&self, sort: &str) -> bool {
        self.indexed.contains_key(sort) && !self.model.is_integer_sort(sort)
    }

    /// The sort that an expression names as the set of all its values, where
    /// they have no atoms.
    pub(super) fn whole_sort(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        let Expr::Name(name) = expr else {
            return None;
        };
        let read =
            bound.contains_key(name) || self.is_local(name) || self.model.relation(name).is_some();
        let (sort, _) = self.indexed.get_key_value(name.as_str())?;
        (!read && self.has_no_atoms(sort)).then_some(*sort)
    }

    /// Every value of a sort without atoms, one by one (#466).
    pub(super) fn every_value(&self, sort: &str) -> Result<indexed_sets::Expression, Unsupported> {
        let layout = self.indexed.get(sort).ok_or_else(indexed_expression)?;
        let count = self.counted(sort, layout)?;
        self.spend_nodes(count)?;
        Ok(indexed_sets::Expression::Every(count as u64))
    }

    /// How many values of a whole sort a domain may give, and one where it
    /// reads none: other sets are as small as what a state stores.
    fn listed(&self, sort: &str, domain: Option<&Expr>, bound: &Bindings) -> usize {
        let every = |sort: &str| {
            let layout = self.indexed.get(sort);
            layout.map_or(1, |layout| layout.count().unwrap_or(usize::MAX))
        };
        let Some(domain) = domain else {
            return every(sort);
        };
        let listed = |domain: &Expr| self.listed(sort, Some(domain), bound);
        match domain {
            Expr::At(_, inner) => listed(inner),
            Expr::If(_, left, right) => listed(left).max(listed(right)),
            Expr::Binary(op, left, right) => match indexed_sets::Operation::from_op(*op) {
                Some(indexed_sets::Operation::Union) => listed(left).max(listed(right)),
                Some(indexed_sets::Operation::Intersection) => listed(left).min(listed(right)),
                Some(indexed_sets::Operation::Difference) => listed(left),
                None => 1,
            },
            Expr::Select(_, sort, domain, _) if self.has_no_atoms(sort) => {
                self.listed(sort, domain.as_deref(), bound)
            }
            _ => self.whole_sort(domain, bound).map_or(1, every),
        }
    }

    /// Whether a value of the domain may be, or hold, a sequence longer than
    /// its sort allows, which has no code (#463).
    pub(super) fn may_be_too_long(&self, name: &str, sort: &str, domain: &Expr) -> bool {
        self.lengthens(domain)
            && (self.inside((name, sort), Some(domain), &Bindings::new()))
                .is_none_or(|(held, _)| held.open || self.is_long(held))
    }

    /// Whether a value may be a sequence longer than its sort allows.
    pub(super) fn is_long(&self, held: Held<'m>) -> bool {
        (self.model.sequence(held.sort)).is_some_and(|own| held.length > own.max)
    }

    /// Reads an expression, and where a sequence in it may be too long, once
    /// more with such sequences as values without a code (#504). One that has
    /// codes is read faster.
    pub(super) fn or_without_codes<T>(
        &self,
        read: impl Fn() -> Result<T, Unsupported>,
    ) -> Result<T, Unsupported> {
        read().or_else(|error| {
            if !error.too_long || self.lengthening.replace(true) {
                return Err(error);
            }
            self.scattered.borrow_mut().clear();
            let again = read();
            self.lengthening.set(false);
            self.scattered.borrow_mut().clear();
            again.map_err(|later| error.or_other_way(later))
        })
    }

    /// Whether an expression builds a sequence by adding elements.
    pub(super) fn lengthens(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Append(..) => true,
            Expr::At(_, inner)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::Elements(inner)
            | Expr::Index(inner, _)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::Variant(_, Some(inner)) => self.lengthens(inner),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.lengthens(left) || self.lengthens(right)
            }
            Expr::Record(_, items) | Expr::Sequence(_, items) => {
                items.iter().any(|item| self.lengthens(item))
            }
            _ => (self.held(expr))
                .is_some_and(|held| held.open || self.model.sequence(held.sort).is_some()),
        }
    }

    /// What the variable of a binder holds, and what its body reads.
    fn inside(
        &self,
        (name, sort): (&str, &str),
        domain: Option<&Expr>,
        bound: &Bindings,
    ) -> Option<(Held<'m>, Steps)> {
        let inside = (self.steps.borrow()).binder(self.model, (name, sort), domain)?;
        let mut held = self.holding(self.declared_sort(sort)?, inside.name(name)?);
        let reach = self.reach_of(sort, domain, bound);
        held.reach = match domain {
            Some(_) => held.reach.and(reach),
            None => reach,
        };
        Some((held, inside))
    }

    /// The values of a domain, each of them once, or those of the sort.
    pub(super) fn visited(
        &self,
        sort: &str,
        domain: Option<&Expr>,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        let Some(domain) = domain else {
            let every = self.every_value(sort)?;
            return Ok(value_sets::Expression::Numbered(Box::new(every)));
        };
        if !self.model.is_integer_sort(sort) {
            return self.value_set(domain, bound, after).map(|values| *values);
        }
        let own = self.coding(sort).ok_or_else(indexed_expression)?;
        let integers = self.integer_operand(domain, bound, after)?;
        Ok(value_sets::Expression::Integers(integers, own))
    }

    /// The values of a domain whose condition holds, which may have no code
    /// (#464).
    pub(super) fn selected(
        &self,
        element: (&str, &str),
        domain: Option<&Expr>,
        condition: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        let values = self.visited(element.1, domain, bound, after)?;
        let condition = self.visiting(element, domain, bound, |bound| {
            self.predicate(condition, bound, after)
        })?;
        Ok(value_sets::Expression::Select(Box::new((
            values, condition,
        ))))
    }

    /// `selected` where the sort of the variable may be the domain.
    pub(super) fn chosen(
        &self,
        element: (&str, &str),
        domain: Option<&Expr>,
        condition: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        let whole = Expr::Name(element.1.to_owned());
        let domain = domain.unwrap_or(&whole);
        self.selected(element, Some(domain), condition, bound, after)
    }

    /// Reads the body of a binder that visits the values of its domain. The
    /// values of a whole sort count as if it were unrolled over them (#466).
    pub(super) fn visiting<T>(
        &self,
        (name, sort): (&str, &str),
        domain: Option<&Expr>,
        bound: &Bindings,
        read: impl FnOnce(&Bindings) -> Result<T, Unsupported>,
    ) -> Result<T, Unsupported> {
        let (held, inside) = (self.inside((name, sort), domain, bound))
            .ok_or_else(|| Unsupported::new(format!("the domain of {name} is not bounded")))?;
        let value = Local {
            name: name.to_owned(),
            held,
        };
        let (listed, before) = (self.listed(sort, domain, bound), self.nodes.get());
        // A binder around this one may have the same name.
        let mut bound = bound.clone();
        bound.remove(name);
        let body = self.computing(vec![value], &inside, || read(&bound))?;
        let inside = self.nodes.get() - before;
        self.spend_nodes(inside.saturating_mul(listed.saturating_sub(1)))?;
        Ok(body)
    }

    /// The fold with the values that facts fix in the ends of its range.
    fn pinned_ends(&self, fold: &Fold) -> Fold {
        let mut fold = fold.clone();
        if let Expr::Range(low, high) = &mut fold.domain {
            for end in [low, high] {
                **end = idealis_semantics::with_fixed_values(end, &self.pinned);
            }
        }
        fold
    }

    fn steps_of(
        &self,
        fold: &Fold,
        held: Held<'m>,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        let init = self.accumulator(held.sort, &fold.init, bound, after)?;
        let inside = (self.steps.borrow())
            .inside(self.model, &self.pinned_ends(fold))
            .ok_or_else(|| Unsupported::new("what a fold computes is not bounded"))?;
        let local = |name: &str, sort| {
            let holding = inside.name(name).ok_or_else(indexed_expression)?;
            Ok::<_, Unsupported>(Local {
                name: name.to_owned(),
                held: self.holding(sort, holding),
            })
        };
        let accumulator = local(&fold.accumulator, held.sort)?;
        let step = |body: &Expr| self.accumulator(held.sort, body, bound, after);
        let visits = if let Expr::Range(low, high) = &fold.domain {
            let (first, last) = (self.range_ends(low, high, bound))
                .and_then(|(low, high)| Some((i64::try_from(low).ok()?, i64::try_from(high).ok()?)))
                .ok_or_else(|| Unsupported::new("an end of a fold's range is not bounded"))?;
            let most = self.model.limits.get(Limit::Fold) as i128;
            if i128::from(last) - i128::from(first) >= most {
                return Err(Unsupported::new(
                    "a fold may visit too many elements to compute",
                ));
            }
            let ends = Box::new((
                self.scalar(low, bound, after)?,
                self.scalar(high, bound, after)?,
            ));
            let each = (first..=last).map(|integer| {
                let mut body = fold.body.clone();
                let (mut read, mut folds) = (false, Vec::new());
                idealis_syntax::walk::expressions(&mut body, &mut |expr| {
                    match expr {
                        Expr::Name(name) if *name == fold.element => {
                            *expr = Expr::Literal(integer);
                            read = true;
                        }
                        Expr::Fold(inner) => folds.push(inner.accumulator.clone()),
                        _ => {}
                    }
                    true
                });
                (body, read, folds)
            });
            let steps = self.computing(vec![accumulator], &inside, || {
                let mut steps = Vec::new();
                for (body, read, folds) in each {
                    // What the folds inside give may depend on the integer.
                    (self.results.borrow_mut()).retain(|name, _| !folds.contains(name));
                    self.scattered.borrow_mut().clear();
                    steps.push(step(&body)?);
                    if !read {
                        break;
                    }
                }
                Ok(steps)
            })?;
            Visits::Integers {
                ends,
                first,
                last,
                steps,
            }
        } else {
            let (layout, items, _) = self.sequence_expression(&fold.domain, bound, after, true)?;
            let sort = (self.declared_sort(&fold.element_sort)).ok_or_else(indexed_expression)?;
            let mut element = local(&fold.element, sort)?;
            // The elements of a sequence that is stored have codes.
            let computed = self.computed_items(&fold.domain)
                || self.computed_value(&fold.domain)
                || self.model.holds_range(sort) && builds_record(&fold.domain);
            element.held.open &= computed;
            let step = self.computing(vec![element, accumulator], &inside, || step(&fold.body))?;
            Visits::Items(layout, Box::new((items, step)))
        };
        Ok(Term::Loop(Box::new(Loop { init, visits })))
    }

    /// Reads what is inside a fold that binds `locals`.
    fn computing<T>(
        &self,
        locals: Vec<Local<'m>>,
        inside: &Steps,
        read: impl FnOnce() -> Result<T, Unsupported>,
    ) -> Result<T, Unsupported> {
        let around = self.locals.borrow().len();
        self.locals.borrow_mut().extend(locals);
        let steps = self.steps.replace(inside.clone());
        self.scattered.borrow_mut().clear();
        let result = read();
        self.scattered.borrow_mut().clear();
        self.steps.replace(steps);
        self.locals.borrow_mut().truncate(around);
        result
    }

    /// A value of `sort` as the accumulator holds it, with a code or not.
    fn accumulator(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        if self.integers.is_none() && self.model.is_integer_sort(sort) {
            let number = self.scalar(expr, bound, after)?;
            return Ok(Term::Integer(Box::new(number)));
        }
        self.indexed_field(sort, expr, bound, after, true)
    }
}

/// Whether a part of an expression is a record given with its integers, which
/// may be outside the range sorts of its fields.
fn builds_record(expr: &Expr) -> bool {
    let mut built = false;
    idealis_syntax::walk::expressions(&mut expr.clone(), &mut |part| {
        built |= matches!(part, Expr::Record(..));
        !built
    });
    built
}
