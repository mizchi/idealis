//! Law examples (plan 0145): a hand-written state or step judged by the
//! properties' formulas alone. The model's guards, updates and initial
//! states are not consulted, so an example may describe a state the model
//! never reaches; that is the point of a corrupted observation.
use super::{Atom, Runtime, Scene, Value, atom_data};
use idealis_syntax::{CheckKind, Expr, Formula, Int, Model, Phase, Shape};
use std::collections::{BTreeMap, BTreeSet};

/// Relation values by name, each a set of tuples of atom names.
pub type ExampleValues = BTreeMap<String, BTreeSet<Vec<String>>>;

/// A state, or a step from `before` to `after` by a named action.
pub struct ExampleInput<'a> {
    pub before: &'a ExampleValues,
    pub step: Option<ExampleStep<'a>>,
}

pub struct ExampleStep<'a> {
    pub action: &'a str,
    pub args: &'a BTreeMap<String, String>,
    pub after: &'a ExampleValues,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExampleError {
    /// The example does not describe a well-typed state or step for the
    /// target, or the target does not exist.
    Invalid(String),
    /// The target's kind has no example semantics yet.
    Unsupported(String),
}

#[derive(Debug, Default)]
pub struct ExampleTruth {
    /// The truth of the target and of every property of the same kind whose
    /// read relations the example fixes completely.
    pub truths: BTreeMap<String, bool>,
    /// Properties of the same kind that read a relation the example omits.
    pub unevaluated: Vec<String>,
    /// Given relations that the target does not read.
    pub unread: Vec<String>,
}

/// The relations a property reads, before and after a step.
#[derive(Default)]
pub(crate) struct Reads {
    pub(crate) before: BTreeSet<String>,
    after: BTreeSet<String>,
    /// Whether a `choose` may find an empty set and fail to evaluate.
    pub(crate) may_fail: bool,
}

pub fn evaluate_example(
    model: &Model,
    target: &str,
    input: &ExampleInput<'_>,
) -> Result<ExampleTruth, ExampleError> {
    let invalid = |message: String| ExampleError::Invalid(format!("{target}: {message}"));
    let runtime = Runtime::new(model);
    let candidates = candidates(model, input, target)?;
    let target_reads = candidates
        .iter()
        .find(|(name, _)| *name == target)
        .map(|(_, formula)| reads(model, formula))
        .expect("the target is a candidate");
    for (phase, read, given) in [
        ("", &target_reads.before, Some(input.before)),
        (
            "after ",
            &target_reads.after,
            input.step.as_ref().map(|s| s.after),
        ),
    ] {
        let Some(given) = given else {
            debug_assert!(read.is_empty(), "after reads only in a step");
            continue;
        };
        if let Some(missing) = read.iter().find(|name| !given.contains_key(*name)) {
            return Err(invalid(format!("{phase}{missing} is read but not given")));
        }
    }
    let mut unread: Vec<String> = input
        .before
        .keys()
        .filter(|name| !target_reads.before.contains(*name))
        .cloned()
        .collect();
    if let Some(step) = &input.step {
        unread.extend(
            step.after
                .keys()
                .filter(|name| !target_reads.after.contains(*name))
                .map(|name| format!("after {name}")),
        );
    }

    let atoms = atom_index(&runtime);
    let before = relations(&runtime, &atoms, input.before, false).map_err(&invalid)?;
    let (after, bound) = match &input.step {
        None => (None, BTreeMap::new()),
        Some(step) => {
            let mut after = relations(&runtime, &atoms, step.after, true).map_err(&invalid)?;
            // The configuration does not change across a step.
            for relation in &runtime.statics {
                let name = relation.name.as_str();
                after.insert(name, before[name].clone());
            }
            (Some(after), bind(&runtime, &atoms, step).map_err(&invalid)?)
        }
    };
    let scene = Scene {
        relations: &before,
        after: after.as_ref(),
        bound: &bound,
        carried: None,
    };

    let mut truth = ExampleTruth {
        unread,
        ..ExampleTruth::default()
    };
    for (name, formula) in &candidates {
        let read = reads(model, formula);
        let fixed = read.before.iter().all(|r| input.before.contains_key(r))
            && read.after.iter().all(|r| {
                input
                    .step
                    .as_ref()
                    .is_some_and(|step| step.after.contains_key(r))
            });
        if !fixed {
            truth.unevaluated.push((*name).to_owned());
            continue;
        }
        let holds = runtime.universe.formula(formula, &scene);
        // A formula that fails to evaluate, such as a `choose` from an
        // empty set, has no truth in the example (#320).
        match runtime.universe.take_fault() {
            Some(message) if *name == target => return Err(invalid(message)),
            Some(_) => truth.unevaluated.push((*name).to_owned()),
            None => {
                truth.truths.insert((*name).to_owned(), holds);
            }
        }
    }
    Ok(truth)
}

