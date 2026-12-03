//! Classifies a mutant against the semantics of the stepwise check (`idealis drive`).
//!
//! The check tracks the set of model states consistent with the observations so far. A case
//! ends as `invalid` when no such state enables the next action (the host does not send it), and
//! as `mismatch` when some state enables it but none allows the observation. A driver whose SUT
//! conforms to the original model only produces traces the original matches, so a mutant can be
//! killed only if one of those traces is a mismatch for the mutant.
//!
//! - `distinguishable`: such a trace exists; one is reported as the witness.
//! - `undetectable`: none exists, but some trace gets another verdict (for example the mutant
//!   refuses an action, which ends the case as `invalid` without reaching the driver). No driver
//!   that conforms to the original model can kill it.
//! - `equivalent`: every trace gets the same verdict from both models.
//! - `unknown`: the pair budget ran out before the analysis finished.

use super::operators::{Change, transitions};
use idealis_core::{Edge, FiniteModel, Value};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Distinguishable,
    Undetectable,
    Equivalent,
    Unknown,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Distinguishable => "distinguishable",
            Class::Undetectable => "undetectable",
            Class::Equivalent => "equivalent",
            Class::Unknown => "unknown",
        }
    }
}

pub struct Verdict {
    pub class: Class,
    /// For `distinguishable`: a trace the original model matches and the mutant does not.
    pub witness: Option<Witness>,
}

/// A trace kept as a reference into the graph's belief sets plus the steps after it, so a
/// witness costs no more than the part where the models differ until it is rendered.
pub struct Witness {
    from: Prefix,
    /// (action key, observation key) after the prefix.
    tail: Vec<(String, String)>,
}

enum Prefix {
    /// Just the reset, with this initial observation key.
    Reset(String),
    /// The trace that first reached this belief set.
    Belief(usize),
}

fn key(v: &Value) -> String {
    serde_json::to_string(v).expect("serializable value")
}

/// Outgoing transitions of one state: action key -> (observation key, target index).
type Moves = BTreeMap<String, Vec<(String, usize)>>;

/// The original model, indexed for repeated analyses. Mutants are overlays on it: they replace
/// the initial entries or the transitions of one state.
pub struct Graph {
    initial: Vec<(usize, String)>,
    moves: Vec<Moves>,
    index: HashMap<String, usize>,
    values: HashMap<String, Value>,
    /// The sets of states the check can be in after a trace the original model matches, found
    /// breadth-first from the reset.
    beliefs: Vec<Belief>,
    /// For each state, the belief sets that contain it, in discovery order.
    containing: Vec<Vec<usize>>,
    /// Whether `beliefs` holds every reachable belief set (the budget did not run out).
    complete: bool,
}

/// A reachable belief set and the step that first reached it (`None` at the reset, where
/// `observation` is the initial observation).
struct Belief {
    set: Set,
    depth: usize,
    up: Option<usize>,
    action: String,
    observation: String,
}

impl Graph {
    /// `model` must be normalized, so equal values have equal keys. At most `max_beliefs` belief
    /// sets of the original model are explored.
    pub fn new(model: &FiniteModel, max_beliefs: usize) -> Self {
        let index: HashMap<String, usize> = model
            .states
            .iter()
            .enumerate()
            .map(|(i, s)| (s.key.clone(), i))
            .collect();
        let mut g = Graph {
            initial: vec![],
            moves: vec![],
            index,
            values: HashMap::new(),
            beliefs: vec![],
            containing: vec![vec![]; model.states.len()],
            complete: true,
        };
        g.initial = g.initial_of(model.initial.iter().map(|i| (&i.key, &i.observation)));
        g.moves = model
            .states
            .iter()
            .map(|s| g.moves_of(&s.transitions))
            .collect();
        g.explore(max_beliefs);
        g
    }

