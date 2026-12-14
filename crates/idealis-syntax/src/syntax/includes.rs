//! `behavior b(params) includes a(args) { … }` (issue #247). After type
//! checking, each including behavior takes the included behavior's checked
//! guard and update, with the arguments in place of the parameters, before
//! its own: TLA+ `B == A(args) /\ G /\ x' = e`. An included behavior is not
//! a step of its own any more, as in a TLA+ trace specification whose `Next`
//! lists only the trace actions. The checked model has no includes left, so
//! every checker and the JSON IR see an ordinary behavior.
//!
//! `not step a, b`, the lowered form of `instance fc = C steps …` (issue
//! #270), removes behaviors from the steps the same way without an including
//! behavior: they run only through `includes`.
use super::{Action, Error, Expr, Formula, Include, Int, Model};
use crate::UpdateBranch;
use std::collections::{BTreeMap, BTreeSet};

/// What the expansion removed and where each included update came from.
#[derive(Default)]
pub(super) struct Expansion {
    /// Behaviors that another behavior includes or that `not step` names;
    /// they are no longer steps.
    pub included: BTreeSet<String>,
    /// For each including behavior, the variables an included update
    /// assigns and the behavior whose update it is.
    pub writers: BTreeMap<String, BTreeMap<String, String>>,
}

type Failure = (Error, Option<usize>);

struct Expanded {
    action: Action,
    writers: BTreeMap<String, String>,
    branches: Vec<UpdateBranch>,
}

struct Expander<'a> {
    model: &'a Model,
    originals: BTreeMap<String, &'a Action>,
    includes: &'a BTreeMap<String, Vec<Include>>,
    branches: &'a BTreeMap<String, Vec<UpdateBranch>>,
    done: BTreeMap<String, Expanded>,
    visiting: Vec<String>,
}

pub(super) fn expand(
    model: &mut Model,
    includes: &BTreeMap<String, Vec<Include>>,
    not_steps: &[(String, usize)],
    update_branches: &mut BTreeMap<String, Vec<UpdateBranch>>,
    declared: &BTreeMap<String, usize>,
) -> Result<Expansion, Failure> {
    if includes.is_empty() && not_steps.is_empty() {
        return Ok(Expansion::default());
    }
    for (name, offset) in not_steps {
        if !model.actions.iter().any(|action| action.name == *name) {
            return Err((
                Error::kind(format!("not step names unknown behavior {name}")),
                Some(*offset),
            ));
        }
    }
    let snapshot = model.clone();
    let mut expander = Expander {
        model: &snapshot,
        originals: snapshot
            .actions
            .iter()
            .map(|action| (action.name.clone(), action))
            .collect(),
        includes,
        branches: update_branches,
        done: BTreeMap::new(),
        visiting: Vec::new(),
    };
    for name in includes.keys() {
        expander.expand(name)?;
    }
    let mut expansion = Expansion {
        included: includes
            .values()
            .flatten()
            .map(|include| include.behavior.clone())
            .chain(not_steps.iter().map(|(name, _)| name.clone()))
            .collect(),
        writers: BTreeMap::new(),
    };
    let mut done = expander.done;
    let mut actions = Vec::new();
    for action in model.actions.drain(..) {
        if expansion.included.contains(&action.name) {
            update_branches.remove(&action.name);
            continue;
        }
        match done.remove(&action.name) {
            Some(expanded) => {
                if expanded.branches.is_empty() {
                    update_branches.remove(&action.name);
                } else {
                    update_branches.insert(action.name.clone(), expanded.branches);
                }
                if !expanded.writers.is_empty() {
                    expansion
                        .writers
                        .insert(action.name.clone(), expanded.writers);
                }
                actions.push(expanded.action);
            }
            None => actions.push(action),
        }
    }
    model.actions = actions;
    // A step's name may appear in fairness and in a transition property;
    // an included behavior is no longer one.
    let includer = |name: &str| {
        includes
            .iter()
            .find(|(_, list)| list.iter().any(|include| include.behavior == name))
            .map(|(includer, _)| includer.clone())
    };
    let not_a_step = |what: &str, name: &str| {
        let message = match includer(name) {
            Some(includer) => format!(
                "{what} refers to {name}, which {includer} includes; an included behavior is not a step"
            ),
            None => format!(
                "{what} refers to {name}, which is not a step; it runs only through includes"
            ),
        };
        (Error::kind(message), declared.get(name).copied())
    };
    for rule in model.fairness.iter().chain(
        model
            .temporal
            .iter()
            .filter_map(|check| check.fairness.as_ref())
            .flatten(),
    ) {
        if let Some(name) = rule
            .actions
            .iter()
            .find(|name| expansion.included.contains(*name))
        {
            return Err(not_a_step("fairness", name));
        }
    }
    for check in &model.transitions {
        if let Some(name) = check
            .action
            .as_ref()
            .filter(|name| expansion.included.contains(*name))
        {
            return Err(not_a_step(&format!("transition {}", check.name), name));
        }
    }
    Ok(expansion)
}

