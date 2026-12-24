use crate::eval::{Budget, Evaluator, World, admits, arrow_admits};
use crate::syntax::{Expr, Module, Parent};
use crate::{CheckReason, CheckStatus, Command, Error, ErrorKind, Instance, InstanceCheck, Stats};
use std::collections::BTreeMap;

enum Failure {
    Invalid(CheckReason),
    Mismatch,
    Unknown,
    Protocol(&'static str),
    /// A field's column product exceeds the 64-bit rows.
    Resource(String),
}
impl From<()> for Failure {
    fn from(_: ()) -> Self {
        Self::Unknown
    }
}

pub(crate) fn check(
    module: &Module,
    command: &Command,
    body: &Expr,
    instance: &Instance,
    max_work: u64,
) -> Result<InstanceCheck, Error> {
    let mut budget = Budget {
        stats: Stats::default(),
        limit: max_work,
    };
    let (status, reason) = match evaluate(module, command, body, instance, &mut budget) {
        Ok(()) => (CheckStatus::Matched, None),
        Err(Failure::Invalid(reason)) => (CheckStatus::Invalid, Some(reason)),
        Err(Failure::Mismatch) => (CheckStatus::Mismatch, Some(CheckReason::Property)),
        Err(Failure::Unknown) => (CheckStatus::Unknown, Some(CheckReason::Work)),
        Err(Failure::Protocol(message)) => return Err(Error::new(ErrorKind::Protocol, message)),
        Err(Failure::Resource(message)) => return Err(Error::new(ErrorKind::Resource, message)),
    };
    Ok(InstanceCheck {
        command: command.clone(),
        status,
        reason,
        stats: budget.stats,
    })
}

fn evaluate(
    module: &Module,
    command: &Command,
    body: &Expr,
    instance: &Instance,
    budget: &mut Budget,
) -> Result<(), Failure> {
    if instance.signatures.len() != module.signatures.len()
        || module
            .signatures
            .iter()
            .any(|signature| !instance.signatures.contains_key(&signature.name))
        || instance.fields.len()
            != module
                .fields
                .iter()
                .filter(|field| command.scope.steps.is_none() || !field.var)
                .count()
        || module.fields.iter().any(|field| {
            (command.scope.steps.is_none() || !field.var)
                && !instance.fields.contains_key(&field.name)
        })
    {
        return Err(Failure::Protocol(
            "instance must specify exactly the declared signatures and fields",
        ));
    }
    let mut world = World::new(command.scope.integer_bitwidth);
    let mut atoms: BTreeMap<_, _> = world
        .names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), index))
        .collect();
    // Top-level signatures own the atoms; the others name atoms of their
    // parent (plan 0080).
    for &index in &module.hierarchy {
        let signature = &module.signatures[index];
        let bound = &command.scope.signatures[index];
        budget.tick()?;
        let values = &instance.signatures[&signature.name];
        // A var signature lists the atoms that are members in some state;
        // its scope and multiplicity are checked in each state below, and
        // the atoms a var child ever holds once the trace is read.
        let var_child = signature.var && signature.parent.is_some();
        if !var_child && values.len() > bound.maximum
            || !signature.var && bound.exact && values.len() != bound.maximum
        {
            return Err(Failure::Invalid(CheckReason::Scope));
        }
        if !signature.var && !admits(signature.mult, values.len() as u32) {
            return Err(Failure::Invalid(CheckReason::Declaration));
        }
        let mut set = 0u64;
        for name in values {
            budget.tick()?;
            let atom = match &signature.parent {
                None => {
                    if name.is_empty()
                        || name.len() > 256
                        || atoms.insert(name.clone(), world.names.len()).is_some()
                    {
                        return Err(Failure::Protocol(
                            "atom names must be nonempty, unique and at most 256 bytes",
                        ));
                    }
                    world.names.push(name.clone());
                    world.names.len() - 1
                }
                Some((_, parent)) => {
                    let atom = *atoms
                        .get(name)
                        .ok_or(Failure::Protocol("unknown signature atom"))?;
                    if world.sets[parent] & (1 << atom) == 0 {
                        return Err(Failure::Invalid(CheckReason::Declaration));
                    }
                    atom
                }
            };
            if set & (1 << atom) != 0 {
                return Err(Failure::Protocol("duplicate signature atom"));
            }
            set |= 1u64 << atom;
        }
        world.sets.insert(signature.name.clone(), set);
    }
    // Children of one parent are disjoint, and an abstract parent with
    // children has no atoms of its own.
    for (index, signature) in module.signatures.iter().enumerate() {
        if signature.var
            || module.signatures.iter().any(|child| {
                child.var
                    && child.parent.as_ref().is_some_and(|(kind, parent)| {
                        *kind == Parent::Extends && *parent == signature.name
                    })
            })
        {
            // Checked state by state, by `var_hierarchy`.
            continue;
        }
        let children: Vec<u64> = module
            .signatures
            .iter()
            .filter(|child| {
                child.parent.as_ref().is_some_and(|(kind, parent)| {
                    *kind == Parent::Extends && *parent == module.signatures[index].name
                })
            })
            .map(|child| world.sets[&child.name])
            .collect();
        let union = children.iter().fold(0, |union, set| union | set);
        if children.iter().map(|set| set.count_ones()).sum::<u32>() != union.count_ones()
            || signature.abstract_ && !children.is_empty() && union != world.sets[&signature.name]
        {
            return Err(Failure::Invalid(CheckReason::Declaration));
        }
    }
    let every = if world.names.len() == 64 {
        u64::MAX
    } else {
        (1u64 << world.names.len()) - 1
    };
    // The atoms of top-level var signatures are present only in the states
    // where they are members.
    let varying = module
        .signatures
        .iter()
        .filter(|signature| signature.var && signature.parent.is_none())
        .fold(0, |mask, signature| mask | world.sets[&signature.name]);
    world.sets.insert("univ".into(), every & !varying);
    // A temporal instance names the static fields once and the `var`
    // fields in every state of a lasso (plan 0090).
    let temporal = command.scope.steps.is_some();
    let states = if temporal {
        let steps = command.scope.steps.unwrap_or(0);
        if instance.trace.is_empty()
            || instance.trace.len() > steps
            || instance
                .back
                .is_none_or(|back| back >= instance.trace.len())
            || instance.trace.iter().any(|state| {
                state.len()
                    != module.fields.iter().filter(|field| field.var).count()
                        + module.signatures.iter().filter(|s| s.var).count()
                    || module
                        .fields
                        .iter()
                        .any(|field| field.var && !state.contains_key(&field.name))
                    || module
                        .signatures
                        .iter()
                        .any(|signature| signature.var && !state.contains_key(&signature.name))
            })
        {
            return Err(Failure::Protocol(
                "a temporal instance needs 1..=steps states of exactly the var fields and var signatures, and a back state",
            ));
        }
        instance.trace.len()
    } else {
        if !instance.trace.is_empty() || instance.back.is_some() {
            return Err(Failure::Protocol("trace for a static model"));
        }
        1
    };
    let base = world;
    let mut trace: Vec<World> = Vec::with_capacity(states);
    for state in 0..states {
        let mut world = base.clone();
        var_members(
            module,
            command,
            &instance.trace,
            state,
            &mut world,
            &atoms,
            budget,
        )?;
        for (index, field) in module.fields.iter().enumerate() {
            // A skolem relation stands for a quantifier of the first state.
            if state > 0 && !field.var && field.skolem.is_some() {
                let first = &trace[0];
                world.fields.push(first.fields[index].clone());
                world.spaces.push(first.spaces[index].clone());
                continue;
            }
            let tuples = if field.var {
                &instance.trace[state][&field.name]
            } else {
                &instance.fields[&field.name]
            };
            let (rows, space) = field_rows(field, tuples, &world, &atoms, budget)?;
            world.fields.push(rows);
            world.spaces.push(space);
        }
        trace.push(world);
    }
    if temporal {
        var_hierarchy(module, command, &trace, budget)?;
    }
    budget.stats.candidates = 1;
    let mut evaluator = Evaluator {
        module,
        world: &trace[0],
        budget,
        trace: &trace,
        time: 0,
        back: instance.back.unwrap_or(0),
        lap: 0,
        laps: crate::syntax::laps(module, body),
    };
    for fact in &module.facts {
        if !evaluator.formula(fact)? {
            return Err(Failure::Invalid(CheckReason::Facts));
        }
    }
    evaluator.budget.stats.fact_instances = 1;
    if !evaluator.formula(body)? {
        return Err(Failure::Mismatch);
    }
    Ok(())
}

