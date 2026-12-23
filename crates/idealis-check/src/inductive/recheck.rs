//! Check a CTI again with the reference semantics (plans 0170, 0171). The CTI's
//! configuration and pre-state are written in the bindings' JSON form, and
//! the model is changed only so that it can start there: `init` is dropped,
//! the invariant under test is the only property, and `scope Int` covers
//! the CTI's integers. An initialization CTI is confirmed when the state
//! breaks the invariant; a step CTI when the state keeps it and the action
//! instance leads to a state that breaks it.
use super::Vc;
use super::encode::{self, Elem, Set};
use idealis_model::{Model, Shape};
use serde_json::{Map, Value};

fn value(solution: &rusmt::Solution, term: &str) -> Option<i64> {
    let name = term.trim_matches('|');
    solution
        .values
        .get(name)
        .or_else(|| solution.values.get(term))
        .and_then(|text| text.parse().ok())
        .or_else(|| term.parse().ok())
}

fn boolean(solution: &rusmt::Solution, name: &str) -> bool {
    let quoted = format!("|{name}|");
    solution
        .booleans
        .get(name)
        .or_else(|| solution.booleans.get(&quoted))
        .copied()
        .unwrap_or(false)
}

fn atom_json(model: &Model, sort: &str, atom: &str) -> Value {
    if sort == idealis_model::BOOL {
        Value::Bool(atom == "true")
    } else {
        let _ = model;
        Value::String(atom.to_owned())
    }
}

fn held(mult: idealis_model::Mult, mut items: Vec<Value>) -> Value {
    match mult {
        idealis_model::Mult::One | idealis_model::Mult::Lone => items.pop().unwrap_or(Value::Null),
        _ => Value::Array(items),
    }
}

/// An element's value in a solution, in the bindings' JSON form.
fn element(
    model: &Model,
    solution: &rusmt::Solution,
    sort: &str,
    elem: &Elem,
    ints: &mut Vec<i64>,
) -> Result<Value, String> {
    Ok(match elem {
        Elem::Pick(index, candidates) => {
            let at = value(solution, index).ok_or_else(|| format!("no value of {index}"))?;
            let chosen = usize::try_from(at)
                .ok()
                .and_then(|at| candidates.get(at))
                .ok_or_else(|| format!("{index} = {at} picks no candidate"))?;
            return element(model, solution, sort, chosen, ints);
        }
        Elem::Atom(atom) => atom_json(model, sort, atom),
        Elem::Int(term) => {
            let v = value(solution, term).ok_or_else(|| format!("no value of {term}"))?;
            ints.push(v);
            Value::from(v)
        }
        Elem::Sequence(items) => {
            let sequence = model.sequence(sort).ok_or("no sequence")?;
            let items = items
                .iter()
                .map(|item| element(model, solution, &sequence.element, item, ints))
                .collect::<Result<Vec<_>, _>>()?;
            let mut object = Map::new();
            object.insert("$sequence".into(), Value::Array(items));
            Value::Object(object)
        }
        Elem::Variant(tag, payload) => {
            let case = model
                .variant(sort)
                .and_then(|variant| variant.cases.iter().find(|case| case.tag == *tag))
                .ok_or("no variant case")?;
            let mut object = Map::new();
            object.insert("tag".into(), Value::String(tag.clone()));
            if let (Some(sort), [value]) = (&case.payload, payload.as_slice()) {
                object.insert("value".into(), element(model, solution, sort, value, ints)?);
            }
            Value::Object(object)
        }
        Elem::Record(name, fields) => {
            let record = model.record(name).ok_or("no record")?;
            let mut object = Map::new();
            for ((field, sort), elem) in record.fields.iter().zip(fields) {
                object.insert(field.clone(), element(model, solution, sort, elem, ints)?);
            }
            Value::Object(object)
        }
    })
}

fn present(solution: &rusmt::Solution, guard: &str) -> Result<bool, String> {
    match guard {
        "true" => Ok(true),
        "false" => Ok(false),
        name if !name.starts_with('(') => Ok(boolean(solution, name.trim_matches('|'))),
        _ => Err(format!("a declared row guarded by {guard}")),
    }
}

/// A relation's value in a solution, in the bindings' JSON form, read from
/// its declared rows.
fn relation(
    model: &Model,
    solution: &rusmt::Solution,
    rows: &Set,
    shape: &Shape,
    ints: &mut Vec<i64>,
) -> Result<Value, String> {
    let mut held_by = |key: Option<&Elem>, sort: &str| -> Result<Vec<Value>, String> {
        let mut items = Vec::new();
        for (guard, tuple) in &rows.0 {
            let elem = match (key, tuple.as_slice()) {
                (None, [elem]) => elem,
                (Some(key), [first, elem]) if first == key => elem,
                _ => continue,
            };
            if present(solution, guard)? {
                items.push(element(model, solution, sort, elem, ints)?);
            }
        }
        Ok(items)
    };
    Ok(match shape {
        Shape::Unary { sig, mult } => held(*mult, held_by(None, sig)?),
        Shape::Binary { from, to, mult } => {
            let mut object = Map::new();
            // A record key is named by its JSON text (#385).
            let keys: Vec<(String, Elem)> = if model.record(from).is_some() {
                idealis_model::bindings::key_values(model, from)
                    .iter()
                    .map(|value| {
                        (
                            idealis_model::bindings::key(value),
                            encode::data_elem(value),
                        )
                    })
                    .collect()
            } else {
                idealis_model::bindings::keys(model, from)
                    .into_iter()
                    .map(|key| (key.clone(), Elem::Atom(key)))
                    .collect()
            };
            for (name, key) in keys {
                let items = held_by(Some(&key), to)?;
                object.insert(name, held(*mult, items));
            }
            Value::Object(object)
        }
    })
}

