//! Check a CTI again with the reference semantics (plans 0170, 0171). The CTI's
//! configuration and pre-state are written in the bindings' JSON form, and
//! the model is changed only so that it can start there: `init` is dropped,
//! the invariant under test is the only property, and `scope Int` covers
//! the CTI's integers. An initialization CTI is confirmed when the state
//! breaks the invariant; a step CTI when the state keeps it and the action
//! instance leads to a state that breaks it.
use super::Vc;
use super::encode::Elem;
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

/// A relation's value in a solution, in the bindings' JSON form.
fn relation(
    model: &Model,
    solution: &rusmt::Solution,
    prefix: &str,
    name: &str,
    shape: &Shape,
    ints: &mut Vec<i64>,
) -> Value {
    let var = |parts: &[&str]| format!("{prefix}.{name}.{}", parts.join("."));
    let atoms = |sort: &str| idealis_model::bindings::keys(model, sort);
    let is_int = |sort: &str| sort == idealis_model::INT || sort == idealis_model::NAT;
    match shape {
        Shape::Unary { sig, mult }
            if is_int(sig)
                && matches!(mult, idealis_model::Mult::Set | idealis_model::Mult::Some) =>
        {
            // One Boolean per integer of the scope (plan 0177).
            let (lo, hi) = model.scope.ints.unwrap_or((0, -1));
            let lo = if sig == idealis_model::NAT {
                lo.max(0)
            } else {
                lo
            };
            Value::Array(
                (lo..=hi)
                    .filter(|v| boolean(solution, &var(&[&v.to_string()])))
                    .map(|v| {
                        ints.push(v);
                        Value::from(v)
                    })
                    .collect(),
            )
        }
        Shape::Unary { sig, mult } if is_int(sig) => {
            let present =
                *mult == idealis_model::Mult::One || boolean(solution, &var(&["present"]));
            match value(solution, &var(&["value"])) {
                Some(v) if present => {
                    ints.push(v);
                    Value::from(v)
                }
                _ => Value::Null,
            }
        }
        Shape::Unary { sig, mult } => held(
            *mult,
            atoms(sig)
                .iter()
                .filter(|a| boolean(solution, &var(&[a])))
                .map(|a| atom_json(model, sig, a))
                .collect(),
        ),
        Shape::Binary { from, to, mult } => {
            let mut object = Map::new();
            for key in atoms(from) {
                let row = if is_int(to) {
                    let present = *mult == idealis_model::Mult::One
                        || boolean(solution, &var(&[&key, "present"]));
                    match value(solution, &var(&[&key, "value"])) {
                        Some(v) if present => {
                            ints.push(v);
                            Value::from(v)
                        }
                        _ => Value::Null,
                    }
                } else {
                    held(
                        *mult,
                        atoms(to)
                            .iter()
                            .filter(|b| boolean(solution, &var(&[&key, b])))
                            .map(|b| atom_json(model, to, b))
                            .collect(),
                    )
                };
                object.insert(key, row);
            }
            Value::Object(object)
        }
    }
}

pub fn confirm(model: &Model, vc: &Vc, solution: &rusmt::Solution) -> Result<super::Cti, String> {
    let mut ints = Vec::new();
    let mut config = Map::new();
    let mut state = Map::new();
    for rel in &model.relations {
        if rel.var {
            state.insert(
                rel.name.clone(),
                relation(model, solution, "pre", &rel.name, &rel.shape, &mut ints),
            );
        } else {
            config.insert(
                rel.name.clone(),
                relation(model, solution, "rel", &rel.name, &rel.shape, &mut ints),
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
            let json = match elem {
                Elem::Atom(atom) => atom_json(model, sort, &atom),
                Elem::Int(term) => {
                    let v = value(solution, &term).ok_or("no argument value")?;
                    ints.push(v);
                    Value::from(v)
                }
            };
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
    let low = ints.iter().copied().min().unwrap_or(0).min(0) - 2;
    let high = ints.iter().copied().max().unwrap_or(0).max(0) + 2;
    changed.scope.ints = Some((low, high));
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
    match (&vc.step, validator.start(&config, &state)) {
        (None, Err(error)) if breaks(&error) => Ok(cti),
        (None, Err(error)) => Err(format!("start: {error}")),
        (None, Ok(_)) => Err(format!("the initial state keeps the invariant: {state}")),
        (Some(_), Err(error)) => Err(format!("start: {error} ({state})")),
        (Some(_), Ok(session)) => match session.validate(&Value::Object(command.clone())) {
            Err(error) if breaks(&error) => Ok(cti),
            Err(error) => Err(format!(
                "step: {error} ({state} {})",
                Value::Object(command)
            )),
            Ok(next) => Err(format!("the step keeps the invariant: {state} -> {next}")),
        },
    }
}
