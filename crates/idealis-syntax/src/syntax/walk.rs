//! Changing the expressions of a formula in place, in the order written.
use super::{Expr, Formula, Int};

/// Calls `visit` on every expression, an outer one before those it holds.
/// Where it returns `false`, the expressions inside are not visited.
pub fn formula_expressions(formula: &mut Formula, visit: &mut dyn FnMut(&mut Expr) -> bool) {
    match formula {
        Formula::BesideConnective(comparison, _) => formula_expressions(comparison, visit),
        Formula::Compare(_, left, right) => {
            expressions(left, visit);
            expressions(right, visit);
        }
        Formula::Ints(_, left, right) => {
            for int in [left, right] {
                match int {
                    Int::Count(inner) | Int::Value(inner) | Int::LocatedValue(inner, _) => {
                        expressions(inner, visit);
                    }
                    Int::Literal(_) => {}
                }
            }
        }
        Formula::Mult(_, inner) | Formula::Empty(inner) | Formula::HasTag(inner, _) => {
            expressions(inner, visit);
        }
        Formula::Not(inner) => formula_expressions(inner, visit),
        Formula::And(parts) => {
            for part in parts {
                formula_expressions(part, visit);
            }
        }
        Formula::Or(left, right) | Formula::Implies(left, right) => {
            formula_expressions(left, visit);
            formula_expressions(right, visit);
        }
        Formula::Quantified(.., domain, body) => {
            if let Some(domain) = domain {
                expressions(domain, visit);
            }
            formula_expressions(body, visit);
        }
    }
}

/// `formula_expressions` from an expression.
pub fn expressions(expression: &mut Expr, visit: &mut dyn FnMut(&mut Expr) -> bool) {
    if !visit(expression) {
        return;
    }
    match expression {
        Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => {}
        Expr::If(condition, then, otherwise) => {
            formula_expressions(condition, visit);
            expressions(then, visit);
            expressions(otherwise, visit);
        }
        Expr::Select(.., domain, predicate) => {
            if let Some(domain) = domain {
                expressions(domain, visit);
            }
            formula_expressions(predicate, visit);
        }
        Expr::Binary(_, left, right)
        | Expr::Sum(_, _, left, right)
        | Expr::Map(_, _, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => {
            expressions(left, visit);
            expressions(right, visit);
        }
        Expr::Fold(fold) => {
            for part in [&mut fold.domain, &mut fold.init, &mut fold.body] {
                expressions(part, visit);
            }
        }
        Expr::With(receiver, fields) => {
            expressions(receiver, visit);
            for (_, value) in fields {
                expressions(value, visit);
            }
        }
        Expr::Row(_, rows) => {
            for (key, value) in rows {
                expressions(key, visit);
                expressions(value, visit);
            }
        }
        Expr::Match(subject, arms) => {
            expressions(subject, visit);
            for arm in arms {
                expressions(&mut arm.value, visit);
            }
        }
        Expr::Record(_, parts)
        | Expr::Sequence(_, parts)
        | Expr::SetLiteral(parts)
        | Expr::Call(_, parts) => {
            for part in parts {
                expressions(part, visit);
            }
        }
        Expr::Count(inner)
        | Expr::Extremum(_, inner)
        | Expr::Choose(_, _, inner)
        | Expr::Field(inner, _)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Variant(_, Some(inner))
        | Expr::Payload(inner, _)
        | Expr::At(_, inner) => expressions(inner, visit),
    }
}

/// A conditional without a condition, which no source writes: it has the
/// type and the number of values of `value`, and shows where one stands.
pub(super) fn marked(value: &Expr) -> Expr {
    Expr::If(
        Box::new(Formula::And(Vec::new())),
        Box::new(value.clone()),
        Box::new(value.clone()),
    )
}

/// Puts `name` where a value stands that `marked` marked. Whether one does.
pub(super) fn name_marked(formula: &mut Formula, name: &str) -> bool {
    let mut found = false;
    formula_expressions(formula, &mut |expression| {
        let marked = matches!(expression, Expr::If(condition, ..)
            if matches!(&**condition, Formula::And(parts) if parts.is_empty()));
        if marked {
            *expression = Expr::Name(name.to_owned());
        }
        found |= marked;
        !marked
    });
    found
}
