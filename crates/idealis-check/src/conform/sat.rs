//! Read a SAT witness back from its Alloy instance (issue #300). The Alloy
//! lowering does not record which behavior makes a step, so each step of
//! the instance is matched against the reference semantics' steps from the
//! state reached so far.
use super::{command, relations};
use crate::{Kind, Question};
use idealis_model::reference::{Data, Next, Runtime, Snapshot};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The relations' values of one state, comparable whatever the order.
type State = BTreeMap<String, BTreeSet<Vec<Data>>>;

/// The depth of the instance's first state that breaks or meets the
/// question, in transitions, and the path to it in the form the `witness`
/// command writes. Steps that change no var are left out: the reference
/// semantics has no stutter, and no behavior is needed to stay in a state.
/// An error names the step that no behavior of the model makes.
pub fn sat_trace(
    model: &idealis_model::Model,
    question: &Question,
    instance: &ralloy::Instance,
) -> Result<(usize, Value), String> {
    let (states, statics) = decode_instance(model, instance)?;
    let Some(first) = states.first() else {
        return Err("the instance has no state".into());
    };

    // Only the question is checked, and a goal is checked as the invariant
    // its negation is, as the witness verifier does.
    let mut target = model.clone();
    target.checks.retain(|check| check.name == question.name);
    target
        .transitions
        .retain(|check| check.name == question.name);
    if question.kind == Kind::Reachable
        && let Some(check) = target.checks.first_mut()
    {
        check.kind = idealis_model::CheckKind::Invariant;
        check.formula = idealis_model::Formula::Not(Box::new(check.formula.clone()));
    }
    let runtime = Runtime::new(&target);
    let listed = |state: &State, relation: &idealis_model::Relation| {
        state
            .get(&relation.name)
            .map(|tuples| tuples.iter().cloned().collect())
    };
    let config = runtime
        .read_configuration(|relation| listed(&statics, relation))
        .ok_or("the instance's static relations do not satisfy the model's facts")?;
    let initial = runtime
        .read_initial(&config, |relation| listed(first, relation))
        .ok_or("the instance's first state does not satisfy init")?;
    let declares = question.name == idealis_model::DECLARATIONS;
    let met = |state: &Snapshot| {
        !declares
            && matches!(question.kind, Kind::Invariant | Kind::Reachable)
            && runtime.violated_invariant(&config, state) == Some(question.name.as_str())
    };
    let values = |state: &Snapshot| -> State {
        runtime
            .state_data(state)
            .into_iter()
            .map(|(name, tuples)| (name, tuples.into_iter().collect()))
            .collect()
    };
    let candidates = candidates(model);

    let mut state = initial.clone();
    let mut commands = Vec::new();
    let mut found = met(&state);
    // Only a transition property needs the behavior that makes a step; the
    // other questions judge the state, which every matching behavior
    // reaches alike.
    let judges_steps = question.kind == Kind::Transition;
    // The steps between the instance's states. The step from the last state
    // back into the lasso's loop is not one of the `steps` transitions.
    for position in 0..states.len().saturating_sub(1) {
        if found {
            break;
        }
        let next = position + 1;
        let wanted = &states[next];
        let unchanged = values(&state) == *wanted;
        if unchanged && !judges_steps {
            continue;
        }
        let mut matched: Option<(Value, Snapshot, bool)> = None;
        for (action, args) in &candidates {
            let Some(bound) = runtime.read_command(action, |param, _| {
                args.iter()
                    .find(|(name, _)| name == param)
                    .map(|(_, value)| value.clone())
            }) else {
                continue;
            };
            let (after, broken) = match runtime.execute(&config, &state, &bound) {
                Some(Next::State(after)) => (after, false),
                // Only Declarations' witness ends at a broken declaration;
                // the lowering stutters after one.
                Some(Next::Broken(after)) if declares => (after, true),
                _ => continue,
            };
            if values(&after) != *wanted {
                continue;
            }
            let ends = broken
                || (question.kind == Kind::Transition
                    && runtime.violated_command_transition(&config, &state, &after, &bound)
                        == Some(question.name.as_str()))
                || met(&after);
            if ends || matched.is_none() {
                matched = Some((command(model, action, args), after, ends));
            }
            if ends || !judges_steps {
                break;
            }
        }
        match matched {
            Some((step, after, ends)) if ends || !unchanged => {
                commands.push(step);
                state = after;
                found = ends;
            }
            _ if unchanged => {}
            _ => {
                return Err(format!(
                    "step {}: no behavior of the model leads from the instance's state {position} to its state {next}",
                    position + 1
                ));
            }
        }
    }
    // SAT lowers only a `choose` from a set shown nonempty, so the replay
    // should evaluate; a failure means the path is not the model's (#320).
    if let Some(message) = runtime.evaluation_error() {
        return Err(format!("the instance's path fails to evaluate: {message}"));
    }
    if !found {
        return Err(format!(
            "no state of the instance {} {}",
            match question.kind {
                Kind::Reachable => "meets",
                _ => "breaks",
            },
            question.name
        ));
    }
    let depth = commands.len();
    Ok((
        depth,
        serde_json::json!({
            "config": relations(model, runtime.configuration_data(&config)),
            "initial": relations(model, runtime.state_data(&initial)),
            "commands": commands,
            "finalState": relations(model, runtime.state_data(&state)),
        }),
    ))
}

