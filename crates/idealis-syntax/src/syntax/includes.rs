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
//! `a.r` in the update or `return` of a behavior that includes `a` is the
//! result `r` of `a` (#404). The type checker reads it by its declared type
//! as one name, `a.r`, and `results` puts the value of `a`'s `return` there.
//! An alternative may have a `return` of its own (#409), which reads what
//! its own steps include; its action then has that value as the result.
//!
//! `not step a, b`, the lowered form of `instance fc = C steps …` (issue
//! #270), removes behaviors from the steps the same way without an including
//! behavior: they run only through `includes`.
use super::operators::Names;
use super::{
    Action, Alternative, Error, Expr, FairnessKind, Formula, Include, Int, Model, Nodes, Phase,
    rows, walk,
};
use crate::{Limit, Limits, UpdateBranch};
use std::collections::{BTreeMap, BTreeSet};

/// What the expansion removed and where each included update came from.
#[derive(Default)]
pub(super) struct Expansion {
    /// Behaviors that another behavior includes or that `not step` names;
    /// they are no longer steps.
    pub included: BTreeSet<String>,
    /// For each including behavior, the variables an included update
    /// assigns and the behaviors whose updates do.
    pub writers: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// The actions of each behavior with alternatives, in source order.
    pub alternatives: BTreeMap<String, Vec<String>>,
}

type Failure = (Error, Option<usize>);

/// An included behavior and the arguments it receives, in terms of the
/// parameters of the behavior that includes it.
type Inclusion = (String, BTreeMap<String, Expr>);

/// The includes and the alternatives of each behavior that has them.
#[derive(Clone, Copy)]
pub(super) struct Clauses<'a> {
    pub includes: &'a BTreeMap<String, Vec<Include>>,
    pub alternatives: &'a BTreeMap<String, Vec<Alternative>>,
}

impl<'a> Clauses<'a> {
    fn header(self, name: &str) -> &'a [Include] {
        self.includes.get(name).map_or(&[], Vec::as_slice)
    }
    fn alternatives(self, name: &str) -> &'a [Alternative] {
        self.alternatives.get(name).map_or(&[], Vec::as_slice)
    }
    /// The behaviors with clauses.
    fn behaviors(self) -> impl Iterator<Item = &'a String> {
        self.includes.keys().chain(self.alternatives.keys())
    }
    /// The includes that every step of a behavior has: those after its
    /// parameters, and those of an alternative that is the only one.
    fn in_every_step(self, name: &str) -> impl Iterator<Item = &'a Include> {
        let only = match self.alternatives(name) {
            [alternative] => alternative.includes.as_slice(),
            _ => &[],
        };
        self.header(name).iter().chain(only)
    }
    /// How the update and `return` of a behavior may read the result of each
    /// behavior it includes (#404).
    pub fn readings(self, name: &str) -> BTreeMap<String, Reading> {
        let mut readings = once_each(self.in_every_step(name));
        let alternatives = self.alternatives(name);
        if alternatives.len() > 1 {
            for include in alternatives.iter().flat_map(|one| &one.includes) {
                readings
                    .entry(include.behavior.clone())
                    .and_modify(|reading| {
                        if *reading == Reading::One {
                            *reading = Reading::Several;
                        }
                    })
                    .or_insert(Reading::Alternative);
            }
        }
        readings
    }
    /// The same for the `return` of each alternative (#409), whose steps
    /// include what every step of the behavior does and what it names.
    pub fn own_readings(self, name: &str) -> Vec<BTreeMap<String, Reading>> {
        let alternatives = self.alternatives(name);
        (alternatives.iter())
            .map(|alternative| {
                let mut readings = once_each(self.header(name).iter().chain(&alternative.includes));
                for include in alternatives.iter().flat_map(|one| &one.includes) {
                    readings
                        .entry(include.behavior.clone())
                        .or_insert(Reading::Another);
                }
                readings
            })
            .collect()
    }
}

/// The behaviors that one step includes, once or more often.
fn once_each<'a>(includes: impl Iterator<Item = &'a Include>) -> BTreeMap<String, Reading> {
    let mut readings = BTreeMap::new();
    for include in includes {
        readings
            .entry(include.behavior.clone())
            .and_modify(|reading| *reading = Reading::Several)
            .or_insert(Reading::One);
    }
    readings
}

/// The value of each `a.r` that a behavior may read, by behavior (#404).
pub(super) type Results = BTreeMap<String, BTreeMap<String, Expr>>;

/// Whether the update and `return` of a behavior may read the result of a
/// behavior it includes (#404).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    One,
    /// Included more than once: either result could be meant.
    Several,
    /// Included by one of several alternatives, which share the update and
    /// the `return` after them.
    Alternative,
    /// Included by another alternative than the one that reads it (#409).
    Another,
}

