//! `behavior b(params) includes a(args) { … }` (issue #247). After type
//! checking, each including behavior takes the included behavior's checked
//! guard and update, with the arguments in place of the parameters, before
//! its own: TLA+ `B == A(args) /\ G /\ x' = e`. An included behavior is not
//! a step of its own any more, as in a TLA+ trace specification whose `Next`
//! lists only the trace actions. An argument is any checked expression of
//! one value (#275); it reads the state before the step, as a TLA+ operator
//! argument does.
//!
//! `when { c } includes a(…) or when { d } includes b(…)` in a body (#275)
//! makes one action per alternative: the shared guard, the condition, the
//! alternative's includes and the shared update. Fairness and `transition …
//! on` name the behavior and are rewritten to all of its alternatives. The
//! checked model has no includes left, so every checker and the JSON IR see
//! ordinary behaviors.
//!
//! `transition … on a` for an included `a` judges the steps that include
//! it (#311), provided each passes the parameters the property reads under
//! their own names.
//!
//! `not step a, b`, the lowered form of `instance fc = C steps …` (issue
//! #270), removes behaviors from the steps the same way without an including
//! behavior: they run only through `includes`.
use super::{Action, Alternative, Error, Expr, FairnessKind, Formula, Include, Int, Model, Phase};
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
    /// The actions of each behavior with alternatives, in source order.
    pub alternatives: BTreeMap<String, Vec<String>>,
}

type Failure = (Error, Option<usize>);

/// An included behavior and the arguments it receives, in terms of the
/// parameters of the behavior that includes it.
type Inclusion = (String, BTreeMap<String, Expr>);

#[derive(Clone)]
struct Expanded {
    action: Action,
    writers: BTreeMap<String, String>,
    branches: Vec<UpdateBranch>,
    /// Every behavior this one includes, directly or through another, with
    /// the arguments it receives in terms of this behavior's parameters
    /// (#311): one entry per include.
    contains: Vec<Inclusion>,
}

struct Expander<'a> {
    originals: BTreeMap<String, &'a Action>,
    includes: &'a BTreeMap<String, Vec<Include>>,
    alternatives: &'a BTreeMap<String, Vec<Alternative>>,
    /// The guard bindings of each behavior (#282), which an included
    /// behavior may not bind.
    guard_names: &'a BTreeMap<String, Vec<String>>,
    branches: &'a BTreeMap<String, Vec<UpdateBranch>>,
    done: BTreeMap<String, Expanded>,
    split: BTreeMap<String, Vec<Expanded>>,
    visiting: Vec<String>,
}

