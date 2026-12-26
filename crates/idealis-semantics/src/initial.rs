//! Initial constraints that bind relations without traversing candidates.
use idealis_syntax::{
    Compare, Expr, Formula, Limit, Limits, Model, Quantifier, Relation, SetOp, Shape,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::reference::{reads, value_reads};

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

/// Why a relation is refused that has too many tuples to try each of its
/// values, when the constraints do not give it one.
pub fn lacks_first_value(model: &Model, relation: &Relation, tuples: usize) -> String {
    let most = model.limits.get(Limit::Pairs);
    let block = if relation.var { "init" } else { "fact" };
    format!(
        "{0} has {tuples} possible tuples, more than {most}, and {block} does not give its \
         value: write {block} {{ {0} = … }}{1}",
        relation.name,
        Limits::allowing(Limit::Pairs, tuples as u128)
    )
}

/// A relation whose first value the constraints give as an expression over
/// other relations (#389): `init { hp = map(u: Unit | u.kind.health) }` with
/// `kind` a `rel`. Unlike `fixed_initial_values`, the value differs between
/// configurations, so it is computed once the relations it reads have
/// theirs, instead of testing every value of the relation.
pub struct Definition<'a> {
    pub name: &'a str,
    pub value: Cow<'a, Expr>,
    /// The constraints written before this one that read only relations
    /// known by now. The type checker may have relied on them, as in
    /// `some top and next = Slot -> (top + 1)`, so the value is computed
    /// only where they hold, in this order. Where one does not, there is no
    /// initial value at all.
    pub guards: Vec<&'a Formula>,
    /// The constraints that say `r = value`, true wherever `r` holds it.
    pub constraints: Vec<&'a Formula>,
}

/// The conjuncts of the facts or of `init`, in order. `Definition` refers to
/// these.
pub fn conjuncts(formulas: &[Formula]) -> Vec<&Formula> {
    fn flatten<'a>(formula: &'a Formula, parts: &mut Vec<&'a Formula>) {
        match formula {
            Formula::And(inner) => inner.iter().for_each(|part| flatten(part, parts)),
            _ => parts.push(formula),
        }
    }
    let mut parts = Vec::new();
    formulas.iter().for_each(|part| flatten(part, &mut parts));
    parts
}

