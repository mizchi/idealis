//! Initial constraints that bind relations without traversing candidates.
use idealis_syntax::{Compare, Expr, Formula, Model, Quantifier, SetOp, Shape};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Closed value expressions can be evaluated before any relation is bound.
/// `bound` names a quantified variable, which is not closed.
fn closed_value(model: &Model, expression: &Expr, bound: Option<&str>) -> bool {
    let closed_value = |model, expression| closed_value(model, expression, bound);
    match expression {
        Expr::None | Expr::Literal(_) => true,
        Expr::Name(name) => model.relation(name).is_none() && bound != Some(name.as_str()),
        Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => closed_value(model, left) && closed_value(model, right),
        Expr::Count(inner)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Field(inner, _)
        | Expr::Payload(inner, _) => closed_value(model, inner),
        Expr::Record(_, fields) | Expr::Sequence(_, fields) => {
            fields.iter().all(|field| closed_value(model, field))
        }
        Expr::Variant(_, payload) => payload
            .as_deref()
            .is_none_or(|value| closed_value(model, value)),
        Expr::If(..) | Expr::Select(..) | Expr::Sum(..) | Expr::At(..) => false,
    }
}

/// Relations whose initial (or, for `rel`, configured) value the
/// constraints fix: `r = e` and `no r` with a closed `e`, and, for a binary
/// relation from `S`, `all x: S | x.r = e` with `e` closed and free of `x`,
/// which fixes `r` to `S -> e` (plan 0165). The checkers bind these values
/// directly instead of enumerating every subset of the relation's domain.
pub fn fixed_initial_values(model: &Model) -> BTreeMap<&str, Cow<'_, Expr>> {
    fn collect<'a>(
        model: &'a Model,
        formula: &'a Formula,
        variables: bool,
        fixed: &mut BTreeMap<&'a str, Cow<'a, Expr>>,
    ) {
        let relation = |name: &str| {
            model
                .relation(name)
                .filter(|relation| relation.var == variables)
        };
        let mut bind = |target: &'a Expr, value: &'a Expr| {
            if let Expr::Name(name) = target
                && relation(name).is_some()
                && closed_value(model, value, None)
            {
                fixed.entry(name).or_insert(Cow::Borrowed(value));
            }
        };
        match formula {
            Formula::And(parts) => {
                for part in parts {
                    collect(model, part, variables, fixed);
                }
            }
            Formula::Compare(Compare::Equal, left, right) => {
                bind(left, right);
                bind(right, left);
            }
            Formula::Empty(target) => bind(target, &Expr::None),
            Formula::Quantified(Quantifier::All, variable, sort, body) => {
                let Formula::Compare(Compare::Equal, left, right) = body.as_ref() else {
                    return;
                };
                for (target, value) in [(left, right), (right, left)] {
                    let Expr::Binary(SetOp::Join, key, name) = target else {
                        continue;
                    };
                    let (Expr::Name(key), Expr::Name(name)) = (key.as_ref(), name.as_ref()) else {
                        continue;
                    };
                    if key == variable
                        && relation(name).is_some_and(|relation| {
                            matches!(&relation.shape, Shape::Binary { from, .. } if from == sort)
                        })
                        && closed_value(model, value, Some(variable))
                    {
                        fixed.entry(name.as_str()).or_insert_with(|| {
                            Cow::Owned(Expr::Binary(
                                SetOp::Product,
                                Box::new(Expr::Name(sort.clone())),
                                Box::new(value.clone()),
                            ))
                        });
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    let mut fixed = BTreeMap::new();
    for fact in &model.facts {
        collect(model, fact, false, &mut fixed);
    }
    for initial in &model.init {
        collect(model, initial, true, &mut fixed);
    }
    fixed
}