/// The behaviors that include others, each after those it includes. Every
/// include names a behavior that can be included, with its arguments.
struct Order<'a> {
    actions: BTreeMap<&'a str, &'a Action>,
    clauses: Clauses<'a>,
    visiting: Vec<&'a str>,
    done: Vec<&'a str>,
}

impl<'a> Order<'a> {
    fn of(actions: &'a [Action], clauses: Clauses<'a>) -> Result<Vec<&'a str>, Failure> {
        let mut order = Self {
            actions: (actions.iter())
                .map(|action| (action.name.as_str(), action))
                .collect(),
            clauses,
            visiting: Vec::new(),
            done: Vec::new(),
        };
        for name in clauses.behaviors() {
            order.visit(name)?;
        }
        Ok(order.done)
    }

    fn visit(&mut self, name: &'a str) -> Result<(), Failure> {
        let header = self.clauses.header(name);
        let alternatives = self.clauses.alternatives(name);
        if (header.is_empty() && alternatives.is_empty()) || self.done.contains(&name) {
            return Ok(());
        }
        self.visiting.push(name);
        for include in (header.iter()).chain(alternatives.iter().flat_map(|one| &one.includes)) {
            self.include(name, include)?;
        }
        self.visiting.pop();
        self.done.push(name);
        Ok(())
    }

    fn include(&mut self, name: &str, include: &'a Include) -> Result<(), Failure> {
        let at = |message: String| Err((Error::kind(message), Some(include.offset)));
        let target = include.behavior.as_str();
        let Some(included) = self.actions.get(target) else {
            return at(format!("{name} includes unknown behavior {target}"));
        };
        let params = included.params.len();
        if self.visiting.contains(&target) {
            return at(format!("{target} includes itself"));
        }
        if self.clauses.alternatives(target).len() > 1 {
            return at(format!(
                "{name} includes {target}, which has alternatives; include the behavior of one alternative"
            ));
        }
        self.visit(target)?;
        if params != include.arguments.len() {
            return at(format!(
                "{name}: {target} takes {params} argument{}, got {}",
                if params == 1 { "" } else { "s" },
                include.arguments.len()
            ));
        }
        Ok(())
    }
}

impl Alternative {
    /// Gives its action the value it returns itself (#409).
    fn return_in(&self, action: &mut Action) {
        if let (Some(result), Some(value)) = (&mut action.result, &self.returned) {
            result.value.clone_from(value);
        }
    }

    /// The values that its own update assigns (#413).
    fn updates(&self) -> impl Iterator<Item = &Expr> {
        let own = self.update.iter().flat_map(|update| &update.assignments);
        own.map(|(_, value)| value)
    }
}

/// The arguments of an include by the parameter each stands for.
fn arguments(target: &Action, include: &Include) -> BTreeMap<String, Expr> {
    (target.params.iter())
        .map(|(param, _)| param.clone())
        .zip(include.arguments.iter().cloned())
        .collect()
}

/// New names for the binders of `inside` that have a name in `taken`, so
/// that no binder stands inside another of the same name, which a model
/// read back from the IR may not have, and none captures a name of the
/// expression put inside it.
fn apart(inside: &Names, taken: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut fresh = (0..)
        .map(|index| format!("_rmodel_bound_{index}"))
        .filter(|name| {
            !taken.contains(name) && !inside.binders.contains(name) && !inside.free.contains(name)
        });
    inside
        .binders
        .intersection(taken)
        .map(|name| (name.clone(), fresh.next().expect("infinitely many names")))
        .collect()
}

/// Whether `value` is one of `known`, whatever names its binders have: an
/// expansion renames those that would meet another (#412).
pub(super) fn holds(known: &[Expr], value: &Expr) -> bool {
    if known.contains(value) {
        return true;
    }
    let kind = std::mem::discriminant(value);
    let mut alike = (known.iter())
        .filter(|other| std::mem::discriminant(*other) == kind)
        .peekable();
    if alike.peek().is_none() {
        return false;
    }
    let names = Names::of(value);
    if names.order.is_empty() {
        return false;
    }
    let nothing = BTreeMap::new();
    alike.any(|other| {
        let others = Names::of(other);
        others.order.len() == names.order.len() && others.free == names.free && {
            let binders = (others.order.into_iter())
                .zip(names.order.iter().cloned())
                .collect();
            let rename = Rename {
                binders: &binders,
                ..Rename::of(&nothing)
            };
            rename.copy(other) == *value
        }
    })
}

