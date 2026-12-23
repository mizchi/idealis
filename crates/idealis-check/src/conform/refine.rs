//! Refinement between models (#323): a detailed model refines an abstract
//! one when, seen through the abstract model's variables, each initial
//! state is an abstract initial state and each step is an abstract step
//! or leaves the variables unchanged (a stutter). The detailed model
//! defines each abstract variable as a variable or an argument-free
//! `derive` of the same name, the observation of `conform_observed`
//! (#310). Atoms are matched by name, so both models declare the shared
//! sorts.
//!
//! An abstract behavior with a result (#401) answers its caller, so the
//! detailed behavior of its name has to answer the same: each of its
//! steps, one that changes no abstract variable too, is a step of that
//! behavior with the same arguments and result. No other detailed
//! behavior takes such a step.
//!
//! Only safety is checked: that the detailed model does nothing the
//! abstract one forbids. Whether it also does what the abstract model's
//! fairness promises is not.
use super::{
    Field, Projection, any_of, command, element, key, relation_value, relations, result_value,
    sorted_set,
};
use idealis_model::Action;
use idealis_model::reference::{Data, Machine, Next, Snapshot, Step};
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
    /// The results the abstract behavior may give there, where only the
    /// result differs, and the one the detailed behavior gave (#401).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<Value>,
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
    /// Of a refined model, the abstract behaviors with a result that no
    /// detailed step was compared with: the detailed model has none of that
    /// name, or never takes one.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub uncompared: BTreeSet<String>,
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
        uncompared: abstract_.actions.iter().filter_map(answering).collect(),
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
    // A search that ended early may have had some still to come.
    if report.status != RefineStatus::Refined {
        report.uncompared.clear();
    }
    report
}

/// The behavior an action with a result answers for (#401); alternatives
/// (#275) answer for the behavior that has them.
fn answering(action: &Action) -> Option<String> {
    action.result.as_ref().map(|_| action.behavior.clone())
}

/// What the caller of an answering behavior sees of a step: the arguments,
/// by the names the source writes, and the result's values.
#[derive(Clone)]
struct Answer {
    behavior: String,
    /// The name of the result as the source writes it.
    name: String,
    arguments: BTreeMap<String, Value>,
    values: Value,
    /// The values in the JSON form of the bindings.
    shown: Value,
}

impl Answer {
    /// The answer of a step whose action has a result.
    fn of(model: &idealis_model::Model, step: &Step) -> Option<Self> {
        let action = model.actions.iter().find(|a| a.name == step.action)?;
        let result = action.result.as_ref()?;
        let values = step.result.as_ref()?;
        Some(Self {
            behavior: action.behavior.clone(),
            name: model
                .written_parameter(&action.name, &result.name)
                .to_owned(),
            arguments: step
                .args
                .iter()
                .map(|(name, value)| {
                    let name = model.written_parameter(&action.name, name);
                    (name.to_owned(), element(value))
                })
                .collect(),
            values: sorted_set(values.iter().map(element).collect()),
            shown: result_value(model, &action.name, values),
        })
    }

    /// Whether the detailed call `self` may be the abstract call: an
    /// argument only one of them has may be any value.
    fn calls(&self, abstract_: &Self) -> bool {
        self.arguments.iter().all(|(name, value)| {
            abstract_
                .arguments
                .get(name)
                .is_none_or(|expected| expected == value)
        })
    }
}

/// A step of the abstract model.
struct Successor {
    action: String,
    /// The next state's JSON.
    next: Value,
    answer: Option<Answer>,
}

/// The abstract model in one configuration, explored as far as the
/// detailed states lead: each abstract state by its variables' JSON.
struct Abstract<'m> {
    model: &'m idealis_model::Model,
    machine: &'m Machine<'m>,
    configuration: Snapshot,
    states: HashMap<Value, Snapshot>,
    next: HashMap<Value, Vec<Successor>>,
}