impl Expander<'_> {
    fn expand(&mut self, name: &str) -> Result<(), Failure> {
        if self.done.contains_key(name) {
            return Ok(());
        }
        let Some(&own) = self.originals.get(name) else {
            // Reported at the include that names it.
            return Ok(());
        };
        self.visiting.push(name.to_owned());
        let mut action = Action {
            name: own.name.clone(),
            params: own.params.clone(),
            guards: Vec::new(),
            assignments: Vec::new(),
        };
        let mut writers = BTreeMap::new();
        let mut branches = Vec::new();
        let own_params: BTreeMap<&str, &str> = own
            .params
            .iter()
            .map(|(param, sort)| (param.as_str(), sort.as_str()))
            .collect();
        for include in self.includes.get(name).into_iter().flatten() {
            let at = |message: String| (Error::kind(message), Some(include.offset));
            let target = include.behavior.as_str();
            if !self.originals.contains_key(target) {
                return Err(at(format!("{name} includes unknown behavior {target}")));
            }
            if self.visiting.iter().any(|open| open == target) {
                return Err(at(format!("{target} includes itself")));
            }
            self.expand(target)?;
            let included = &self.done[target];
            let params = &included.action.params;
            if params.len() != include.arguments.len() {
                return Err(at(format!(
                    "{name}: {target} takes {} argument{}, got {}",
                    params.len(),
                    if params.len() == 1 { "" } else { "s" },
                    include.arguments.len()
                )));
            }
            let mut substitution = BTreeMap::new();
            for ((param, sort), argument) in params.iter().zip(&include.arguments) {
                let value = self
                    .argument(argument, sort, &own_params)
                    .map_err(|problem| {
                        at(match problem {
                            Some(other) => format!(
                                "{name}: argument {argument} of {target} is a {other}, not a {sort}"
                            ),
                            None => format!(
                                "{name}: argument {argument} of {target} is not a parameter of {name} or a member of {sort}"
                            ),
                        })
                    })?;
                substitution.insert(param.clone(), value);
            }
            let rename = Rename {
                substitution: &substitution,
                reserved: &own_params,
            };
            let bound = |binder: String| {
                at(format!(
                    "{name}: {target} binds {binder}, a parameter of {name}; rename one"
                ))
            };
            for guard in &included.action.guards {
                let mut guard = guard.clone();
                rename.formula(&mut guard).map_err(bound)?;
                action.guards.push(guard);
            }
            for (var, value) in &included.action.assignments {
                let mut value = value.clone();
                rename.expr(&mut value).map_err(bound)?;
                if action.assignments.iter().any(|(other, _)| other == var) {
                    return Err(at(format!("{name}: {var} assigned twice")));
                }
                action.assignments.push((var.clone(), value));
                let writer = included
                    .writers
                    .get(var)
                    .cloned()
                    .unwrap_or_else(|| target.to_owned());
                writers.insert(var.clone(), writer);
            }
            branches.extend(included.branches.iter().cloned());
        }
        action.guards.extend(own.guards.iter().cloned());
        for (var, value) in &own.assignments {
            if action.assignments.iter().any(|(other, _)| other == var) {
                let offset = self.includes[name].first().map(|include| include.offset);
                return Err((Error::kind(format!("{name}: {var} assigned twice")), offset));
            }
            action.assignments.push((var.clone(), value.clone()));
        }
        branches.extend(self.branches.get(name).into_iter().flatten().cloned());
        branches.sort_by_key(|branch| branch.offset);
        self.visiting.pop();
        self.done.insert(
            name.to_owned(),
            Expanded {
                action,
                writers,
                branches,
            },
        );
        Ok(())
    }

    /// The checked name an argument stands for: a parameter of the including
    /// behavior whose sort fits, or a member of the parameter's sort. `Err`
    /// carries the sort of a parameter that does not fit.
    fn argument(
        &self,
        argument: &str,
        sort: &str,
        own: &BTreeMap<&str, &str>,
    ) -> Result<String, Option<String>> {
        let model = self.model;
        if let Some(&given) = own.get(argument) {
            return if model.subsort(given, sort) {
                Ok(argument.to_owned())
            } else {
                Err(Some(given.to_owned()))
            };
        }
        if model
            .member(argument)
            .is_some_and(|enumeration| model.subsort(enumeration, sort))
        {
            return Ok(argument.to_owned());
        }
        let mut shared = model
            .shared_members
            .get(argument)
            .into_iter()
            .flatten()
            .filter(|(enumeration, _)| model.subsort(enumeration, sort));
        match (shared.next(), shared.next()) {
            (Some((_, internal)), None) => Ok(internal.clone()),
            _ => Err(None),
        }
    }
}