/// The places of the behaviors, each after those it includes, whose guards
/// are known when it is checked (#412), and else as declared. An include
/// that cannot be expanded is reported by `results`, after the types.
pub(super) fn included_first(actions: &[Action], clauses: Clauses) -> Vec<usize> {
    fn visit(
        place: usize,
        actions: &[Action],
        clauses: Clauses,
        places: &BTreeMap<&str, usize>,
        seen: &mut BTreeSet<usize>,
        order: &mut Vec<usize>,
    ) {
        if !seen.insert(place) {
            return;
        }
        let name = &actions[place].name;
        let named = clauses.alternatives(name).iter().map(|one| &one.includes);
        for include in clauses.header(name).iter().chain(named.flatten()) {
            if let Some(&target) = places.get(include.behavior.as_str()) {
                visit(target, actions, clauses, places, seen, order);
            }
        }
        order.push(place);
    }
    let places = (actions.iter().enumerate())
        .map(|(place, action)| (action.name.as_str(), place))
        .collect();
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    for place in 0..actions.len() {
        visit(place, actions, clauses, &places, &mut seen, &mut order);
    }
    order
}

/// `conditions`, those of `target` that may show a value, with the arguments
/// that `include` gives it. Each level may double them, so past the size of
/// a declaration the rest are left out.
pub(super) fn conditions(
    target: &Action,
    include: &Include,
    conditions: &[Formula],
    limits: &Limits,
) -> Vec<Formula> {
    let substitution = arguments(target, include);
    let mut taken = BTreeSet::new();
    for argument in substitution.values() {
        let names = Names::of(argument);
        taken.extend(names.free);
        taken.extend(names.binders);
    }
    let mut inside = Names::default();
    for condition in conditions {
        inside.read_formula(condition);
    }
    let rename = Rename {
        binders: &apart(&inside, &taken),
        ..Rename::of(&substitution)
    };
    let mut nodes = Nodes::of(limits);
    let mut placed: Vec<Formula> = Vec::new();
    for condition in conditions {
        let mut condition = condition.clone();
        let fits = rename.formula(&mut condition).is_ok()
            && super::inspect_formula(&condition, &mut nodes, 0, &mut BTreeSet::new()).is_ok();
        if nodes.used > limits.get(Limit::Nodes) {
            break;
        }
        if fits && !placed.contains(&condition) {
            placed.push(condition);
        }
    }
    placed
}

/// Puts the value of each result that a `return` reads as `a.r` in its place
/// (#404), and gives those that an update may read. An alternative may
/// return a value of its own (#409).
pub(super) fn results(
    actions: &mut [Action],
    includes: &BTreeMap<String, Vec<Include>>,
    alternatives: &mut BTreeMap<String, Vec<Alternative>>,
    limits: &Limits,
) -> Result<Results, Failure> {
    let mut results = Results::new();
    let clauses = Clauses {
        includes,
        alternatives,
    };
    let order: Vec<String> = Order::of(actions, clauses)?
        .into_iter()
        .map(str::to_owned)
        .collect();
    let places: BTreeMap<String, usize> = (actions.iter().enumerate())
        .map(|(place, action)| (action.name.clone(), place))
        .collect();
    let too_large = |name: &str, offset| {
        let reason = "reading included results exceeds the declaration size limit";
        let message = format!("{name}: {reason}{}", limits.allowing_more(Limit::Nodes));
        move |_| (Error::kind(message), offset)
    };
    for name in order {
        let clauses = Clauses {
            includes,
            alternatives,
        };
        let own = &actions[places[&name]];
        let mut around = Names::default();
        for (_, value) in &own.assignments {
            around.read(value);
        }
        if let Some(result) = &own.result {
            around.read(&result.value);
        }
        for alternative in clauses.alternatives(&name) {
            for value in alternative.returned.iter().chain(alternative.updates()) {
                around.read(value);
            }
        }
        let included = |includes: &mut dyn Iterator<Item = &Include>| -> BTreeMap<String, Expr> {
            includes
                .filter_map(|include| {
                    let target = &actions[places[&include.behavior]];
                    result_of(own, &around, include, target)
                })
                .collect()
        };
        let shared = included(&mut clauses.in_every_step(&name));
        // The results that each alternative has, and what it returns itself.
        let mut each = Vec::new();
        for alternative in clauses.alternatives(&name) {
            let own = included(&mut clauses.header(&name).iter().chain(&alternative.includes));
            let value = (alternative.returned.as_ref()).map(|value| Rename::of(&own).copy(value));
            if let Some(value) = &value {
                // A value that reads a result twice doubles at each level.
                super::inspect_expression(value, &mut Nodes::of(limits), 0, &mut BTreeSet::new())
                    .map_err(too_large(&name, Some(alternative.return_offset)))?;
            }
            each.push((own, value));
        }
        if let Some(result) = &mut actions[places[&name]].result {
            if let Some((_, Some(first))) = each.first() {
                result.value.clone_from(first);
            } else {
                result.value = Rename::of(&shared).copy(&result.value);
                super::inspect_expression(
                    &result.value,
                    &mut Nodes::of(limits),
                    0,
                    &mut BTreeSet::new(),
                )
                .map_err(too_large(&name, None))?;
            }
        }
        let own = alternatives.get_mut(&name).into_iter().flatten();
        for (alternative, (results, value)) in own.zip(each) {
            alternative.results = results;
            alternative.returned = value;
        }
        results.insert(name, shared);
    }
    Ok(results)
}

