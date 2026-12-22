//! Lemmas that make invariants inductive together (plan 0178). Houdini's
//! method: start from candidate lemmas and the invariants expected to
//! hold, and drop each one that an initial state or a step breaks, until
//! none is broken. What is left holds initially and is kept by every step,
//! whichever candidates it started from, so each invariant left is shown.

use super::encode::{self, Elem, Encoder, and, not, or};
use super::{Solved, header, solve};
use std::collections::BTreeSet;

/// The most rows whose pairs are candidates: the clauses grow with the
/// square of the rows.
const ROWS: usize = 64;

/// The most rounds of dropping before giving up.
const ROUNDS: usize = 400;

/// The most conditions solved to leave out lemmas the others do without.
const REDUCTIONS: usize = 200;

/// The invariants shown with lemmas, and the lemmas each needed, written in
/// the model's syntax.
pub struct Shown {
    pub invariants: BTreeSet<String>,
    pub lemmas: Vec<String>,
}

/// A row of a variable relation: its variable before and after the step,
/// and how the model writes its membership.
struct Row {
    pre: String,
    post: String,
    /// The member, such as `Old` or `(A -> B)`.
    member: String,
    relation: String,
}

/// A clause in the model's syntax: a membership, an implication, an
/// exclusion or a choice.
fn lemma(rows: &[Row], clause: &Clause) -> String {
    let member = |row: usize, present: bool| {
        let row = &rows[row];
        let op = if present { "in" } else { "not in" };
        format!("{} {op} {}", row.member, row.relation)
    };
    match clause.as_slice() {
        [(a, pa)] => member(*a, *pa),
        [(a, false), (b, true)] => format!("{} implies {}", member(*a, true), member(*b, true)),
        [(a, true), (b, false)] => format!("{} implies {}", member(*b, true), member(*a, true)),
        [(a, false), (b, false)] => {
            format!("not ({} and {})", member(*a, true), member(*b, true))
        }
        [(a, true), (b, true)] => format!("{} or {}", member(*a, true), member(*b, true)),
        _ => unreachable!("clauses have one or two rows"),
    }
}

/// A clause of one or two rows, each wanted present or absent.
type Clause = Vec<(usize, bool)>;

