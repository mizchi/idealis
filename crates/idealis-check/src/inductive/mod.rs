//! Inductive invariants over unbounded integers (#323, plans 0170 and
//! 0171). Atoms of finite sorts are expanded within the scope; integers are
//! unbounded `Int` terms, and rusmt answers each verification condition.
//! An invariant is inductive when initialization and every action instance
//! keep it, assuming it and the other invariants expected to hold in the
//! state before. A CTI is accepted only when the reference semantics
//! confirms it; one that it does not confirm is an `error`, never
//! `not-inductive`.
mod encode;
mod recheck;

use encode::{Elem, Encoder, and, not};
use serde::Serialize;
use serde_json::Value;

/// rusmt work per verification condition.
pub const DEFAULT_WORK: u32 = 200_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    /// Every verification condition of the model is unsatisfiable: the
    /// invariant holds in every reachable state, for every integer value.
    Inductive,
    /// Its own conditions are unsatisfiable, assuming the other invariants;
    /// some other invariant is not shown inductive.
    Relative,
    /// A confirmed CTI: a state that keeps the invariants and a step, or an
    /// initial state, that breaks this one. The state need not be reachable.
    NotInductive,
    /// rusmt ran out of work.
    Budget,
    /// rusmt does not solve a condition, such as a sum of two variables.
    Rejected,
    /// The model is outside the fragment.
    Unsupported,
    /// A CTI the reference semantics does not confirm, or none within the
    /// bounds tried.
    Error,
}

/// A counterexample to induction, in the bindings' JSON form.
#[derive(Clone, Debug, Serialize)]
pub struct Cti {
    pub config: Value,
    /// The state before the step, or the initial state.
    pub state: Value,
    /// The command that breaks the invariant; none for an initial state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Invariant {
    pub name: String,
    pub answer: Answer,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cti: Option<Cti>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// `inductive` when every invariant is; else the first of
    /// `error`, `not-inductive`, `unsupported`, `rejected`, `budget`,
    /// `relative` that some invariant has.
    pub status: Answer,
    pub invariants: Vec<Invariant>,
}

/// A verification condition: what it shows, and the SMT-LIB script whose
/// unsatisfiability proves it.
pub struct Vc {
    pub invariant: String,
    /// `None` for initialization, else the action and its arguments.
    pub step: Option<(String, Vec<(String, Elem)>)>,
    pub script: String,
}

/// The model's conditions and its integer names, or why it is outside the
/// fragment.
fn conditions(model: &idealis_model::Model) -> Result<(Vec<Vc>, Vec<String>), String> {
    let mut encoder = Encoder::new(model);
    let pre = encoder.state("pre", None)?;
    let post = encoder.state("post", Some(&pre))?;
    let mut facts = Vec::new();
    for fact in &model.facts {
        facts.push(encoder.holds(fact, &pre)?);
    }
    let mut init = Vec::new();
    for formula in &model.init {
        init.push(encoder.holds(formula, &pre)?);
    }
    let invariants = encode::invariants(model);
    let mut before = Vec::new();
    let mut after = Vec::new();
    for (_, formula, _) in &invariants {
        before.push(encoder.holds(formula, &pre)?);
        after.push(encoder.holds(formula, &post)?);
    }
    let steps = encoder.steps(&pre, &post)?;
    // Built last: encoding declares auxiliary integers with their facts.
    let base = and([
        and(encoder.decls.facts.clone()),
        and(facts),
        encoder.multiplicities(&pre),
    ]);
    let assumed = and(invariants
        .iter()
        .zip(&before)
        .filter(|((_, _, assumed), _)| *assumed)
        .map(|(_, holds)| holds.clone()));
    let post_mult = encoder.multiplicities(&post);
    let header = header(&encoder.decls.bools, &encoder.decls.ints);
    let script = |goal: String| format!("{header}(assert {goal})\n(check-sat)\n");
    let mut out = Vec::new();
    for (index, (name, _, _)) in invariants.iter().enumerate() {
        out.push(Vc {
            invariant: (*name).to_owned(),
            step: None,
            script: script(and([
                base.clone(),
                and(init.clone()),
                not(before[index].clone()),
            ])),
        });
        for step in &steps {
            out.push(Vc {
                invariant: (*name).to_owned(),
                step: Some((step.action.clone(), step.args.clone())),
                script: script(and([
                    base.clone(),
                    assumed.clone(),
                    // The invariant itself is the induction hypothesis, also
                    // when it is not assumed for the others.
                    before[index].clone(),
                    step.guard.clone(),
                    step.update.clone(),
                    post_mult.clone(),
                    not(after[index].clone()),
                ])),
            });
        }
    }
    Ok((out, encoder.decls.ints.clone()))
}

fn header(bools: &[String], ints: &[String]) -> String {
    let mut text = String::from("(set-logic QF_LIA)\n(set-option :produce-models true)\n");
    for name in bools {
        text.push_str(&format!("(declare-const {name} Bool)\n"));
    }
    for name in ints {
        text.push_str(&format!("(declare-const {name} Int)\n"));
    }
    text
}

enum Solved {
    Unsat,
    Sat(rusmt::Solution),
    Budget,
    Rejected(String),
}

fn solve(script: &str, work: u32) -> Solved {
    let problem = match rusmt::Problem::parse(script) {
        Ok(problem) => problem,
        Err(error) => return Solved::Rejected(error.to_string()),
    };
    let solution = problem.solve_cdcl(work);
    match solution.status.as_str() {
        "unsat" => Solved::Unsat,
        "sat" => Solved::Sat(solution),
        "unknown" => Solved::Budget,
        _ => Solved::Rejected(solution.reason.unwrap_or_default()),
    }
}