/// The result `a.r` that `include` gives to a step of `own`, whose own values
/// have the names `around`, with its value.
fn result_of(
    own: &Action,
    around: &Names,
    include: &Include,
    target: &Action,
) -> Option<(String, Expr)> {
    let result = target.result.as_ref()?;
    // An argument and a result may stand inside a binder of this behavior,
    // and an argument inside one of the result.
    let nothing = BTreeMap::new();
    let mut substitution = arguments(target, include);
    let mut taken = around.binders.clone();
    taken.extend(own.params.iter().map(|(param, _)| param.clone()));
    for argument in substitution.values_mut() {
        let rename = Rename {
            binders: &apart(&Names::of(argument), &around.binders),
            ..Rename::of(&nothing)
        };
        *argument = rename.copy(argument);
        let names = Names::of(argument);
        taken.extend(names.free);
        taken.extend(names.binders);
    }
    let rename = Rename {
        binders: &apart(&Names::of(&result.value), &taken),
        ..Rename::of(&substitution)
    };
    let name = format!("{}.{}", target.name, result.name);
    Some((name, rename.copy(&result.value)))
}

#[derive(Clone)]
struct Expanded {
    action: Action,
    writers: BTreeMap<String, BTreeSet<String>>,
    branches: Vec<UpdateBranch>,
    /// The relations of which it assigns rows and nothing else (#416).
    rows: BTreeSet<String>,
    /// Every behavior this one includes, directly or through another, with
    /// the arguments it receives in terms of this behavior's parameters
    /// (#311): one entry per include.
    contains: Vec<Inclusion>,
}

struct Expander<'a> {
    originals: BTreeMap<String, &'a Action>,
    clauses: Clauses<'a>,
    results: &'a Results,
    /// The guard bindings of each behavior (#282), which an included
    /// behavior may not bind.
    guard_names: &'a BTreeMap<String, Vec<String>>,
    branches: &'a BTreeMap<String, Vec<UpdateBranch>>,
    /// What the bindings of each shared update read as `x'` (#417).
    primed: &'a BTreeMap<String, super::PrimedBindings>,
    /// The relations of which each shared update changes rows (#416).
    rows: &'a BTreeMap<String, BTreeSet<String>>,
    /// Those in which two values for one key break the declaration, so that
    /// several parts of a step may each change a row.
    one_per_key: BTreeSet<&'a str>,
    model: &'a Model,
    done: BTreeMap<String, Expanded>,
    split: BTreeMap<String, Vec<Expanded>>,
}

/// `value` with the results it reads as `a.r` in their places (#404), and
/// their names.
pub(super) fn with_results(value: &Expr, results: &BTreeMap<String, Expr>) -> (Expr, Vec<String>) {
    let free = Names::of(value).free;
    let read = (results.keys())
        .filter(|name| free.contains(*name))
        .cloned()
        .collect();
    (Rename::of(results).copy(value), read)
}

