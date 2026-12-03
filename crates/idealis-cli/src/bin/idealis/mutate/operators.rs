//! Mutation operators on a compiled finite model. They only touch the graph (initial entries,
//! transition targets and observations), so they apply to an artifact from any frontend.
//!
//! Ids name positions in the artifact: `s<i>` is the i-th entry of `states`, `t<j>` the j-th
//! transition of that state, `i<k>` the k-th entry of `initial`, and `#<c>` the c-th candidate
//! value of the operator. They are stable for the same artifact and `--max-candidates`.

use idealis_core::{Edge, FiniteModel, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};

pub const OPERATORS: [&str; 5] = ["initial", "drop", "redirect", "observation", "swap"];

#[derive(Clone, Debug)]
pub enum Change {
    /// The initial entry starts in another state, keeping its observation.
    Initial {
        entry: usize,
        key: String,
    },
    /// The initial entry observes another value.
    InitialObservation {
        entry: usize,
        observation: Value,
    },
    Drop {
        state: usize,
        edge: usize,
    },
    Redirect {
        state: usize,
        edge: usize,
        target: String,
    },
    Observation {
        state: usize,
        edge: usize,
        observation: Value,
    },
    /// Two transitions of a state with different observations exchange them.
    Swap {
        state: usize,
        a: usize,
        b: usize,
    },
}

#[derive(Clone, Debug)]
pub struct Mutant {
    pub id: String,
    pub operator: &'static str,
    pub description: String,
    pub change: Change,
}

fn text(v: &Value) -> String {
    serde_json::to_string(v).expect("serializable value")
}

/// A state key as a JSON string.
fn quote(key: &str) -> String {
    serde_json::to_string(key).expect("serializable key")
}

fn edge_name(model: &FiniteModel, state: usize, edge: usize) -> String {
    let s = &model.states[state];
    let e = &s.transitions[edge];
    format!(
        "{} --{}--> {} / {}",
        quote(&s.key),
        text(&e.action),
        quote(&e.target),
        text(&e.observation)
    )
}

/// The first `limit` values of `values` whose text is not in `seen` yet (`seen` starts with the
/// value being replaced).
fn take<'a>(
    values: impl Iterator<Item = &'a Value>,
    mut seen: BTreeSet<String>,
    limit: usize,
) -> Vec<Value> {
    let mut out = vec![];
    for v in values {
        if out.len() >= limit {
            break;
        }
        if seen.insert(text(v)) {
            out.push(v.clone());
        }
    }
    out
}

/// Every observation of the model in artifact order: initial entries, then transitions.
fn observations(model: &FiniteModel) -> Vec<Value> {
    let all = model.initial.iter().map(|i| &i.observation).chain(
        model
            .states
            .iter()
            .flat_map(|s| s.transitions.iter().map(|e| &e.observation)),
    );
    take(all, BTreeSet::new(), usize::MAX)
}

/// State indices in breadth-first order from `start` (excluding it), then the rest in artifact
/// order.
fn nearby(model: &FiniteModel, index: &HashMap<&str, usize>, start: usize) -> Vec<usize> {
    let mut seen = vec![false; model.states.len()];
    seen[start] = true;
    let mut order = vec![];
    let mut queue = VecDeque::from([start]);
    while let Some(i) = queue.pop_front() {
        for e in &model.states[i].transitions {
            if let Some(&j) = index.get(e.target.as_str())
                && !seen[j]
            {
                seen[j] = true;
                order.push(j);
                queue.push_back(j);
            }
        }
    }
    order.extend((0..model.states.len()).filter(|&j| !seen[j]));
    order
}

