//! Folds that are computed one step after another (#460), and the names
//! that they bind.
use super::*;
use idealis_syntax::{Fold, Holding};

pub(super) const MAY_LEAVE: &str = "a value that a fold computes may leave its sort, which is supported only where it is stored, compared or counted";

/// Names of the values that a quantifier or a `sum` carries over the elements
/// of a computed sequence (#461). They cannot be written in a model.
const CARRIED: &str = "carried value";
/// As `CARRIED`, over a set: equal elements are visited once.
const CARRIED_OVER_SET: &str = "carried value over a set";

/// What is known of a value that a fold binds or gives.
#[derive(Clone, Copy)]
pub(super) struct Held<'m> {
    pub(super) sort: &'m str,
    /// Whether the value, or a part of it, may have no code, because an
    /// integer or the length of a sequence in it may leave its sort.
    pub(super) open: bool,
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

    fn declared_sort(&self, sort: &str) -> Option<&'m str> {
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
                    pending.extend(ty.children());
                }
            }
            open
        };
        Held {
            sort,
            open,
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
        let long = (self.model.sequence(held.sort)).is_some_and(|own| held.length > own.max);
        if !write && (held.open || long) {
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

    /// The sequence whose elements a binder of `sort` visits one by one
    /// (#461), since they may have no code to unroll the binder over. A copy
    /// of a binder, inside another one that does, visits them as well.
    pub(super) fn computed_elements(&self, name: &str, sort: &str, domain: &Expr) -> Option<Expr> {
        let sequence = match domain {
            Expr::Elements(sequence) => sequence.as_ref().clone(),
            Expr::At(phase, inner) => {
                Expr::At(*phase, Box::new(self.computed_elements(name, sort, inner)?))
            }
            _ => return None,
        };
        let computed = self.is_local(name)
            || self.computed_value(domain)
            || self.model.is_integer_sort(sort) && self.computed_integers(domain);
        computed.then_some(sequence)
    }

    /// Whether the body holds for every element, or for one: a fold that
    /// carries 1 once it has found an element that decides the answer.
    pub(super) fn quantified_elements(
        &self,
        kind: Quantifier,
        (name, sort): (&str, &str),
        sequence: Expr,
        body: &Formula,
    ) -> Formula {
        let carried = self.carried(CARRIED);
        let (kept, found) = (
            Box::new(Expr::Name(carried.clone())),
            Box::new(Expr::Literal(1)),
        );
        let (yes, no, answer) = match kind {
            Quantifier::All => (kept, found, 0),
            Quantifier::Some => (found, kept, 1),
        };
        let step = Expr::If(Box::new(body.clone()), yes, no);
        Formula::Ints(
            IntCompare::Equal,
            Int::Value(over_elements((name, sort), carried, sequence, step)),
            Int::Value(Expr::Literal(answer)),
        )
    }

    /// The sum of the body over the elements, equal ones counted once.
    pub(super) fn summed_elements(
        &self,
        element: (&str, &str),
        sequence: Expr,
        body: &Expr,
    ) -> Expr {
        let carried = self.carried(CARRIED_OVER_SET);
        let step = Expr::Arith(
            Arith::Add,
            Box::new(Expr::Name(carried.clone())),
            Box::new(body.clone()),
        );
        over_elements(element, carried, sequence, step)
    }

    /// A name of its own, since what is known of a fold is kept by the name
    /// of its accumulator.
    fn carried(&self, purpose: &str) -> String {
        let number = self.carried.get();
        self.carried.set(number + 1);
        format!("{purpose} {number}")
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
            let (first, last) = (self.range_ends(low, high))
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
            // A binder around this one may have the same name.
            let mut nested = bound.clone();
            nested.remove(&fold.element);
            let step = self.computing(vec![element, accumulator], &inside, || {
                self.accumulator(held.sort, &fold.body, &nested, after)
            })?;
            Visits::Items {
                layout,
                once: fold.accumulator.starts_with(CARRIED_OVER_SET),
                parts: Box::new((items, step)),
            }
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
        let result = read();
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

/// `fold(name: sequence, carried = 0 | step)`.
fn over_elements((name, sort): (&str, &str), carried: String, sequence: Expr, step: Expr) -> Expr {
    Expr::Fold(Box::new(Fold {
        element: name.to_owned(),
        element_sort: sort.to_owned(),
        accumulator: carried,
        accumulator_sort: idealis_syntax::INT.to_owned(),
        accumulator_type: None,
        domain: sequence,
        init: Expr::Literal(0),
        body: step,
    }))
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