pub(super) fn expand(
    model: &mut Model,
    includes: &BTreeMap<String, Vec<Include>>,
    alternatives: &BTreeMap<String, Vec<Alternative>>,
    guard_names: &BTreeMap<String, Vec<String>>,
    not_steps: &[(String, usize)],
    update_branches: &mut BTreeMap<String, Vec<UpdateBranch>>,
    declared: &mut BTreeMap<String, usize>,
) -> Result<Expansion, Failure> {
    if includes.is_empty() && alternatives.is_empty() && not_steps.is_empty() {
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
        originals: snapshot
            .actions
            .iter()
            .map(|action| (action.name.clone(), action))
            .collect(),
        includes,
        alternatives,
        guard_names,
        branches: update_branches,
        done: BTreeMap::new(),
        split: BTreeMap::new(),
        visiting: Vec::new(),
    };
    for name in includes.keys().chain(alternatives.keys()) {
        expander.expand(name)?;
    }
    let mut expansion = Expansion {
        included: includes
            .values()
            .flatten()
            .chain(
                alternatives
                    .values()
                    .flatten()
                    .flat_map(|alternative| &alternative.includes),
            )
            .map(|include| include.behavior.clone())
            .chain(not_steps.iter().map(|(name, _)| name.clone()))
            .collect(),
        ..Expansion::default()
    };
    let mut done = expander.done;
    let mut split = expander.split;
    let mut actions = Vec::new();
    // The steps that include each behavior, with the arguments it gets.
    let mut includers: BTreeMap<String, Vec<Inclusion>> = BTreeMap::new();
    let mut keep = |expanded: Expanded,
                    actions: &mut Vec<Action>,
                    expansion: &mut Expansion,
                    update_branches: &mut BTreeMap<String, Vec<UpdateBranch>>| {
        let name = expanded.action.name.clone();
        for (behavior, arguments) in expanded.contains {
            includers
                .entry(behavior)
                .or_default()
                .push((name.clone(), arguments));
        }
        if expanded.branches.is_empty() {
            update_branches.remove(&name);
        } else {
            update_branches.insert(name.clone(), expanded.branches);
        }
        if !expanded.writers.is_empty() {
            expansion.writers.insert(name, expanded.writers);
        }
        actions.push(expanded.action);
    };
    for action in model.actions.drain(..) {
        if expansion.included.contains(&action.name) {
            update_branches.remove(&action.name);
            continue;
        }
        if let Some(list) = split.remove(&action.name) {
            update_branches.remove(&action.name);
            let offset = declared.get(&action.name).copied();
            let mut names = Vec::new();
            for expanded in list {
                let alternative = expanded.action.name.clone();
                if declared.contains_key(&alternative)
                    || snapshot
                        .actions
                        .iter()
                        .any(|other| other.name == alternative)
                    || expansion
                        .alternatives
                        .values()
                        .flatten()
                        .any(|other| *other == alternative)
                {
                    return Err((
                        Error::kind(format!(
                            "{}: alternative {alternative} is already declared; rename one",
                            action.name
                        )),
                        offset,
                    ));
                }
                if let Some(offset) = offset {
                    declared.insert(alternative.clone(), offset);
                }
                names.push(alternative);
                keep(expanded, &mut actions, &mut expansion, update_branches);
            }
            expansion.alternatives.insert(action.name.clone(), names);
            continue;
        }
        match done.remove(&action.name) {
            Some(expanded) => keep(expanded, &mut actions, &mut expansion, update_branches),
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
            .map(|(includer, _)| includer)
            .or_else(|| {
                alternatives
                    .iter()
                    .find(|(_, list)| {
                        list.iter()
                            .flat_map(|alternative| &alternative.includes)
                            .any(|include| include.behavior == name)
                    })
                    .map(|(includer, _)| includer)
            })
            .cloned()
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
    // `transition … on a` for an included `a` judges the steps that include
    // it (#311). A step that includes nothing named stays an error: the
    // property would judge no step and hold without being checked.
    for check in &mut model.transitions {
        if !check
            .actions
            .iter()
            .any(|name| expansion.included.contains(name))
        {
            continue;
        }
        let read = super::operators::Names::of_formula(&check.formula).free;
        let mut actions = Vec::new();
        for name in &check.actions {
            if !expansion.included.contains(name) {
                actions.push(name.clone());
                continue;
            }
            let Some(steps) = includers.get(name) else {
                return Err(not_a_step(&format!("transition {}", check.name), name));
            };
            let params = &snapshot
                .actions
                .iter()
                .find(|action| action.name == *name)
                .expect("an included behavior is declared")
                .params;
            for (step, arguments) in steps {
                let own = &actions_by_name(&model.actions, step).params;
                // The formula reads a parameter by its name, so the step
                // must hold the same value under that name.
                for (param, _) in params.iter().filter(|(param, _)| read.contains(param)) {
                    let passed = matches!(arguments.get(param), Some(Expr::Name(argument)) if argument == param)
                        && own.iter().any(|(other, _)| other == param);
                    if !passed {
                        return Err((
                            Error::kind(format!(
                                "transition {} reads {param}, a parameter of {name}, which {step} does not pass as its own parameter {param}",
                                check.name
                            )),
                            declared.get(step).copied(),
                        ));
                    }
                }
                actions.push(step.clone());
            }
        }
        let mut seen = BTreeSet::new();
        actions.retain(|name| seen.insert(name.clone()));
        check.actions = actions;
    }
    // The behavior's name stands for the disjunction of its alternatives:
    // `weak t` is `weak (t_a | t_b)`, and `transition … on t` is on each.
    let split = &expansion.alternatives;
    let model_fairness = model.fairness.iter_mut();
    let temporal_fairness = model
        .temporal
        .iter_mut()
        .filter_map(|check| check.fairness.as_mut())
        .flatten();
    for rule in model_fairness.chain(temporal_fairness) {
        if let Some(name) = rule.actions.iter().find(|name| split.contains_key(*name)) {
            if rule.each {
                let kind = match rule.kind {
                    FairnessKind::Weak => "weak",
                    FairnessKind::Strong => "strong",
                };
                return Err((
                    Error::kind(format!(
                        "fairness {kind} {}: {name} has alternatives; per-argument fairness of several actions is not supported",
                        rule.subject()
                    )),
                    declared.get(name).copied(),
                ));
            }
            rule.actions = rule
                .actions
                .iter()
                .flat_map(|name| {
                    split
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| vec![name.clone()])
                })
                .collect();
        }
    }
    for check in &mut model.transitions {
        check.actions = check
            .actions
            .iter()
            .flat_map(|name| {
                split
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| vec![name.clone()])
            })
            .collect();
    }
    Ok(expansion)
}