/// Enumerates the mutants of `operators` in a fixed order. `limit` bounds the candidate values
/// (states or observations) each operator tries per position.
pub fn enumerate(model: &FiniteModel, operators: &[&str], limit: usize) -> Vec<Mutant> {
    let on = |op: &str| operators.contains(&op);
    let keys: HashMap<&str, usize> = model
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key.as_str(), i))
        .collect();
    let index = |key: &str| keys.get(key).copied();
    let global = observations(model);
    let mut out = vec![];
    for (k, entry) in model.initial.iter().enumerate() {
        if on("initial")
            && let Some(start) = index(&entry.key)
        {
            for j in nearby(model, &keys, start).into_iter().take(limit) {
                let key = model.states[j].key.clone();
                out.push(Mutant {
                    id: format!("initial:i{k}->s{j}"),
                    operator: "initial",
                    description: format!(
                        "initial entry {k} starts in {} instead of {}",
                        quote(&key),
                        quote(&entry.key)
                    ),
                    change: Change::Initial { entry: k, key },
                });
            }
        }
        if on("observation") {
            let values = take(
                model.initial.iter().map(|i| &i.observation).chain(&global),
                BTreeSet::from([text(&entry.observation)]),
                limit,
            );
            for (c, v) in values.into_iter().enumerate() {
                out.push(Mutant {
                    id: format!("observation:i{k}#{c}"),
                    operator: "observation",
                    description: format!(
                        "initial entry {k} observes {} instead of {}",
                        text(&v),
                        text(&entry.observation)
                    ),
                    change: Change::InitialObservation {
                        entry: k,
                        observation: v,
                    },
                });
            }
        }
    }
    for (s, state) in model.states.iter().enumerate() {
        for (t, edge) in state.transitions.iter().enumerate() {
            if on("drop") {
                out.push(Mutant {
                    id: format!("drop:s{s}.t{t}"),
                    operator: "drop",
                    description: format!("drop {}", edge_name(model, s, t)),
                    change: Change::Drop { state: s, edge: t },
                });
            }
            if on("redirect") {
                let mut targets = vec![];
                let mut seen = BTreeSet::from([edge.target.clone()]);
                let candidates = std::iter::once(state.key.as_str())
                    .chain(state.transitions.iter().map(|e| e.target.as_str()))
                    .chain(model.initial.iter().map(|i| i.key.as_str()))
                    .chain(model.states.iter().map(|s| s.key.as_str()));
                for key in candidates {
                    if targets.len() >= limit {
                        break;
                    }
                    if seen.insert(key.to_string()) {
                        targets.push(key.to_string());
                    }
                }
                for target in targets {
                    let j = index(&target).expect("candidate is a state");
                    out.push(Mutant {
                        id: format!("redirect:s{s}.t{t}->s{j}"),
                        operator: "redirect",
                        description: format!(
                            "{} goes to {} instead",
                            edge_name(model, s, t),
                            quote(&target)
                        ),
                        change: Change::Redirect {
                            state: s,
                            edge: t,
                            target,
                        },
                    });
                }
            }
            if on("observation") {
                let after = index(&edge.target)
                    .map(|j| model.states[j].transitions.as_slice())
                    .unwrap_or_default();
                let candidates = state
                    .transitions
                    .iter()
                    .chain(after)
                    .map(|e| &e.observation)
                    .chain(model.initial.iter().map(|i| &i.observation))
                    .chain(&global);
                let values = take(candidates, BTreeSet::from([text(&edge.observation)]), limit);
                for (c, v) in values.into_iter().enumerate() {
                    out.push(Mutant {
                        id: format!("observation:s{s}.t{t}#{c}"),
                        operator: "observation",
                        description: format!(
                            "{} observes {} instead",
                            edge_name(model, s, t),
                            text(&v)
                        ),
                        change: Change::Observation {
                            state: s,
                            edge: t,
                            observation: v,
                        },
                    });
                }
            }
            if on("swap")
                && let Some(u) = (t + 1..state.transitions.len())
                    .find(|&u| text(&state.transitions[u].observation) != text(&edge.observation))
            {
                out.push(Mutant {
                    id: format!("swap:s{s}.t{t}.t{u}"),
                    operator: "swap",
                    description: format!(
                        "swap the observations of {} and {}",
                        edge_name(model, s, t),
                        edge_name(model, s, u)
                    ),
                    change: Change::Swap {
                        state: s,
                        a: t,
                        b: u,
                    },
                });
            }
        }
    }
    out
}

/// The transitions of `state` after `change`, or `None` when the change leaves them alone.
pub fn transitions(model: &FiniteModel, change: &Change, state: usize) -> Option<Vec<Edge>> {
    let edges = || model.states[state].transitions.clone();
    match change {
        Change::Drop { state: s, edge } if *s == state => {
            let mut e = edges();
            e.remove(*edge);
            Some(e)
        }
        Change::Redirect {
            state: s,
            edge,
            target,
        } if *s == state => {
            let mut e = edges();
            e[*edge].target = target.clone();
            Some(e)
        }
        Change::Observation {
            state: s,
            edge,
            observation,
        } if *s == state => {
            let mut e = edges();
            e[*edge].observation = observation.clone();
            Some(e)
        }
        Change::Swap { state: s, a, b } if *s == state => {
            let mut e = edges();
            let first = e[*a].observation.clone();
            e[*a].observation = std::mem::replace(&mut e[*b].observation, first);
            Some(e)
        }
        _ => None,
    }
}

/// The model with `change` applied.
pub fn apply(model: &FiniteModel, change: &Change) -> FiniteModel {
    let mut out = model.clone();
    match change {
        Change::Initial { entry, key } => out.initial[*entry].key = key.clone(),
        Change::InitialObservation { entry, observation } => {
            out.initial[*entry].observation = observation.clone()
        }
        Change::Drop { state, .. }
        | Change::Redirect { state, .. }
        | Change::Observation { state, .. }
        | Change::Swap { state, .. } => {
            out.states[*state].transitions =
                transitions(model, change, *state).expect("a state-local change");
        }
    }
    out
}