impl Abstract<'_> {
    fn json(&self, state: &Snapshot) -> Value {
        relations(self.model, self.machine.state_data(state))
    }

    fn successors(&mut self, from: &Value) -> Result<&[Successor], Stop> {
        if !self.next.contains_key(from) {
            let state = &self.states[from];
            let steps = self.machine.steps(&self.configuration, state);
            evaluated(self.machine)?;
            let mut out = Vec::new();
            for step in steps {
                let answer = Answer::of(self.model, &step);
                if let Some(Next::State(next)) = step.next {
                    let value = self.json(&next);
                    self.states.entry(value.clone()).or_insert(next);
                    out.push(Successor {
                        action: step.action,
                        next: value,
                        answer,
                    });
                }
            }
            self.next.insert(from.clone(), out);
        }
        Ok(&self.next[from])
    }

    /// The abstract actions a detailed step from `before` to `after`
    /// matches. `answer` is its answer where it is a step of a behavior
    /// that answers in the abstract model.
    fn matching(
        &mut self,
        before: &Value,
        after: &Value,
        answer: Option<&Answer>,
    ) -> Result<Result<Vec<String>, Mismatch>, Stop> {
        let Some(answer) = answer else {
            if after == before {
                return Ok(Ok(vec![STUTTER.to_owned()]));
            }
            let mut matched = Vec::new();
            let mut answers = None;
            for step in self.successors(before)? {
                if step.next == *after {
                    match &step.answer {
                        None => matched.push(step.action.clone()),
                        Some(answer) => answers = Some(answer),
                    }
                }
            }
            return Ok(match (matched.is_empty(), answers) {
                (false, _) => Ok(matched),
                (true, None) => Err("a step that is neither an abstract step nor a stutter".into()),
                (true, Some(Answer { behavior, name, .. })) => Err(format!(
                    "a step that only {behavior} of the abstract model takes, and {behavior} \
                     returns {name}: return it from a behavior named {behavior}"
                )
                .into()),
            });
        };
        let mut matched = Vec::new();
        let mut expected = Vec::new();
        for step in self.successors(before)? {
            let Some(allowed) = &step.answer else {
                continue;
            };
            if allowed.behavior != answer.behavior || step.next != *after || !answer.calls(allowed)
            {
                continue;
            }
            if allowed.values == answer.values {
                matched.push(step.action.clone());
            } else if !expected.contains(&allowed.shown) {
                expected.push(allowed.shown.clone());
            }
        }
        Ok(if !matched.is_empty() {
            Ok(matched)
        } else if expected.is_empty() {
            Err(format!(
                "a step that {} of the abstract model does not take",
                answer.behavior
            )
            .into())
        } else {
            Err(Mismatch {
                reason: format!("a different result {}", answer.name),
                expected: Some(any_of(expected)),
                actual: Some(answer.shown.clone()),
            })
        })
    }
}

/// Why a detailed step matches no abstract one.
struct Mismatch {
    reason: String,
    expected: Option<Value>,
    actual: Option<Value>,
}

impl From<String> for Mismatch {
    fn from(reason: String) -> Self {
        Self {
            reason,
            expected: None,
            actual: None,
        }
    }
}

impl From<&str> for Mismatch {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}

/// The abstract behaviors that answer. The detailed behavior of the same
/// name has to answer too.
fn answering_behaviors(
    concrete: &idealis_model::Model,
    abstract_: &idealis_model::Model,
) -> Result<BTreeSet<String>, Stop> {
    for action in &abstract_.actions {
        let Some(result) = &action.result else {
            continue;
        };
        let silent =
            |detailed: &Action| detailed.result.is_none() && detailed.behavior == action.behavior;
        if concrete.actions.iter().any(silent) {
            return Err(Stop::Error(format!(
                "{} returns {} in the abstract model and nothing in the detailed one",
                action.behavior,
                abstract_.written_parameter(&action.name, &result.name)
            )));
        }
    }
    Ok(abstract_.actions.iter().filter_map(answering).collect())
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
    let answering = answering_behaviors(concrete, abstract_)?;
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
        let abstract_configuration = same_configuration(&config, &abstract_configurations)?;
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
                    expected: None,
                    actual: None,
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
                let answer =
                    Answer::of(concrete, &step).filter(|a| answering.contains(&a.behavior));
                // A broken or outside state ends the search there, as in
                // the reference semantics; the detailed model's own
                // declarations report it.
                let Some(Next::State(next)) = step.next else {
                    continue;
                };
                report.transitions += 1;
                let after = shown(&next)?;
                if after == before {
                    report.stutters += 1;
                }
                if let Some(answer) = &answer {
                    report.uncompared.remove(&answer.behavior);
                }
                let matched = match abstraction.matching(&before, &after, answer.as_ref())? {
                    Ok(matched) => matched,
                    Err(mismatch) => {
                        let mut path = trail(&parents, &state);
                        path.push(command(concrete, &step.action, &step.args));
                        return Err(Stop::Violated(Box::new(RefineFailure {
                            config,
                            path,
                            before: Some(before),
                            after,
                            expected: mismatch.expected,
                            actual: mismatch.actual,
                            reason: mismatch.reason,
                        })));
                    }
                };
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
fn same_configuration(config: &Value, abstract_: &[(Value, Snapshot)]) -> Result<Snapshot, Stop> {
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
    let mut data: HashMap<String, Vec<Vec<Data>>> = machine.state_data(state).into_iter().collect();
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
