//! Initial constraints that bind relations without traversing candidates.
use idealis_syntax::{Compare, Expr, Formula, Model, Quantifier, SetOp, Shape};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(crate) type Fixed<'a> = BTreeMap<&'a str, Cow<'a, Expr>>;

/// `expression` as a closed value: as it is, or with the relations whose
/// values are already fixed replaced by those values (issue #244), so that
/// `init { target = base }` binds `target` once a pin fixes `base`.
/// `bound` names a quantified variable, which is not closed.
fn closed_value<'a>(
    model: &Model,
    expression: &'a Expr,
    bound: Option<&str>,
    known: &Fixed<'_>,
) -> Option<Cow<'a, Expr>> {
    if model.closed_value(expression, bound) {
        return Some(Cow::Borrowed(expression));
    }
    let value = substitute(expression, bound, known);
    model
        .closed_value(&value, bound)
        .then_some(Cow::Owned(value))
}

/// Replaces the names of fixed relations within the expressions that
/// `Model::closed_value` can accept; any other expression stays open.
fn substitute(expression: &Expr, bound: Option<&str>, known: &Fixed<'_>) -> Expr {
    let go = |inner: &Expr| Box::new(substitute(inner, bound, known));
    match expression {
        Expr::Name(name) if bound != Some(name.as_str()) => known
            .get(name.as_str())
            .map_or_else(|| expression.clone(), |value| value.as_ref().clone()),
        Expr::Binary(op, left, right) => Expr::Binary(*op, go(left), go(right)),
        Expr::Arith(op, left, right) => Expr::Arith(*op, go(left), go(right)),
        Expr::Range(low, high) => Expr::Range(go(low), go(high)),
        Expr::Extremum(extremum, set) => Expr::Extremum(*extremum, go(set)),
        Expr::Choose(sort, nonempty, set) => Expr::Choose(sort.clone(), *nonempty, go(set)),
        Expr::Append(left, right) => Expr::Append(go(left), go(right)),
        Expr::Take(left, right) => Expr::Take(go(left), go(right)),
        Expr::RemoveAt(left, right) => Expr::RemoveAt(go(left), go(right)),
        Expr::RemoveAll(left, right) => Expr::RemoveAll(go(left), go(right)),
        Expr::ReachableFrom(left, right) => Expr::ReachableFrom(go(left), go(right)),
        Expr::Index(left, right) => Expr::Index(go(left), go(right)),
        Expr::Count(inner) => Expr::Count(go(inner)),
        Expr::Tail(inner) => Expr::Tail(go(inner)),
        Expr::Keys(inner) => Expr::Keys(go(inner)),
        Expr::Closure(inner) => Expr::Closure(go(inner)),
        Expr::Length(inner) => Expr::Length(go(inner)),
        Expr::Elements(inner) => Expr::Elements(go(inner)),
        Expr::Field(inner, field) => Expr::Field(go(inner), field.clone()),
        Expr::Payload(inner, case) => Expr::Payload(go(inner), case.clone()),
        Expr::Record(name, fields) => Expr::Record(
            name.clone(),
            fields.iter().map(|field| *go(field)).collect(),
        ),
        Expr::Sequence(name, items) => {
            Expr::Sequence(name.clone(), items.iter().map(|item| *go(item)).collect())
        }
        Expr::Variant(tag, payload) => Expr::Variant(tag.clone(), payload.as_deref().map(go)),
        _ => expression.clone(),
    }
}

/// `expression` with the names of fixed relations replaced by their
/// values, as `fixed_initial_values` found them.
pub fn with_fixed_values(expression: &Expr, known: &Fixed<'_>) -> Expr {
    substitute(expression, None, known)
}

