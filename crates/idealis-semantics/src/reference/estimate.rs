//! How many conditions one evaluation of a formula tests, estimated before the
//! evaluator starts (plan 0165).
use super::Universe;
use idealis_syntax::{Draws, Expr, Fold, Formula, Int, Limit, Model};

/// How the size of a domain is estimated.
enum Estimate<'e, 'm> {
    /// By the type of its values alone.
    Types(&'e Universe<'m>),
    /// By what the domain is made of as well, which takes longer (#501).
    Domains(&'e Universe<'m>, Draws<'m>),
}

impl<'e, 'm> Estimate<'e, 'm> {
    /// How many values a binder takes, and the estimate of its body.
    fn binder(&self, variable: (&str, &str), domain: Option<&Expr>) -> (u128, Option<Self>) {
        let (_, sort) = variable;
        match self {
            Self::Types(universe) => (binder_size(universe, sort, domain), None),
            Self::Domains(universe, draws) => {
                let every = binder_size(universe, sort, domain);
                let (drawn, inside) = match domain {
                    Some(domain) => draws.binder(variable, domain),
                    None => (None, draws.whole(variable)),
                };
                let size = drawn.map_or(every, |drawn| drawn.min(every));
                (size, Some(Self::Domains(universe, inside)))
            }
        }
    }

    /// How many elements a fold visits, and the estimate of its body.
    fn fold(&self, fold: &Fold) -> (u128, Option<Self>) {
        match self {
            Self::Types(universe) => {
                let steps = idealis_syntax::fold_steps(universe.model, fold).unwrap_or(0);
                (steps as u128, None)
            }
            Self::Domains(universe, draws) => {
                let (steps, inside) = draws.fold(fold);
                (steps.unwrap_or(0), Some(Self::Domains(universe, inside)))
            }
        }
    }

    /// How many atomic conditions one evaluation of `formula` tests: one per
    /// comparison, multiplied by the size of every enclosing quantifier, sum
    /// or selection, and summed over the parts of a connective.
    fn formula(&self, formula: &Formula) -> u128 {
        let expr = |e: &Expr| self.expression(e);
        let int = |i: &Int| match i {
            Int::Count(e) | Int::Value(e) | Int::LocatedValue(e, _) => expr(e),
            Int::Literal(_) => 0,
        };
        let leaf = |inner: u128| inner.max(1);
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, left, right) => leaf(expr(left).saturating_add(expr(right))),
            Formula::Ints(_, left, right) => leaf(int(left).saturating_add(int(right))),
            Formula::Mult(_, e) | Formula::Empty(e) | Formula::HasTag(e, _) => leaf(expr(e)),
            Formula::Not(inner) => self.formula(inner),
            Formula::And(parts) => {
                (parts.iter()).fold(0, |sum, part| sum.saturating_add(self.formula(part)))
            }
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left).saturating_add(self.formula(right))
            }
            // Every binding is enumerated even when the body tests nothing.
            Formula::Quantified(_, name, sort, domain, body) => {
                let (size, inside) = self.binder((name, sort), domain.as_deref());
                (domain.as_deref().map_or(0, expr)).saturating_add(
                    size.saturating_mul(inside.as_ref().unwrap_or(self).formula(body).max(1)),
                )
            }
        }
    }

    /// The conditions an expression tests: those of its selections and
    /// conditionals, none for a plain value.
    fn expression(&self, expression: &Expr) -> u128 {
        let expr = |e: &Expr| self.expression(e);
        match expression {
            Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Name(_) | Expr::None | Expr::Literal(_) => 0,
            Expr::Select(name, sort, domain, predicate) => {
                let (size, inside) = self.binder((name, sort), domain.as_deref());
                (domain.as_deref().map_or(0, expr)).saturating_add(
                    size.saturating_mul(inside.as_ref().unwrap_or(self).formula(predicate).max(1)),
                )
            }
            // The domain is evaluated once; the body once per value of it.
            Expr::Sum(name, sort, domain, body) | Expr::Map(name, sort, domain, body) => {
                let (size, inside) = self.binder((name, sort), Some(domain));
                expr(domain).saturating_add(
                    size.saturating_mul(inside.as_ref().unwrap_or(self).expression(body).max(1)),
                )
            }
            // The body once per element.
            Expr::Fold(fold) => {
                let (steps, inside) = self.fold(fold);
                let body = inside.as_ref().unwrap_or(self).expression(&fold.body);
                expr(&fold.domain)
                    .saturating_add(expr(&fold.init))
                    .saturating_add(steps.saturating_mul(body.max(1)))
            }
            Expr::If(condition, then, otherwise) => (self.formula(condition))
                .saturating_add(expr(then))
                .saturating_add(expr(otherwise)),
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => expr(left).saturating_add(expr(right)),
            Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::At(_, inner) => expr(inner),
            Expr::Record(_, fields) | Expr::Sequence(_, fields) => fields
                .iter()
                .fold(0, |sum, field| sum.saturating_add(expr(field))),
            Expr::Variant(_, payload) => payload.as_deref().map_or(0, expr),
        }
    }
}

