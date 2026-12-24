//! Field ranges and multiplicity arrows.
//!
//! A field range that is a chain of signatures (`A`, `lone A`, `A one -> B`,
//! `A -> B -> C`) keeps the bounds and multiplicities the backends encode
//! directly. Any other range (another field of the signature, a union,
//! parentheses, arrow multiplicities that the direct encoding has no place
//! for) becomes columns inferred from the expression and a signature fact:
//! `f in range`, with the range's multiplicities spelled out.
//!
//! `e in A m -> n B` holds when `e` is in the product, every tuple of `A`
//! relates to `n` tuples of `B` through `e`, and every tuple of `B` is related
//! from `m` tuples of `A`. A side that holds arrows itself constrains, for
//! each tuple of the other side, the part of `e` it is joined with.
use crate::syntax::{Binary, Declaration, Expr, Field, Module, Mult, Quantifier, Unary};
use crate::{Error, ErrorKind};
use std::collections::BTreeMap;

/// Column signatures, one per column.
type Columns = Vec<String>;

fn unsupported(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, message)
}

fn binary(operator: Binary, left: Expr, right: Expr) -> Expr {
    Expr::Binary(operator, Box::new(left), Box::new(right))
}

fn conjunction(mut parts: Vec<Expr>) -> Expr {
    let first = parts.remove(0);
    parts
        .into_iter()
        .fold(first, |all, part| binary(Binary::And, all, part))
}

pub(crate) fn has_arrow(expression: &Expr) -> bool {
    match expression {
        Expr::Binary(Binary::Arrow(..), _, _) => true,
        Expr::Binary(_, left, right) => has_arrow(left) || has_arrow(right),
        Expr::Unary(_, child) => has_arrow(child),
        Expr::Apply(_, arguments) | Expr::Block(arguments) => arguments.iter().any(has_arrow),
        Expr::Conditional(test, yes, no) => has_arrow(test) || has_arrow(yes) || has_arrow(no),
        Expr::Quantified(_, declarations, body) => {
            declarations
                .iter()
                .any(|declaration| has_arrow(&declaration.domain))
                || has_arrow(body)
        }
        Expr::Name(_) | Expr::Number(_) => false,
    }
}

/// The range with every arrow a plain product.
fn strip(expression: &Expr) -> Expr {
    match expression {
        Expr::Binary(Binary::Arrow(..), left, right) => {
            binary(Binary::Product, strip(left), strip(right))
        }
        Expr::Binary(operator, left, right) => binary(*operator, strip(left), strip(right)),
        other => other.clone(),
    }
}

fn multiplicity(mult: Mult, expression: Expr) -> Option<Expr> {
    let operator = match mult {
        Mult::Set => return None,
        Mult::One => Unary::One,
        Mult::Lone => Unary::Lone,
        Mult::Some => Unary::Some,
    };
    Some(Expr::Unary(operator, Box::new(expression)))
}

/// `body(t)` for every tuple `t` of `domain`, whose arity is `arity`. The
/// variables are named `arrow$N`, which no source name can be.
fn for_each_tuple(
    domain: &Expr,
    arity: usize,
    fresh: &mut usize,
    body: impl FnOnce(&[Expr], &mut usize) -> Result<Expr, Error>,
) -> Result<Expr, Error> {
    let names: Vec<String> = (0..arity)
        .map(|_| {
            *fresh += 1;
            format!("arrow${fresh}")
        })
        .collect();
    let variables: Vec<Expr> = names.iter().cloned().map(Expr::Name).collect();
    let inner = body(&variables, fresh)?;
    if arity == 1 {
        return Ok(Expr::Quantified(
            Quantifier::All,
            vec![Declaration {
                names,
                domain: domain.clone(),
                disjoint: false,
            }],
            Box::new(inner),
        ));
    }
    let tuple = variables
        .iter()
        .cloned()
        .reduce(|tuple, variable| binary(Binary::Product, tuple, variable))
        .unwrap();
    Ok(Expr::Quantified(
        Quantifier::All,
        vec![Declaration {
            names,
            domain: Expr::Name("univ".into()),
            disjoint: false,
        }],
        Box::new(binary(
            Binary::Implies,
            binary(Binary::In, tuple, domain.clone()),
            inner,
        )),
    ))
}

