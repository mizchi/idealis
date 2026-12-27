//! `fold` written out (#386), and a value read from a relation an
//! expression builds (#387), for a checker without its own form of either.
use crate::{fixed_initial_values, initial::Fixed, with_fixed_values};
use idealis_syntax::{
    Compare, Expr, Fold, Formula, INT, Int, IntCompare, Limit, Model, Mult, Phase, SetOp, Shape,
    Steps,
};
use std::borrow::Cow;

/// The model with every fold replaced by the value of its last step, or why
/// it cannot be written out, and with `k.(r ++ a -> e)` and the like
/// replaced by the row they read. A model with neither is returned as it is.
pub fn written_out(model: &Model) -> Result<Cow<'_, Model>, String> {
    unrolled(model, false).map(|(model, _)| model)
}

/// `written_out`, except that a fold of single values stays a fold where it
/// takes more than a few nodes to write it out, for a checker that computes
/// one step after another (#460). The names that such a fold binds are its
/// own in the model, and the folds in its parts are replaced as elsewhere.
/// The second value tells whether one stays.
pub fn written_out_but_loops(model: &Model) -> Result<(Cow<'_, Model>, bool), String> {
    unrolled(model, true)
}

/// The most nodes of a fold that is written out where it may stay.
const SHORT: usize = 1_000;

fn unrolled(model: &Model, loops: bool) -> Result<(Cow<'_, Model>, bool), String> {
    let mut unrolled = model.clone();
    let mut unroller = Unroller {
        model,
        // A var's initial value is not its value in later states.
        fixed: fixed_initial_values(model)
            .into_iter()
            .filter(|(name, _)| model.relation(name).is_some_and(|relation| !relation.var))
            .collect(),
        bindings: Vec::new(),
        sorts: Vec::new(),
        nodes: 0,
        most: model.limits.get(Limit::Unroll),
        found: false,
        loops,
        kept: 0,
        substitutes: false,
        steps: Steps::default(),
    };
    let formulas = (unrolled.facts.iter_mut())
        .chain(&mut unrolled.init)
        .chain(
            unrolled
                .checks
                .iter_mut()
                .flat_map(|check| check.formulas_mut()),
        )
        .chain(unrolled.temporal.iter_mut().flat_map(|check| {
            std::iter::once(&mut check.formula)
                .chain(&mut check.trigger)
                .chain(check.until.as_mut().map(|until| &mut until.hold))
        }));
    for formula in formulas {
        unroller.formula(formula, Phase::Before)?;
    }
    for formula in unrolled.facts.iter_mut().chain(&mut unrolled.init) {
        unroller.defined(formula)?;
    }
    for check in &mut unrolled.transitions {
        unroller.sorts = (check.actions.first())
            .and_then(|name| model.actions.iter().find(|action| action.name == *name))
            .map_or_else(Vec::new, |action| action.params.clone());
        for formula in &mut check.formulas {
            unroller.formula(formula, Phase::Before)?;
        }
        // Checking the model again must not bring the folds back.
        check.named = None;
    }
    for action in &mut unrolled.actions {
        unroller.sorts.clone_from(&action.params);
        for domain in action.domains.values_mut() {
            unroller.expression(domain, Phase::Before)?;
        }
        for guard in &mut action.guards {
            unroller.formula(guard, Phase::Before)?;
        }
        for (name, value) in &mut action.assignments {
            unroller.expression(value, Phase::Before)?;
            unroller.stored(name, value)?;
        }
        // As for a transition: `value` is what the checkers read.
        action.named.clear();
        if let Some(result) = &mut action.result {
            unroller.expression(&mut result.value, Phase::Before)?;
        }
    }
    Ok(if unroller.found {
        (Cow::Owned(unrolled), unroller.kept > 0)
    } else {
        (Cow::Borrowed(model), false)
    })
}