/// Every behavior with every binding of its parameters, in declaration and
/// argument order, with the arguments named as the reference names them.
fn candidates(model: &idealis_model::Model) -> Vec<(String, Vec<(String, Data)>)> {
    let mut all = Vec::new();
    for action in &model.actions {
        let mut bindings: Vec<Vec<(String, Data)>> = vec![Vec::new()];
        for (param, sort) in &action.params {
            // An integer parameter ranges over the scope (#322).
            let keys: Vec<Data> = match (sort.as_str(), model.scope.ints) {
                (idealis_model::INT, Some((low, high))) => (low..=high).map(Data::Int).collect(),
                (idealis_model::NAT, Some((low, high))) => {
                    (low.max(0)..=high).map(Data::Int).collect()
                }
                _ => idealis_model::bindings::keys(model, sort)
                    .into_iter()
                    .map(Data::Atom)
                    .collect(),
            };
            bindings = bindings
                .into_iter()
                .flat_map(|bound| {
                    keys.iter().map(move |key| {
                        let mut bound = bound.clone();
                        bound.push((param.clone(), key.clone()));
                        bound
                    })
                })
                .collect();
        }
        all.extend(bindings.into_iter().map(|args| (action.name.clone(), args)));
    }
    all
}

/// The model's atom for each atom of the instance. A named member or enum
/// member is the `one sig e_Name`, whose atom is `e_Name$0`; the other
/// atoms of a sig are `s_Sig$i` and take the sig's remaining atom names in
/// order, which symmetry allows.
fn atom_data(
    model: &idealis_model::Model,
    instance: &ralloy::Instance,
) -> Result<BTreeMap<String, Data>, String> {
    let mut atoms = BTreeMap::new();
    for listed in instance.signatures.values() {
        for atom in listed {
            if let Some(name) = atom
                .strip_prefix("e_")
                .and_then(|rest| rest.strip_suffix("$0"))
            {
                atoms.insert(atom.clone(), Data::Atom(name.to_owned()));
            }
        }
    }
    for sig in &model.sigs {
        let Some(listed) = instance.signatures.get(&format!("s_{sig}")) else {
            continue;
        };
        let prefix = format!("s_{sig}$");
        let mut unnamed: Vec<(usize, &String)> = listed
            .iter()
            .filter_map(|atom| Some((atom.strip_prefix(&prefix)?.parse().ok()?, atom)))
            .collect();
        unnamed.sort();
        let members = model.sig_members.get(sig);
        let names: Vec<String> = model
            .sig_atom_names(sig)
            .into_iter()
            .filter(|name| !members.is_some_and(|members| members.contains(name)))
            .collect();
        if unnamed.len() > names.len() {
            return Err(format!(
                "the instance has {} unnamed atoms of {sig}, the model {}",
                unnamed.len(),
                names.len()
            ));
        }
        for ((_, atom), name) in unnamed.into_iter().zip(names) {
            atoms.insert(atom.clone(), Data::Atom(name));
        }
    }
    Ok(atoms)
}

