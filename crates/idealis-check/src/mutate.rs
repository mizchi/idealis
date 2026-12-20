//! Mutants of a model's behaviors and initial state, judged by the model's
//! own properties. A property kills a mutant when a checker's definite
//! answer differs from what the property expects (its `expect`, or the
//! default for its kind), as a plain run fails. The properties are never
//! mutated: they are the tests.
//!
//! The score measures how much of the model the properties pin down. A
//! survivor is a change of the model that no property notices, or a
//! mutant with the same behavior as the model, which this does not detect.
use crate::{Budget, Error, Selection, Verdict};
use idealis_model::{Compare, Formula, IntCompare, Model};
use serde::Serialize;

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
            changed(format!("guard-drop:{name}#{guard}"), &|action| {
                action.guards.remove(guard);
            });
            changed(format!("guard-negate:{name}#{guard}"), &|action| {
                let negated = Formula::Not(Box::new(action.guards[guard].clone()));
                action.guards[guard] = negated;
            });
            for nth in 0..comparisons(formula) {
                changed(format!("compare:{name}#{guard}.{nth}"), &|action| {
                    flip(&mut action.guards[guard], &mut nth.clone());
                });
            }
        }
        for (var, _) in &action.assignments {
            changed(format!("update-drop:{name}.{var}"), &|action| {
                action.assignments.retain(|(assigned, _)| assigned != var);
            });
        }
        let mut dropped = model.clone();
        dropped.actions.remove(index);
        out.push((format!("action-drop:{name}"), dropped));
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

/// Judge every mutant by the model's properties.
pub fn mutate(model: &Model, selection: &Selection, budget: Budget) -> Report {
    let mut report = Report {
        model: model.name.clone(),
        status: Status::Completed,
        baseline: None,
        mutants: Vec::new(),
        totals: Totals::default(),
        score: None,
    };
    match judge(model, model, selection, budget) {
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
            Ok(checked) => judge(model, &checked.into_model(), selection, budget),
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
    let mut unknown = None;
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
        Formula::Compare(operator, ..) => {
            if !hit(nth) {
                return false;
            }
            *operator = match operator {
                Compare::In => Compare::NotIn,
                Compare::NotIn => Compare::In,
                Compare::Equal => Compare::NotEqual,
                Compare::NotEqual => Compare::Equal,
            };
            true
        }
        Formula::Ints(operator, ..) => {
            if !hit(nth) {
                return false;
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
        Formula::Not(inner) | Formula::Quantified(.., inner) => flip(inner, nth),
        Formula::And(parts) => parts.iter_mut().any(|part| flip(part, nth)),
        Formula::Or(left, right) | Formula::Implies(left, right) => {
            flip(left, nth) || flip(right, nth)
        }
        Formula::BesideConnective(..)
        | Formula::Mult(..)
        | Formula::Empty(..)
        | Formula::HasTag(..) => false,
    }
}
