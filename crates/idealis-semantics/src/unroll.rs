//! `fold` written out, for a checker without one of its own (#386).
use crate::{fixed_initial_values, initial::Fixed, with_fixed_values};
use idealis_syntax::{
    Expr, Fold, Formula, Int, IntCompare, Model, Phase, fold_steps, integer_bounds,
};
use std::borrow::Cow;

/// Expression nodes that written-out folds may add. A step that reads the
/// accumulator several times copies the steps before it that often.
const MAX_NODES: usize = 250_000;

/// The model with every fold replaced by the value of its last step, or why
/// it cannot be written out. A model without a fold is returned as it is.
pub fn without_folds(model: &Model) -> Result<Cow<'_, Model>, String> {
    let mut unrolled = model.clone();
    let mut unroller = Unroller {
        model,
        // A var's initial value is not its value in later states.
        fixed: fixed_initial_values(model)
            .into_iter()
            .filter(|(name, _)| model.relation(name).is_some_and(|relation| !relation.var))
            .collect(),
        bindings: Vec::new(),
        nodes: 0,
        found: false,
    };
    let formulas = (unrolled.facts.iter_mut())
        .chain(&mut unrolled.init)
        .chain(unrolled.checks.iter_mut().map(|check| &mut check.formula))
        .chain(unrolled.temporal.iter_mut().flat_map(|check| {
            std::iter::once(&mut check.formula)
                .chain(&mut check.trigger)
                .chain(check.until.as_mut().map(|until| &mut until.hold))
        }))
        .chain(
            unrolled
                .transitions
                .iter_mut()
                .map(|check| &mut check.formula),
        );
    for formula in formulas {
        unroller.formula(formula, Phase::Before)?;
    }
    for action in &mut unrolled.actions {
        for domain in action.domains.values_mut() {
            unroller.expression(domain, Phase::Before)?;
        }
        for guard in &mut action.guards {
            unroller.formula(guard, Phase::Before)?;
        }
        for (_, value) in &mut action.assignments {
            unroller.expression(value, Phase::Before)?;
        }
    }
    Ok(if unroller.found {
        Cow::Owned(unrolled)
    } else {
        Cow::Borrowed(model)
    })
}

struct Unroller<'m> {
    model: &'m Model,
    fixed: Fixed<'m>,
    /// The element and accumulator of each fold around the expression, with
    /// their values and the state those values are read in. A checked binder
    /// never shadows another name, so no binder captures a name in a value.
    bindings: Vec<(String, Expr, Phase)>,
    nodes: usize,
    found: bool,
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
        Expr::With(..) | Expr::Row(..) => unreachable!("removed by type checking"),
    }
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
        self.nodes += nodes;
        if self.nodes > MAX_NODES {
            return Err(format!(
                "a fold written out step by step exceeds {MAX_NODES} nodes"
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
            Formula::Quantified(_, _, _, domain, body) => {
                if let Some(domain) = domain {
                    self.expression(domain, phase)?;
                }
                self.formula(body, phase)
            }
        }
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
            Expr::Fold(fold) => {
                self.found = true;
                *expression = self.fold(fold, phase)?;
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
            Expr::Select(_, _, domain, predicate) => {
                if let Some(domain) = domain {
                    self.expression(domain, phase)?;
                }
                self.formula(predicate, phase)
            }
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
            Expr::SetLiteral(_) | Expr::Call(..) | Expr::With(..) | Expr::Row(..) => {
                unreachable!("removed by type checking")
            }
        }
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

    fn fold(&mut self, fold: &Fold, phase: Phase) -> Result<Expr, String> {
        let mut value = fold.init.clone();
        self.expression(&mut value, phase)?;
        if let Some((low, high)) = fold.ends(self.model) {
            let (mut low, mut high) = (low.clone(), high.clone());
            self.expression(&mut low, phase)?;
            self.expression(&mut high, phase)?;
            let (least_low, last_low) = self.bounds(&low)?;
            let (least_high, last) = self.bounds(&high)?;
            if last - least_low >= idealis_syntax::MAX_FOLD_STEPS {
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
            let steps = fold_steps(self.model, &written)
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
        integer_bounds(self.model, &end)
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