pub fn strengthen(model: &idealis_model::Model, work: u32) -> Option<Shown> {
    let mut encoder = Encoder::new(model);
    let pre = encoder.state("pre", None).ok()?;
    let post = encoder.state("post", Some(&pre)).ok()?;
    let rows = rows(model, &pre, &post);
    if rows.is_empty() || rows.len() > ROWS {
        return None;
    }
    let mut facts = Vec::new();
    for fact in &model.facts {
        facts.push(encoder.holds(fact, &pre).ok()?);
    }
    let mut init = Vec::new();
    for formula in &model.init {
        init.push(encoder.holds(formula, &pre).ok()?);
    }
    // The invariants expected to hold, each named before and after so that
    // a solution says which one broke.
    let mut invariants: Vec<(String, String, String)> = Vec::new();
    for (name, formula, assumed) in encode::invariants(model) {
        if !assumed {
            continue;
        }
        let (Ok(before), Ok(after)) = (encoder.holds(formula, &pre), encoder.holds(formula, &post))
        else {
            continue;
        };
        let before = encoder.name(before);
        let after = encoder.name(after);
        invariants.push((name.to_owned(), before, after));
    }
    let steps = encoder.steps(&pre, &post).ok()?;
    let pre_mult = encoder.multiplicities(&pre);
    let post_mult = encoder.multiplicities(&post);
    let base = and([and(encoder.decls.facts.clone()), and(facts), pre_mult]);
    let step = or(steps
        .iter()
        .map(|step| and([step.guard.clone(), step.update.clone()])));
    let header = header(&encoder.decls.bools, &encoder.decls.ints);
    let script = |goal: String| format!("{header}(assert {goal})\n(check-sat)\n");

    let mut clauses = candidates(rows.len());
    let mut kept: Vec<bool> = vec![true; invariants.len()];
    let holds = |clause: &Clause, after: bool| {
        or(clause.iter().map(|(row, present)| {
            let name = if after {
                &rows[*row].post
            } else {
                &rows[*row].pre
            };
            if *present {
                name.clone()
            } else {
                not(name.clone())
            }
        }))
    };
    let value = |solution: &rusmt::Solution, name: &str| {
        let bare = name.trim_matches('|');
        solution
            .booleans
            .get(bare)
            .or_else(|| solution.booleans.get(name))
            .copied()
    };
    // A clause or invariant whose variable the solution leaves out cannot
    // be judged; giving up keeps the answers sound.
    let satisfied = |solution: &rusmt::Solution, clause: &Clause, after: bool| {
        clause.iter().try_fold(false, |any, (row, present)| {
            let name = if after {
                &rows[*row].post
            } else {
                &rows[*row].pre
            };
            Some(any || value(solution, name)? == *present)
        })
    };
    for phase in [false, true] {
        let mut settled = false;
        for _ in 0..ROUNDS {
            let all = |after: bool| {
                and(clauses.iter().map(|clause| holds(clause, after)).chain(
                    invariants.iter().zip(&kept).filter(|(_, kept)| **kept).map(
                        |((_, before, after_name), _)| {
                            if after {
                                after_name.clone()
                            } else {
                                before.clone()
                            }
                        },
                    ),
                ))
            };
            let goal = if phase {
                and([
                    base.clone(),
                    all(false),
                    step.clone(),
                    post_mult.clone(),
                    not(all(true)),
                ])
            } else {
                and([base.clone(), and(init.clone()), not(all(false))])
            };
            let solution = match solve(&script(goal), work) {
                Solved::Unsat => {
                    settled = true;
                    break;
                }
                Solved::Sat(solution) => solution,
                Solved::Budget | Solved::Rejected(_) => return None,
            };
            let before = clauses.len() + kept.iter().filter(|kept| **kept).count();
            let mut judged = Vec::new();
            for clause in &clauses {
                judged.push(satisfied(&solution, clause, phase)?);
            }
            let mut index = 0;
            clauses.retain(|_| {
                index += 1;
                judged[index - 1]
            });
            for ((_, before_name, after_name), kept) in invariants.iter().zip(kept.iter_mut()) {
                if *kept {
                    *kept = value(&solution, if phase { after_name } else { before_name })?;
                }
            }
            if clauses.len() + kept.iter().filter(|kept| **kept).count() == before {
                return None;
            }
        }
        if !settled {
            return None;
        }
    }
    // Most clauses left hold for reasons such as the multiplicities, and
    // would bury the few that the proof needs. Leaving out halves, then
    // quarters, down to single clauses keeps the set inductive; a subset
    // still holds initially. Unsure answers end the reduction early.
    let shown_after: Vec<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((_, _, after), _)| after.clone())
        .collect();
    let shown_before: Vec<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((_, before, _), _)| before.clone())
        .collect();
    let closed = |set: &[Clause]| {
        let before = and(set
            .iter()
            .map(|clause| holds(clause, false))
            .chain(shown_before.iter().cloned()));
        let after = and(set
            .iter()
            .map(|clause| holds(clause, true))
            .chain(shown_after.iter().cloned()));
        let goal = and([
            base.clone(),
            before,
            step.clone(),
            post_mult.clone(),
            not(after),
        ]);
        match solve(&script(goal), work) {
            Solved::Unsat => Some(true),
            Solved::Sat(_) => Some(false),
            Solved::Budget | Solved::Rejected(_) => None,
        }
    };
    let mut chunk = clauses.len().div_ceil(2).max(1);
    let mut solved = 0;
    'reduce: loop {
        let mut start = 0;
        while start < clauses.len() {
            if solved == REDUCTIONS {
                break 'reduce;
            }
            solved += 1;
            let end = (start + chunk).min(clauses.len());
            let trial: Vec<Clause> = clauses[..start]
                .iter()
                .chain(&clauses[end..])
                .cloned()
                .collect();
            match closed(&trial) {
                Some(true) => clauses = trial,
                Some(false) => start = end,
                None => break 'reduce,
            }
        }
        if chunk == 1 {
            break;
        }
        chunk = chunk.div_ceil(2);
    }
    let shown: BTreeSet<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((name, _, _), _)| name.clone())
        .collect();
    if shown.is_empty() {
        return None;
    }
    let lemmas = clauses.iter().map(|clause| lemma(&rows, clause)).collect();
    Some(Shown {
        invariants: shown,
        lemmas,
    })
}

/// The rows of the variable relations between atoms whose membership is a
/// variable before and after the step.
fn rows(model: &idealis_model::Model, pre: &encode::State, post: &encode::State) -> Vec<Row> {
    let mut out = Vec::new();
    for relation in model.vars() {
        let (Some(before), Some(after)) = (
            pre.relations.get(&relation.name),
            post.relations.get(&relation.name),
        ) else {
            continue;
        };
        for (guard, tuple) in &before.0 {
            if !guard.starts_with('|') {
                continue;
            }
            let atoms: Option<Vec<&str>> = tuple
                .iter()
                .map(|elem| match elem {
                    Elem::Atom(atom) => Some(atom.as_str()),
                    _ => None,
                })
                .collect();
            let Some(atoms) = atoms else { continue };
            let Some((after_guard, _)) = after.0.iter().find(|(_, other)| other == tuple) else {
                continue;
            };
            if !after_guard.starts_with('|') || after_guard == guard {
                continue;
            }
            out.push(Row {
                pre: guard.clone(),
                post: after_guard.clone(),
                member: if atoms.len() == 1 {
                    atoms[0].to_owned()
                } else {
                    format!("({})", atoms.join(" -> "))
                },
                relation: relation.name.clone(),
            });
        }
    }
    out
}

/// Every clause of one row, and of two rows with each polarity.
fn candidates(rows: usize) -> Vec<Clause> {
    let mut out = Vec::new();
    for a in 0..rows {
        for present in [true, false] {
            out.push(vec![(a, present)]);
        }
        for b in a + 1..rows {
            for pa in [true, false] {
                for pb in [true, false] {
                    out.push(vec![(a, pa), (b, pb)]);
                }
            }
        }
    }
    out
}