/// Expands the includes that `results` checked while the model was type
/// checked.
pub(super) fn expand(
    model: &mut Model,
    clauses: Clauses,
    results: &Results,
    not_steps: &[(String, usize)],
    locations: &mut super::Locations,
) -> Result<Expansion, Failure> {
    let super::Locations {
        guard_names,
        update_branches,
        primed,
        rows,
        named: declared,
        ..
    } = locations;
    for (name, primed) in &*primed {
        // `finish` finds the others.
        if clauses.header(name).is_empty()
            && clauses.alternatives(name).is_empty()
            && let Some((var, offset)) = primed.first()
        {
            return Err((Error::kind(unassigned(name, var)), Some(*offset)));
        }
    }
    let Clauses {
        includes,
        alternatives,
    } = clauses;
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
        clauses,
        results,
        guard_names,
        branches: update_branches,
        primed,
        rows,
        one_per_key: (snapshot.relations.iter())
            .filter(|relation| super::one_per_key(&relation.shape))
            .map(|relation| relation.name.as_str())
            .collect(),
        model: &snapshot,
        done: BTreeMap::new(),
        split: BTreeMap::new(),
    };
    for name in clauses.behaviors() {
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
        let read: BTreeSet<String> = (check.formulas.iter())
            .flat_map(|formula| Names::of_formula(formula).free)
            .collect();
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
        // The step has a result of its own, or none: what the included
        // behavior returned is no result of the checked model.
        check.named = None;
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
        let own = self.originals[name];
        let mut shared = Expanded {
            action: Action {
                name: own.name.clone(),
                behavior: own.name.clone(),
                params: own.params.clone(),
                domains: own.domains.clone(),
                guards: Vec::new(),
                assignments: Vec::new(),
                named: BTreeMap::new(),
                result: own.result.clone(),
            },
            writers: BTreeMap::new(),
            branches: Vec::new(),
            rows: BTreeSet::new(),
            contains: Vec::new(),
        };
        for include in self.clauses.header(name) {
            self.include(name, include, &mut shared)?;
        }
        shared.action.guards.extend(own.guards.iter().cloned());
        let alternatives = self.clauses.alternatives(name);
        if alternatives.is_empty() {
            let offset = (self.clauses.header(name).first()).map(|include| include.offset);
            let expanded = self.finish(name, own, None, shared, offset)?;
            self.done.insert(name.to_owned(), expanded);
            return Ok(());
        }
        if let [alternative] = alternatives {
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
            let offset = Some(alternative.offset);
            let mut expanded = self.finish(name, own, Some(alternative), expanded, offset)?;
            alternative.return_in(&mut expanded.action);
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
            let offset = Some(alternative.offset);
            let mut expanded = self.finish(name, own, Some(alternative), expanded, offset)?;
            alternative.return_in(&mut expanded.action);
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
        self.split.insert(name.to_owned(), list);
        Ok(())
    }

    /// Appends the update and branches of an alternative (#413), and those of
    /// the behavior, after the included ones.
    fn finish(
        &self,
        name: &str,
        own: &Action,
        alternative: Option<&Alternative>,
        mut expanded: Expanded,
        offset: Option<usize>,
    ) -> Result<Expanded, Failure> {
        let nothing = BTreeMap::new();
        let after: BTreeSet<String> = (expanded.action.assignments.iter())
            .map(|(var, _)| var.clone())
            .collect();
        let apart = alternative.and_then(|one| Some((one.update.as_ref()?, &one.results)));
        let primed = (apart.iter().flat_map(|(update, _)| &update.primed))
            .chain(self.primed.get(name).into_iter().flatten());
        for (var, offset) in primed {
            if !after.contains(var) {
                return Err((Error::kind(unassigned(name, var)), Some(*offset)));
            }
        }
        let (no_rows, no_branches) = (BTreeSet::new(), Vec::new());
        let own = Written {
            assignments: &own.assignments,
            results: self.results.get(name).unwrap_or(&nothing),
            branches: self.branches.get(name).unwrap_or(&no_branches),
            rows: self.rows.get(name).unwrap_or(&no_rows),
            offset,
        };
        let updates: Vec<Written> = (apart.iter())
            .map(|(update, results)| Written {
                assignments: &update.assignments,
                results,
                branches: &update.branches,
                rows: &update.rows,
                offset: Some(update.offset),
            })
            .chain([own])
            .collect();
        let assigned: BTreeSet<&String> = (updates.iter())
            .flat_map(|update| update.assignments.iter().map(|(var, _)| var))
            .collect();
        for update in updates {
            let Written {
                assignments,
                results,
                rows,
                offset,
                ..
            } = update;
            let mut branches = update.branches.clone();
            for (var, value) in assignments {
                let mut read = BTreeMap::new();
                let free = Names::of(value).free;
                for (result, value) in results.iter().filter(|(result, _)| free.contains(*result)) {
                    let value = result_in_update(value, &after, &assigned).map_err(|state| {
                        (
                            Error::kind(format!(
                                "{name}: {var} reads {result}, which reads {state} after the step, but {name} assigns {state} in the same step"
                            )),
                            offset,
                        )
                    })?;
                    read.insert(result.clone(), value);
                }
                let value = Rename::of(&read).copy(value);
                let primes = primes(&value);
                if let Some(read) = primes.difference(&after).next() {
                    return Err((Error::kind(unassigned(name, read)), offset));
                }
                let part = Part {
                    var,
                    value,
                    only_rows: rows.contains(var),
                };
                self.assign(part, &mut branches, &mut expanded)
                    .map_err(|refused| {
                        let (both, offset) = match apart {
                            Some((update, _)) if !after.contains(var) => (
                                ", in an alternative and in the update after the alternatives",
                                Some(update.offset),
                            ),
                            _ => ("", offset),
                        };
                        (Error::kind(refused.message(name, var, both)), offset)
                    })?;
                // A row beside those of an included behavior.
                if let Some(writers) = expanded.writers.get_mut(var) {
                    writers.insert(name.to_owned());
                }
            }
            join_branches(&mut expanded.branches, branches);
        }
        put_assigned(&mut expanded.action, Nodes::of(&self.model.limits))
            .map_err(|error| (error, offset))?;
        expanded.branches.sort_by_key(|branch| branch.offset);
        Ok(expanded)
    }

    /// Adds an assignment, which may read `x'`, to what a step does so far.
    /// `branches` are those of the update that made it.
    fn assign(
        &self,
        part: Part,
        branches: &mut [UpdateBranch],
        into: &mut Expanded,
    ) -> Result<(), Refused> {
        let Part {
            var,
            mut value,
            only_rows,
        } = part;
        let action = &mut into.action;
        match (action.assignments.iter()).position(|(other, _)| other == var) {
            None => {
                action.assignments.push((var.clone(), value.clone()));
                if only_rows {
                    into.rows.insert(var.clone());
                }
            }
            Some(at) => {
                let both = [into.rows.contains(var), only_rows];
                if both != [true, true] || !self.one_per_key.contains(var.as_str()) {
                    return Err(Refused::Twice(both));
                }
                // It holds each `x'` until `finish` puts the values there.
                let before = std::mem::replace(&mut action.assignments[at].1, Expr::None);
                let key_union = rows::key_union(self.model, var);
                let combined = rows::Combined::new(var, [before, value], key_union);
                super::inspect_expression(
                    &combined.value,
                    &mut Nodes::of(&self.model.limits),
                    0,
                    &mut BTreeSet::new(),
                )
                .map_err(|_| Refused::Size(self.model.limits.allowing_more(Limit::Nodes)))?;
                for branch in &mut into.branches {
                    combined.move_branch(0, branch);
                }
                for branch in branches {
                    combined.move_branch(1, branch);
                }
                value = combined.value;
                action.assignments[at].1.clone_from(&value);
            }
        }
        if !primes(&value).is_empty() {
            action.named.insert(var.clone(), value);
        }
        Ok(())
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
        self.expand(target)?;
        let included = &self.done[target];
        let substitution = arguments(&included.action, include);
        // A name the included behavior binds may be neither a parameter of
        // the including one nor read by an argument: it would capture it.
        let mut reserved: BTreeMap<String, String> = BTreeMap::new();
        let mut taken = BTreeSet::new();
        for (index, argument) in include.arguments.iter().enumerate() {
            let names = Names::of(argument);
            for free in names.free {
                reserved.insert(free, format!("which argument {} reads", index + 1));
            }
            taken.extend(names.binders);
        }
        let mut inside = Names::default();
        for guard in &included.action.guards {
            inside.read_formula(guard);
        }
        let written = |var: &String, value| included.action.named.get(var).unwrap_or(value);
        for (var, value) in &included.action.assignments {
            inside.read(written(var, value));
        }
        for binding in self.guard_names.get(name).into_iter().flatten() {
            reserved.insert(binding.clone(), format!("a binding of {name}'s guard"));
        }
        for (param, _) in &self.originals[name].params {
            reserved.insert(param.clone(), format!("a parameter of {name}"));
        }
        let rename = Rename {
            reserved: &reserved,
            binders: &apart(&inside, &taken),
            ..Rename::of(&substitution)
        };
        let bound = |capture: Capture| match capture {
            Capture::Binder(binder, reason) => at(format!(
                "{name}: {target} binds {binder}, {reason}; rename one"
            )),
            Capture::Unassigned(var) => at(unassigned(name, &var)),
        };
        // An argument that reads its parameter twice doubles at each level
        // of includes, so the source size does not bound the result.
        let mut nodes = Nodes::of(&self.model.limits);
        let mut names = BTreeSet::new();
        let limit = |_| {
            at(format!(
                "{name}: including {target} exceeds the declaration size limit{}",
                self.model.limits.allowing_more(Limit::Nodes)
            ))
        };
        for guard in &included.action.guards {
            let mut guard = guard.clone();
            rename.formula(&mut guard).map_err(bound)?;
            super::inspect_formula(&guard, &mut nodes, 0, &mut names).map_err(limit)?;
            into.action.guards.push(guard);
        }
        let mut branches = included.branches.clone();
        for (var, value) in &included.action.assignments {
            let mut value = written(var, value).clone();
            rename.expr(&mut value).map_err(bound)?;
            super::inspect_expression(&value, &mut nodes, 0, &mut names).map_err(limit)?;
            let part = Part {
                var,
                value,
                only_rows: included.rows.contains(var),
            };
            self.assign(part, &mut branches, into)
                .map_err(|refused| at(refused.message(name, var, "")))?;
            let writers = (included.writers.get(var).cloned())
                .unwrap_or_else(|| BTreeSet::from([target.to_owned()]));
            (into.writers.entry(var.clone()).or_default()).extend(writers);
        }
        join_branches(&mut into.branches, branches);
        let compose = Rename::of(&substitution);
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

/// An update of a behavior, its own or that of one alternative, as the parts
/// of the source it comes from hold it.
struct Written<'a> {
    assignments: &'a [(String, Expr)],
    /// The results of included behaviors that it may read.
    results: &'a BTreeMap<String, Expr>,
    branches: &'a Vec<UpdateBranch>,
    /// The relations of which it changes rows.
    rows: &'a BTreeSet<String>,
    /// Where its errors are.
    offset: Option<usize>,
}

/// One assignment of an update that joins a step.
struct Part<'a> {
    var: &'a String,
    value: Expr,
    /// Whether it changes rows of `var` and nothing else.
    only_rows: bool,
}