/// A property an example can judge: its name and formula.
type Candidate<'m> = (&'m str, &'m Formula);

/// The properties an example of this shape can judge, target included.
fn candidates<'m>(
    model: &'m Model,
    input: &ExampleInput<'_>,
    target: &str,
) -> Result<Vec<Candidate<'m>>, ExampleError> {
    let invalid = |message: &str| ExampleError::Invalid(format!("{target}: {message}"));
    let invariant = model
        .checks
        .iter()
        .find(|check| check.name == target)
        .map(|check| check.kind);
    let transition = model.transitions.iter().find(|check| check.name == target);
    match (&input.step, invariant, transition) {
        (_, Some(CheckKind::Reachable), _) => Err(ExampleError::Unsupported(format!(
            "{target}: a reachable property has no examples; use a witness"
        ))),
        (_, Some(CheckKind::Deadlock), _) => Err(ExampleError::Unsupported(format!(
            "{target}: a deadlock property has no examples; use a witness"
        ))),
        (_, Some(CheckKind::AlwaysReachable), _) => Err(ExampleError::Unsupported(format!(
            "{target}: an always reachable property has no examples; use a witness"
        ))),
        (None, Some(CheckKind::Invariant), _) => Ok(model
            .checks
            .iter()
            .filter(|check| check.kind == CheckKind::Invariant)
            .map(|check| (check.name.as_str(), &check.formula))
            .collect()),
        (Some(_), Some(CheckKind::Invariant), _) => {
            Err(invalid("an invariant is judged on a state, not a step"))
        }
        (None, None, Some(_)) => Err(invalid("a transition is judged on a step")),
        (Some(step), None, Some(check)) => {
            if !check.judges(step.action) {
                return Err(invalid(&format!(
                    "the step is {}, the transition is on {}",
                    step.action,
                    check.actions.join(" | ")
                )));
            }
            Ok(model
                .transitions
                .iter()
                .filter_map(|check| Some((check.name.as_str(), check.formula_on(step.action)?)))
                .collect())
        }
        (_, None, None) if model.temporal.iter().any(|check| check.name == target) => Err(
            ExampleError::Unsupported(format!("{target}: temporal properties need lasso examples")),
        ),
        _ => Err(invalid("no invariant or transition of this name")),
    }
}

/// Atoms by display name. An entity atom and an enum member can display
/// alike (`A0`), so a name can stand for more than one atom.
type Atoms = BTreeMap<String, Vec<Atom>>;

fn atom_index(runtime: &Runtime<'_>) -> Atoms {
    let mut atoms = Atoms::new();
    for atom in runtime.universe.sorts.values().flatten() {
        let name = match atom_data(runtime.model, &runtime.names, atom) {
            super::Data::Atom(name) => name,
            super::Data::Int(value) => value.to_string(),
            other => format!("{other:?}"),
        };
        let found = atoms.entry(name).or_default();
        if !found.contains(atom) {
            found.push(atom.clone());
        }
    }
    atoms
}

/// The atom a name stands for, preferring one of the sort it must belong
/// to; a name of no such atom is left to the sort check to reject.
fn atom(runtime: &Runtime<'_>, atoms: &Atoms, name: &str, sort: &str) -> Result<Atom, String> {
    if let Some(found) = atoms.get(name) {
        let fits = found
            .iter()
            .find(|atom| runtime.universe.contains(sort, atom));
        return Ok(fits.unwrap_or(&found[0]).clone());
    }
    name.parse::<i64>()
        .map(Atom::Int)
        .map_err(|_| format!("unknown atom {name}"))
}

