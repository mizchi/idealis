use crate::{
    ConformanceResult, CoreError, Effect, Response, Session, State, Trace, Transition, Value,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub struct PreparedFiniteModel {
    pub(crate) model: FiniteModel,
    edges: BTreeMap<String, BTreeMap<String, Vec<Transition>>>,
}

impl PreparedFiniteModel {
    pub fn name(&self) -> &str {
        &self.model.name
    }
    pub(crate) fn successors(&self, key: &str, action: &Value) -> Result<&[Transition], CoreError> {
        let edges = self
            .edges
            .get(key)
            .ok_or_else(|| CoreError::protocol("Unknown finite state"))?;
        Ok(edges
            .get(&serde_json::to_string(action).expect("serializable action"))
            .map_or(&[], Vec::as_slice))
    }
    pub fn response(&self, effect: &Effect) -> Result<Option<Response>, CoreError> {
        match effect {
            Effect::ModelInitial { .. } => self.model.response(effect),
            Effect::ModelStep { states, action, .. } => {
                let mut transitions = vec![];
                for state in states {
                    transitions.extend_from_slice(self.successors(&state.key, action)?);
                }
                Ok(Some(Response::Transitions { transitions }))
            }
            _ => Ok(None),
        }
    }
    pub fn check_history(&self, trace: Trace) -> Result<ConformanceResult, CoreError> {
        let trace = trace.normalize()?;
        if trace.model != self.model.name {
            return Err(CoreError::protocol("Finite history model differs"));
        }
        let mut session = Session::new(
            trace.model.clone(),
            trace.steps.iter().map(|step| step.action.clone()).collect(),
        )?;
        let mut position = 0;
        loop {
            let effect = session.effect();
            if let Some(response) = self.response(&effect)? {
                let id = match effect {
                    Effect::ModelInitial { id } | Effect::ModelStep { id, .. } => id,
                    _ => unreachable!(),
                };
                session.resume(id, response)?;
                continue;
            }
            match effect {
                Effect::Done { result } => return Ok(result),
                Effect::DriverReset { id } => {
                    session.resume(
                        id,
                        Response::Observation {
                            observation: trace.initial.clone(),
                        },
                    )?;
                }
                Effect::DriverStep { id, .. } => {
                    let observation = trace
                        .steps
                        .get(position)
                        .ok_or_else(|| CoreError::protocol("Missing finite history step"))?
                        .observation
                        .clone();
                    position += 1;
                    session.resume(id, Response::Observation { observation })?;
                }
                _ => unreachable!(),
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Initial {
    pub key: String,
    pub observation: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub action: Value,
    pub target: String,
    pub observation: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiniteState {
    pub key: String,
    pub violations: Vec<String>,
    pub transitions: Vec<Edge>,
}
/// A finite model in its expanded (v1) form. Deserialization also accepts the
/// compact v2 encoding (interned `values` / `labels`, index edges) and expands
/// it, so every loader sees the same graph; serialization always writes v1.
#[derive(Clone, Debug, Serialize)]
pub struct FiniteModel {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub initial: Vec<Initial>,
    pub states: Vec<FiniteState>,
}

type CompactState = (String, Vec<usize>, Vec<(usize, usize, usize)>);

struct CompactWire {
    format: String,
    name: String,
    values: Vec<Value>,
    labels: Vec<String>,
    initial: Vec<(usize, usize)>,
    states: Vec<CompactState>,
}

fn entry<T, E: serde::de::Error>(table: &[T], index: usize) -> Result<&T, E> {
    table
        .get(index)
        .ok_or_else(|| E::custom("invalid compact finite index"))
}

impl CompactWire {
    fn expand<E: serde::de::Error>(self) -> Result<FiniteModel, E> {
        let keys: Vec<&String> = self.states.iter().map(|(key, _, _)| key).collect();
        let initial = self
            .initial
            .iter()
            .map(|&(state, observation)| {
                Ok(Initial {
                    key: entry::<_, E>(&keys, state)?.to_string(),
                    observation: entry::<_, E>(&self.values, observation)?.clone(),
                })
            })
            .collect::<Result<_, E>>()?;
        let states = self
            .states
            .iter()
            .map(|(key, violations, transitions)| {
                Ok(FiniteState {
                    key: key.clone(),
                    violations: violations
                        .iter()
                        .map(|&label| entry::<_, E>(&self.labels, label).cloned())
                        .collect::<Result<_, E>>()?,
                    transitions: transitions
                        .iter()
                        .map(|&(action, target, observation)| {
                            Ok(Edge {
                                action: entry::<_, E>(&self.values, action)?.clone(),
                                target: entry::<_, E>(&keys, target)?.to_string(),
                                observation: entry::<_, E>(&self.values, observation)?.clone(),
                            })
                        })
                        .collect::<Result<_, E>>()?,
                })
            })
            .collect::<Result<_, E>>()?;
        Ok(FiniteModel {
            format: self.format,
            version: 1,
            name: self.name,
            initial,
            states,
        })
    }
}

/// A field read before `version` is known is kept as JSON and typed later;
/// writers put `version` first, so the usual path decodes directly.
enum Part<T> {
    Typed(T),
    Raw(serde_json::Value),
}

impl<T: serde::de::DeserializeOwned> Part<T> {
    fn typed<E: serde::de::Error>(self) -> Result<T, E> {
        match self {
            Part::Typed(value) => Ok(value),
            Part::Raw(value) => serde_json::from_value(value).map_err(E::custom),
        }
    }
}

const FIELDS: &[&str] = &[
    "format", "version", "name", "values", "labels", "initial", "states",
];

struct ModelVisitor;

impl<'de> serde::de::Visitor<'de> for ModelVisitor {
    type Value = FiniteModel;
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a modelt.finite-model object")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<FiniteModel, A::Error> {
        use serde::de::Error;
        fn once<T, E: Error>(slot: &mut Option<T>, field: &'static str, value: T) -> Result<(), E> {
            if slot.replace(value).is_some() {
                return Err(E::duplicate_field(field));
            }
            Ok(())
        }
        let (mut format, mut version, mut name) = (None::<String>, None::<u32>, None::<String>);
        let mut values = None::<Vec<Value>>;
        let mut labels = None::<Vec<String>>;
        let mut expanded_initial = None::<Part<Vec<Initial>>>;
        let mut compact_initial = None::<Part<Vec<(usize, usize)>>>;
        let mut expanded_states = None::<Part<Vec<FiniteState>>>;
        let mut compact_states = None::<Part<Vec<CompactState>>>;
        let mut raw_initial = None::<serde_json::Value>;
        let mut raw_states = None::<serde_json::Value>;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "format" => once(&mut format, "format", map.next_value()?)?,
                "version" => once(&mut version, "version", map.next_value()?)?,
                "name" => once(&mut name, "name", map.next_value()?)?,
                "values" => once(&mut values, "values", map.next_value()?)?,
                "labels" => once(&mut labels, "labels", map.next_value()?)?,
                "initial" => match version {
                    _ if raw_initial.is_some()
                        || expanded_initial.is_some()
                        || compact_initial.is_some() =>
                    {
                        return Err(A::Error::duplicate_field("initial"));
                    }
                    Some(2) => compact_initial = Some(Part::Typed(map.next_value()?)),
                    Some(_) => expanded_initial = Some(Part::Typed(map.next_value()?)),
                    None => raw_initial = Some(map.next_value()?),
                },
                "states" => match version {
                    _ if raw_states.is_some()
                        || expanded_states.is_some()
                        || compact_states.is_some() =>
                    {
                        return Err(A::Error::duplicate_field("states"));
                    }
                    Some(2) => compact_states = Some(Part::Typed(map.next_value()?)),
                    Some(_) => expanded_states = Some(Part::Typed(map.next_value()?)),
                    None => raw_states = Some(map.next_value()?),
                },
                other => return Err(A::Error::unknown_field(other, FIELDS)),
            }
        }
        let format = format.ok_or_else(|| A::Error::missing_field("format"))?;
        let version = version.ok_or_else(|| A::Error::missing_field("version"))?;
        let name = name.ok_or_else(|| A::Error::missing_field("name"))?;
        if version == 2 {
            let initial = compact_initial
                .or(raw_initial.map(Part::Raw))
                .ok_or_else(|| A::Error::missing_field("initial"))?
                .typed()?;
            let states = compact_states
                .or(raw_states.map(Part::Raw))
                .ok_or_else(|| A::Error::missing_field("states"))?
                .typed()?;
            return CompactWire {
                format,
                name,
                values: values.ok_or_else(|| A::Error::missing_field("values"))?,
                labels: labels.ok_or_else(|| A::Error::missing_field("labels"))?,
                initial,
                states,
            }
            .expand();
        }
        if values.is_some() {
            return Err(A::Error::unknown_field("values", &FIELDS[..3]));
        }
        if labels.is_some() {
            return Err(A::Error::unknown_field("labels", &FIELDS[..3]));
        }
        Ok(FiniteModel {
            format,
            version,
            name,
            initial: expanded_initial
                .or(raw_initial.map(Part::Raw))
                .ok_or_else(|| A::Error::missing_field("initial"))?
                .typed()?,
            states: expanded_states
                .or(raw_states.map(Part::Raw))
                .ok_or_else(|| A::Error::missing_field("states"))?
                .typed()?,
        })
    }
}

impl<'de> Deserialize<'de> for FiniteModel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ModelVisitor)
    }
}