/// The CTI of a solution once the reference semantics confirms it, with the
/// evaluation error it shows when the CTI is one (#320).
pub fn confirm(
    model: &Model,
    vc: &Vc,
    solution: &rusmt::Solution,
) -> Result<(super::Cti, Option<String>), String> {
    let mut ints = Vec::new();
    let mut config = Map::new();
    let mut state = Map::new();
    for rel in &model.relations {
        if rel.var {
            state.insert(
                rel.name.clone(),
                relation(model, solution, &vc.state[&rel.name], &rel.shape, &mut ints)?,
            );
        } else {
            config.insert(
                rel.name.clone(),
                relation(model, solution, &vc.state[&rel.name], &rel.shape, &mut ints)?,
            );
        }
    }
    let mut command = Map::new();
    if let Some((action, args)) = &vc.step {
        command.insert("kind".into(), Value::String(action.clone()));
        let declared = model
            .actions
            .iter()
            .find(|a| a.name == *action)
            .ok_or("no action")?;
        for (param, sort) in &declared.params {
            let elem = args
                .iter()
                .find(|(name, _)| name == param)
                .map(|(_, e)| e.clone())
                .ok_or("no argument")?;
            let json = element(model, solution, sort, &elem, &mut ints)?;
            let key = idealis_model::bindings::command_argument_key(
                model.written_parameter(action, param),
            );
            command.insert(key.to_owned(), json);
        }
    }
    let mut changed = model.clone();
    changed.init.clear();
    changed.checks.retain(|check| check.name == vc.invariant);
    changed.expectations.remove(&vc.invariant);
    changed.selection = None;
    changed.unchecked.clear();
    changed.transitions.clear();
    changed.temporal.clear();
    // The model's own scope too: a step's result, which the CTI does not
    // hold, may lie past the CTI's integers but within it.
    let (scope_low, scope_high) = model.scope.ints.unwrap_or((0, 0));
    let low = ints
        .iter()
        .copied()
        .min()
        .unwrap_or(0)
        .min(0)
        .min(scope_low)
        - 2;
    let high = ints
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .max(0)
        .max(scope_high)
        + 2;
    changed.scope.ints = Some((low, high));
    // The wider scope has more values of a record key with an integer; the
    // encoding holds none past `scope Int` (#385).
    for rel in &changed.relations {
        let Shape::Binary { from, mult, .. } = &rel.shape else {
            continue;
        };
        if changed.record(from).is_none() {
            continue;
        }
        let object = if rel.var { &mut state } else { &mut config };
        if let Some(Value::Object(rows)) = object.get_mut(&rel.name) {
            for value in idealis_model::bindings::key_values(&changed, from) {
                rows.entry(idealis_model::bindings::key(&value))
                    .or_insert_with(|| held(*mult, Vec::new()));
            }
        }
    }
    let validator = crate::conform::Validator::new(&changed)?;
    let config = Value::Object(config);
    let state = Value::Object(state);
    let breaks = |error: &crate::conform::ValidationError| {
        error
            .to_string()
            .contains(&format!("invariant {}", vc.invariant))
    };
    let cti = super::Cti {
        config: config.clone(),
        state: state.clone(),
        command: vc.step.as_ref().map(|_| Value::Object(command.clone())),
    };
    // A `choose` from an empty set is the one fault the encoding states.
    let fault = |error: &crate::conform::ValidationError| match error {
        crate::conform::ValidationError::Domain(message)
            if message.contains("choose from an empty set") =>
        {
            Some(message.clone())
        }
        _ => None,
    };
    match (&vc.step, validator.start(&config, &state)) {
        (None, Err(error)) if breaks(&error) => Ok((cti, None)),
        (None, Err(error)) if fault(&error).is_some() => Ok((cti, fault(&error))),
        (None, Err(error)) => Err(format!("start: {error}")),
        (None, Ok(_)) => Err(format!("the initial state keeps the invariant: {state}")),
        (Some(_), Err(error)) => Err(format!("start: {error} ({state})")),
        (Some(_), Ok(session)) => match session.validate(&Value::Object(command.clone())) {
            Err(error) if breaks(&error) => Ok((cti, None)),
            Err(error) if fault(&error).is_some() => Ok((cti, fault(&error))),
            Err(error) => Err(format!(
                "step: {error} ({state} {})",
                Value::Object(command)
            )),
            Ok(next) => Err(format!("the step keeps the invariant: {state} -> {next}")),
        },
    }
}