/// The members of each var signature in one state, checked against its
/// declaration: within the parent's members of the state, within the scope,
/// of its multiplicity. A static signature inside a var one is inside it in
/// the state. The state's `univ` gains the members of the top-level ones.
fn var_members(
    module: &Module,
    command: &Command,
    trace: &[BTreeMap<String, Vec<Vec<String>>>],
    state: usize,
    world: &mut World,
    atoms: &BTreeMap<String, usize>,
    budget: &mut Budget,
) -> Result<(), Failure> {
    let var = |name: &str| {
        module
            .signatures
            .iter()
            .any(|signature| signature.var && signature.name == name)
    };
    for &index in &module.hierarchy {
        let signature = &module.signatures[index];
        if !signature.var {
            if let Some((_, parent)) = &signature.parent
                && var(parent)
                && world.sets[&signature.name] & !world.sets[parent] != 0
            {
                return Err(Failure::Invalid(CheckReason::Declaration));
            }
            continue;
        }
        let candidates = world.sets[&signature.name];
        let mut set = 0u64;
        for tuple in &trace[state][&signature.name] {
            budget.tick()?;
            let [name] = tuple.as_slice() else {
                return Err(Failure::Protocol("a var signature holds atoms"));
            };
            let atom = *atoms
                .get(name)
                .ok_or(Failure::Protocol("unknown var signature atom"))?;
            if candidates & (1 << atom) == 0 {
                return Err(Failure::Protocol(
                    "a var signature's member must be listed in its signature",
                ));
            }
            set |= 1 << atom;
        }
        let count = set.count_ones();
        if count as usize > command.scope.signatures[index].maximum {
            return Err(Failure::Invalid(CheckReason::Scope));
        }
        let within = match &signature.parent {
            Some((_, parent)) => set & !world.sets[parent] == 0,
            None => true,
        };
        if !within || !admits(signature.mult, count) {
            return Err(Failure::Invalid(CheckReason::Declaration));
        }
        world.sets.insert(signature.name.clone(), set);
        if signature.parent.is_none() {
            *world.sets.get_mut("univ").expect("univ") |= set;
        }
    }
    Ok(())
}