/// Why an assignment cannot join the one a step already has.
enum Refused {
    /// Whether the one there and the other are of rows.
    Twice([bool; 2]),
    /// With the end of the refusal: the limit to raise.
    Size(String),
}

impl Refused {
    /// `both` says where the two are.
    fn message(&self, name: &str, var: &str, both: &str) -> String {
        match self {
            Self::Twice(rows) => {
                format!(
                    "{name}: {var} assigned twice{both}{}",
                    rows::uncombined(*rows)
                )
            }
            Self::Size(more) => format!(
                "{name}: the rows of {var} that the step changes exceed the declaration size limit{more}"
            ),
        }
    }
}

/// Adds the branches of an update to those of a step. One conditional of the
/// source is one branch: a binding of the guard that two updates read, or an
/// update that the step includes twice (#416).
fn join_branches(branches: &mut Vec<UpdateBranch>, others: Vec<UpdateBranch>) {
    for branch in others {
        match (branches.iter_mut()).find(|other| other.offset == branch.offset) {
            Some(other) => other.sites.extend(branch.sites),
            None => branches.push(branch),
        }
    }
}

/// Puts arguments in place of parameters. A name that the included behavior
/// binds may not be a parameter of the including one: the two would meet in
/// one behavior.
struct Rename<'a> {
    substitution: &'a BTreeMap<String, Expr>,
    /// Names a binder may not take, with the reason.
    reserved: &'a BTreeMap<String, String>,
    /// Binders that take another name, and it. No name outside their scopes
    /// is one of them, as no binder shadows another name.
    binders: &'a BTreeMap<String, String>,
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