/// `e in range`, the multiplicities of `range` spelled out. `arity` tells the
/// arity of a side whose tuples a multiplicity quantifies over.
pub(crate) fn contain(
    expression: Expr,
    range: &Expr,
    arity: &dyn Fn(&Expr) -> Result<usize, Error>,
    fresh: &mut usize,
) -> Result<Expr, Error> {
    if !has_arrow(range) {
        return Ok(binary(Binary::In, expression, range.clone()));
    }
    let (left_mult, right_mult, left, right) = match range {
        Expr::Binary(Binary::Arrow(left_mult, right_mult), left, right) => {
            (*left_mult, *right_mult, left, right)
        }
        Expr::Binary(Binary::Product, left, right) => (Mult::Set, Mult::Set, left, right),
        _ => {
            return Err(unsupported(
                "multiplicity arrows under an operator other than ->",
            ));
        }
    };
    let mut parts = vec![binary(Binary::In, expression.clone(), strip(range))];
    let (lefts, rights) = (strip(left), strip(right));
    if right_mult != Mult::Set || has_arrow(right) {
        // Each tuple of the left side, joined with `e`, against the right.
        parts.push(for_each_tuple(
            &lefts,
            arity(&lefts)?,
            fresh,
            |tuple, fresh| {
                let image = tuple.iter().fold(expression.clone(), |image, atom| {
                    binary(Binary::Join, atom.clone(), image)
                });
                let mut constraints: Vec<Expr> = multiplicity(right_mult, image.clone())
                    .into_iter()
                    .collect();
                if has_arrow(right) {
                    constraints.push(contain(image, right, arity, fresh)?);
                }
                Ok(conjunction(constraints))
            },
        )?);
    }
    if left_mult != Mult::Set || has_arrow(left) {
        // Each tuple of the right side, `e` joined with it, against the left.
        parts.push(for_each_tuple(
            &rights,
            arity(&rights)?,
            fresh,
            |tuple, fresh| {
                let image = tuple.iter().rev().fold(expression.clone(), |image, atom| {
                    binary(Binary::Join, image, atom.clone())
                });
                let mut constraints: Vec<Expr> =
                    multiplicity(left_mult, image.clone()).into_iter().collect();
                if has_arrow(left) {
                    constraints.push(contain(image, left, arity, fresh)?);
                }
                Ok(conjunction(constraints))
            },
        )?);
    }
    Ok(conjunction(parts))
}

/// The signatures of `name` and its ancestors, nearest first.
fn ancestors(module: &Module, name: &str) -> Vec<String> {
    let mut chain = vec![name.to_owned()];
    while let Some((_, parent)) = module
        .signatures
        .iter()
        .find(|signature| signature.name == *chain.last().unwrap())
        .and_then(|signature| signature.parent.clone())
    {
        if chain.contains(&parent) {
            break;
        }
        chain.push(parent);
    }
    chain
}

/// The nearest signature both columns are in, else `univ`.
fn common(module: &Module, left: &str, right: &str) -> String {
    let rights = ancestors(module, right);
    ancestors(module, left)
        .into_iter()
        .find(|name| rights.contains(name))
        .unwrap_or_else(|| "univ".into())
}