/// Puts arguments in place of parameters. A name that the included behavior
/// binds may not be a parameter of the including one: the two would meet in
/// one behavior.
struct Rename<'a> {
    substitution: &'a BTreeMap<String, String>,
    reserved: &'a BTreeMap<&'a str, &'a str>,
}

impl Rename<'_> {
    fn binder(&self, name: &str) -> Result<(), String> {
        if self.reserved.contains_key(name) {
            Err(name.to_owned())
        } else {
            Ok(())
        }
    }

    fn formula(&self, formula: &mut Formula) -> Result<(), String> {
        match formula {
            Formula::Compare(_, left, right) => {
                self.expr(left)?;
                self.expr(right)
            }
            Formula::Ints(_, left, right) => {
                self.int(left)?;
                self.int(right)
            }
            Formula::Mult(_, expression)
            | Formula::Empty(expression)
            | Formula::HasTag(expression, _) => self.expr(expression),
            Formula::Not(inner) => self.formula(inner),
            Formula::And(children) => children.iter_mut().try_for_each(|c| self.formula(c)),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left)?;
                self.formula(right)
            }
            Formula::Quantified(_, variable, _, domain, body) => {
                self.binder(variable)?;
                if let Some(domain) = domain {
                    self.expr(domain)?;
                }
                self.formula(body)
            }
        }
    }

    fn int(&self, int: &mut Int) -> Result<(), String> {
        match int {
            Int::Count(expression) | Int::Value(expression) | Int::LocatedValue(expression, _) => {
                self.expr(expression)
            }
            Int::Literal(_) => Ok(()),
        }
    }

    fn expr(&self, expression: &mut Expr) -> Result<(), String> {
        match expression {
            Expr::Name(name) => {
                if let Some(value) = self.substitution.get(name) {
                    value.clone_into(name);
                }
                Ok(())
            }
            Expr::None | Expr::Literal(_) => Ok(()),
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => {
                self.expr(left)?;
                self.expr(right)
            }
            Expr::If(condition, yes, no) => {
                self.formula(condition)?;
                self.expr(yes)?;
                self.expr(no)
            }
            Expr::Select(variable, _, domain, predicate) => {
                self.binder(variable)?;
                if let Some(domain) = domain {
                    self.expr(domain)?;
                }
                self.formula(predicate)
            }
            Expr::Sum(variable, _, domain, body) => {
                self.binder(variable)?;
                self.expr(domain)?;
                self.expr(body)
            }
            Expr::Record(_, values) | Expr::Sequence(_, values) => {
                values.iter_mut().try_for_each(|value| self.expr(value))
            }
            // Type checking lowers set literals and calls before includes are
            // expanded; substituting here keeps the walk total all the same.
            Expr::SetLiteral(items) | Expr::Call(_, items) => {
                items.iter_mut().try_for_each(|item| self.expr(item))
            }
            Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::At(_, inner) => self.expr(inner),
            Expr::Variant(_, payload) => payload
                .as_deref_mut()
                .map_or(Ok(()), |payload| self.expr(payload)),
        }
    }
}