struct Unroller<'m> {
    model: &'m Model,
    fixed: Fixed<'m>,
    /// The element and accumulator of each fold around the expression, with
    /// their values and the state those values are read in. A checked binder
    /// never shadows another name, so no binder captures a name in a value.
    bindings: Vec<(String, Expr, Phase)>,
    /// The sorts of the variables around the expression.
    sorts: Vec<(String, String)>,
    nodes: usize,
    /// The most nodes to write.
    most: usize,
    found: bool,
    /// Whether a long fold of single values stays a fold.
    loops: bool,
    /// How many folds stayed, which numbers the names that they bind.
    kept: usize,
    /// Whether only the names are replaced, and every fold stays.
    substitutes: bool,
    /// What the names hold that the folds around the expression bind.
    steps: Steps,
}

/// `value`, read in the state `from`, where the state `to` is read.
fn read_in(value: Expr, from: Phase, to: Phase) -> Expr {
    if from == to {
        value
    } else {
        Expr::At(from, Box::new(value))
    }
}

/// The nodes of an expression, those of its conditions included.
fn size(expression: &Expr) -> usize {
    fn formula(value: &Formula) -> usize {
        let int = |int: &Int| match int {
            Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => size(value),
            Int::Literal(_) => 1,
        };
        1 + match value {
            Formula::BesideConnective(..) => 0,
            Formula::Compare(_, left, right) => size(left) + size(right),
            Formula::Ints(_, left, right) => int(left) + int(right),
            Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                size(value)
            }
            Formula::Not(inner) => formula(inner),
            Formula::And(parts) => parts.iter().map(formula).sum(),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                formula(left) + formula(right)
            }
            Formula::Quantified(_, _, _, domain, body) => {
                domain.as_deref().map_or(0, size) + formula(body)
            }
        }
    }
    1 + match expression {
        Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => 0,
        Expr::If(condition, yes, no) => formula(condition) + size(yes) + size(no),
        Expr::Select(_, _, domain, predicate) => {
            domain.as_deref().map_or(0, size) + formula(predicate)
        }
        Expr::Fold(fold) => size(&fold.domain) + size(&fold.init) + size(&fold.body),
        Expr::Sum(_, _, left, right)
        | Expr::Map(_, _, left, right)
        | Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => size(left) + size(right),
        Expr::Count(inner)
        | Expr::Extremum(_, inner)
        | Expr::Choose(_, _, inner)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Field(inner, _)
        | Expr::Variant(_, Some(inner))
        | Expr::Payload(inner, _)
        | Expr::At(_, inner) => size(inner),
        Expr::Record(_, values)
        | Expr::Sequence(_, values)
        | Expr::SetLiteral(values)
        | Expr::Call(_, values) => values.iter().map(size).sum(),
        Expr::With(..) | Expr::Row(..) | Expr::Match(..) => {
            unreachable!("removed by type checking")
        }
    }
}

/// The rows of `r + a -> x + b -> y`, and `r`: `None` where the first row
/// is the start of the union.
fn added(relation: &Expr) -> (Option<&Expr>, Vec<(&Expr, &Expr)>) {
    let (mut rows, mut rest) = (Vec::new(), Some(relation));
    while let Some(relation) = rest {
        let (left, row) = match relation {
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, row) => (Some(&**left), &**row),
            row => (None, row),
        };
        let Expr::Binary(SetOp::Product, keys, value) = row else {
            break;
        };
        rows.push((&**keys, &**value));
        rest = left;
    }
    rows.reverse();
    (rest, rows)
}

fn union(parts: impl IntoIterator<Item = Expr>) -> Option<Expr> {
    (parts.into_iter())
        .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)))
}

/// A relation, and the rows that replace its rows of their keys: those of
/// `withoutKeys(r, a + b) + a -> x + b -> y` and `r ++ (a -> x + b -> y)`.
fn replaced(relation: &Expr) -> Option<(&Expr, Vec<(&Expr, &Expr)>)> {
    if let Expr::Binary(SetOp::Override, base, rows) = relation {
        // The checker showed the value of each added row nonempty.
        let (None, rows) = added(rows) else {
            return None;
        };
        return Some((base, rows));
    }
    let (Some(Expr::Binary(SetOp::WithoutKeys, base, removed)), rows) = added(relation) else {
        return None;
    };
    // The keys are joined in the order of the rows, the last one outermost.
    let mut keys = &**removed;
    for (key, _) in rows.iter().skip(1).rev() {
        let Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) = keys else {
            return None;
        };
        if right.as_ref() != *key {
            return None;
        }
        keys = left;
    }
    (keys == rows.first()?.0).then_some((base, rows))
}