/// The declarations of `extends` hierarchies with a var member, over the
/// whole trace (Alloy 6.2.0's BoundsComputer): an atom is in at most one
/// child in all states together, an abstract parent is its children in each
/// state, an atom ever in a var child is never in the rest of its parent,
/// and a var `extends` child ever holds at most its scope's atoms (a subset
/// signature has no scope of its own).
fn var_hierarchy(
    module: &Module,
    command: &Command,
    trace: &[World],
    budget: &mut Budget,
) -> Result<(), Failure> {
    let ever = |name: &str| {
        trace
            .iter()
            .fold(0u64, |ever, world| ever | world.sets[name])
    };
    for (index, signature) in module.signatures.iter().enumerate() {
        budget.tick()?;
        if signature.var
            && matches!(signature.parent, Some((Parent::Extends, _)))
            && ever(&signature.name).count_ones() as usize > command.scope.signatures[index].maximum
        {
            return Err(Failure::Invalid(CheckReason::Scope));
        }
    }
    for parent in &module.signatures {
        budget.tick()?;
        let children: Vec<&crate::syntax::Signature> = module
            .signatures
            .iter()
            .filter(|child| {
                child
                    .parent
                    .as_ref()
                    .is_some_and(|(kind, name)| *kind == Parent::Extends && *name == parent.name)
            })
            .collect();
        let varying = children.iter().any(|child| child.var);
        if children.is_empty() || !parent.var && !varying {
            continue;
        }
        let evers: Vec<u64> = children.iter().map(|child| ever(&child.name)).collect();
        let in_child = evers.iter().fold(0, |union, set| union | set);
        if evers.iter().map(|set| set.count_ones()).sum::<u32>() != in_child.count_ones() {
            return Err(Failure::Invalid(CheckReason::Declaration));
        }
        for world in trace {
            let now = children
                .iter()
                .fold(0, |union, child| union | world.sets[&child.name]);
            let members = world.sets[&parent.name];
            if parent.abstract_ && members != now
                || !parent.abstract_ && varying && members & in_child & !now != 0
            {
                return Err(Failure::Invalid(CheckReason::Declaration));
            }
        }
    }
    Ok(())
}