impl Expander<'_> {
    fn expand(&mut self, name: &str) -> Result<(), Failure> {
        if self.done.contains_key(name) || self.split.contains_key(name) {
            return Ok(());
        }
        let Some(&own) = self.originals.get(name) else {
            // Reported at the include that names it.
            return Ok(());
        };
        self.visiting.push(name.to_owned());
        let mut shared = Expanded {
            action: Action {
                name: own.name.clone(),
                params: own.params.clone(),
                domains: own.domains.clone(),
                guards: Vec::new(),
                assignments: Vec::new(),
                result: own.result.clone(),
            },
            writers: BTreeMap::new(),
            branches: Vec::new(),
            contains: Vec::new(),
        };
        for include in self.includes.get(name).into_iter().flatten() {
            self.include(name, include, &mut shared)?;
        }
        shared.action.guards.extend(own.guards.iter().cloned());
        let Some(alternatives) = self.alternatives.get(name) else {
            let offset = self
                .includes
                .get(name)
                .and_then(|list| list.first())
                .map(|include| include.offset);
            let expanded = self.finish(name, own, shared, offset)?;
            self.visiting.pop();
            self.done.insert(name.to_owned(), expanded);
            return Ok(());
        };
        if let [alternative] = alternatives.as_slice() {
            // One alternative is one step under the behavior's own name:
            // its condition is a guard that comes before its includes.
            let mut expanded = shared;
            expanded
                .action
                .guards
                .extend(alternative.condition.iter().cloned());
            for include in &alternative.includes {
                self.include(name, include, &mut expanded)?;
            }
            let expanded = self.finish(name, own, expanded, Some(alternative.offset))?;
            self.visiting.pop();
            self.done.insert(name.to_owned(), expanded);
            return Ok(());
        }
        let bases: Vec<String> = alternatives
            .iter()
            .map(|alternative| {
                let targets: Vec<&str> = alternative
                    .includes
                    .iter()
                    .map(|include| include.behavior.as_str())
                    .collect();
                format!("{name}_{}", targets.join("_"))
            })
            .collect();
        let mut list = Vec::new();
        for (alternative, base) in alternatives.iter().zip(&bases) {
            let mut expanded = shared.clone();
            expanded
                .action
                .guards
                .extend(alternative.condition.iter().cloned());
            for include in &alternative.includes {
                self.include(name, include, &mut expanded)?;
            }
            let mut expanded = self.finish(name, own, expanded, Some(alternative.offset))?;
            // Alternatives that include the same behaviors are numbered in
            // the order written.
            expanded.action.name = if bases.iter().filter(|other| *other == base).count() > 1 {
                let position = list
                    .iter()
                    .zip(&bases)
                    .filter(|(_, other)| *other == base)
                    .count();
                format!("{base}_{}", position + 1)
            } else {
                base.clone()
            };
            list.push(expanded);
        }
        self.visiting.pop();
        self.split.insert(name.to_owned(), list);
        Ok(())
    }

    /// Appends the behavior's own update and branches after the included ones.
    fn finish(
        &self,
        name: &str,
        own: &Action,
        mut expanded: Expanded,
        offset: Option<usize>,
    ) -> Result<Expanded, Failure> {
        let after: BTreeMap<String, Expr> = expanded.action.assignments.iter().cloned().collect();
        let primes = Rename {
            substitution: &BTreeMap::new(),
            reserved: &BTreeMap::new(),
            after: Some(&after),
        };
        // Each `x'` copies an included value, so the source size does not
        // bound the result.
        let mut nodes = 0;
        let mut names = BTreeSet::new();
        for (var, value) in &own.assignments {
            let mut value = value.clone();
            primes.expr(&mut value).map_err(|capture| match capture {
                Capture::Unassigned(read) => (Error::kind(unassigned(name, &read)), offset),
                Capture::Binder(..) => unreachable!("no name is reserved"),
            })?;
            super::inspect_expression(&value, &mut nodes, 0, &mut names).map_err(|_| {
                (
                    Error::kind(format!(
                        "{name}: reading included values with x' exceeds the declaration size limit"
                    )),
                    offset,
                )
            })?;
            if expanded
                .action
                .assignments
                .iter()
                .any(|(other, _)| other == var)
            {
                return Err((Error::kind(format!("{name}: {var} assigned twice")), offset));
            }
            expanded.action.assignments.push((var.clone(), value));
        }
        expanded
            .branches
            .extend(self.branches.get(name).into_iter().flatten().cloned());
        expanded.branches.sort_by_key(|branch| branch.offset);
        Ok(expanded)
    }

    /// Conjoins one included behavior, its arguments in place of its
    /// parameters, with what `name` has so far.
    fn include(
        &mut self,
        name: &str,
        include: &Include,
        into: &mut Expanded,
    ) -> Result<(), Failure> {
        let at = |message: String| (Error::kind(message), Some(include.offset));
        let target = include.behavior.as_str();
        if !self.originals.contains_key(target) {
            return Err(at(format!("{name} includes unknown behavior {target}")));
        }
        if self.visiting.iter().any(|open| open == target) {
            return Err(at(format!("{target} includes itself")));
        }
        if self
            .alternatives
            .get(target)
            .is_some_and(|list| list.len() > 1)
        {
            return Err(at(format!(
                "{name} includes {target}, which has alternatives; include the behavior of one alternative"
            )));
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
        let substitution: BTreeMap<String, Expr> = params
            .iter()
            .map(|(param, _)| param.clone())
            .zip(include.arguments.iter().cloned())
            .collect();
        // A name the included behavior binds may be neither a parameter of
        // the including one nor read by an argument: it would capture it.
        let mut reserved: BTreeMap<String, String> = BTreeMap::new();
        for (index, argument) in include.arguments.iter().enumerate() {
            for free in super::operators::Names::of(argument).free {
                reserved.insert(free, format!("which argument {} reads", index + 1));
            }
        }
        for binding in self.guard_names.get(name).into_iter().flatten() {
            reserved.insert(binding.clone(), format!("a binding of {name}'s guard"));
        }
        for (param, _) in &self.originals[name].params {
            reserved.insert(param.clone(), format!("a parameter of {name}"));
        }
        let rename = Rename {
            substitution: &substitution,
            reserved: &reserved,
            after: None,
        };
        let bound = |capture: Capture| match capture {
            Capture::Binder(binder, reason) => at(format!(
                "{name}: {target} binds {binder}, {reason}; rename one"
            )),
            Capture::Unassigned(var) => at(unassigned(name, &var)),
        };
        // An argument that reads its parameter twice doubles at each level
        // of includes, so the source size does not bound the result.
        let mut nodes = 0;
        let mut names = BTreeSet::new();
        let limit = |_| {
            at(format!(
                "{name}: including {target} exceeds the declaration size limit"
            ))
        };
        for guard in &included.action.guards {
            let mut guard = guard.clone();
            rename.formula(&mut guard).map_err(bound)?;
            super::inspect_formula(&guard, &mut nodes, 0, &mut names).map_err(limit)?;
            into.action.guards.push(guard);
        }
        for (var, value) in &included.action.assignments {
            let mut value = value.clone();
            rename.expr(&mut value).map_err(bound)?;
            super::inspect_expression(&value, &mut nodes, 0, &mut names).map_err(limit)?;
            if into
                .action
                .assignments
                .iter()
                .any(|(other, _)| other == var)
            {
                return Err(at(format!("{name}: {var} assigned twice")));
            }
            into.action.assignments.push((var.clone(), value));
            let writer = included
                .writers
                .get(var)
                .cloned()
                .unwrap_or_else(|| target.to_owned());
            into.writers.insert(var.clone(), writer);
        }
        into.branches.extend(included.branches.iter().cloned());
        let compose = Rename {
            substitution: &substitution,
            reserved: &BTreeMap::new(),
            after: None,
        };
        let mut contains = vec![(target.to_owned(), substitution.clone())];
        for (behavior, arguments) in &included.contains {
            let mut arguments = arguments.clone();
            for argument in arguments.values_mut() {
                compose.expr(argument).map_err(bound)?;
            }
            contains.push((behavior.clone(), arguments));
        }
        into.contains.extend(contains);
        Ok(())
    }
}