/// How many values a sort gives a binder: its atoms, or the integers of a
/// range with literal ends, which may reach past the scope (#267).
fn binder_size(universe: &Universe<'_>, sort: &str, domain: Option<&Expr>) -> u128 {
    match domain {
        Some(Expr::Range(low, high)) => match (low.as_ref(), high.as_ref()) {
            (Expr::Literal(low), Expr::Literal(high)) => {
                u128::try_from(i128::from(*high) - i128::from(*low) + 1).unwrap_or(0)
            }
            _ => universe.size(sort) as u128,
        },
        _ => universe.size(sort) as u128,
    }
}

/// The first formula whose quantifiers expand more than the limit.
///
/// The body of a quantifier is evaluated for each value of its domain, so
/// nested quantifiers over a wide integer scope would run for hours; the
/// evaluator declines such a model and leaves it to a checker with a search
/// budget. Only a formula over types too large for the limit has its domains
/// read (#501).
pub(super) fn large_quantifier(model: &Model, universe: &Universe<'_>) -> Option<(String, u128)> {
    let most = model.limits.get(Limit::Tests) as u128;
    let types = Estimate::Types(universe);
    let excess = |conditions: &dyn Fn(&Estimate<'_, '_>) -> u128| {
        (conditions(&types) > most)
            .then(|| conditions(&Estimate::Domains(universe, Draws::new(model))))
            .filter(|&conditions| conditions > most)
    };
    let mut formulas: Vec<(String, &Formula)> = Vec::new();
    formulas.extend(model.facts.iter().map(|f| ("fact".to_owned(), f)));
    formulas.extend(model.init.iter().map(|f| ("init".to_owned(), f)));
    formulas.extend((model.checks.iter()).flat_map(|check| {
        check
            .formulas()
            .map(|formula| (check.name.clone(), formula))
    }));
    formulas.extend(
        (model.transitions.iter())
            .flat_map(|t| t.formulas.iter().map(|formula| (t.name.clone(), formula))),
    );
    for temporal in &model.temporal {
        formulas.push((temporal.name.clone(), &temporal.formula));
        formulas.extend(temporal.trigger.iter().map(|f| (temporal.name.clone(), f)));
        formulas.extend(
            temporal
                .until
                .iter()
                .map(|until| (temporal.name.clone(), &until.hold)),
        );
    }
    for action in &model.actions {
        let name = format!("action {}", action.name);
        formulas.extend(action.guards.iter().map(|f| (name.clone(), f)));
    }
    let from_formulas = formulas
        .into_iter()
        .find_map(|(name, formula)| Some((name, excess(&|estimate| estimate.formula(formula))?)));
    from_formulas.or_else(|| {
        model.actions.iter().find_map(|action| {
            let assigned = action.assignments.iter().map(|(_, value)| value);
            let returned = action.result.iter().map(|result| &result.value);
            assigned.chain(returned).find_map(|value| {
                let conditions = excess(&|estimate| estimate.expression(value))?;
                Some((format!("action {}", action.name), conditions))
            })
        })
    })
}