/// No names.
static NONE: BTreeMap<String, String> = BTreeMap::new();

impl<'a> Rename<'a> {
    fn of(substitution: &'a BTreeMap<String, Expr>) -> Self {
        Self {
            substitution,
            reserved: &NONE,
            binders: &NONE,
            after: None,
        }
    }

    /// `expr` on a copy, where nothing can fail: no name is reserved, and
    /// every `x'` stays or has a value.
    fn copy(&self, value: &Expr) -> Expr {
        let mut value = value.clone();
        match self.expr(&mut value) {
            Ok(()) => value,
            Err(_) => unreachable!("no reserved name and no x' without a value"),
        }
    }

    fn binder(&self, name: &mut String) -> Result<(), Capture> {
        if let Some(reason) = self.reserved.get(name) {
            return Err(Capture::Binder(name.clone(), reason.clone()));
        }
        if let Some(fresh) = self.binders.get(name) {
            name.clone_from(fresh);
        }
        Ok(())
    }

    fn formula(&self, formula: &mut Formula) -> Result<(), Capture> {
        match formula {
            Formula::BesideConnective(comparison, _) => self.formula(comparison),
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
                if let Some(fresh) = self.binders.get(name) {
                    name.clone_from(fresh);
                } else if let Some(value) = self.substitution.get(name) {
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
                self.binder(&mut fold.element)?;
                self.binder(&mut fold.accumulator)?;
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

/// The variables that a value reads as `x'`.
pub(super) fn primes(value: &Expr) -> BTreeSet<String> {
    let mut read = BTreeSet::new();
    walk::expressions(&mut value.clone(), &mut |expression| {
        if let Expr::At(Phase::After, inner) = expression
            && let Expr::Name(var) = inner.as_ref()
        {
            read.insert(var.clone());
        }
        true
    });
    read
}

/// The value of a result in an update (#404): `x'` in it is what the included
/// updates assign to `x`, those in `after`, and the value it has where no
/// update assigns it. The error is a variable that the including behavior
/// assigns itself.
fn result_in_update(
    value: &Expr,
    after: &BTreeSet<String>,
    assigned: &BTreeSet<&String>,
) -> Result<Expr, String> {
    let mut values = BTreeMap::new();
    for var in primes(value) {
        let now = Expr::Name(var.clone());
        let read = if after.contains(&var) {
            Expr::At(Phase::After, Box::new(now))
        } else if assigned.contains(&var) {
            return Err(var);
        } else {
            now
        };
        values.insert(var, read);
    }
    let nothing = BTreeMap::new();
    let rename = Rename {
        after: Some(&values),
        ..Rename::of(&nothing)
    };
    Ok(rename.copy(value))
}

/// `named` with the value of `x` in the place of each `x'` that has one.
fn put_values(named: &Expr, values: &BTreeMap<String, Expr>) -> Expr {
    let nothing = BTreeMap::new();
    let around = Names::of(named).binders;
    let after: BTreeMap<String, Expr> = (primes(named).into_iter())
        .map(|var| {
            let value = match values.get(&var) {
                Some(value) => {
                    let rename = Rename {
                        binders: &apart(&Names::of(value), &around),
                        ..Rename::of(&nothing)
                    };
                    rename.copy(value)
                }
                None => Expr::At(Phase::After, Box::new(Expr::Name(var.clone()))),
            };
            (var, value)
        })
        .collect();
    let rename = Rename {
        after: Some(&after),
        ..Rename::of(&nothing)
    };
    rename.copy(named)
}

impl Action {
    /// Drops the update of `var`. The other updates keep their values, those
    /// that read `x'` of the variable included (#410).
    pub fn drop_update(&mut self, var: &str) {
        let Some(at) = self.assignments.iter().position(|(other, _)| other == var) else {
            return;
        };
        let dropped = BTreeMap::from([self.assignments.remove(at)]);
        self.named.remove(var);
        self.named.retain(|_, value| {
            *value = put_values(value, &dropped);
            !primes(value).is_empty()
        });
    }
}

impl Action {
    /// How many rows of `var` the update changes in one step at most, where
    /// it assigns rows (`r[k] = e`) and nothing else (#422).
    pub fn updated_rows(&self, var: &str) -> usize {
        (self.assignments.iter())
            .find(|(other, _)| other == var)
            .and_then(|(_, value)| rows::changed(var, value))
            .unwrap_or(0)
    }

    /// Leaves out one of the `updated_rows` of `var`, by its position. Those
    /// in the arms of a conditional are numbered in each arm. An update that
    /// reads `x'` of the variable reads the rows that are left, as if the
    /// source did not assign the row.
    pub fn drop_updated_row(&mut self, var: &str, row: usize) {
        if let Some(value) = self.named.get_mut(var) {
            *value = rows::without(var, value, row);
            if primes(value).is_empty() {
                let value = self.named.remove(var).expect("a named value");
                self.assign(var, value);
            }
        } else if let Some((_, value)) = self.assignments.iter().find(|(other, _)| other == var) {
            self.assign(var, rows::without(var, value, row));
        }
        put_assigned(self, Nodes::unlimited()).expect("the update was checked before");
    }

    fn assign(&mut self, var: &str, value: Expr) {
        let assignment = self.assignments.iter_mut().find(|(other, _)| other == var);
        assignment.expect("an assigned variable").1 = value;
    }
}

/// Assigns each value of `action.named` with what the step assigns to `x` in
/// the place of `x'` (#312). An expansion always can; a model built outside
/// the parser may name a value that the step does not assign.
pub(super) fn put_assigned(action: &mut Action, mut nodes: Nodes) -> Result<(), Error> {
    let name = &action.name;
    let mut waiting: BTreeMap<&String, BTreeSet<String>> = (action.named.iter())
        .map(|(var, value)| (var, primes(value)))
        .collect();
    let assigned: BTreeSet<&String> = action.assignments.iter().map(|(var, _)| var).collect();
    if let Some(var) = waiting.keys().find(|var| !assigned.contains(*var)) {
        return Err(Error::kind(format!(
            "{name}: {var} has a named value, but {name} does not assign {var}"
        )));
    }
    for (var, read) in &waiting {
        if let Some(read) = read.iter().find(|read| !assigned.contains(read)) {
            return Err(Error::kind(format!(
                "{name}: {var} reads {read}', but {name} does not assign {read}"
            )));
        }
    }
    let mut values: BTreeMap<String, Expr> = (action.assignments.iter())
        .filter(|(var, _)| !waiting.contains_key(var))
        .cloned()
        .collect();
    // Each `x'` copies a value, so the size of the named ones does not bound
    // the result.
    while !waiting.is_empty() {
        let ready = (waiting.iter())
            .find(|(_, read)| read.iter().all(|read| values.contains_key(read)))
            .map(|(var, _)| *var);
        let Some(var) = ready else {
            let left: Vec<&str> = waiting.keys().map(|var| var.as_str()).collect();
            let reads = match left.as_slice() {
                [var] => format!(
                    "reads its own value after the step; {var} without ' is the value before it"
                ),
                _ => "read each other's value after the step".into(),
            };
            return Err(Error::kind(format!(
                "{name}: {} {reads}",
                left.join(" and ")
            )));
        };
        waiting.remove(var);
        let value = put_values(&action.named[var], &values);
        super::inspect_expression(&value, &mut nodes, 0, &mut BTreeSet::new()).map_err(|_| {
            Error::kind(format!(
                "{name}: reading included values with x' exceeds the declaration size limit{}",
                nodes.more()
            ))
        })?;
        values.insert(var.clone(), value);
    }
    for (var, value) in &mut action.assignments {
        if let Some(put) = values
            .remove(var)
            .filter(|_| action.named.contains_key(var))
        {
            *value = put;
        }
    }
    Ok(())
}

fn unassigned(behavior: &str, var: &str) -> String {
    format!("{behavior}: {var}' reads {var} after the step, but no included behavior assigns it")
}

/// `x'` left in a behavior that includes nothing (#312): only `finish`
/// replaces it, with the value an included update assigns.
/// The error names the behavior, to locate it.
pub(super) fn reject_primes(model: &Model) -> Result<(), (Error, String)> {
    let none = BTreeMap::new();
    let rename = Rename {
        after: Some(&none),
        ..Rename::of(&none)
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
