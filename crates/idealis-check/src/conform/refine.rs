//! Refinement between models (#323): a detailed model refines an abstract
//! one when, seen through the abstract model's variables, each initial
//! state is an abstract initial state and each step is an abstract step
//! or leaves the variables unchanged (a stutter). The detailed model
//! defines each abstract variable as a variable or an argument-free
//! `derive` of the same name, the observation of `conform_observed`
//! (#310). Atoms are matched by name, so both models declare the shared
//! sorts.
//!
//! Only safety is checked: that the detailed model does nothing the
//! abstract one forbids. Whether it also does what the abstract model's
//! fairness promises is not.
use super::{Field, Projection, command, key, relation_value, relations};
use idealis_model::reference::{Machine, Next, Snapshot};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// The `actions` entry of a detailed step that changes no abstract variable.
pub const STUTTER: &str = "(stutter)";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefineStatus {
    /// Every reachable initial state and step of the detailed model maps.
    Refined,
    /// A detailed initial state or step has no abstract counterpart.
    Violated,
    /// No configuration of the detailed model has an initial state.
    Empty,
    /// The state budget ran out first.
    Unknown,
    /// The mapping or a model cannot be evaluated.
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefineFailure {
    /// The detailed model's configuration.
    pub config: Value,
    /// Detailed commands from the initial state, the last one failing;
    /// empty when the initial state does not map.
    pub path: Vec<Value>,
    /// The abstract variables before the failing step; none for an initial state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    /// The abstract variables the detailed state shows, which no abstract
    /// initial state or step from `before` has.
    pub after: Value,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefineReport {
    pub status: RefineStatus,
    pub configurations: usize,
    /// Detailed states visited.
    pub states: usize,
    /// Abstract states the detailed states map to.
    #[serde(rename = "abstractStates")]
    pub abstract_states: usize,
    pub transitions: usize,
    pub stutters: usize,
    /// For each detailed action, the abstract actions its steps match.
    pub actions: BTreeMap<String, BTreeSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<RefineFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

enum Stop {
    Violated(Box<RefineFailure>),
    Budget,
    Error(String),
}

/// Whether `concrete` refines `abstract_`, visiting at most `max_states`
/// detailed and abstract states in all.
pub fn refines(
    concrete: &idealis_model::Model,
    abstract_: &idealis_model::Model,
    max_states: usize,
) -> RefineReport {
    let mut report = RefineReport {
        status: RefineStatus::Refined,
        configurations: 0,
        states: 0,
        abstract_states: 0,
        transitions: 0,
        stutters: 0,
        actions: BTreeMap::new(),
        failure: None,
        detail: None,
    };
    let outcome = check(concrete, abstract_, max_states, &mut report);
    match outcome {
        Ok(()) if report.configurations == 0 => report.status = RefineStatus::Empty,
        Ok(()) => {}
        Err(Stop::Violated(failure)) => {
            report.status = RefineStatus::Violated;
            report.failure = Some(*failure);
        }
        Err(Stop::Budget) => report.status = RefineStatus::Unknown,
        Err(Stop::Error(detail)) => {
            report.status = RefineStatus::Error;
            report.detail = Some(detail);
        }
    }
    report
}

/// The abstract model in one configuration, explored as far as the
/// detailed states lead: each abstract state by its variables' JSON.
struct Abstract<'m> {
    model: &'m idealis_model::Model,
    machine: &'m Machine<'m>,
    configuration: Snapshot,
    states: HashMap<Value, Snapshot>,
    /// Successors of an abstract state: the action and the next state's JSON.
    next: HashMap<Value, Vec<(String, Value)>>,
}

impl Abstract<'_> {
    fn json(&self, state: &Snapshot) -> Value {
        relations(self.model, self.machine.state_data(state))
    }

    fn successors(&mut self, from: &Value) -> Result<&[(String, Value)], Stop> {
        if !self.next.contains_key(from) {
            let state = &self.states[from];
            let steps = self.machine.steps(&self.configuration, state);
            evaluated(self.machine)?;
            let mut out = Vec::new();
            for step in steps {
                if let Some(Next::State(next)) = step.next {
                    let value = self.json(&next);
                    self.states.entry(value.clone()).or_insert(next);
                    out.push((step.action, value));
                }
            }
            self.next.insert(from.clone(), out);
        }
        Ok(&self.next[from])
    }
}

fn evaluated(machine: &Machine<'_>) -> Result<(), Stop> {
    match machine.evaluation_error() {
        Some(message) => Err(Stop::Error(message)),
        None => Ok(()),
    }
}

fn check(
    concrete: &idealis_model::Model,
    abstract_: &idealis_model::Model,
    max_states: usize,
    report: &mut RefineReport,
) -> Result<(), Stop> {
    let names: Vec<String> = abstract_.vars().map(|var| var.name.clone()).collect();
    let projection = Projection::new(concrete, &names)
        .map_err(|reason| Stop::Error(format!("the detailed model: {reason}")))?;
    let machine = Machine::new(concrete).map_err(Stop::Error)?;
    let abstract_machine = Machine::new(abstract_).map_err(Stop::Error)?;
    let abstract_configurations: Vec<(Value, Snapshot)> = abstract_machine
        .configurations()
        .map(|configuration| {
            let value = relations(
                abstract_,
                abstract_machine.configuration_data(&configuration),
            );
            (value, configuration)
        })
        .collect();
    let mut spent = 0usize;
    let mut spend = || {
        spent += 1;
        if spent > max_states {
            Err(Stop::Budget)
        } else {
            Ok(())
        }
    };
    for configuration in machine.configurations() {
        let initial = machine.initial(&configuration);
        evaluated(&machine)?;
        if initial.is_empty() {
            continue;
        }
        report.configurations += 1;
        let config = relations(concrete, machine.configuration_data(&configuration));
        let abstract_configuration = matching(&config, &abstract_configurations)?;
        let mut abstraction = Abstract {
            model: abstract_,
            machine: &abstract_machine,
            configuration: abstract_configuration,
            states: HashMap::new(),
            next: HashMap::new(),
        };
        let abstract_initial = abstract_machine.initial(&abstraction.configuration);
        evaluated(&abstract_machine)?;
        for state in abstract_initial {
            abstraction.states.insert(abstraction.json(&state), state);
        }
        let initial_values: Vec<Value> = abstraction.states.keys().cloned().collect();
        // The abstract side of a detailed state, in the abstract model's JSON form.
        let shown = |state: &Snapshot| -> Result<Value, Stop> {
            let value = shown(&projection, abstract_, &machine, &configuration, state);
            evaluated(&machine)?;
            value
        };
        let mut parents: BTreeMap<Snapshot, Option<(Snapshot, Value)>> = BTreeMap::new();
        let mut queue = VecDeque::new();
        for state in initial {
            let value = shown(&state)?;
            if !initial_values.contains(&value) {
                return Err(Stop::Violated(Box::new(RefineFailure {
                    config,
                    path: Vec::new(),
                    before: None,
                    after: value,
                    reason: "an initial state that is not an abstract initial state".into(),
                })));
            }
            if parents.insert(state.clone(), None).is_none() {
                spend()?;
                queue.push_back(state);
            }
        }
        while let Some(state) = queue.pop_front() {
            report.states += 1;
            let before = shown(&state)?;
            let steps = machine.steps(&configuration, &state);
            evaluated(&machine)?;
            for step in steps {
                // A broken or outside state ends the search there, as in
                // the reference semantics; the detailed model's own
                // declarations report it.
                let Some(Next::State(next)) = step.next else {
                    continue;
                };
                report.transitions += 1;
                let after = shown(&next)?;
                let matched: Vec<String> = if after == before {
                    report.stutters += 1;
                    vec![STUTTER.to_owned()]
                } else {
                    let mut matched = Vec::new();
                    for (action, value) in abstraction.successors(&before)? {
                        if *value == after {
                            matched.push(action.clone());
                        }
                    }
                    matched
                };
                if matched.is_empty() {
                    let mut path = trail(&parents, &state);
                    path.push(command(concrete, &step.action, &step.args));
                    return Err(Stop::Violated(Box::new(RefineFailure {
                        config,
                        path,
                        before: Some(before),
                        after,
                        reason: "a step that is neither an abstract step nor a stutter".into(),
                    })));
                }
                report
                    .actions
                    .entry(step.action.clone())
                    .or_default()
                    .extend(matched);
                if !parents.contains_key(&next) {
                    spend()?;
                    let cmd = command(concrete, &step.action, &step.args);
                    parents.insert(next.clone(), Some((state.clone(), cmd)));
                    queue.push_back(next);
                }
            }
        }
        report.abstract_states += abstraction.states.len();
    }
    evaluated(&machine)?;
    evaluated(&abstract_machine)?;
    Ok(())
}

/// The abstract configuration whose relations the detailed one has with
/// the same values.
fn matching(config: &Value, abstract_: &[(Value, Snapshot)]) -> Result<Snapshot, Stop> {
    let empty = Map::new();
    let detailed = config.as_object().unwrap_or(&empty);
    abstract_
        .iter()
        .find(|(value, _)| {
            value
                .as_object()
                .unwrap_or(&empty)
                .iter()
                .all(|(name, value)| detailed.get(name) == Some(value))
        })
        .map(|(_, configuration)| configuration.clone())
        .ok_or_else(|| {
            Stop::Error(format!(
                "no abstract configuration has the detailed configuration's values {config}"
            ))
        })
}

/// The detailed commands from an initial state to `state`.
fn trail(parents: &BTreeMap<Snapshot, Option<(Snapshot, Value)>>, state: &Snapshot) -> Vec<Value> {
    let mut path = Vec::new();
    let mut at = state;
    while let Some(Some((parent, cmd))) = parents.get(at) {
        path.push(cmd.clone());
        at = parent;
    }
    path.reverse();
    path
}

/// A detailed state's abstract variables, each from the detailed variable
/// or `derive` of its name, in the abstract model's JSON form.
fn shown(
    projection: &Projection<'_>,
    abstract_: &idealis_model::Model,
    machine: &Machine<'_>,
    configuration: &Snapshot,
    state: &Snapshot,
) -> Result<Value, Stop> {
    let Projection::Fields(fields) = projection else {
        unreachable!("refinement observes named fields");
    };
    let derives: Vec<String> = fields
        .iter()
        .filter_map(|field| match field {
            Field::Derive(name) => Some((*name).to_owned()),
            Field::Var(_) => None,
        })
        .collect();
    let mut data: HashMap<String, Vec<Vec<idealis_model::reference::Data>>> =
        machine.state_data(state).into_iter().collect();
    if !derives.is_empty() {
        let derived = machine
            .derived_data(configuration, state, &derives)
            .map_err(Stop::Error)?;
        data.extend(derived);
    }
    let mut object = Map::new();
    for field in fields {
        let (Field::Var(name) | Field::Derive(name)) = field;
        let tuples = &data[*name];
        let relation = abstract_.relation(name).expect("an abstract variable");
        // A binary value keeps only the keys of the abstract sort; a key
        // outside it would vanish, so it is an error, not a match.
        if let idealis_model::Shape::Binary { from, .. } = &relation.shape {
            let keys = idealis_model::bindings::keys(abstract_, from);
            if let Some(tuple) = tuples.iter().find(|tuple| !keys.contains(&key(&tuple[0]))) {
                return Err(Stop::Error(format!(
                    "{name}: the key {} is not an atom of the abstract sort {from}",
                    key(&tuple[0])
                )));
            }
        }
        object.insert((*name).to_owned(), relation_value(abstract_, name, tuples));
    }
    Ok(Value::Object(object))
}