impl FiniteModel {
    pub fn prepare(self) -> Result<PreparedFiniteModel, CoreError> {
        let model = self.normalize()?;
        let mut edges = BTreeMap::new();
        for state in &model.states {
            let mut actions = BTreeMap::<String, Vec<Transition>>::new();
            for edge in &state.transitions {
                actions
                    .entry(serde_json::to_string(&edge.action).expect("serializable action"))
                    .or_default()
                    .push(Transition {
                        key: edge.target.clone(),
                        state: Value::String(edge.target.clone()),
                        observation: edge.observation.clone(),
                    });
            }
            edges.insert(state.key.clone(), actions);
        }
        Ok(PreparedFiniteModel { model, edges })
    }
    pub fn normalize(self) -> Result<Self, CoreError> {
        if self.format != "modelt.finite-model" || self.version != 1 {
            return Err(CoreError::protocol("Unsupported finite model"));
        }
        let keys: BTreeSet<_> = self.states.iter().map(|state| state.key.as_str()).collect();
        if keys.len() != self.states.len()
            || self
                .initial
                .iter()
                .any(|entry| !keys.contains(entry.key.as_str()))
            || self.states.iter().any(|state| {
                state
                    .transitions
                    .iter()
                    .any(|edge| !keys.contains(edge.target.as_str()))
            })
        {
            return Err(CoreError::protocol("Duplicate state or missing target"));
        }
        Ok(Self {
            initial: self
                .initial
                .into_iter()
                .map(|entry| {
                    Ok(Initial {
                        observation: entry.observation.normalize()?,
                        ..entry
                    })
                })
                .collect::<Result<_, CoreError>>()?,
            states: self
                .states
                .into_iter()
                .map(|state| {
                    Ok(FiniteState {
                        transitions: state
                            .transitions
                            .into_iter()
                            .map(|edge| {
                                Ok(Edge {
                                    action: edge.action.normalize()?,
                                    observation: edge.observation.normalize()?,
                                    ..edge
                                })
                            })
                            .collect::<Result<_, CoreError>>()?,
                        ..state
                    })
                })
                .collect::<Result<_, CoreError>>()?,
            ..self
        })
    }
    pub fn response(&self, effect: &Effect) -> Result<Option<Response>, CoreError> {
        match effect {
            Effect::ModelInitial { .. } => Ok(Some(Response::Transitions {
                transitions: self
                    .initial
                    .iter()
                    .map(|entry| Transition {
                        key: entry.key.clone(),
                        state: Value::String(entry.key.clone()),
                        observation: entry.observation.clone(),
                    })
                    .collect(),
            })),
            Effect::ModelStep { states, action, .. } => Ok(Some(Response::Transitions {
                transitions: self.successors(states, action)?,
            })),
            _ => Ok(None),
        }
    }
    fn successors(&self, states: &[State], action: &Value) -> Result<Vec<Transition>, CoreError> {
        let mut transitions = vec![];
        for entry in states {
            let state = self
                .states
                .iter()
                .find(|state| state.key == entry.key)
                .ok_or_else(|| CoreError::protocol("Unknown finite state"))?;
            for edge in state
                .transitions
                .iter()
                .filter(|edge| edge.action == *action)
            {
                transitions.push(Transition {
                    key: edge.target.clone(),
                    state: Value::String(edge.target.clone()),
                    observation: edge.observation.clone(),
                });
            }
        }
        Ok(transitions)
    }
    pub fn check_history(&self, trace: Trace) -> Result<ConformanceResult, CoreError> {
        let trace = trace.normalize()?;
        if trace.model != self.name {
            return Err(CoreError::protocol("Finite history model differs"));
        }
        let mut session = Session::new(
            self.name.clone(),
            trace.steps.iter().map(|step| step.action.clone()).collect(),
        )?;
        let mut position = 0;
        loop {
            let effect = session.effect();
            if let Some(response) = self.response(&effect)? {
                let id = match effect {
                    Effect::ModelInitial { id } | Effect::ModelStep { id, .. } => id,
                    _ => unreachable!(),
                };
                session.resume(id, response)?;
                continue;
            }
            match effect {
                Effect::Done { result } => return Ok(result),
                Effect::DriverReset { id } => {
                    session.resume(
                        id,
                        Response::Observation {
                            observation: trace.initial.clone(),
                        },
                    )?;
                }
                Effect::DriverStep { id, .. } => {
                    let observation = trace
                        .steps
                        .get(position)
                        .ok_or_else(|| CoreError::protocol("Missing finite history step"))?
                        .observation
                        .clone();
                    position += 1;
                    session.resume(id, Response::Observation { observation })?;
                }
                _ => unreachable!(),
            }
        }
    }
}
