//! Mutants of a model's behaviors and initial state, judged by the model's
//! own properties, or by conformance to an implementation (#316). A
//! property kills a mutant when a checker's definite answer differs from
//! what the property expects (its `expect`, or the default for its kind),
//! as a plain run fails. The properties are never
//! mutated: they are the tests.
//!
//! The score measures how much of the model the properties pin down. A
//! survivor is a change of the model that no property notices, or a
//! mutant with the same behavior as the model, which this does not detect.
use crate::{Budget, Error, Selection, Verdict};
use idealis_model::{
    Action, ActionResult, Compare, Expr, Formula, Int, IntCompare, Model, Mult, Phase, Shape, walk,
};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Completed,
    /// The model itself does not meet its properties, so no mutant is run.
    BaselineFailed,
    /// A property of the model itself has no definite answer (the budget
    /// ran out, or a checker failed), so no mutant is run (#371).
    BaselineUnknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum Outcome {
    /// The first property, in question order, whose answer differs.
    Killed {
        #[serde(rename = "killedBy")]
        by: String,
    },
    Survived,
    /// A question without a definite answer, or a checker error, and none
    /// that kills.
    Unknown {
        reason: String,
    },
    /// The mutated model does not type-check. It is not counted.
    Invalid {
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Mutant {
    pub id: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Totals {
    pub killed: usize,
    pub survived: usize,
    pub unknown: usize,
    pub invalid: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub model: String,
    pub status: Status,
    /// Why the model fails its own properties, or has no answer for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<String>,
    pub mutants: Vec<Mutant>,
    pub totals: Totals,
    /// killed / (killed + survived); none when nothing was judged.
    pub score: Option<f64>,
}

/// Every mutant of the model, in a fixed order, with its id.
pub fn mutants(model: &Model) -> Vec<(String, Model)> {
    let mut out = Vec::new();
    for (index, action) in model.actions.iter().enumerate() {
        let name = &action.name;
        let mut changed = |id: String, change: &dyn Fn(&mut idealis_model::Action)| {
            let mut mutant = model.clone();
            change(&mut mutant.actions[index]);
            out.push((id, mutant));
        };
        for (guard, formula) in action.guards.iter().enumerate() {
            if is_domain(action, formula) {
                continue;
            }
            changed(format!("guard-drop:{name}#{guard}"), &|action| {
                action.guards.remove(guard);
            });
            changed(format!("guard-negate:{name}#{guard}"), &|action| {
                let negated = Formula::Not(Box::new(action.guards[guard].clone()));
                action.guards[guard] = negated;
            });
            // #370: when the guard is one `=` or `in` under any `not`,
            // flipping it negates the guard, which guard-negate counts.
            let first = usize::from(negates(formula));
            for nth in first..comparisons(formula) {
                changed(format!("compare:{name}#{guard}.{nth}"), &|action| {
                    flip(&mut action.guards[guard], &mut nth.clone());
                });
            }
        }
        for (var, _) in &action.assignments {
            changed(format!("update-drop:{name}.{var}"), &|action| {
                action.drop_update(var);
            });
            // One row alone is the whole update (#422).
            let rows = action.updated_rows(var);
            for row in (0..rows).filter(|_| rows > 1) {
                changed(format!("update-drop:{name}.{var}#{row}"), &|action| {
                    action.drop_updated_row(var, row);
                });
            }
        }
        let mut dropped = model.clone();
        dropped.actions.remove(index);
        out.push((format!("action-drop:{name}"), dropped));
    }
    for Returned {
        name,
        result,
        actions,
    } in results(model)
    {
        let mut changed = |id: String, value: Expr| {
            let mut mutant = model.clone();
            for index in &actions {
                if let Some(other) = &mut mutant.actions[*index].result {
                    other.value = value.clone();
                }
            }
            out.push((id, mutant));
        };
        for nth in 0.. {
            let mut value = result.value.clone();
            if !flip_expr(&mut value, &mut nth.clone()) {
                break;
            }
            changed(format!("compare:{name}.return.{nth}"), value);
        }
        let one = matches!(
            result.shape,
            Shape::Unary {
                mult: Mult::One,
                ..
            }
        );
        if result.value != Expr::None && !one {
            // `none` of the value's own type, which a bare `none` lacks where
            // a property quantifies over the result.
            let never = Expr::If(
                Box::new(Formula::falsum()),
                Box::new(result.value.clone()),
                Box::new(Expr::None),
            );
            changed(format!("return-drop:{name}"), never);
        }
        // The variables that a step with this value assigns. The others have
        // one value before and after it.
        let assigned: BTreeSet<&String> = (actions.iter())
            .flat_map(|index| model.actions[*index].assignments.iter().map(|(var, _)| var))
            .collect();
        for var in assigned {
            let mut value = result.value.clone();
            if exchange_states(&mut value, var) {
                changed(format!("return-state:{name}.{var}"), value);
            }
        }
    }
    for (index, formula) in model.init.iter().enumerate() {
        let mut dropped = model.clone();
        dropped.init.remove(index);
        out.push((format!("init-drop:#{index}"), dropped));
        for nth in 0..comparisons(formula) {
            let mut mutant = model.clone();
            flip(&mut mutant.init[index], &mut nth.clone());
            out.push((format!("compare:init#{index}.{nth}"), mutant));
        }
    }
    out
}

/// A value that a behavior returns (#395), with the actions that return it.
struct Returned<'m> {
    /// The behavior, or the one action whose value it is.
    name: &'m String,
    result: &'m ActionResult,
    actions: Vec<usize>,
}

/// The value of each behavior, once for all its alternatives, or the value
/// of each alternative where they return different ones (#409).
fn results(model: &Model) -> Vec<Returned<'_>> {
    let mut all: Vec<Returned> = Vec::new();
    for (index, action) in model.actions.iter().enumerate() {
        let Some(result) = &action.result else {
            continue;
        };
        if let Some(one) = all.iter_mut().find(|one| *one.name == action.behavior) {
            one.actions.push(index);
        } else {
            all.push(Returned {
                name: &action.behavior,
                result,
                actions: vec![index],
            });
        }
    }
    let result = |index: &usize| model.actions[*index].result.as_ref();
    all.into_iter()
        .flat_map(|one| {
            let same = |index| result(index).is_some_and(|other| other.same_value(one.result));
            if one.actions.iter().all(same) {
                return vec![one];
            }
            (one.actions.iter())
                .filter_map(|index| {
                    Some(Returned {
                        name: &model.actions[*index].name,
                        result: result(index)?,
                        actions: vec![*index],
                    })
                })
                .collect()
        })
        .collect()
}

/// Reads `var` after the step where the result reads it before, and before
/// where it reads it after (`var'`). Whether the result reads it.
fn exchange_states(value: &mut Expr, var: &str) -> bool {
    let mut found = false;
    let is_var = |expr: &Expr| matches!(expr, Expr::Name(name) if name == var);
    walk::expressions(value, &mut |expr| {
        match expr {
            Expr::At(Phase::After, inner) if is_var(inner) => {
                *expr = Expr::Name(var.to_owned());
                found = true;
            }
            // The source writes `x'` on a name alone.
            Expr::At(..) => {}
            _ if is_var(expr) => {
                *expr = Expr::At(Phase::After, Box::new(expr.clone()));
                found = true;
            }
            _ => return true,
        }
        false
    });
    found
}

/// `d in S` that the type checker adds for a parameter `d: S` (#321): the
/// user did not write it, and every checker enumerates the domain anyway,
/// so dropping or changing it is no change of the model (#370).
fn is_domain(action: &Action, formula: &Formula) -> bool {
    matches!(formula, Formula::Compare(Compare::In, Expr::Name(param), domain)
        if action.domains.get(param) == Some(domain))
}

/// Whether flipping the formula's first comparison negates it: the
/// formula is one comparison whose flip is its complement (`=`, `in`, or
/// an integer `=`), under any number of `not`.
fn negates(formula: &Formula) -> bool {
    match formula {
        Formula::Not(inner) => negates(inner),
        Formula::Compare(..) => true,
        Formula::Ints(operator, ..) => {
            matches!(operator, IntCompare::Equal | IntCompare::NotEqual)
        }
        _ => false,
    }
}

/// Judge every mutant by the model's properties.
pub fn mutate(model: &Model, selection: &Selection, budget: Budget) -> Report {
    run(model, |candidate| {
        judge(model, candidate, selection, budget)
    })
}

/// Judge every mutant by conformance (#316): the implementation behind
/// `driver` kills a mutant when `conform` (or `conform_observed`, with
/// `observe`) finds it different. The model itself has to match first.
pub fn conform(
    model: &Model,
    driver: &mut dyn crate::conform::Driver,
    budget: crate::conform::Budget,
    observe: Option<&[String]>,
) -> Report {
    use crate::conform::Status as Conform;
    run(model, |candidate| {
        let report = match observe {
            Some(fields) => crate::conform::conform_observed(candidate, driver, budget, fields),
            None => crate::conform::conform(candidate, driver, budget),
        };
        let status = serde_json::to_value(&report.status).expect("JSON");
        let status = status.as_str().unwrap_or_default();
        match report.status {
            Conform::Matched => Outcome::Survived,
            Conform::Mismatch | Conform::Invalid => Outcome::Killed {
                by: format!("conform {status}"),
            },
            // Agreement on part of the configurations, a budget, nothing
            // to check, or a failed driver: not a pass (#316).
            Conform::Bounded | Conform::Unknown | Conform::Empty | Conform::Error => {
                Outcome::Unknown {
                    reason: match report.detail {
                        Some(detail) => format!("conform {status}: {detail}"),
                        None => format!("conform {status}"),
                    },
                }
            }
        }
    })
}

/// The model judged first, then every mutant that type-checks.
fn run(model: &Model, mut judge: impl FnMut(&Model) -> Outcome) -> Report {
    let mut report = Report {
        model: model.name.clone(),
        status: Status::Completed,
        baseline: None,
        mutants: Vec::new(),
        totals: Totals::default(),
        score: None,
    };
    match judge(model) {
        Outcome::Survived => {}
        Outcome::Killed { by } => {
            report.status = Status::BaselineFailed;
            report.baseline = Some(format!("{by} does not meet its expectation"));
            return report;
        }
        Outcome::Unknown { reason } | Outcome::Invalid { reason } => {
            report.status = Status::BaselineUnknown;
            report.baseline = Some(reason);
            return report;
        }
    }
    for (id, mutant) in mutants(model) {
        let outcome = match idealis_model::validate_checked(mutant) {
            Ok(checked) => judge(&checked.into_model()),
            Err(error) => Outcome::Invalid {
                reason: error.to_string(),
            },
        };
        let totals = &mut report.totals;
        match outcome {
            Outcome::Killed { .. } => totals.killed += 1,
            Outcome::Survived => totals.survived += 1,
            Outcome::Unknown { .. } => totals.unknown += 1,
            Outcome::Invalid { .. } => totals.invalid += 1,
        }
        report.mutants.push(Mutant { id, outcome });
    }
    let judged = report.totals.killed + report.totals.survived;
    report.score = (judged > 0).then(|| report.totals.killed as f64 / judged as f64);
    report
}

/// The candidate against the original's questions and expectations.
fn judge(original: &Model, candidate: &Model, selection: &Selection, budget: Budget) -> Outcome {
    let mut unknown = unread_result(original, candidate);
    for question in crate::questions(original) {
        let Some(expected) = original.expected(&question.name) else {
            continue;
        };
        let report = match crate::check(candidate, &question.name, selection, budget) {
            Ok(report) => report,
            // A property no chosen checker answers does not decide a run.
            Err(Error::UnsupportedSkipped(..)) => continue,
            Err(error) => {
                unknown.get_or_insert_with(|| format!("{}: {error}", question.name));
                continue;
            }
        };
        let definite: Vec<_> = report.answers.iter().filter(|a| a.definite()).collect();
        if definite
            .iter()
            .any(|answer| answer.verdict.as_str() != expected.as_str())
        {
            return Outcome::Killed { by: question.name };
        }
        if let Some(failed) = report.answers.iter().find(|a| a.verdict == Verdict::Error) {
            unknown.get_or_insert_with(|| {
                format!("{}: checker {} failed", question.name, failed.checker)
            });
        } else if definite.is_empty() {
            unknown.get_or_insert_with(|| format!("{}: no definite answer", question.name));
        }
    }
    match unknown {
        Some(reason) => Outcome::Unknown { reason },
        None => Outcome::Survived,
    }
}

/// Why a changed result is not judged: a transition reads it, but its
/// formula keeps the original value in a place the name cannot stand in.
fn unread_result(original: &Model, candidate: &Model) -> Option<String> {
    let result = |model: &Model, action: &String| {
        let action = model.actions.iter().find(|a| a.name == *action);
        action.and_then(|action| action.result.clone())
    };
    original.transitions.iter().find_map(|check| {
        // Formulas of its own for each action read the result all the same.
        if check.named.is_none() && check.formulas.len() == 1 {
            return None;
        }
        let mut named = check.named.clone();
        check.actions.iter().find_map(|action| {
            let written = result(original, action)?;
            if result(candidate, action).is_none_or(|changed| changed == written) {
                return None;
            }
            let mut reads = false;
            if let Some(named) = &mut named {
                walk::formula_expressions(named, &mut |expr| {
                    reads |= matches!(expr, Expr::Name(name) if *name == written.name);
                    true
                });
            }
            (!reads).then(|| {
                format!(
                    "{}: cannot put another value in place of {}",
                    check.name, written.name
                )
            })
        })
    })
}

/// The comparisons in a formula that `flip` can change, in preorder.
fn comparisons(formula: &Formula) -> usize {
    let mut probe = formula.clone();
    let mut count = 0;
    loop {
        let mut nth = count;
        if !flip(&mut probe, &mut nth) {
            return count;
        }
        probe = formula.clone();
        count += 1;
    }
}

/// Flip the `nth` comparison in preorder: `=` and `!=`, `in` and `not in`,
/// `<` and `<=`, `>` and `>=`. Whether one was flipped.
fn flip(formula: &mut Formula, nth: &mut usize) -> bool {
    let hit = |nth: &mut usize| {
        if *nth == 0 {
            true
        } else {
            *nth -= 1;
            false
        }
    };
    match formula {
        Formula::Compare(operator, left, right) => {
            if !hit(nth) {
                return flip_expr(left, nth) || flip_expr(right, nth);
            }
            *operator = match operator {
                Compare::In => Compare::NotIn,
                Compare::NotIn => Compare::In,
                Compare::Equal => Compare::NotEqual,
                Compare::NotEqual => Compare::Equal,
            };
            true
        }
        Formula::Ints(operator, left, right) => {
            if !hit(nth) {
                return flip_int(left, nth) || flip_int(right, nth);
            }
            *operator = match operator {
                IntCompare::Less => IntCompare::LessEqual,
                IntCompare::LessEqual => IntCompare::Less,
                IntCompare::Greater => IntCompare::GreaterEqual,
                IntCompare::GreaterEqual => IntCompare::Greater,
                IntCompare::Equal => IntCompare::NotEqual,
                IntCompare::NotEqual => IntCompare::Equal,
            };
            true
        }
        Formula::Not(inner) => flip(inner, nth),
        Formula::Quantified(.., domain, inner) => {
            domain
                .as_deref_mut()
                .is_some_and(|domain| flip_expr(domain, nth))
                || flip(inner, nth)
        }
        Formula::And(parts) => parts.iter_mut().any(|part| flip(part, nth)),
        Formula::Or(left, right) | Formula::Implies(left, right) => {
            flip(left, nth) || flip(right, nth)
        }
        Formula::Mult(_, expr) | Formula::Empty(expr) | Formula::HasTag(expr, _) => {
            flip_expr(expr, nth)
        }
        // A parse-time marker the type checker removes.
        Formula::BesideConnective(..) => false,
    }
}

/// `flip` through the formulas an integer holds.
fn flip_int(int: &mut Int, nth: &mut usize) -> bool {
    match int {
        Int::Count(expr) | Int::Value(expr) | Int::LocatedValue(expr, _) => flip_expr(expr, nth),
        Int::Literal(_) => false,
    }
}

/// `flip` through the formulas an expression holds (#370), left to right:
/// an `if` condition, a `select` predicate, and those of nested
/// expressions.
fn flip_expr(expr: &mut Expr, nth: &mut usize) -> bool {
    match expr {
        Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => false,
        Expr::If(condition, then, otherwise) => {
            flip(condition, nth) || flip_expr(then, nth) || flip_expr(otherwise, nth)
        }
        Expr::Select(_, _, domain, predicate) => {
            domain
                .as_deref_mut()
                .is_some_and(|domain| flip_expr(domain, nth))
                || flip(predicate, nth)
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
        | Expr::Index(left, right) => flip_expr(left, nth) || flip_expr(right, nth),
        Expr::Fold(fold) => {
            flip_expr(&mut fold.domain, nth)
                || flip_expr(&mut fold.init, nth)
                || flip_expr(&mut fold.body, nth)
        }
        Expr::Row(_, rows) => rows
            .iter_mut()
            .any(|(key, value)| flip_expr(key, nth) || flip_expr(value, nth)),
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
        | Expr::At(_, inner) => flip_expr(inner, nth),
        Expr::Record(_, parts)
        | Expr::Sequence(_, parts)
        | Expr::SetLiteral(parts)
        | Expr::Call(_, parts) => parts.iter_mut().any(|part| flip_expr(part, nth)),
        Expr::Match(subject, arms) => {
            flip_expr(subject, nth) || arms.iter_mut().any(|arm| flip_expr(&mut arm.value, nth))
        }
        Expr::With(receiver, fields) => {
            flip_expr(receiver, nth) || fields.iter_mut().any(|(_, value)| flip_expr(value, nth))
        }
    }
}