    fn explore(&mut self, budget: usize) {
        let same = Overlay {
            initial: None,
            state: None,
        };
        let mut seen = BTreeSet::new();
        for (o, set) in self.start(&same, Side::Original) {
            if seen.insert(set.clone()) {
                self.beliefs.push(Belief {
                    set,
                    depth: 0,
                    up: None,
                    action: String::new(),
                    observation: o,
                });
            }
        }
        let mut next = 0;
        while next < self.beliefs.len() {
            if next >= budget {
                self.complete = false;
                self.beliefs.truncate(budget);
                break;
            }
            let depth = self.beliefs[next].depth + 1;
            for (a, by_obs) in self.step(&same, Side::Original, &self.beliefs[next].set) {
                for (o, set) in by_obs {
                    if seen.insert(set.clone()) {
                        self.beliefs.push(Belief {
                            set,
                            depth,
                            up: Some(next),
                            action: a.clone(),
                            observation: o,
                        });
                    }
                }
            }
            next += 1;
        }
        for (id, b) in self.beliefs.iter().enumerate() {
            for &s in &b.set {
                self.containing[s].push(id);
            }
        }
    }

    fn remember(&mut self, v: &Value) -> String {
        let k = key(v);
        self.values.entry(k.clone()).or_insert_with(|| v.clone());
        k
    }