/// Puts arguments in place of parameters. A name that the included behavior
/// binds may not be a parameter of the including one: the two would meet in
/// one behavior.
struct Rename<'a> {
    substitution: &'a BTreeMap<String, Expr>,
    /// Names a binder may not take, with the reason.
    reserved: &'a BTreeMap<String, String>,
    /// The values the included updates assign (#312), for `x'` in the
    /// including behavior's own update; `None` where no `x'` may appear.
    after: Option<&'a BTreeMap<String, Expr>>,
}

/// Why a rename failed: a binder and why it may not have its name, or an
/// `x'` that no included update assigns.
enum Capture {
    Binder(String, String),
    Unassigned(String),
}

impl Rename<'_> {
    fn binder(&self, name: &str) -> Result<(), Capture> {
        match self.reserved.get(name) {
            Some(reason) => Err(Capture::Binder(name.to_owned(), reason.clone())),
            None => Ok(()),
        }
    }

    fn formula(&self, formula: &mut Formula) -> Result<(), Capture> {
        match formula {
            Formula::Compare(_, left, right) | Formula::BesideConnective(_, left, right, _) => {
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

    fn int(&self, int: &mut Int) -> Result<(), Capture> {
        match int {
            Int::Count(expression) | Int::Value(expression) | Int::LocatedValue(expression, _) => {
                self.expr(expression)
            }
            Int::Literal(_) => Ok(()),
        }
    }

    fn expr(&self, expression: &mut Expr) -> Result<(), Capture> {
        match expression {
            Expr::Name(name) => {
                if let Some(value) = self.substitution.get(name) {
                    *expression = value.clone();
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
            Expr::Sum(variable, _, domain, body) | Expr::Map(variable, _, domain, body) => {
                self.binder(variable)?;
                self.expr(domain)?;
                self.expr(body)
            }
            Expr::Fold(fold) => {
                self.binder(&fold.element)?;
                self.binder(&fold.accumulator)?;
                self.expr(&mut fold.domain)?;
                self.expr(&mut fold.init)?;
                self.expr(&mut fold.body)
            }
            Expr::Record(_, values) | Expr::Sequence(_, values) => {
                values.iter_mut().try_for_each(|value| self.expr(value))
            }
            Expr::With(receiver, fields) => {
                self.expr(receiver)?;
                fields
                    .iter_mut()
                    .try_for_each(|(_, value)| self.expr(value))
            }
            Expr::Match(subject, arms) => {
                self.expr(subject)?;
                arms.iter_mut()
                    .try_for_each(|arm| self.expr(&mut arm.value))
            }
            // Type checking lowers set literals and calls before includes are
            // expanded; substituting here keeps the walk total all the same.
            Expr::SetLiteral(items) | Expr::Call(_, items) => {
                items.iter_mut().try_for_each(|item| self.expr(item))
            }
            Expr::Row(_, rows) => rows.iter_mut().try_for_each(|(key, value)| {
                self.expr(key)?;
                self.expr(value)
            }),
            Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::At(Phase::Before, inner) => self.expr(inner),
            Expr::At(Phase::After, inner) => match (self.after, inner.as_ref()) {
                (Some(after), Expr::Name(var)) => {
                    let value = after
                        .get(var)
                        .ok_or_else(|| Capture::Unassigned(var.clone()))?;
                    *expression = value.clone();
                    Ok(())
                }
                _ => self.expr(inner),
            },
            Expr::Variant(_, payload) => payload
                .as_deref_mut()
                .map_or(Ok(()), |payload| self.expr(payload)),
        }
    }
}

fn unassigned(behavior: &str, var: &str) -> String {
    format!("{behavior}: {var}' reads {var} after the step, but no included behavior assigns it")
}

/// Puts the value a step assigns in place of `x'` in its result (#395), and
/// `x` itself where the step does not change it. It runs once the includes
/// are expanded, so an alternative's result reads what that one assigns.
pub(super) fn assigned_results(model: &mut Model) -> Result<(), (Error, String)> {
    let unchanged: BTreeMap<String, Expr> = model
        .vars()
        .map(|var| (var.name.clone(), Expr::Name(var.name.clone())))
        .collect();
    for action in &mut model.actions {
        let Some(result) = &mut action.result else {
            continue;
        };
        let mut after = unchanged.clone();
        after.extend(action.assignments.iter().cloned());
        let primes = Rename {
            substitution: &BTreeMap::new(),
            reserved: &BTreeMap::new(),
            after: Some(&after),
        };
        let failed = |message: String| (Error::kind(message), action.name.clone());
        primes
            .expr(&mut result.value)
            .map_err(|capture| match capture {
                Capture::Unassigned(var) => failed(unassigned(&action.name, &var)),
                Capture::Binder(..) => unreachable!("no name is reserved"),
            })?;
        super::inspect_expression(&result.value, &mut 0, 0, &mut BTreeSet::new()).map_err(
            |_| {
                failed(format!(
                    "{}: reading assigned values with x' exceeds the declaration size limit",
                    action.name
                ))
            },
        )?;
    }
    Ok(())
}

/// `x'` left in a behavior that includes nothing (#312): only `finish`
/// replaces it, with the value an included update assigns.
/// The error names the behavior, to locate it.
pub(super) fn reject_primes(model: &Model) -> Result<(), (Error, String)> {
    let rename = Rename {
        substitution: &BTreeMap::new(),
        reserved: &BTreeMap::new(),
        after: Some(&BTreeMap::new()),
    };
    for action in &model.actions {
        for (_, value) in &action.assignments {
            if let Err(Capture::Unassigned(var)) = rename.expr(&mut value.clone()) {
                return Err((
                    Error::kind(unassigned(&action.name, &var)),
                    action.name.clone(),
                ));
            }
        }
    }
    Ok(())
}

fn actions_by_name<'a>(actions: &'a [Action], name: &str) -> &'a Action {
    actions
        .iter()
        .find(|action| action.name == name)
        .expect("a step that includes a behavior is kept")
}
