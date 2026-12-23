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
mod strengthen;

use encode::{Elem, Encoder, and, not, or};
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
    /// Inductive together with the lemmas in `lemmas` and the other
    /// invariants shown with them (plan 0178): all of them hold initially
    /// and every step keeps them.
    Strengthened,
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
    /// The lemmas a `strengthened` invariant was shown with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lemmas: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// `inductive` when every invariant is; else the first of
    /// `error`, `not-inductive`, `unsupported`, `rejected`, `budget`,
    /// `relative` that some invariant has.
    pub status: Answer,
    pub invariants: Vec<Invariant>,
    /// Sets of integers whose elements are encoded within `scope Int` only
    /// (plan 0177): the answers hold for every value of the other integers,
    /// but for these sets only over the scope, and a step that would add an
    /// element outside it is not taken.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bounded: Vec<String>,
}

/// A verification condition: what it shows, and the SMT-LIB script whose
/// unsatisfiability proves it.
pub struct Vc {
    pub invariant: String,
    /// `None` for initialization, else the action and its arguments.
    pub step: Option<(String, Vec<(String, Elem)>)>,
    pub script: String,
    /// The rows of every relation before the step, read back into a CTI.
    pub state: std::sync::Arc<std::collections::BTreeMap<String, encode::Set>>,
}

/// The model's conditions and its integer names, or why it is outside the
/// fragment.
/// The verification conditions, the integer variables, and the invariants
/// outside the fragment with their reasons.
type Conditions = (Vec<Vc>, Vec<String>, Vec<(String, String)>);