/// The column signatures of a range, given the columns of the fields it may
/// name (`None` for a field not resolved yet).
fn columns(
    module: &Module,
    expression: &Expr,
    fields: &BTreeMap<String, Option<Vec<String>>>,
) -> Result<Option<Vec<String>>, Error> {
    let both = |left: &Expr, right: &Expr| -> Result<Option<(Columns, Columns)>, Error> {
        Ok(
            match (
                columns(module, left, fields)?,
                columns(module, right, fields)?,
            ) {
                (Some(left), Some(right)) => Some((left, right)),
                _ => None,
            },
        )
    };
    Ok(match expression {
        Expr::Name(name)
            if ["Int", "String", "univ"].contains(&name.as_str())
                || module
                    .signatures
                    .iter()
                    .any(|signature| signature.name == *name) =>
        {
            Some(vec![name.clone()])
        }
        Expr::Name(name) => match fields.get(name) {
            Some(columns) => columns.clone(),
            None => return Err(unsupported(format!("field range {name}"))),
        },
        Expr::Binary(Binary::Product | Binary::Arrow(..), left, right) => {
            both(left, right)?.map(|(mut left, right)| {
                left.extend(right);
                left
            })
        }
        Expr::Binary(Binary::Union | Binary::Override, left, right) => match both(left, right)? {
            Some((left, right)) if left.len() == right.len() => Some(
                left.iter()
                    .zip(&right)
                    .map(|(left, right)| common(module, left, right))
                    .collect(),
            ),
            Some(_) => return Err(Error::new(ErrorKind::Type, "union of different arities")),
            None => None,
        },
        Expr::Binary(Binary::Intersection | Binary::Difference | Binary::Range, left, _) => {
            columns(module, left, fields)?
        }
        Expr::Binary(Binary::Domain, _, right) => columns(module, right, fields)?,
        Expr::Binary(Binary::Join, left, right) => both(left, right)?.map(|(left, right)| {
            let mut joined = left[..left.len() - 1].to_vec();
            joined.extend(right[1..].iter().cloned());
            joined
        }),
        _ => {
            return Err(unsupported(
                "field range other than a relational expression",
            ));
        }
    })
}

/// The column signatures of a chain of signatures, with its arrow
/// multiplicities, when the backends encode it directly.
fn chain(module: &Module, expression: &Expr) -> Option<(Columns, Vec<(Mult, Mult)>)> {
    match expression {
        Expr::Name(name)
            if ["Int", "String"].contains(&name.as_str())
                || module
                    .signatures
                    .iter()
                    .any(|signature| signature.name == *name) =>
        {
            Some((vec![name.clone()], Vec::new()))
        }
        Expr::Binary(operator @ (Binary::Product | Binary::Arrow(..)), left, right) => {
            let (mut columns, mut arrows) = chain(module, left)?;
            let (right_columns, right_arrows) = chain(module, right)?;
            arrows.push(match operator {
                Binary::Arrow(left_mult, right_mult) => (*left_mult, *right_mult),
                _ => (Mult::Set, Mult::Set),
            });
            columns.extend(right_columns);
            arrows.extend(right_arrows);
            Some((columns, arrows))
        }
        _ => None,
    }
}