/// Per owner atom the target set or column-product mask, and the product.
type FieldRows = (Vec<u64>, Option<Vec<Vec<u8>>>);
/// One field's rows in a world whose signatures are set: per owner atom, the
/// target set or a mask over the column product, checked against the
/// declaration.
fn field_rows(
    field: &crate::syntax::Field,
    tuples: &[Vec<String>],
    world: &World,
    atoms: &BTreeMap<String, usize>,
    budget: &mut Budget,
) -> Result<FieldRows, Failure> {
    let space = (field.columns.len() > 1).then(|| world.space(&field.columns));
    if space.as_ref().is_some_and(|space| space.len() > 64) {
        return Err(Failure::Resource(format!(
            "field {} exceeds 64 tuples per owner atom",
            field.name
        )));
    }
    let mut rows = vec![0u64; world.names.len()];
    for tuple in tuples {
        budget.tick()?;
        if tuple.len() != 1 + field.columns.len() {
            return Err(Failure::Protocol("field tuple arity"));
        }
        let atoms = tuple
            .iter()
            .map(|name| {
                atoms
                    .get(name)
                    .copied()
                    .ok_or(Failure::Protocol("unknown field tuple atom"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let source = atoms[0];
        if world.sets[&field.owner] & (1 << source) == 0
            || field
                .columns
                .iter()
                .zip(&atoms[1..])
                .any(|(column, atom)| world.sets[column] & (1 << atom) == 0)
        {
            return Err(Failure::Invalid(CheckReason::Declaration));
        }
        let bit = match &space {
            None => atoms[1],
            Some(space) => space
                .iter()
                .position(|candidate| {
                    candidate
                        .iter()
                        .map(|atom| *atom as usize)
                        .eq(atoms[1..].iter().copied())
                })
                .expect("member of the column product"),
        };
        if rows[source] & (1 << bit) != 0 {
            return Err(Failure::Protocol("duplicate field tuple"));
        }
        rows[source] |= 1 << bit;
    }
    for (source, row) in rows.iter().enumerate() {
        budget.tick()?;
        if world.sets[&field.owner] & (1 << source) != 0 {
            let admitted = match (&space, field.arrow) {
                (Some(space), Some(arrow)) => arrow_admits(
                    *row,
                    space,
                    world.sets[&field.columns[0]],
                    world.sets[&field.columns[1]],
                    arrow,
                ),
                _ => admits(field.mult, row.count_ones()),
            };
            if !admitted {
                return Err(Failure::Invalid(CheckReason::Declaration));
            }
        }
    }
    Ok((rows, space))
}