/// The definitions of the `rel`s by the facts, or of the `var`s by `init`,
/// in an order in which each reads only relations that have their values:
/// those fixed, defined earlier, or enumerated. The constraints themselves
/// are checked as before, so a second, conflicting one leaves no value.
///
/// Forms, as for fixed values: `r = e`, `all x: S | x.r = e`, and `A.r = e`
/// for every member `A` of an enum. A value that reads its own relation, or
/// a `choose` that may find an empty set, is left to enumeration, which
/// reports the error only where the constraints before it hold.
pub fn initial_definitions<'a>(model: &'a Model, variables: bool) -> Vec<Definition<'a>> {
    let parts = conjuncts(if variables { &model.init } else { &model.facts });
    let fixed = fixed_initial_values(model);
    let wanted = |name: &str| {
        model.relation(name).is_some_and(|r| r.var == variables) && !fixed.contains_key(name)
    };
    // Every equation that would define a relation: the constraints that say
    // it, and what it reads.
    struct Equation<'a> {
        name: &'a str,
        value: Cow<'a, Expr>,
        at: Vec<usize>,
        reads: BTreeSet<String>,
    }
    let mut equations: Vec<Equation<'a>> = Vec::new();
    let mut add = |name: &'a str, value: Cow<'a, Expr>, at: Vec<usize>| {
        let reads = value_reads(model, &value);
        if !reads.may_fail && !reads.before.contains(name) {
            let reads = reads.before;
            equations.push(Equation {
                name,
                value,
                at,
                reads,
            });
        }
    };
    let mut pins: BTreeMap<&str, BTreeMap<&str, (&Expr, usize)>> = BTreeMap::new();
    // `key.r` with the relation's domain sort.
    let row = |target: &'a Expr| match target {
        Expr::Binary(SetOp::Join, key, name) => match (key.as_ref(), name.as_ref()) {
            (Expr::Name(key), Expr::Name(name)) if wanted(name) => {
                match &model.relation(name)?.shape {
                    Shape::Binary { from, .. } => Some((key.as_str(), name.as_str(), from)),
                    Shape::Unary { .. } => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    for (at, part) in parts.iter().enumerate() {
        match part {
            Formula::Compare(Compare::Equal, left, right) => {
                for (target, value) in [(left, right), (right, left)] {
                    if let Expr::Name(name) = target
                        && wanted(name)
                    {
                        add(name, Cow::Borrowed(value), vec![at]);
                    } else if let Some((key, name, from)) = row(target)
                        && model.member(key) == Some(from.as_str())
                    {
                        pins.entry(name)
                            .or_default()
                            .entry(key)
                            .or_insert((value, at));
                    }
                }
            }
            Formula::Quantified(Quantifier::All, variable, sort, None, body) => {
                let Formula::Compare(Compare::Equal, left, right) = body.as_ref() else {
                    continue;
                };
                for (target, value) in [(left, right), (right, left)] {
                    if let Some((key, name, from)) = row(target)
                        && key == variable
                        && from == sort
                    {
                        let rows = Expr::Map(
                            variable.clone(),
                            sort.clone(),
                            Box::new(Expr::Name(sort.clone())),
                            Box::new(value.clone()),
                        );
                        add(name, Cow::Owned(rows), vec![at]);
                    }
                }
            }
            _ => {}
        }
    }
    for (name, pinned) in pins {
        let Some(Shape::Binary { from, .. }) = model.relation(name).map(|r| &r.shape) else {
            continue;
        };
        let Some((_, members)) = model.enums.iter().find(|(sort, _)| sort == from) else {
            continue;
        };
        if members.iter().any(|m| !pinned.contains_key(m.as_str())) {
            continue;
        }
        let rows = members
            .iter()
            .map(|member| {
                Expr::Binary(
                    SetOp::Product,
                    Box::new(Expr::Name(member.clone())),
                    Box::new(pinned[member.as_str()].0.clone()),
                )
            })
            .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)));
        if let Some(rows) = rows {
            let at = pinned.values().map(|(_, at)| *at).collect();
            add(name, Cow::Owned(rows), at);
        }
    }
    // A relation is known once it is fixed, enumerated or defined. Before
    // the facts are checked, a `rel` cannot read a `var`.
    let mut known: BTreeSet<&str> = model
        .relations
        .iter()
        .filter(|r| r.var != variables || !equations.iter().any(|equation| equation.name == r.name))
        .map(|r| r.name.as_str())
        .collect();
    let mut definitions = Vec::new();
    while let Some(undefined) = equations
        .iter()
        .find(|equation| !known.contains(equation.name))
        .map(|equation| equation.name)
    {
        let ready = equations.iter().position(|equation| {
            !known.contains(equation.name)
                && (equation.reads.iter()).all(|name| known.contains(name.as_str()))
        });
        // Relations that define each other: one of them is enumerated.
        let Some(ready) = ready else {
            known.insert(undefined);
            continue;
        };
        let equation = equations.swap_remove(ready);
        let last = equation.at.iter().copied().max().unwrap_or(0);
        let guards = parts[..last]
            .iter()
            .copied()
            .filter(|part| {
                let reads = reads(model, part);
                !reads.may_fail && (reads.before.iter()).all(|name| known.contains(name.as_str()))
            })
            .collect();
        known.insert(equation.name);
        definitions.push(Definition {
            name: equation.name,
            value: equation.value,
            guards,
            constraints: equation.at.iter().map(|&at| parts[at]).collect(),
        });
    }
    definitions
}