/// Relations whose initial (or, for `rel`, configured) value the
/// constraints fix: `r = e` and `no r` with a closed `e`, and, for a binary
/// relation from `S`, `all x: S | x.r = e` with `e` closed and free of `x`,
/// which fixes `r` to `S -> e` (plan 0165). The checkers bind these values
/// directly instead of enumerating every subset of the relation's domain.
///
/// For a binary relation from an enum, `A.r = e` for every member `A` (in
/// any order, across the conjuncts) fixes `r` to the union of `A -> e`
/// (plan 0166). When only some members are pinned, the relation is still
/// enumerated. The constraints themselves are checked as before, so
/// conflicting pins still leave no configuration.
///
/// A value may name relations fixed this way (`init { target = base }` with
/// `base` pinned): their values are substituted, so the bindings are taken
/// to a fixpoint, facts before init (issue #244).
pub fn fixed_initial_values(model: &Model) -> Fixed<'_> {
    type Pins<'a> = BTreeMap<&'a str, BTreeMap<&'a str, Cow<'a, Expr>>>;
    fn collect<'a>(
        model: &'a Model,
        formula: &'a Formula,
        variables: bool,
        known: &Fixed<'a>,
        fixed: &mut Fixed<'a>,
        pins: &mut Pins<'a>,
    ) {
        let relation = |name: &str| {
            model
                .relation(name)
                .filter(|relation| relation.var == variables)
        };
        let mut bind = |target: &'a Expr, value: &'a Expr| {
            if let Expr::Name(name) = target
                && relation(name).is_some()
                && !fixed.contains_key(name.as_str())
                && let Some(value) = closed_value(model, value, None, known)
            {
                fixed.insert(name, value);
            }
        };
        match formula {
            Formula::And(parts) => {
                for part in parts {
                    collect(model, part, variables, known, fixed, pins);
                }
            }
            Formula::Compare(Compare::Equal, left, right) => {
                bind(left, right);
                bind(right, left);
                for (target, value) in [(left, right), (right, left)] {
                    let Expr::Binary(SetOp::Join, key, name) = target else {
                        continue;
                    };
                    let (Expr::Name(key), Expr::Name(name)) = (key.as_ref(), name.as_ref()) else {
                        continue;
                    };
                    let from_enum = relation(name).is_some_and(|relation| {
                        matches!(&relation.shape, Shape::Binary { from, .. }
                            if model.member(key) == Some(from.as_str()))
                    });
                    if from_enum && let Some(value) = closed_value(model, value, None, known) {
                        pins.entry(name.as_str())
                            .or_default()
                            .entry(key.as_str())
                            .or_insert(value);
                        break;
                    }
                }
            }
            Formula::Empty(target) => bind(target, &Expr::None),
            Formula::Quantified(Quantifier::All, variable, sort, None, body) => {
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
                        && let Some(value) = closed_value(model, value, Some(variable), known)
                    {
                        fixed.entry(name.as_str()).or_insert_with(|| {
                            Cow::Owned(Expr::Binary(
                                SetOp::Product,
                                Box::new(Expr::Name(sort.clone())),
                                Box::new(value.into_owned()),
                            ))
                        });
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    let mut fixed = Fixed::new();
    let mut pins = Pins::new();
    for (formulas, variables) in [(&model.facts, false), (&model.init, true)] {
        loop {
            let before = fixed.len();
            let known = fixed.clone();
            for formula in formulas {
                collect(model, formula, variables, &known, &mut fixed, &mut pins);
            }
            for (&name, pinned) in &pins {
                let Some(Shape::Binary { from, .. }) = model.relation(name).map(|r| &r.shape)
                else {
                    continue;
                };
                let Some((_, members)) = model.enums.iter().find(|(sort, _)| sort == from) else {
                    continue;
                };
                if fixed.contains_key(name)
                    || members.iter().any(|m| !pinned.contains_key(m.as_str()))
                {
                    continue;
                }
                let value = members
                    .iter()
                    .map(|member| {
                        Expr::Binary(
                            SetOp::Product,
                            Box::new(Expr::Name(member.clone())),
                            Box::new(pinned[member.as_str()].as_ref().clone()),
                        )
                    })
                    .reduce(|left, right| {
                        Expr::Binary(SetOp::Union, Box::new(left), Box::new(right))
                    });
                if let Some(value) = value {
                    fixed.insert(name, Cow::Owned(value));
                }
            }
            if fixed.len() == before {
                break;
            }
        }
    }
    fixed
}