/// Fills in the columns of every field from its range, and adds the
/// signature facts of ranges the backends do not encode directly.
pub(crate) fn resolve_ranges(module: &mut Module) -> Result<(), Error> {
    let mut resolved: BTreeMap<String, Option<Vec<String>>> = module
        .fields
        .iter()
        .map(|field| {
            let done = field.range.is_none();
            (field.name.clone(), done.then(|| field.columns.clone()))
        })
        .collect();
    // A name several signatures give a field means, in a range, the one of
    // the range's own signature (`this.f`).
    let mut own: BTreeMap<(String, String), Option<Vec<String>>> = module
        .fields
        .iter()
        .map(|field| {
            let done = field.range.is_none();
            (
                (field.owner.clone(), field.name.clone()),
                done.then(|| field.columns.clone()),
            )
        })
        .collect();
    let view = |resolved: &BTreeMap<String, Option<Vec<String>>>,
                own: &BTreeMap<(String, String), Option<Vec<String>>>,
                owner: &str| {
        let mut view = resolved.clone();
        for ((declared, name), columns) in own {
            if declared == owner {
                view.insert(name.clone(), columns.clone());
            }
        }
        view
    };
    let mut general: Vec<usize> = Vec::new();
    for index in 0..module.fields.len() {
        let Some((explicit, range)) = module.fields[index].range.clone() else {
            continue;
        };
        let direct = chain(module, &range).filter(|(_, arrows)| match arrows.as_slice() {
            [] => true,
            [_] => explicit.is_none(),
            arrows => {
                explicit.is_none() && arrows.iter().all(|arrow| *arrow == (Mult::Set, Mult::Set))
            }
        });
        if let Some((columns, arrows)) = direct {
            let field = &mut module.fields[index];
            field.mult = if arrows.is_empty() {
                explicit.unwrap_or(Mult::One)
            } else {
                Mult::Set
            };
            field.arrow = (arrows.len() == 1).then(|| arrows[0]);
            field.columns = columns.clone();
            field.range = None;
            own.insert(
                (field.owner.clone(), field.name.clone()),
                Some(columns.clone()),
            );
            resolved.insert(field.name.clone(), Some(columns));
        } else {
            general.push(index);
        }
    }
    // A range may name a field declared after it: resolve until no progress.
    let mut pending = general.clone();
    while !pending.is_empty() {
        let mut waiting = Vec::new();
        for &index in &pending {
            let (_, range) = module.fields[index].range.as_ref().unwrap();
            let owner = &module.fields[index].owner;
            match columns(module, range, &view(&resolved, &own, owner))? {
                Some(columns) => {
                    own.insert(
                        (owner.clone(), module.fields[index].name.clone()),
                        Some(columns.clone()),
                    );
                    resolved.insert(module.fields[index].name.clone(), Some(columns.clone()));
                    module.fields[index].columns = columns;
                }
                None => waiting.push(index),
            }
        }
        if waiting.len() == pending.len() {
            return Err(unsupported("field ranges that name each other"));
        }
        pending = waiting;
    }
    let temporal = module.fields.iter().any(|field| field.var);
    let mut fresh = 0;
    for index in general {
        let field: &mut Field = &mut module.fields[index];
        let (explicit, range) = field.range.take().unwrap();
        field.mult = Mult::Set;
        field.arrow = None;
        let unary = field.columns.len() == 1;
        let mult = match explicit {
            Some(mult) if !unary && mult != Mult::Set => {
                return Err(unsupported(
                    "a multiplicity before a range of several columns",
                ));
            }
            Some(mult) => mult,
            None if unary => Mult::One,
            None => Mult::Set,
        };
        let name = Expr::Name(field.name.clone());
        let owner = field.owner.clone();
        let known = view(&resolved, &own, &owner);
        let arity = |side: &Expr| -> Result<usize, Error> {
            columns(module, side, &known)?
                .map(|columns| columns.len())
                .ok_or_else(|| unsupported("field range"))
        };
        let mut parts: Vec<Expr> = multiplicity(mult, name.clone()).into_iter().collect();
        parts.push(contain(name, &range, &arity, &mut fresh)?);
        let mut fact = conjunction(parts);
        // Declarations hold in every state (plan 0090).
        if temporal {
            fact = Expr::Unary(Unary::Always, Box::new(fact));
        }
        module.signature_facts.push((owner, fact));
    }
    Ok(())
}

/// The arity of an expression where `locals` gives the bound names'.
fn arity(module: &Module, expression: &Expr, locals: &BTreeMap<String, usize>) -> Option<usize> {
    let of = |child: &Expr| arity(module, child, locals);
    match expression {
        Expr::Name(name) => {
            if let Some(arity) = locals.get(name) {
                Some(*arity)
            } else if ["Int", "String", "univ", "none"].contains(&name.as_str())
                || module
                    .signatures
                    .iter()
                    .any(|signature| signature.name == *name)
            {
                Some(1)
            } else if name == "iden" {
                Some(2)
            } else {
                module
                    .fields
                    .iter()
                    .find(|field| field.name == *name)
                    .map(|field| 1 + field.columns.len())
            }
        }
        Expr::Binary(Binary::Product | Binary::Arrow(..), left, right) => {
            Some(of(left)? + of(right)?)
        }
        Expr::Binary(Binary::Join, left, right) => (of(left)? + of(right)?).checked_sub(2),
        Expr::Binary(
            Binary::Union
            | Binary::Difference
            | Binary::Intersection
            | Binary::Override
            | Binary::Range,
            left,
            right,
        ) => of(left).or_else(|| of(right)),
        Expr::Binary(Binary::Domain, _, right) => of(right),
        Expr::Unary(Unary::Transpose | Unary::Closure | Unary::Reflexive, _) => Some(2),
        Expr::Unary(Unary::Prime, child) => of(child),
        Expr::Conditional(_, yes, _) => of(yes),
        _ => None,
    }
}