fn conditions(model: &idealis_model::Model) -> Result<Conditions, String> {
    let mut encoder = Encoder::new(model);
    let pre = encoder.state("pre", None)?;
    let post = encoder.state("post", Some(&pre))?;
    let rows = std::sync::Arc::new(pre.relations.clone());
    // A fault in a fact, the initial condition, a step or an invariant is
    // an evaluation error of the reference semantics, never a pass (#320):
    // each condition also holds where one occurs.
    encoder.faults();
    let mut facts = Vec::new();
    for fact in &model.facts {
        facts.push(encoder.holds(fact, &pre)?);
    }
    let facts_fault = encoder.faults();
    // Every candidate state is tested against the initial condition, so a
    // fault in any of them stops the search.
    let mut init = Vec::new();
    for formula in &model.init {
        init.push(encoder.holds(formula, &pre)?);
    }
    let init_fault = encoder.faults();
    // An invariant outside the fragment is left out, also from the
    // assumptions of the others: assuming less keeps their answers sound
    // (plan 0177).
    let mut invariants = Vec::new();
    let mut outside = Vec::new();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut local = Vec::new();
    let mut optional: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (name, formula, assumed) in encode::invariants(model) {
        let facts = encoder.decls.facts.len();
        let declared = (encoder.decls.bools.len(), encoder.decls.ints.len());
        // Kept and evaluated without a fault, before and after.
        let bounded = encoder.bounded;
        let encoded = encoder.holds(formula, &pre).and_then(|holds| {
            let pre = and([not(encoder.faults()), holds]);
            let holds = encoder.holds(formula, &post)?;
            Ok((pre, and([not(encoder.faults()), holds])))
        });
        encoder.faults();
        match encoded {
            Ok((pre, post)) => {
                // A bounded closure holds for relations that are not the
                // closure: assumed for the others, it would only make
                // their conditions larger.
                let assumed = assumed && encoder.bounded == bounded;
                // Their facts, too, are left out of the others' conditions;
                // a condition with fewer facts only has more solutions.
                local.push(if encoder.bounded == bounded {
                    String::from("true")
                } else {
                    // So are its names: the solver gives each declared name
                    // a value, which costs as much as the free choices are
                    // many.
                    optional.extend(encoder.decls.bools[declared.0..].iter().cloned());
                    optional.extend(encoder.decls.ints[declared.1..].iter().cloned());
                    and(encoder.decls.facts.split_off(facts))
                });
                invariants.push((name, formula, assumed));
                before.push(pre);
                after.push(post);
            }
            Err(reason) => outside.push((name.to_owned(), reason)),
        }
    }
    if invariants.is_empty() {
        // Nothing left to check: the steps are not encoded.
        return Ok((Vec::new(), encoder.decls.ints.clone(), outside));
    }
    let steps = encoder.steps(&pre, &post)?;
    // Built last: encoding declares auxiliary variables with their facts.
    let pre_mult = encoder.multiplicities(&pre);
    let post_mult = encoder.multiplicities(&post);
    let declared = and([and(encoder.decls.facts.clone()), pre_mult]);
    let facts = and(facts);
    let assumed = and(invariants
        .iter()
        .zip(&before)
        .filter(|((_, _, assumed), _)| *assumed)
        .map(|(_, holds)| holds.clone()));
    let full = header(&encoder.decls.bools, &encoder.decls.ints);
    let script = |goal: String| {
        if optional.is_empty() {
            return format!("{full}(assert {goal})\n(check-sat)\n");
        }
        let used: std::collections::HashSet<&str> = goal.split('|').skip(1).step_by(2).collect();
        let keep = |names: &[String]| -> Vec<String> {
            names
                .iter()
                .filter(|name| !optional.contains(*name) || used.contains(&name[1..name.len() - 1]))
                .cloned()
                .collect()
        };
        let header = header(&keep(&encoder.decls.bools), &keep(&encoder.decls.ints));
        format!("{header}(assert {goal})\n(check-sat)\n")
    };
    let mut out = Vec::new();
    for (index, (name, formula, _)) in invariants.iter().enumerate() {
        let reads = encode::reads(model, formula);
        let declared = and([declared.clone(), local[index].clone()]);
        out.push(Vc {
            invariant: (*name).to_owned(),
            step: None,
            state: rows.clone(),
            script: script(and([
                declared.clone(),
                or([
                    facts_fault.clone(),
                    and([
                        facts.clone(),
                        or([
                            init_fault.clone(),
                            and([and(init.clone()), not(before[index].clone())]),
                        ]),
                    ]),
                ]),
            ])),
        });
        for step in &steps {
            // A step that keeps every rel the invariant reads keeps its
            // value too: only a fault of the step can break it. Encoded, a
            // closure too large to build is not the same term before and
            // after, so the solver would have to find it equal.
            let keeps = reads
                .as_ref()
                .is_some_and(|reads| reads.iter().all(|name| step.kept.contains(name)));
            let breaks = if keeps {
                "false".to_owned()
            } else {
                and([
                    step.guard.clone(),
                    step.update.clone(),
                    post_mult.clone(),
                    not(after[index].clone()),
                ])
            };
            let goal = and([
                declared.clone(),
                or([
                    facts_fault.clone(),
                    and([
                        facts.clone(),
                        assumed.clone(),
                        // The invariant itself is the induction
                        // hypothesis, also when it is not assumed for
                        // the others.
                        before[index].clone(),
                        or([step.fault.clone(), breaks]),
                    ]),
                ]),
            ]);
            if goal == "false" {
                continue;
            }
            out.push(Vc {
                invariant: (*name).to_owned(),
                step: Some((step.action.clone(), step.args.clone())),
                state: rows.clone(),
                script: script(goal),
            });
        }
    }
    Ok((out, encoder.decls.ints.clone(), outside))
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
    // The script is built here, not received: the protocol's limits guard
    // untrusted input, and a closure over many atoms needs more (plan 0177).
    let limits = rusmt::Limits {
        source_bytes: 256 << 20,
        tokens: 40_000_000,
        declarations: 1 << 20,
        // Sums such as `x + y <= 10` (plan 0177).
        linear: true,
    };
    let problem = match rusmt::Problem::parse_with_limits(script, &limits) {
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
    // A range sort whose ends only the configs fix has no values with the
    // rels free, so each config is checked with its own (#385).
    let unfixed = model
        .ranges
        .iter()
        .any(|range| model.range_bounds(&range.name).is_none());
    if unfixed && !model.configs.is_empty() {
        let mut kept: Vec<Invariant> = Vec::new();
        let mut bounded: Vec<String> = Vec::new();
        for config in &model.configs {
            let Some(configured) = model.configured(&config.name) else {
                continue;
            };
            let report = inductive(&configured, work);
            for name in report.bounded {
                if !bounded.contains(&name) {
                    bounded.push(name);
                }
            }
            for other in report.invariants {
                match kept
                    .iter_mut()
                    .find(|invariant| invariant.name == other.name)
                {
                    Some(invariant) if rank(other.answer) < rank(invariant.answer) => {
                        *invariant = other;
                    }
                    Some(_) => {}
                    None => kept.push(other),
                }
            }
        }
        let mut report = report(kept);
        report.bounded = bounded;
        return report;
    }
    let mut report = each_scope(model, work);
    if report.status != Answer::Unsupported {
        report.bounded = encode::integer_sets(model);
    }
    report
}

fn each_scope(model: &idealis_model::Model, work: u32) -> Report {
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
    let (vcs, ints, outside) = match conditions(model) {
        Ok(found) => found,
        Err(reason) => {
            let invariants: Vec<Invariant> = names
                .into_iter()
                .map(|name| Invariant {
                    name,
                    answer: Answer::Unsupported,
                    reason: Some(reason.clone()),
                    cti: None,
                    lemmas: Vec::new(),
                })
                .collect();
            return report(invariants);
        }
    };
    let mut invariants: Vec<Invariant> = names
        .iter()
        .map(|name| {
            let reason = outside
                .iter()
                .find(|(outside, _)| outside == name)
                .map(|(_, reason)| reason.clone());
            Invariant {
                name: name.clone(),
                answer: if reason.is_some() {
                    Answer::Unsupported
                } else {
                    Answer::Inductive
                },
                reason,
                cti: None,
                lemmas: Vec::new(),
            }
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
                    Some(Ok((cti, fault))) => (Answer::NotInductive, fault, Some(cti)),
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
    // Lemmas are sought only where some invariant has a CTI, since the
    // search solves a condition per round (plan 0178).
    if invariants
        .iter()
        .any(|invariant| matches!(invariant.answer, Answer::NotInductive | Answer::Budget))
    {
        // Memberships of atoms first; the rows of records and sequences,
        // many and long to read, only for the invariants left. With them at
        // once, a queue of 40 sequence values left hundreds of lemmas that
        // the reduction did not finish.
        for (structured, block) in [(false, false), (true, false), (false, true)] {
            if !invariants.iter().any(|invariant| {
                matches!(
                    invariant.answer,
                    Answer::Relative | Answer::NotInductive | Answer::Budget
                )
            }) {
                break;
            }
            let Some(shown) = strengthen::strengthen(model, work, structured, block) else {
                continue;
            };
            for invariant in &mut invariants {
                if shown.invariants.contains(&invariant.name)
                    && matches!(
                        invariant.answer,
                        Answer::Relative | Answer::NotInductive | Answer::Budget
                    )
                {
                    invariant.answer = Answer::Strengthened;
                    invariant.cti = None;
                    invariant.lemmas = shown.lemmas.clone();
                }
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
        Answer::Strengthened => 6,
        Answer::Inductive => 7,
    }
}

fn report(invariants: Vec<Invariant>) -> Report {
    // A model without invariants shows nothing; it is not a pass.
    if invariants.is_empty() {
        return Report {
            status: Answer::Unsupported,
            invariants,
            bounded: Vec::new(),
        };
    }
    let status = invariants
        .iter()
        .map(|invariant| invariant.answer)
        .min_by_key(|answer| rank(*answer))
        .unwrap_or(Answer::Inductive);
    Report {
        status,
        invariants,
        bounded: Vec::new(),
    }
}