/// Build every relation's value. A relation the example omits is empty;
/// no property reads it, because omitted reads are rejected or the
/// property is left unevaluated.
fn relations<'a>(
    runtime: &Runtime<'a>,
    atoms: &Atoms,
    given: &ExampleValues,
    after: bool,
) -> Result<BTreeMap<&'a str, Value>, String> {
    let prefix = if after { "after " } else { "" };
    for name in given.keys() {
        match runtime.model.relation(name) {
            None => return Err(format!("{prefix}{name} is not a relation of the model")),
            Some(relation) if after && !relation.var => {
                return Err(format!("{prefix}{name} is a configuration relation"));
            }
            Some(_) => {}
        }
    }
    let mut values = BTreeMap::new();
    for relation in runtime.statics.iter().chain(&runtime.vars) {
        let Some(tuples) = given.get(&relation.name) else {
            values.insert(relation.name.as_str(), Value::new());
            continue;
        };
        let columns: Vec<&str> = match &relation.shape {
            Shape::Unary { sig, .. } => vec![sig],
            Shape::Binary { from, to, .. } => vec![from, to],
        };
        let arity = columns.len();
        let mut value = Value::new();
        for tuple in tuples {
            if tuple.len() != arity {
                return Err(format!(
                    "{prefix}{}: a tuple of {} atoms, expected {arity}",
                    relation.name,
                    tuple.len()
                ));
            }
            value.insert(
                tuple
                    .iter()
                    .zip(&columns)
                    .map(|(name, sort)| atom(runtime, atoms, name, sort))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|message| format!("{prefix}{}: {message}", relation.name))?,
            );
        }
        let universe = &runtime.universe;
        if !universe.in_domain(&relation.shape, &value) {
            return Err(format!(
                "{prefix}{}: an atom outside its sort",
                relation.name
            ));
        }
        if !universe.in_scope(&relation.shape, &value) {
            return Err(format!(
                "{prefix}{}: a value outside the scope",
                relation.name
            ));
        }
        if !universe.admits(&relation.shape, &value) {
            return Err(format!(
                "{prefix}{}: breaks its multiplicity",
                relation.name
            ));
        }
        values.insert(relation.name.as_str(), value);
    }
    Ok(values)
}

fn bind(
    runtime: &Runtime<'_>,
    atoms: &Atoms,
    step: &ExampleStep<'_>,
) -> Result<BTreeMap<String, Atom>, String> {
    let action = runtime
        .model
        .actions
        .iter()
        .find(|action| action.name == step.action)
        .ok_or_else(|| format!("no behavior {}", step.action))?;
    if let Some(extra) = step
        .args
        .keys()
        .find(|name| !action.params.iter().any(|(param, _)| param == *name))
    {
        return Err(format!("{} has no parameter {extra}", step.action));
    }
    let mut bound = BTreeMap::new();
    for (param, sort) in &action.params {
        let name = step
            .args
            .get(param)
            .ok_or_else(|| format!("{}: missing argument {param}", step.action))?;
        let atom = atom(runtime, atoms, name, sort)?;
        if !runtime.universe.contains(sort, &atom) {
            return Err(format!("{}: {param} = {name} is not a {sort}", step.action));
        }
        bound.insert(param.clone(), atom);
    }
    Ok(bound)
}

/// The relations a named invariant or transition reads before and after a
/// step: the relations an example of it must give.
pub fn property_reads(model: &Model, name: &str) -> Option<(BTreeSet<String>, BTreeSet<String>)> {
    let formulas = model
        .checks
        .iter()
        .find(|check| check.name == name && check.kind == CheckKind::Invariant)
        .map(|check| std::slice::from_ref(&check.formula))
        .or_else(|| {
            model
                .transitions
                .iter()
                .find(|check| check.name == name)
                .map(|check| check.formulas.as_slice())
        })?;
    let mut read = (BTreeSet::new(), BTreeSet::new());
    for formula in formulas {
        let reads = reads(model, formula);
        read.0.extend(reads.before);
        read.1.extend(reads.after);
    }
    Some(read)
}

/// The relations a formula reads, by phase. Bare names read the state
/// before the step; `after(e)` reads the state after it. Derivations are
/// followed; bound variables shadow relations.
pub(crate) fn reads(model: &Model, formula: &Formula) -> Reads {
    let mut reads = Reads::default();
    let mut walker = Walker {
        model,
        reads: &mut reads,
        bound: Vec::new(),
        expanding: Vec::new(),
    };
    walker.formula(formula, Phase::Before);
    reads
}