fn at_least(value: &Expr, limit: i64) -> Formula {
    Formula::Ints(
        IntCompare::GreaterEqual,
        Int::Value(value.clone()),
        Int::Literal(limit),
    )
}

impl Unroller<'_> {
    fn spend(&mut self, nodes: usize) -> Result<(), String> {
        // A step that reads the accumulator several times copies the steps
        // before it that often.
        self.nodes += nodes;
        if self.nodes > self.most {
            return Err(format!(
                "a fold or a relation written out step by step exceeds {} nodes{}",
                self.most,
                self.model.limits.allowing_more(Limit::Unroll)
            ));
        }
        Ok(())
    }

    fn formula(&mut self, formula: &mut Formula, phase: Phase) -> Result<(), String> {
        self.spend(1)?;
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, left, right) => {
                self.expression(left, phase)?;
                self.expression(right, phase)
            }
            Formula::Ints(_, left, right) => {
                for side in [left, right] {
                    match side {
                        Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                            self.expression(value, phase)?;
                        }
                        Int::Literal(_) => {}
                    }
                }
                Ok(())
            }
            Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                self.expression(value, phase)
            }
            Formula::Not(inner) => self.formula(inner, phase),
            Formula::And(parts) => parts
                .iter_mut()
                .try_for_each(|part| self.formula(part, phase)),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left, phase)?;
                self.formula(right, phase)
            }
            Formula::Quantified(_, name, sort, domain, body) => {
                if let Some(domain) = domain {
                    self.expression(domain, phase)?;
                }
                self.binder(name, sort, domain.as_deref(), |own| {
                    own.formula(body, phase)
                })
            }
        }
    }

    /// Reads what is inside a binder.
    fn binder(
        &mut self,
        name: &str,
        sort: &str,
        domain: Option<&Expr>,
        read: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let inside = (self.steps.binder(self.model, (name, sort), domain))
            .ok_or_else(|| format!("the domain of {name} is not bounded"))?;
        let outside = std::mem::replace(&mut self.steps, inside);
        self.sorts.push((name.to_owned(), sort.to_owned()));
        let result = read(self);
        self.sorts.pop();
        self.steps = outside;
        result
    }

    fn expression(&mut self, expression: &mut Expr, phase: Phase) -> Result<(), String> {
        self.spend(1)?;
        match expression {
            Expr::Name(name) => {
                let Some((_, value, from)) =
                    self.bindings.iter().rev().find(|(bound, ..)| bound == name)
                else {
                    return Ok(());
                };
                let (value, from) = (value.clone(), *from);
                self.spend(size(&value))?;
                *expression = read_in(value, from, phase);
                Ok(())
            }
            Expr::Fold(fold) if self.substitutes => {
                self.expression(&mut fold.domain, phase)?;
                self.expression(&mut fold.init, phase)?;
                self.steps_body(fold, phase)
            }
            Expr::Fold(fold) => {
                self.found = true;
                *expression = if self.loops && fold.carries_rows().is_none() {
                    self.short_or_loop(fold, phase)?
                } else {
                    self.fold(fold, phase)?
                };
                Ok(())
            }
            Expr::At(inner_phase, inner) => {
                let phase = *inner_phase;
                self.expression(inner, phase)
            }
            Expr::Field(receiver, field) => {
                // Only the field of an accumulator is copied.
                if let Expr::Name(name) = receiver.as_ref()
                    && let Some((_, value, from)) =
                        self.bindings.iter().rev().find(|(bound, ..)| bound == name)
                {
                    let (value, from) = (self.field(value, field), *from);
                    self.spend(size(&value))?;
                    *expression = read_in(value, from, phase);
                    return Ok(());
                }
                self.expression(receiver, phase)?;
                let value = self.field(receiver, field);
                *expression = value;
                Ok(())
            }
            Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => Ok(()),
            Expr::If(condition, yes, no) => {
                self.formula(condition, phase)?;
                self.expression(yes, phase)?;
                self.expression(no, phase)
            }
            Expr::Select(name, sort, domain, predicate) => {
                if let Some(domain) = domain {
                    self.expression(domain, phase)?;
                }
                self.binder(name, sort, domain.as_deref(), |own| {
                    own.formula(predicate, phase)
                })
            }
            Expr::Sum(name, sort, domain, body) | Expr::Map(name, sort, domain, body) => {
                self.expression(domain, phase)?;
                self.binder(name, sort, Some(domain), |own| own.expression(body, phase))
            }
            Expr::Binary(SetOp::Join, key, relation) => {
                self.expression(key, phase)?;
                self.expression(relation, phase)?;
                if self.computes_values(relation)
                    && let Some(value) = self.row(key, relation, phase)?
                {
                    self.found = true;
                    *expression = value;
                }
                Ok(())
            }
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => {
                self.expression(left, phase)?;
                self.expression(right, phase)
            }
            Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Variant(_, Some(inner))
            | Expr::Payload(inner, _) => self.expression(inner, phase),
            Expr::Record(_, values) | Expr::Sequence(_, values) => values
                .iter_mut()
                .try_for_each(|value| self.expression(value, phase)),
            Expr::SetLiteral(_)
            | Expr::Call(..)
            | Expr::With(..)
            | Expr::Row(..)
            | Expr::Match(..) => {
                unreachable!("removed by type checking")
            }
        }
    }

    /// `r = e` in the constraints of the first state is computed as a write
    /// of `r` (#389), so its rows are stored as those of an update.
    fn defined(&mut self, formula: &mut Formula) -> Result<(), String> {
        match formula {
            Formula::And(parts) => parts.iter_mut().try_for_each(|part| self.defined(part)),
            Formula::Compare(Compare::Equal, Expr::Name(name), value)
            | Formula::Compare(Compare::Equal, value, Expr::Name(name)) => self.stored(name, value),
            _ => Ok(()),
        }
    }

    /// A stored relation to integers whose computed rows are not all rows it
    /// keeps: `(r ++ a -> x) ++ b -> y` and `withoutKeys(r ++ a -> x, b)`
    /// become one row for each key, since a row that is overridden or
    /// removed is not stored and may leave the scope.
    fn stored(&mut self, name: &str, value: &mut Expr) -> Result<(), String> {
        const KEY: &str = "_rmodel_row";
        let Some(Shape::Binary { from, to, .. }) =
            self.model.relation(name).map(|relation| &relation.shape)
        else {
            return Ok(());
        };
        if !self.model.is_integer_sort(to) || self.keeps_rows(value) || !self.keys_in(value, from) {
            return Ok(());
        }
        self.sorts.push((KEY.to_owned(), from.clone()));
        let row = self.row(&Expr::Name(KEY.to_owned()), value, Phase::Before);
        self.sorts.pop();
        if let Some(row) = row? {
            self.found = true;
            *value = Expr::Map(
                KEY.to_owned(),
                from.clone(),
                Box::new(Expr::Name(from.clone())),
                Box::new(row),
            );
        }
        Ok(())
    }

    /// Whether a checker that computes an integer only to store it can store
    /// the relation as it is written: it keeps every row that it computes.
    fn keeps_rows(&self, value: &Expr) -> bool {
        // The conditionals around the whole value choose what to store.
        if let Expr::If(_, yes, no) = value {
            return self.keeps_rows(yes) && self.keeps_rows(no);
        }
        fn kept(unroller: &Unroller<'_>, value: &Expr) -> bool {
            !unroller.computes_values(value)
                || match value {
                    Expr::Binary(SetOp::Product, ..) => true,
                    Expr::Binary(SetOp::Union, left, right) => {
                        kept(unroller, left) && kept(unroller, right)
                    }
                    Expr::Binary(SetOp::Override, base, added) => {
                        !unroller.computes_values(base) && kept(unroller, added)
                    }
                    Expr::Map(_, sort, domain, _) => {
                        matches!(domain.as_ref(), Expr::Name(whole) if whole == sort)
                    }
                    _ => false,
                }
        }
        kept(self, value)
    }

    /// Whether every key that a relation adds is one of the atoms of `sort`,
    /// so that counting them finds every row. A range sort holds integers,
    /// and a key outside it breaks the declaration, so it must not be lost.
    fn keys_in(&self, relation: &Expr, sort: &str) -> bool {
        if self.model.is_value(sort) {
            return false;
        }
        if !self.model.is_integer_sort(sort) {
            return true;
        }
        let within = |found: &str| found == sort || self.model.subsort(found, sort);
        // Whether `named` holds for each part of a set of keys.
        fn all(keys: &Expr, named: &impl Fn(&Expr) -> bool) -> bool {
            match keys {
                Expr::None => true,
                Expr::If(_, left, right)
                | Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                    all(left, named) && all(right, named)
                }
                key => named(key),
            }
        }
        let bounds = self.model.range_bounds(sort);
        let named = |key: &Expr| match key {
            Expr::Name(whole) if within(whole) => true,
            Expr::Literal(value) => bounds.is_some_and(|(low, high)| (low..=high).contains(value)),
            key => self.sort(key).is_some_and(|found| within(&found)),
        };
        match relation {
            Expr::None => true,
            Expr::Name(name) => (self.model.relation(name)).is_some_and(
                |relation| matches!(&relation.shape, Shape::Binary { from, .. } if within(from)),
            ),
            Expr::If(_, left, right)
            | Expr::Binary(SetOp::Union | SetOp::SetUnion | SetOp::Override, left, right) => {
                self.keys_in(left, sort) && self.keys_in(right, sort)
            }
            // What these take away has no row in the result.
            Expr::Binary(
                SetOp::WithoutKeys | SetOp::Difference | SetOp::SetDifference | SetOp::Intersection,
                left,
                _,
            ) => self.keys_in(left, sort),
            Expr::Binary(SetOp::Product, keys, _) => all(keys, &named),
            Expr::Map(_, bound, keys, _) => within(bound) || all(keys, &named),
            _ => false,
        }
    }

    /// Whether an expression gives a relation, or a value of one, that holds
    /// integers computed from the state. A relation of stored values and
    /// literals needs no rewriting: a checker holds it as a set of rows.
    fn computes_values(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Arith(..)
            | Expr::Count(_)
            | Expr::Length(_)
            | Expr::Sum(..)
            | Expr::Fold(_)
            | Expr::Extremum(..) => true,
            Expr::Literal(value) => {
                (self.model.scope.ints).is_some_and(|(low, high)| !(low..=high).contains(value))
            }
            Expr::At(_, inner) => self.computes_values(inner),
            Expr::Map(_, _, _, value) | Expr::Binary(SetOp::Product | SetOp::Join, _, value) => {
                self.computes_values(value)
            }
            Expr::If(_, left, right) | Expr::Binary(_, left, right) | Expr::Append(left, right) => {
                self.computes_values(left) || self.computes_values(right)
            }
            Expr::Sequence(_, items) | Expr::Record(_, items) => {
                items.iter().any(|item| self.computes_values(item))
            }
            Expr::Variant(_, Some(value)) | Expr::Field(value, _) | Expr::Payload(value, _) => {
                self.computes_values(value)
            }
            Expr::Elements(seq)
            | Expr::Index(seq, _)
            | Expr::Tail(seq)
            | Expr::Take(seq, _)
            | Expr::RemoveAt(seq, _)
            | Expr::RemoveAll(seq, _) => self.computes_values(seq),
            _ => false,
        }
    }

    /// `key.relation` for a relation the expression builds: the value of the
    /// one row it reads, or `None` where the join stays as it is. `key` is
    /// one value, read in `phase`.
    fn row(&mut self, key: &Expr, relation: &Expr, phase: Phase) -> Result<Option<Expr>, String> {
        let Some(sort) = self.sort(key) else {
            return Ok(None);
        };
        self.spend(1 + size(key))?;
        // `value` for the keys in `keys`, and `other` for the rest.
        let chosen = |unroller: &Self, keys: &Expr, value: Expr, other: Expr| {
            let every = matches!(keys, Expr::Name(name) if *name == sort
                || unroller.model.subsort(&sort, name));
            if every || keys == key {
                return value;
            }
            let member = Formula::Compare(Compare::In, key.clone(), keys.clone());
            Expr::If(
                Box::new(Formula::And(vec![member])),
                Box::new(value),
                Box::new(other),
            )
        };
        let read = |unroller: &mut Self, relation: &Expr| {
            Ok::<_, String>(match unroller.row(key, relation, phase)? {
                Some(value) => value,
                None => {
                    unroller.spend(size(relation))?;
                    Expr::Binary(
                        SetOp::Join,
                        Box::new(key.clone()),
                        Box::new(relation.clone()),
                    )
                }
            })
        };
        Ok(Some(match relation {
            Expr::Binary(SetOp::Product, keys, value) => {
                self.spend(size(keys) + size(value))?;
                chosen(self, keys, value.as_ref().clone(), Expr::None)
            }
            Expr::Map(name, _, keys, body) => {
                self.bindings.push((name.clone(), key.clone(), phase));
                let mut value = body.as_ref().clone();
                let result = self.expression(&mut value, phase);
                self.bindings.pop();
                result?;
                self.spend(size(keys))?;
                chosen(self, keys, value, Expr::None)
            }
            relation if let Some((base, rows)) = replaced(relation) => {
                let other = read(self, base)?;
                for (keys, value) in &rows {
                    self.spend(2 * size(keys) + size(value))?;
                }
                if let [(keys, value)] = rows[..] {
                    return Ok(Some(chosen(self, keys, value.clone(), other)));
                }
                // Keys that meet hold the values of all their rows, so none
                // of the rows stands for the others (#421).
                let values = union(
                    (rows.iter())
                        .map(|(keys, value)| chosen(self, keys, (*value).clone(), Expr::None)),
                );
                let keys = union(rows.iter().map(|(keys, _)| (*keys).clone()));
                let (values, keys) = values.zip(keys).expect("a relation with a row");
                chosen(self, &keys, values, other)
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                let (left, right) = (read(self, left)?, read(self, right)?);
                Expr::Binary(SetOp::Union, Box::new(left), Box::new(right))
            }
            // One key has the same rows on both sides or not.
            Expr::Binary(
                op @ (SetOp::Difference | SetOp::SetDifference | SetOp::Intersection),
                left,
                right,
            ) => {
                let (left, right) = (read(self, left)?, read(self, right)?);
                Expr::Binary(*op, Box::new(left), Box::new(right))
            }
            Expr::Binary(SetOp::WithoutKeys, base, removed) => {
                let other = read(self, base)?;
                self.spend(size(removed))?;
                chosen(self, removed, Expr::None, other)
            }
            Expr::If(condition, yes, no) => {
                let (yes, no) = (read(self, yes)?, read(self, no)?);
                Expr::If(condition.clone(), Box::new(yes), Box::new(no))
            }
            _ => return Ok(None),
        }))
    }

    /// The sort of an expression that is one value by its form.
    fn sort(&self, key: &Expr) -> Option<String> {
        let name = match key {
            Expr::Name(name) => name,
            Expr::Literal(_) => return Some(INT.to_owned()),
            _ => return None,
        };
        (self.sorts.iter().rev())
            .find_map(|(bound, sort)| (bound == name).then(|| sort.clone()))
            .or_else(|| self.model.member(name).map(str::to_owned))
            .or_else(|| match &self.model.relation(name)?.shape {
                Shape::Unary {
                    sig,
                    mult: Mult::One,
                } => Some(sig.clone()),
                _ => None,
            })
    }

    /// `value.field`, read from the record literals the value chooses
    /// between, so that an accumulator of several fields needs no value of
    /// its own at each step.
    fn field(&self, value: &Expr, field: &str) -> Expr {
        match value {
            Expr::Record(name, values) => {
                let index = (self.model.record(name))
                    .and_then(|record| record.fields.iter().position(|(name, _)| name == field))
                    .expect("a field resolved by the checker");
                values[index].clone()
            }
            Expr::If(condition, yes, no) => Expr::If(
                condition.clone(),
                Box::new(self.field(yes, field)),
                Box::new(self.field(no, field)),
            ),
            Expr::At(phase, inner) => Expr::At(*phase, Box::new(self.field(inner, field))),
            value => Expr::Field(Box::new(value.clone()), field.to_owned()),
        }
    }

    /// The body of a fold that stays.
    fn steps_body(&mut self, fold: &mut Fold, phase: Phase) -> Result<(), String> {
        let sorts = self.sorts.len();
        (self.sorts).push((fold.element.clone(), fold.element_sort.clone()));
        if fold.carries_rows().is_none() {
            (self.sorts).push((fold.accumulator.clone(), fold.accumulator_sort.clone()));
        }
        let result = self.expression(&mut fold.body, phase);
        self.sorts.truncate(sorts);
        result
    }

    /// A fold of single values written out where that is short, and as a
    /// fold with names of its own elsewhere.
    fn short_or_loop(&mut self, fold: &Fold, phase: Phase) -> Result<Expr, String> {
        let (nodes, most) = (self.nodes, self.most);
        self.most = most.min(nodes + SHORT);
        let written = self.fold(fold, phase);
        self.most = most;
        if written.is_ok() || self.nodes <= nodes + SHORT {
            return written;
        }
        self.nodes = nodes;
        self.kept += 1;
        let mut kept = Fold {
            element: format!("{}#{}", fold.element, self.kept),
            accumulator: format!("{}#{}", fold.accumulator, self.kept),
            ..fold.clone()
        };
        if let Some((low, high)) = fold.ends(self.model) {
            kept.domain = Expr::Range(Box::new(low.clone()), Box::new(high.clone()));
        }
        self.expression(&mut kept.domain, phase)?;
        self.expression(&mut kept.init, phase)?;
        // What the names hold is read from the folds in the body as they are
        // written, so the names around them are replaced first.
        let around = self.bindings.len();
        for (name, own) in [
            (&fold.element, &kept.element),
            (&fold.accumulator, &kept.accumulator),
        ] {
            (self.bindings).push((name.clone(), Expr::Name(own.clone()), phase));
        }
        let substitutes = std::mem::replace(&mut self.substitutes, true);
        let result = self.steps_body(&mut kept, phase);
        self.substitutes = substitutes;
        self.bindings.truncate(around);
        result?;
        let pinned = self.pinned_ends(&kept);
        let steps = (self.steps.fold_steps(self.model, &pinned))
            .ok_or("the elements that a fold visits are not bounded")?;
        if steps > self.model.limits.get(Limit::Fold) {
            return Err("a fold may visit too many elements to compute".to_owned());
        }
        let inside = (self.steps.inside(self.model, &pinned))
            .ok_or("what a fold computes is not bounded")?;
        let outside = std::mem::replace(&mut self.steps, inside);
        let bindings = std::mem::take(&mut self.bindings);
        let result = self.steps_body(&mut kept, phase);
        self.bindings = bindings;
        self.steps = outside;
        result?;
        Ok(Expr::Fold(Box::new(kept)))
    }

    /// The fold with the values that facts fix in the ends of its range.
    fn pinned_ends(&self, fold: &Fold) -> Fold {
        let mut fold = fold.clone();
        if let Expr::Range(low, high) = &mut fold.domain {
            for end in [low, high] {
                **end = with_fixed_values(end, &self.fixed);
            }
        }
        fold
    }

    fn fold(&mut self, fold: &Fold, phase: Phase) -> Result<Expr, String> {
        let mut value = fold.init.clone();
        self.expression(&mut value, phase)?;
        if let Some((low, high)) = fold.ends(self.model) {
            let (mut low, mut high) = (low.clone(), high.clone());
            self.expression(&mut low, phase)?;
            self.expression(&mut high, phase)?;
            let (least_low, last_low) = self.bounds(&low)?;
            let (least_high, last) = self.bounds(&high)?;
            if last - least_low >= self.model.limits.get(Limit::Fold) as i64 {
                return Err("a fold may visit too many elements to write out".to_owned());
            }
            if least_low == last_low {
                let elements = (least_low..=last)
                    .map(|element| {
                        let visited = (element > least_high).then(|| at_least(&high, element));
                        (Expr::Literal(element), visited)
                    })
                    .collect();
                return self.prefix(fold, value, elements, phase);
            }
            for element in least_low..=last {
                let next = self.step(fold, &value, Expr::Literal(element), phase)?;
                let visited = Formula::And(vec![
                    Formula::Ints(
                        IntCompare::LessEqual,
                        Int::Value(low.clone()),
                        Int::Literal(element),
                    ),
                    at_least(&high, element),
                ]);
                self.spend(size(&low) + size(&high) + size(&value))?;
                value = Expr::If(Box::new(visited), Box::new(next), Box::new(value));
            }
            return Ok(value);
        }
        let mut domain = fold.domain.clone();
        self.expression(&mut domain, phase)?;
        let elements = if let Expr::Sequence(_, items) = domain {
            items.into_iter().map(|item| (item, None)).collect()
        } else {
            // The length is bounded for the domain as written out, which
            // shows how long an accumulator it reads has grown.
            let written = Fold {
                domain,
                ..fold.clone()
            };
            let steps = (self.steps.fold_steps(self.model, &written))
                .ok_or("the length of a fold's domain is not bounded")?;
            let domain = Box::new(written.domain);
            let length = Expr::Length(domain.clone());
            self.spend(2 * steps * size(&domain))?;
            (0..steps as i64)
                .map(|index| {
                    let item = Expr::Index(domain.clone(), Box::new(Expr::Literal(index)));
                    (item, Some(at_least(&length, index + 1)))
                })
                .collect()
        };
        self.prefix(fold, value, elements, phase)
    }

    /// The least and the greatest integer an end of a range may be.
    fn bounds(&self, end: &Expr) -> Result<(i64, i64), String> {
        let end = with_fixed_values(end, &self.fixed);
        (self.steps.integer_bounds(self.model, &end))
            .and_then(|(low, high)| Some((i64::try_from(low).ok()?, i64::try_from(high).ok()?)))
            .ok_or_else(|| "an end of a fold's range is not bounded".to_owned())
    }

    /// The steps over `elements`, where a condition tells whether an element
    /// and those before it are visited: the first that fails ends the fold,
    /// so each step reads the accumulator with no condition of its own.
    fn prefix(
        &mut self,
        fold: &Fold,
        init: Expr,
        elements: Vec<(Expr, Option<Formula>)>,
        phase: Phase,
    ) -> Result<Expr, String> {
        let mut ended = Vec::new();
        let mut value = init;
        for (element, visited) in elements {
            let next = self.step(fold, &value, element, phase)?;
            let before = std::mem::replace(&mut value, next);
            if let Some(visited) = visited {
                ended.push((visited, before));
            }
        }
        Ok(ended
            .into_iter()
            .rev()
            .fold(value, |rest, (visited, before)| {
                Expr::If(Box::new(visited), Box::new(rest), Box::new(before))
            }))
    }

    /// The body with the element and the accumulator in place of their names.
    fn step(
        &mut self,
        fold: &Fold,
        accumulator: &Expr,
        element: Expr,
        phase: Phase,
    ) -> Result<Expr, String> {
        self.bindings.push((fold.element.clone(), element, phase));
        self.bindings
            .push((fold.accumulator.clone(), accumulator.clone(), phase));
        let mut body = fold.body.clone();
        let result = self.expression(&mut body, phase);
        self.bindings.truncate(self.bindings.len() - 2);
        result.map(|()| body)
    }
}