/// The var relations of each state of the instance's trace, and the static
/// relations, in the model's atoms.
fn decode_instance(
    model: &idealis_model::Model,
    instance: &ralloy::Instance,
) -> Result<(Vec<State>, State), String> {
    let atoms = atom_data(model, instance)?;
    let decode = |fields: &BTreeMap<String, Vec<Vec<String>>>, relation: &str| {
        fields
            .get(&format!("r_{relation}"))
            .into_iter()
            .flatten()
            .map(|row| {
                // The first atom is World's, the owner of every field.
                row.iter()
                    .skip(1)
                    .map(|atom| {
                        atoms
                            .get(atom)
                            .cloned()
                            // An Alloy integer is its decimal text (#322).
                            .or_else(|| atom.parse().ok().map(Data::Int))
                            .ok_or_else(|| format!("unknown Alloy atom {atom}"))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<BTreeSet<_>, _>>()
    };
    let states = instance
        .trace
        .iter()
        .map(|fields| {
            model
                .vars()
                .map(|var| Ok((var.name.clone(), decode(fields, &var.name)?)))
                .collect::<Result<State, String>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let statics = model
        .relations
        .iter()
        .filter(|relation| !relation.var)
        .map(|relation| {
            Ok((
                relation.name.clone(),
                decode(&instance.fields, &relation.name)?,
            ))
        })
        .collect::<Result<State, String>>()?;
    Ok((states, statics))
}

/// The counterexample of an `until` or `unless` in an Alloy instance
/// (#323), checked by the reference semantics: a finite path to the first
/// state where a wait has not ended and the second condition is false, or
/// else the whole lasso, closed by the step from the last state back to
/// the instance's loop. The depth is the finite path's.
pub fn sat_lasso(
    model: &idealis_model::Model,
    question: &Question,
    instance: &ralloy::Instance,
    work: u64,
) -> Result<(Option<usize>, Value), String> {
    let check = model
        .temporal
        .iter()
        .find(|check| check.name == question.name)
        .ok_or_else(|| format!("no temporal property named {}", question.name))?;
    let until = check
        .until
        .as_ref()
        .ok_or("SAT checks only until and unless")?;
    let (states, statics) = decode_instance(model, instance)?;
    let Some(first) = states.first() else {
        return Err("the instance has no state".into());
    };
    let runtime = Runtime::new(model);
    let listed = |state: &State, relation: &idealis_model::Relation| {
        state
            .get(&relation.name)
            .map(|tuples| tuples.iter().cloned().collect())
    };
    let config = runtime
        .read_configuration(|relation| listed(&statics, relation))
        .ok_or("the instance's static relations do not satisfy the model's facts")?;
    let initial = runtime
        .read_initial(&config, |relation| listed(first, relation))
        .ok_or("the instance's first state does not satisfy init")?;
    let values = |state: &Snapshot| -> State {
        runtime
            .state_data(state)
            .into_iter()
            .map(|(name, tuples)| (name, tuples.into_iter().collect()))
            .collect()
    };
    let candidates = candidates(model);

    // The instance's states in visiting order: on a lasso, twice round the
    // loop, so a wait that starts late in the loop reaches its states again.
    let mut order: Vec<usize> = (0..states.len()).collect();
    if let Some(back) = instance.back {
        order.extend(back..states.len());
    }
    let mut snapshots = vec![initial.clone()];
    let mut commands = Vec::new();
    // A step the model does not make, such as one that breaks a
    // declaration after which the lowering stutters, ends the replay; the
    // path before it may already break the property.
    let mut unmatched = None;
    for pair in order.windows(2) {
        let state = snapshots.last().expect("initial state").clone();
        let wanted = &states[pair[1]];
        if values(&state) == *wanted {
            commands.push(Value::Null);
            snapshots.push(state);
            continue;
        }
        let step = candidates.iter().find_map(|(action, args)| {
            let bound = runtime.read_command(action, |param, _| {
                args.iter()
                    .find(|(name, _)| name == param)
                    .map(|(_, value)| value.clone())
            })?;
            match runtime.execute(&config, &state, &bound) {
                Some(Next::State(after)) if values(&after) == *wanted => {
                    Some((command(model, action, args), after))
                }
                _ => None,
            }
        });
        let Some((step, after)) = step else {
            unmatched = Some(format!(
                "step {}: no behavior of the model leads from the instance's state {} to its state {}",
                commands.len() + 1,
                pair[0],
                pair[1]
            ));
            break;
        };
        commands.push(step);
        snapshots.push(after);
    }
    if let Some(message) = runtime.evaluation_error() {
        return Err(format!("the instance's path fails to evaluate: {message}"));
    }
    let path: Vec<&Snapshot> = snapshots.iter().collect();
    let mut budget = work;
    let broken = runtime
        .until_violation(&config, &path, check, until, &mut budget)
        .map_err(|error| format!("{error:?}"))?;
    let (end, loop_start) = match (broken, instance.back, unmatched) {
        (Some(index), _, _) => (index, None),
        (None, _, Some(error)) => return Err(error),
        // The lasso: each state once, and the step back into the loop.
        (None, Some(back), None) if until.strong => (states.len(), Some(back)),
        _ => return Err(format!("the instance does not violate {}", question.name)),
    };
    let mut witness = serde_json::json!({
        "config": relations(model, runtime.configuration_data(&config)),
        "initial": relations(model, runtime.state_data(&initial)),
        "commands": commands[..end],
        "finalState": relations(model, runtime.state_data(&snapshots[end])),
    });
    if let Some(start) = loop_start {
        witness["loopStart"] = serde_json::json!(start);
    }
    let concrete = serde_json::from_value(witness.clone()).map_err(|error| error.to_string())?;
    match super::validation::verify_lasso(model, question, &concrete, loop_start, work) {
        Ok(()) | Err(idealis_model::reference::LassoError::Unverified(_)) => {}
        Err(idealis_model::reference::LassoError::Invalid(reason)) => return Err(reason),
    }
    Ok((loop_start.is_none().then_some(end), witness))
}