/// `reads` of an expression.
pub(crate) fn value_reads(model: &Model, value: &Expr) -> Reads {
    let mut reads = Reads::default();
    let mut walker = Walker {
        model,
        reads: &mut reads,
        bound: Vec::new(),
        expanding: Vec::new(),
    };
    walker.expr(value, Phase::Before);
    reads
}

struct Walker<'m, 'r> {
    model: &'m Model,
    reads: &'r mut Reads,
    bound: Vec<&'m str>,
    expanding: Vec<&'m str>,
}

impl<'m> Walker<'m, '_> {
    fn formula(&mut self, formula: &'m Formula, phase: Phase) {
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, left, right) => {
                self.expr(left, phase);
                self.expr(right, phase);
            }
            Formula::Ints(_, left, right) => {
                self.int(left, phase);
                self.int(right, phase);
            }
            Formula::Mult(_, e) | Formula::Empty(e) | Formula::HasTag(e, _) => self.expr(e, phase),
            Formula::Not(inner) => self.formula(inner, phase),
            Formula::And(items) => items.iter().for_each(|item| self.formula(item, phase)),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left, phase);
                self.formula(right, phase);
            }
            Formula::Quantified(_, var, _, domain, body) => {
                if let Some(domain) = domain {
                    self.expr(domain, phase);
                }
                self.scoped(var, |w| w.formula(body, phase));
            }
        }
    }

    fn int(&mut self, int: &'m Int, phase: Phase) {
        match int {
            Int::Count(e) | Int::Value(e) | Int::LocatedValue(e, _) => self.expr(e, phase),
            Int::Literal(_) => {}
        }
    }

    fn scoped(&mut self, var: &'m str, body: impl FnOnce(&mut Self)) {
        self.bound.push(var);
        body(self);
        self.bound.pop();
    }

    fn expr(&mut self, expr: &'m Expr, phase: Phase) {
        match expr {
            Expr::Name(name) => self.name(name, phase),
            Expr::At(inner_phase, inner) => self.expr(inner, *inner_phase),
            Expr::If(condition, then, otherwise) => {
                self.formula(condition, phase);
                self.expr(then, phase);
                self.expr(otherwise, phase);
            }
            Expr::Select(var, _, domain, body) => {
                if let Some(domain) = domain {
                    self.expr(domain, phase);
                }
                self.scoped(var, |w| w.formula(body, phase));
            }
            Expr::Sum(var, _, domain, body) | Expr::Map(var, _, domain, body) => {
                self.expr(domain, phase);
                self.scoped(var, |w| w.expr(body, phase));
            }
            Expr::Fold(fold) => {
                self.expr(&fold.domain, phase);
                self.expr(&fold.init, phase);
                self.scoped(&fold.element, |w| {
                    w.scoped(&fold.accumulator, |w| w.expr(&fold.body, phase));
                });
            }
            Expr::Record(_, items)
            | Expr::Sequence(_, items)
            | Expr::SetLiteral(items)
            | Expr::Call(_, items) => {
                items.iter().for_each(|item| self.expr(item, phase));
            }
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => {}
            Expr::Choose(_, nonempty, inner) => {
                self.reads.may_fail |= !nonempty;
                self.expr(inner, phase);
            }
            Expr::Variant(_, Some(inner))
            | Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Field(inner, _)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Payload(inner, _) => self.expr(inner, phase),
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => {
                self.expr(left, phase);
                self.expr(right, phase);
            }
        }
    }

    fn name(&mut self, name: &'m str, phase: Phase) {
        if self.bound.contains(&name) {
            return;
        }
        if let Some(relation) = self.model.relation(name) {
            // A configuration relation does not change, so it is read
            // before the step whatever the phase.
            let set = match phase {
                Phase::After if relation.var => &mut self.reads.after,
                _ => &mut self.reads.before,
            };
            set.insert(name.to_owned());
        } else if let Some((_, body)) = self
            .model
            .derivations
            .iter()
            .find(|(derived, _)| derived == name)
            && !self.expanding.contains(&name)
        {
            self.expanding.push(name);
            self.expr(body, phase);
            self.expanding.pop();
        }
    }
}