fn expand(
    module: &Module,
    expression: Expr,
    locals: &mut BTreeMap<String, usize>,
    fresh: &mut usize,
) -> Result<Expr, Error> {
    Ok(match expression {
        Expr::Binary(operator @ (Binary::In | Binary::NotIn), left, right) if has_arrow(&right) => {
            let left = expand(module, *left, locals, fresh)?;
            let known = locals.clone();
            let arity = |side: &Expr| {
                arity(module, side, &known).ok_or_else(|| {
                    unsupported("a multiplicity arrow on a side whose arity ralloy cannot tell")
                })
            };
            let contained = contain(left, &right, &arity, fresh)?;
            if matches!(operator, Binary::NotIn) {
                Expr::Unary(Unary::Not, Box::new(contained))
            } else {
                contained
            }
        }
        Expr::Binary(Binary::Arrow(..), _, _) => {
            return Err(unsupported(
                "multiplicity arrows outside a field range and the right of in",
            ));
        }
        Expr::Binary(operator, left, right) => binary(
            operator,
            expand(module, *left, locals, fresh)?,
            expand(module, *right, locals, fresh)?,
        ),
        Expr::Unary(operator, child) => {
            Expr::Unary(operator, Box::new(expand(module, *child, locals, fresh)?))
        }
        Expr::Apply(name, arguments) => Expr::Apply(
            name,
            arguments
                .into_iter()
                .map(|argument| expand(module, argument, locals, fresh))
                .collect::<Result<_, _>>()?,
        ),
        Expr::Block(parts) => Expr::Block(
            parts
                .into_iter()
                .map(|part| expand(module, part, locals, fresh))
                .collect::<Result<_, _>>()?,
        ),
        Expr::Conditional(test, yes, no) => Expr::Conditional(
            Box::new(expand(module, *test, locals, fresh)?),
            Box::new(expand(module, *yes, locals, fresh)?),
            Box::new(expand(module, *no, locals, fresh)?),
        ),
        Expr::Quantified(quantifier, declarations, body) => {
            let saved = locals.clone();
            for declaration in &declarations {
                if has_arrow(&declaration.domain) {
                    return Err(unsupported("multiplicity arrows in a declaration"));
                }
                if let Some(arity) = arity(module, &declaration.domain, locals) {
                    for name in &declaration.names {
                        locals.insert(name.clone(), arity);
                    }
                }
            }
            let body = expand(module, *body, locals, fresh)?;
            *locals = saved;
            Expr::Quantified(quantifier, declarations, Box::new(body))
        }
        other @ (Expr::Name(_) | Expr::Number(_)) => other,
    })
}

/// Turns `e in A m -> n B` in facts, preds, assertions and commands into a
/// product and its constraints, and refuses multiplicity arrows elsewhere.
pub(crate) fn expand_arrows(module: &mut Module) -> Result<(), Error> {
    let mut fresh = 0;
    let facts = std::mem::take(&mut module.facts);
    let mut expanded = Vec::with_capacity(facts.len());
    for fact in facts {
        expanded.push(expand(module, fact, &mut BTreeMap::new(), &mut fresh)?);
    }
    module.facts = expanded;
    let names: Vec<String> = module.predicates.keys().cloned().collect();
    for name in names {
        let predicate = &module.predicates[&name];
        let mut locals = BTreeMap::new();
        for param in &predicate.params {
            if has_arrow(&param.domain) {
                return Err(unsupported("multiplicity arrows in a parameter"));
            }
            if let Some(arity) = arity(module, &param.domain, &locals) {
                for parameter in &param.names {
                    locals.insert(parameter.clone(), arity);
                }
            }
        }
        let body = expand(module, predicate.body.clone(), &mut locals, &mut fresh)?;
        module.predicates.get_mut(&name).unwrap().body = body;
    }
    let names: Vec<String> = module.assertions.keys().cloned().collect();
    for name in names {
        let body = expand(
            module,
            module.assertions[&name].clone(),
            &mut BTreeMap::new(),
            &mut fresh,
        )?;
        module.assertions.insert(name, body);
    }
    for index in 0..module.commands.len() {
        let body = module.commands[index].body.clone();
        module.commands[index].body = expand(module, body, &mut BTreeMap::new(), &mut fresh)?;
    }
    Ok(())
}

/// The number of columns a range declares, read from its shape, for telling
/// fields of one arity apart before signatures are known.
pub(crate) fn declared_columns(range: &Expr) -> usize {
    match range {
        Expr::Binary(Binary::Product | Binary::Arrow(..), left, right) => {
            declared_columns(left) + declared_columns(right)
        }
        Expr::Binary(_, left, _) => declared_columns(left),
        _ => 1,
    }
}