/// The same script with every integer between `-bound` and `bound`, for a
/// CTI small enough for the reference evaluator's integer scope.
fn bounded(script: &str, ints: &[String], bound: i64) -> String {
    let limits: Vec<String> = ints
        .iter()
        .flat_map(|name| {
            [
                format!("(<= {name} {bound})"),
                format!("(>= {name} (- {bound}))"),
            ]
        })
        .collect();
    script.replacen(
        "(check-sat)",
        &format!("(assert {})\n(check-sat)", and(limits)),
        1,
    )
}

/// Whether each invariant of the model is inductive. A model with configs
/// keeps its rels free, so one answer covers every config's rel values; a
/// config's own scope is a different universe of atoms, so each distinct
/// scope is checked and an invariant keeps its weakest answer (plan 0176).
pub fn inductive(model: &idealis_model::Model, work: u32) -> Report {
    let mut scopes: Vec<&idealis_model::Scope> = Vec::new();
    for config in &model.configs {
        // Scope has no equality; its debug form names every bound.
        if !scopes
            .iter()
            .any(|seen| format!("{seen:?}") == format!("{:?}", config.scope))
        {
            scopes.push(&config.scope);
        }
    }
    if scopes.len() <= 1 {
        let mut model = model.clone();
        if let Some(scope) = scopes.first() {
            model.scope = (*scope).clone();
        }
        return in_scope(&model, work);
    }
    let mut combined: Option<Vec<Invariant>> = None;
    for scope in scopes {
        let mut scoped = model.clone();
        scoped.scope = scope.clone();
        let answers = in_scope(&scoped, work).invariants;
        combined = Some(match combined {
            None => answers,
            Some(kept) => kept
                .into_iter()
                .zip(answers)
                .map(|(kept, other)| {
                    if rank(other.answer) < rank(kept.answer) {
                        other
                    } else {
                        kept
                    }
                })
                .collect(),
        });
    }
    report(combined.unwrap_or_default())
}

fn in_scope(model: &idealis_model::Model, work: u32) -> Report {
    let names: Vec<String> = encode::invariants(model)
        .iter()
        .map(|(name, _, _)| (*name).to_owned())
        .collect();
    let (vcs, ints) = match conditions(model) {
        Ok(found) => found,
        Err(reason) => {
            let invariants: Vec<Invariant> = names
                .into_iter()
                .map(|name| Invariant {
                    name,
                    answer: Answer::Unsupported,
                    reason: Some(reason.clone()),
                    cti: None,
                })
                .collect();
            return report(invariants);
        }
    };
    let mut invariants: Vec<Invariant> = names
        .iter()
        .map(|name| Invariant {
            name: name.clone(),
            answer: Answer::Inductive,
            reason: None,
            cti: None,
        })
        .collect();
    let mut all_unsat = true;
    for vc in &vcs {
        let entry = invariants
            .iter_mut()
            .find(|invariant| invariant.name == vc.invariant)
            .expect("a condition of a named invariant");
        // One confirmed CTI or error settles the invariant.
        if matches!(entry.answer, Answer::NotInductive | Answer::Error) {
            continue;
        }
        let (answer, reason, cti) = match solve(&vc.script, work) {
            Solved::Unsat => continue,
            Solved::Budget => (Answer::Budget, None, None),
            Solved::Rejected(reason) => (Answer::Rejected, Some(reason), None),
            Solved::Sat(_) => {
                let small = [4, 16, 64, 256].iter().find_map(|bound| {
                    match solve(&bounded(&vc.script, &ints, *bound), work) {
                        Solved::Sat(solution) => Some(solution),
                        _ => None,
                    }
                });
                match small.map(|solution| recheck::confirm(model, vc, &solution)) {
                    Some(Ok(cti)) => (Answer::NotInductive, None, Some(cti)),
                    Some(Err(reason)) => (
                        Answer::Error,
                        Some(format!(
                            "the reference semantics does not confirm a CTI: {reason}"
                        )),
                        None,
                    ),
                    None => (
                        Answer::Error,
                        Some("no CTI with integers within 256".into()),
                        None,
                    ),
                }
            }
        };
        all_unsat = false;
        if rank(answer) < rank(entry.answer) {
            entry.answer = answer;
            entry.reason = reason;
            entry.cti = cti;
        }
    }
    if !all_unsat {
        for invariant in &mut invariants {
            if invariant.answer == Answer::Inductive {
                invariant.answer = Answer::Relative;
            }
        }
    }
    report(invariants)
}

/// Which answer an invariant keeps when its conditions differ: the one
/// that says most about why it is not shown inductive.
fn rank(answer: Answer) -> u8 {
    match answer {
        Answer::Error => 0,
        Answer::NotInductive => 1,
        Answer::Unsupported => 2,
        Answer::Rejected => 3,
        Answer::Budget => 4,
        Answer::Relative => 5,
        Answer::Inductive => 6,
    }
}

fn report(invariants: Vec<Invariant>) -> Report {
    // A model without invariants shows nothing; it is not a pass.
    if invariants.is_empty() {
        return Report {
            status: Answer::Unsupported,
            invariants,
        };
    }
    let status = invariants
        .iter()
        .map(|invariant| invariant.answer)
        .min_by_key(|answer| rank(*answer))
        .unwrap_or(Answer::Inductive);
    Report { status, invariants }
}