    fn initial_of<'a>(
        &mut self,
        entries: impl Iterator<Item = (&'a String, &'a Value)>,
    ) -> Vec<(usize, String)> {
        entries
            .filter_map(|(k, o)| Some((*self.index.get(k)?, self.remember(o))))
            .collect()
    }

    fn moves_of(&mut self, edges: &[Edge]) -> Moves {
        let mut moves = Moves::new();
        for e in edges {
            let Some(&target) = self.index.get(&e.target) else {
                continue;
            };
            let a = self.remember(&e.action);
            let o = self.remember(&e.observation);
            moves.entry(a).or_default().push((o, target));
        }
        moves
    }

    /// Classifies the mutant `change` of `model` (the model this graph was built from), visiting
    /// at most `max_pairs` pairs of belief sets where the two models differ.
    pub fn classify(&mut self, model: &FiniteModel, change: &Change, max_pairs: usize) -> Verdict {
        let mutant = match change {
            Change::Initial { .. } | Change::InitialObservation { .. } => {
                let mut initial = model.initial.clone();
                match change {
                    Change::Initial { entry, key } => initial[*entry].key = key.clone(),
                    Change::InitialObservation { entry, observation } => {
                        initial[*entry].observation = observation.clone()
                    }
                    _ => unreachable!(),
                }
                let initial = self.initial_of(initial.iter().map(|i| (&i.key, &i.observation)));
                Overlay {
                    initial: Some(initial),
                    state: None,
                }
            }
            Change::Drop { state, .. }
            | Change::Redirect { state, .. }
            | Change::Observation { state, .. }
            | Change::Swap { state, .. } => {
                let edges = transitions(model, change, *state).expect("a state-local change");
                Overlay {
                    initial: None,
                    state: Some((*state, self.moves_of(&edges))),
                }
            }
        };
        // A state-local change is only visible from belief sets that contain the state; without
        // all of them, finding no witness proves nothing.
        let partial = mutant.state.is_some() && !self.complete;
        let unknown = Verdict {
            class: Class::Unknown,
            witness: None,
        };
        let mut budget = max_pairs;
        match self.witness(&mutant, &mut budget) {
            Search::Found(trace) => Verdict {
                class: Class::Distinguishable,
                witness: Some(trace),
            },
            Search::Exhausted => unknown,
            Search::None if partial => unknown,
            Search::None => Verdict {
                class: match self.equal(&mutant, &mut budget) {
                    Some(true) => Class::Equivalent,
                    Some(false) => Class::Undetectable,
                    None => Class::Unknown,
                },
                witness: None,
            },
        }
    }

    fn moves<'a>(&'a self, m: &'a Overlay, side: Side, s: usize) -> &'a Moves {
        match (side, &m.state) {
            (Side::Mutant, Some((i, moves))) if *i == s => moves,
            _ => &self.moves[s],
        }
    }

    /// Initial observation key -> the set of initial states with it.
    fn start(&self, m: &Overlay, side: Side) -> BTreeMap<String, Set> {
        let entries = match (side, &m.initial) {
            (Side::Mutant, Some(initial)) => initial,
            _ => &self.initial,
        };
        let mut out = BTreeMap::<String, Set>::new();
        for (s, o) in entries {
            out.entry(o.clone()).or_default().insert(*s);
        }
        out
    }

    /// Action key -> observation key -> successor set, over the states of `from`.
    fn step(&self, m: &Overlay, side: Side, from: &Set) -> BTreeMap<String, BTreeMap<String, Set>> {
        let mut out = BTreeMap::<String, BTreeMap<String, Set>>::new();
        for &s in from {
            for (a, edges) in self.moves(m, side, s) {
                let by_obs = out.entry(a.clone()).or_default();
                for (o, t) in edges {
                    by_obs.entry(o.clone()).or_default().insert(*t);
                }
            }
        }
        out
    }

    /// The pairs (original set, mutant set) where the two models may start to differ. Until a
    /// trace reaches one, both models are in the same set and behave the same, so equal pairs
    /// never need exploring. `Err` is a witness at the reset itself.
    fn sources(&self, m: &Overlay) -> std::result::Result<Vec<Pair>, Witness> {
        let mut out = vec![];
        match &m.state {
            Some((s, _)) => {
                for &id in &self.containing[*s] {
                    let set = self.beliefs[id].set.clone();
                    out.push(Pair {
                        ours: set.clone(),
                        theirs: set,
                        up: Up::Belief(id),
                        action: String::new(),
                        observation: String::new(),
                    });
                }
            }
            None => {
                let theirs = self.start(m, Side::Mutant);
                for (o, set) in self.start(m, Side::Original) {
                    match theirs.get(&o) {
                        Some(other) if *other == set => {}
                        Some(other) => out.push(Pair {
                            ours: set,
                            theirs: other.clone(),
                            up: Up::Reset,
                            action: String::new(),
                            observation: o,
                        }),
                        // No initial state at all: the reset is invalid, not a mismatch.
                        None if theirs.is_empty() => {}
                        None => {
                            return Err(Witness {
                                from: Prefix::Reset(o),
                                tail: vec![],
                            });
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Breadth-first search for a trace the original matches and the mutant mismatches.
    fn witness(&self, m: &Overlay, budget: &mut usize) -> Search {
        let mut pairs = match self.sources(m) {
            Ok(pairs) => pairs,
            Err(trace) => return Search::Found(trace),
        };
        let mut seen: BTreeSet<(Set, Set)> = pairs
            .iter()
            .map(|p| (p.ours.clone(), p.theirs.clone()))
            .collect();
        let mut next = 0;
        while next < pairs.len() {
            if *budget == 0 {
                return Search::Exhausted;
            }
            *budget -= 1;
            let theirs = self.step(m, Side::Mutant, &pairs[next].theirs);
            for (a, by_obs) in self.step(m, Side::Original, &pairs[next].ours) {
                // The mutant refuses the action: the case ends as invalid, never as a mismatch.
                let Some(mutant_obs) = theirs.get(&a) else {
                    continue;
                };
                for (o, set) in by_obs {
                    let Some(other) = mutant_obs.get(&o) else {
                        return Search::Found(self.trace(&pairs, next, (&a, &o)));
                    };
                    if set != *other && seen.insert((set.clone(), other.clone())) {
                        pairs.push(Pair {
                            ours: set,
                            theirs: other.clone(),
                            up: Up::Pair(next),
                            action: a.clone(),
                            observation: o,
                        });
                    }
                }
            }
            next += 1;
        }
        Search::None
    }

    /// Whether both models give every trace the same verdict, or `None` past the budget.
    fn equal(&self, m: &Overlay, budget: &mut usize) -> Option<bool> {
        if m.initial.is_some() {
            let (ours, theirs) = (self.start(m, Side::Original), self.start(m, Side::Mutant));
            if !ours.keys().eq(theirs.keys()) {
                return Some(false);
            }
        }
        let mut queue: VecDeque<(Set, Set)> = self
            .sources(m)
            .ok()?
            .into_iter()
            .map(|p| (p.ours, p.theirs))
            .collect();
        let mut seen = BTreeSet::new();
        while let Some((a, b)) = queue.pop_front() {
            if !seen.insert((a.clone(), b.clone())) {
                continue;
            }
            if *budget == 0 {
                return None;
            }
            *budget -= 1;
            let (ours, theirs) = (
                self.step(m, Side::Original, &a),
                self.step(m, Side::Mutant, &b),
            );
            if !ours.keys().eq(theirs.keys()) {
                return Some(false);
            }
            for (action, by_obs) in ours {
                let other = &theirs[&action];
                if !by_obs.keys().eq(other.keys()) {
                    return Some(false);
                }
                for (o, set) in by_obs {
                    if set != other[&o] {
                        queue.push_back((set, other[&o].clone()));
                    }
                }
            }
        }
        Some(true)
    }

    /// The trace that reaches pair `at`, then takes `last` (action, observation).
    fn trace(&self, pairs: &[Pair], at: usize, last: (&str, &str)) -> Witness {
        let mut tail = vec![(last.0.to_string(), last.1.to_string())];
        let mut at = at;
        let from = loop {
            let p = &pairs[at];
            match p.up {
                Up::Reset => break Prefix::Reset(p.observation.clone()),
                Up::Belief(id) => break Prefix::Belief(id),
                Up::Pair(up) => {
                    tail.push((p.action.clone(), p.observation.clone()));
                    at = up;
                }
            }
        };
        tail.reverse();
        Witness { from, tail }
    }

    /// The number of steps of a witness (the reset not counted).
    pub fn witness_steps(&self, w: &Witness) -> usize {
        let prefix = match w.from {
            Prefix::Reset(_) => 0,
            Prefix::Belief(id) => self.beliefs[id].depth,
        };
        prefix + w.tail.len()
    }

    /// A witness as `{"initial": <observation>, "steps": [{"action", "observation"}...]}`.
    pub fn witness_json(&self, w: &Witness) -> Json {
        let value = |k: &str| self.values[k].clone();
        let step = |a: &str, o: &str| json!({"action": value(a), "observation": value(o)});
        let (initial, mut steps) = match &w.from {
            Prefix::Reset(o) => (value(o), vec![]),
            Prefix::Belief(id) => {
                let mut steps = vec![];
                let mut id = *id;
                loop {
                    let b = &self.beliefs[id];
                    match b.up {
                        None => break (value(&b.observation), steps),
                        Some(up) => {
                            steps.push(step(&b.action, &b.observation));
                            id = up;
                        }
                    }
                }
            }
        };
        steps.reverse();
        steps.extend(w.tail.iter().map(|(a, o)| step(a, o)));
        json!({"initial": initial, "steps": steps})
    }
}

type Set = BTreeSet<usize>;

#[derive(Clone, Copy)]
enum Side {
    Original,
    Mutant,
}

struct Overlay {
    initial: Option<Vec<(usize, String)>>,
    state: Option<(usize, Moves)>,
}

/// Where a pair of the search came from.
#[derive(Clone, Copy)]
enum Up {
    /// The reset; the pair's observation is the initial observation.
    Reset,
    /// A belief set of the original model, which the mutant shares.
    Belief(usize),
    /// A step from another pair.
    Pair(usize),
}

struct Pair {
    ours: Set,
    theirs: Set,
    up: Up,
    action: String,
    observation: String,
}

enum Search {
    Found(Witness),
    None,
    Exhausted,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mutate::operators::{apply, enumerate};

    fn model(initial: &[(&str, &str)], edges: &[(&str, &str, &str, &str)]) -> FiniteModel {
        let s = |v: &str| json!({"type": "string", "value": v});
        let mut keys: Vec<&str> = initial.iter().map(|i| i.0).collect();
        for e in edges {
            keys.extend([e.0, e.2]);
        }
        keys.dedup();
        let keys: BTreeSet<&str> = keys.into_iter().collect();
        let states: Vec<Json> = keys
            .iter()
            .map(|k| {
                let transitions: Vec<Json> = edges
                    .iter()
                    .filter(|e| e.0 == *k)
                    .map(|e| json!({"action": s(e.1), "target": e.2, "observation": s(e.3)}))
                    .collect();
                json!({"key": k, "violations": [], "transitions": transitions})
            })
            .collect();
        let initial: Vec<Json> = initial
            .iter()
            .map(|(k, o)| json!({"key": k, "observation": s(o)}))
            .collect();
        serde_json::from_value(json!({
            "format": "modelt.finite-model", "version": 1, "name": "m",
            "initial": initial, "states": states,
        }))
        .unwrap()
    }

    fn class(m: &FiniteModel, change: Change) -> Class {
        Graph::new(m, 10_000).classify(m, &change, 10_000).class
    }

    #[test]
    fn redirecting_to_a_bisimilar_state_is_equivalent() {
        // b and c behave the same, so going to c instead of b changes nothing observable.
        let m = model(
            &[("a", "start")],
            &[
                ("a", "go", "b", "moved"),
                ("a", "jump", "c", "moved"),
                ("b", "back", "a", "start"),
                ("c", "back", "a", "start"),
            ],
        );
        let change = Change::Redirect {
            state: 0,
            edge: 0,
            target: "c".into(),
        };
        assert_eq!(class(&m, change), Class::Equivalent);
    }

    #[test]
    fn redirecting_to_a_different_state_has_the_shortest_witness() {
        let m = model(
            &[("a", "0")],
            &[
                ("a", "inc", "b", "1"),
                ("b", "read", "b", "1"),
                ("a", "read", "a", "0"),
            ],
        );
        let change = Change::Redirect {
            state: 0,
            edge: 0,
            target: "a".into(),
        };
        let mut g = Graph::new(&m, 10_000);
        let v = g.classify(&m, &change, 10_000);
        assert_eq!(v.class, Class::Distinguishable);
        let w = g.witness_json(v.witness.as_ref().unwrap());
        assert_eq!(g.witness_steps(v.witness.as_ref().unwrap()), 2);
        assert_eq!(w["initial"]["value"], "0");
        let steps: Vec<_> = w["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["action"]["value"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(steps, ["inc", "read"]);
    }

    #[test]
    fn a_changed_initial_observation_is_witnessed_by_the_reset() {
        let m = model(&[("a", "0")], &[("a", "read", "a", "0")]);
        let mut g = Graph::new(&m, 10_000);
        let v = g.classify(
            &m,
            &Change::InitialObservation {
                entry: 0,
                observation: Value::String("1".into()),
            },
            10_000,
        );
        assert_eq!(v.class, Class::Distinguishable);
        assert_eq!(g.witness_json(&v.witness.unwrap())["steps"], json!([]));
    }

    #[test]
    fn dropping_a_deterministic_transition_is_undetectable() {
        let m = model(&[("a", "0")], &[("a", "inc", "a", "1")]);
        assert_eq!(
            class(&m, Change::Drop { state: 0, edge: 0 }),
            Class::Undetectable
        );
    }

    #[test]
    fn dropping_one_branch_of_a_nondeterministic_action_is_distinguishable() {
        let m = model(
            &[("a", "0")],
            &[("a", "flip", "a", "heads"), ("a", "flip", "a", "tails")],
        );
        assert_eq!(
            class(&m, Change::Drop { state: 0, edge: 1 }),
            Class::Distinguishable
        );
    }

    #[test]
    fn a_tiny_budget_is_unknown() {
        let m = model(
            &[("a", "0")],
            &[("a", "inc", "b", "1"), ("b", "inc", "a", "0")],
        );
        let v = Graph::new(&m, 10_000).classify(&m, &Change::Drop { state: 1, edge: 0 }, 1);
        assert_eq!(v.class, Class::Unknown);
    }

    #[test]
    fn every_enumerated_mutant_applies_and_prepares() {
        let m = model(
            &[("a", "0")],
            &[
                ("a", "inc", "b", "1"),
                ("a", "read", "a", "0"),
                ("b", "dec", "a", "0"),
            ],
        );
        let all = enumerate(&m, &super::super::operators::OPERATORS, 3);
        assert!(!all.is_empty());
        for mutant in &all {
            apply(&m, &mutant.change)
                .prepare()
                .unwrap_or_else(|e| panic!("{}: {e}", mutant.id));
        }
    }

    use idealis_core::{PreparedFiniteModel, Status, Step, Trace};

    fn verdict(m: &PreparedFiniteModel, initial: &Value, steps: &[Step]) -> Status {
        m.check_history(Trace {
            format: "modelt.portable-trace".into(),
            version: 1,
            model: m.name().into(),
            initial: initial.clone(),
            steps: steps.to_vec(),
        })
        .unwrap()
        .status
    }

    /// Every trace up to `depth` steps over the model's own actions and observations that the
    /// original or the mutant matches (the others end there for both), with both verdicts, as
    /// idealis-core's own checker gives them.
    fn verdicts(
        original: &PreparedFiniteModel,
        mutant: &PreparedFiniteModel,
        actions: &[Value],
        observations: &[Value],
        depth: usize,
    ) -> Vec<(Status, Status)> {
        let mut out = vec![];
        let mut stack: Vec<(Value, Vec<Step>)> =
            observations.iter().map(|o| (o.clone(), vec![])).collect();
        while let Some((initial, steps)) = stack.pop() {
            let pair = (
                verdict(original, &initial, &steps),
                verdict(mutant, &initial, &steps),
            );
            let more = pair.0 == Status::Matched || pair.1 == Status::Matched;
            out.push(pair);
            if steps.len() < depth && more {
                for a in actions {
                    for o in observations {
                        let mut next = steps.clone();
                        next.push(Step {
                            action: a.clone(),
                            observation: o.clone(),
                        });
                        stack.push((initial.clone(), next));
                    }
                }
            }
        }
        out
    }

    /// Cross-checks every class against the core checker on the CLI's fixture models: a
    /// witness is matched by the original and a mismatch for the mutant; no bounded trace the
    /// original matches is a mismatch for an undetectable or equivalent mutant; and an
    /// equivalent mutant gives every bounded trace the same verdict.
    #[test]
    fn classes_agree_with_the_core_checker_on_bounded_traces() {
        for name in ["counter", "coin", "counter-acked"] {
            let path = format!(
                "{}/tests/specs/stdio-driver/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            );
            let m: FiniteModel = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let m = m.normalize().unwrap();
            let original = m.clone().prepare().unwrap();
            let mut seen = BTreeSet::new();
            let actions: Vec<Value> = m
                .states
                .iter()
                .flat_map(|s| s.transitions.iter().map(|e| e.action.clone()))
                .filter(|a| seen.insert(key(a)))
                .collect();
            let mut seen = BTreeSet::new();
            let observations: Vec<Value> = m
                .initial
                .iter()
                .map(|i| i.observation.clone())
                .chain(
                    m.states
                        .iter()
                        .flat_map(|s| s.transitions.iter().map(|e| e.observation.clone())),
                )
                .filter(|o| seen.insert(key(o)))
                .collect();
            let mut g = Graph::new(&m, 10_000);
            for mutant in enumerate(&m, &super::super::operators::OPERATORS, 3) {
                let v = g.classify(&m, &mutant.change, 10_000);
                let changed = apply(&m, &mutant.change).prepare().unwrap();
                let id = format!("{name} {}", mutant.id);
                match v.class {
                    Class::Distinguishable => {
                        let w = g.witness_json(v.witness.as_ref().unwrap());
                        let steps: Vec<Step> = serde_json::from_value(w["steps"].clone()).unwrap();
                        let initial: Value = serde_json::from_value(w["initial"].clone()).unwrap();
                        assert_eq!(
                            verdict(&original, &initial, &steps),
                            Status::Matched,
                            "{id}"
                        );
                        assert_eq!(
                            verdict(&changed, &initial, &steps),
                            Status::Mismatch,
                            "{id}"
                        );
                    }
                    Class::Undetectable | Class::Equivalent => {
                        let all = verdicts(&original, &changed, &actions, &observations, 4);
                        assert!(
                            !all.contains(&(Status::Matched, Status::Mismatch)),
                            "{id} is {:?} but a bounded trace kills it",
                            v.class
                        );
                        if v.class == Class::Equivalent {
                            assert!(all.iter().all(|(a, b)| a == b), "{id}");
                        } else {
                            // Not a proof at this depth, but every undetectable mutant of these
                            // small models differs within 4 steps.
                            assert!(all.iter().any(|(a, b)| a != b), "{id}");
                        }
                    }
                    Class::Unknown => panic!("{id} is unknown under a large budget"),
                }
            }
        }
    }
}
