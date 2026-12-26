//! Conformance of an implementation to a model (plan 0102). The model's
//! reference semantics is the oracle: for every configuration, the
//! implementation's initial state must be an initial state of the model,
//! and along every reachable state each action instance must be accepted
//! exactly when its guards hold and lead to the model's next state. The
//! implementation is reached through a `Driver` speaking the JSON form of
//! `idealis_model::bindings`; each answer is first checked against the model's
//! JSON Schema.
mod boundaries;
mod branch_map;
pub mod external;
pub mod itf;
mod refine;
pub use refine::{RefineFailure, RefineReport, RefineStatus, STUTTER, refines};
mod sat;
pub use sat::{sat_lasso, sat_trace};
mod temporal;
pub(crate) use temporal::rprob_temporal_answer;
mod validation;
pub use boundaries::{
    boundary_cases, boundary_go, boundary_typescript, data_boundary_cases, data_boundary_typescript,
};
pub use branch_map::{BranchMap, generate as generate_branch_map};
pub use validation::{Session, ValidationError, Validator};

use idealis_model::reference::{Data, Machine, Next, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, VecDeque};

/// The model's next state and the result of a step that leads there.
type Outcome = (Next, Option<Value>);

/// An implementation, in the JSON form of the bindings.
pub trait Driver {
    /// Starts a fresh instance with a configuration; returns its state.
    fn reset(&mut self, config: &Value) -> Result<Value, String>;
    /// Applies a command; returns whether it was accepted, and the state.
    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String>;
    /// Applies a command and answers with its result too (#395). A driver
    /// of a model whose behaviors have results implements this; the
    /// default answers without one, which `conform` reports as an error
    /// where the model has a result.
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        let (accepted, state) = self.apply(command)?;
        Ok(Reply {
            accepted,
            state,
            result: None,
        })
    }
}

/// A driver's answer to a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub accepted: bool,
    pub state: Value,
    /// What the behavior returned (#395), in the JSON form of a state
    /// variable of its type. A refused command needs none.
    pub result: Option<Value>,
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Configurations to check; more make the result `bounded`.
    pub configurations: usize,
    /// Driver calls in all.
    pub calls: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            configurations: usize::MAX,
            calls: 10_000_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Every configuration and every reachable state agree.
    Matched,
    /// Agreement on the configurations checked, but not all of them.
    Bounded,
    /// The implementation answers differently from the model.
    Mismatch,
    /// The implementation's answer does not fit the model's JSON form.
    Invalid,
    /// No configuration has an initial state: nothing was checked.
    Empty,
    /// The call budget ran out.
    Unknown,
    /// The model cannot be driven, or the driver failed.
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct Failure {
    pub config: Value,
    /// Accepted commands from the initial state, then the failing one.
    pub path: Vec<Value>,
    pub expected: Value,
    pub actual: Value,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub status: Status,
    pub configurations: usize,
    pub states: usize,
    pub transitions: usize,
    pub calls: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Report {
    /// A check that could not start: nothing was compared (#315).
    pub fn error(detail: impl Into<String>) -> Self {
        Self {
            status: Status::Error,
            configurations: 0,
            states: 0,
            transitions: 0,
            calls: 0,
            failure: None,
            detail: Some(detail.into()),
        }
    }
}

/// A value of the model in the JSON form.
fn element(data: &Data) -> Value {
    match data {
        // Bool's atoms are the only ones named true and false (keywords).
        Data::Atom(name) if name == "true" => Value::Bool(true),
        Data::Atom(name) if name == "false" => Value::Bool(false),
        Data::Atom(name) => Value::String(name.clone()),
        Data::Int(value) => Value::from(*value),
        Data::Sequence(items) => {
            serde_json::json!({"$sequence": items.iter().map(element).collect::<Vec<_>>()})
        }
        Data::Variant(tag, value) => match value {
            Some(value) => serde_json::json!({"tag": tag, "value": element(value)}),
            None => serde_json::json!({"tag": tag}),
        },
        Data::Record(_, fields) => Value::Object(
            fields
                .iter()
                .map(|(field, value)| (field.clone(), element(value)))
                .collect(),
        ),
    }
}

fn key(data: &Data) -> String {
    idealis_model::bindings::key(data)
}

fn held(mult: idealis_model::Mult, elements: Vec<Value>) -> Value {
    match mult {
        idealis_model::Mult::Set | idealis_model::Mult::Some => sorted_set(elements),
        // A broken multiplicity shows as an array, which the schema rejects
        // for an implementation but the model may reach.
        idealis_model::Mult::Lone | idealis_model::Mult::One if elements.len() > 1 => {
            sorted_set(elements)
        }
        idealis_model::Mult::Lone | idealis_model::Mult::One => {
            elements.into_iter().next().unwrap_or(Value::Null)
        }
    }
}

/// Relations' tuples in the JSON form of the bindings.
fn relations(model: &idealis_model::Model, data: Vec<(String, Vec<Vec<Data>>)>) -> Value {
    Value::Object(
        data.into_iter()
            .map(|(name, tuples)| {
                let value = relation_value(model, &name, &tuples);
                (name, value)
            })
            .collect(),
    )
}

fn relation_value(model: &idealis_model::Model, name: &str, tuples: &[Vec<Data>]) -> Value {
    let relation = model.relation(name).expect("a relation of the model");
    match &relation.shape {
        idealis_model::Shape::Unary { mult, .. } => {
            held(*mult, tuples.iter().map(|t| element(&t[0])).collect())
        }
        idealis_model::Shape::Binary { from, mult, .. } => {
            let mut map = Map::new();
            for atom in idealis_model::bindings::keys(model, from) {
                let elements = tuples
                    .iter()
                    .filter(|t| key(&t[0]) == atom)
                    .map(|t| element(&t[1]))
                    .collect();
                map.insert(atom, held(*mult, elements));
            }
            Value::Object(map)
        }
    }
}

/// The values of an action's result in the JSON form of the bindings.
fn result_value(model: &idealis_model::Model, action: &str, values: &[Data]) -> Value {
    let action = model.actions.iter().find(|a| a.name == action);
    let result = action.and_then(|action| action.result.as_ref());
    let idealis_model::Shape::Unary { mult, .. } = &result.expect("a result").shape else {
        unreachable!("a result is unary")
    };
    held(*mult, values.iter().map(element).collect())
}

/// The action of a command that has a result, with the name of the result
/// as the source writes it.
fn result_of<'m>(model: &'m idealis_model::Model, command: &Value) -> Option<(&'m str, &'m str)> {
    let kind = command["kind"].as_str()?;
    let action = model.actions.iter().find(|action| action.name == kind)?;
    let name = &action.result.as_ref()?.name;
    Some((&action.name, model.written_parameter(&action.name, name)))
}

/// The one value expected, or the values any of which would do.
fn any_of(expected: Vec<Value>) -> Value {
    match <[Value; 1]>::try_from(expected) {
        Ok([one]) => one,
        Err(many) => serde_json::json!({ "anyOf": many }),
    }
}

fn sorted_set(mut items: Vec<Value>) -> Value {
    items.sort_by_key(Value::to_string);
    Value::Array(items)
}

/// Normalize a JSON snapshot supplied by a caller for comparison.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Array(items) => sorted_set(items.iter().map(canonical).collect()),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(name, value)| {
                    let value = match (name.as_str(), value) {
                        ("$sequence", Value::Array(items)) => {
                            Value::Array(items.iter().map(canonical).collect())
                        }
                        _ => canonical(value),
                    };
                    (name.clone(), value)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Encode named arguments of `declaration`, a behavior or a property, in the
/// JSON form of the bindings, under the names the source writes.
pub fn arguments<'a>(
    model: &'a idealis_model::Model,
    declaration: &'a str,
    args: &'a [(String, Data)],
) -> impl Iterator<Item = (String, Value)> + 'a {
    args.iter().map(move |(param, value)| {
        (
            model.written_parameter(declaration, param).to_owned(),
            element(value),
        )
    })
}

fn command(model: &idealis_model::Model, action: &str, args: &[(String, Data)]) -> Value {
    let mut object = Map::new();
    object.insert("kind".into(), Value::String(action.to_owned()));
    object.extend(args.iter().map(|(param, value)| {
        (
            idealis_model::bindings::command_argument_key(model.written_parameter(action, param))
                .to_owned(),
            element(value),
        )
    }));
    Value::Object(object)
}

/// Encode a finite reference witness or an explicit temporal lasso for replay.
pub fn witness(
    model: &idealis_model::Model,
    question: &str,
    budget: usize,
) -> Result<Value, String> {
    if let Some(skipped) = skipped_witness(model, question) {
        return Ok(skipped);
    }
    let asked = model.asking(question);
    let model = &asked;
    if model.temporal.iter().any(|check| check.name == question) {
        return temporal::witness(model, question, budget);
    }
    witness_with_budget(
        model,
        question,
        idealis_model::reference::SearchBudget::for_states(budget),
    )
}

/// Encode a witness from finite reference search with separate limits.
pub fn witness_with_budget(
    model: &idealis_model::Model,
    question: &str,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    if let Some(skipped) = skipped_witness(model, question) {
        return Ok(skipped);
    }
    let asked = model.asking(question);
    let model = &asked;
    let result = idealis_model::reference::witness_with_budget(model, question, budget)?;
    Ok(question_witness(model, question, result))
}

/// Encode the witness of an `always reachable` property for one value of its
/// parameters (#448): `args` has one entry for each, as an answer writes them.
pub fn witness_for_arguments(
    model: &idealis_model::Model,
    question: &str,
    args: &Value,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    one_value_witness(model, question, args, |model, values| {
        idealis_model::reference::witness_for_arguments(model, question, values, budget)
    })
}

/// `witness_for_arguments` from rprob, which counts arguments only with
/// `max_arguments`.
pub fn rprob_witness_for_arguments(
    model: &idealis_model::Model,
    question: &str,
    args: &Value,
    max_states: usize,
    max_arguments: Option<u64>,
) -> Result<Value, String> {
    one_value_witness(model, question, args, |model, values| {
        rprob::witness_for_arguments(model, question, values, max_states, max_arguments)
            .map_err(|error| error.to_string())
    })
}

fn one_value_witness(
    model: &idealis_model::Model,
    question: &str,
    args: &Value,
    search: impl FnOnce(
        &idealis_model::Model,
        &[idealis_model::reference::Data],
    ) -> Result<idealis_model::reference::WitnessResult, String>,
) -> Result<Value, String> {
    let check = (model.checks.iter())
        .find(|check| check.name == question)
        .filter(|check| check.kind == idealis_model::CheckKind::AlwaysReachable)
        .filter(|check| !check.params.is_empty())
        .ok_or_else(|| {
            format!(
                "--args is for an always reachable property with parameters; {question} is not one"
            )
        })?;
    if let Some(skipped) = skipped_witness(model, question) {
        return Ok(skipped);
    }
    let names: Vec<_> = (check.params.iter())
        .map(|(name, _)| model.written_parameter(question, name))
        .collect();
    let given = args
        .as_object()
        .filter(|given| given.len() == names.len())
        .filter(|given| names.iter().all(|name| given.contains_key(*name)))
        .ok_or_else(|| {
            let names = names.join(", ");
            format!("--args takes an object with a value for each parameter of {question}: {names}")
        })?;
    let values = (check.params.iter().zip(&names))
        .map(|((_, sort), name)| {
            validation::typed_value(model, sort, &given[*name])
                .filter(|value| element(value) == given[*name])
                .filter(|value| idealis_model::reference::has_value(model, sort, value))
                .ok_or_else(|| format!("--args: {} is not a value of {name}", given[*name]))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let asked = model.asking(question);
    let model = &asked;
    let result = search(model, &values)?;
    let mut response = question_witness(model, question, result);
    // Also where that value has every path it needs.
    response["args"] = args.clone();
    Ok(response)
}

pub fn rprob_witness(
    model: &idealis_model::Model,
    question: &str,
    budget: usize,
) -> Result<Value, String> {
    if let Some(skipped) = skipped_witness(model, question) {
        return Ok(skipped);
    }
    let asked = model.asking(question);
    let model = &asked;
    if model.temporal.iter().any(|check| check.name == question) {
        return temporal::rprob_witness(model, question, budget);
    }
    let result = rprob::witness(model, question, budget).map_err(|error| error.to_string())?;
    Ok(question_witness(model, question, result))
}

pub fn rprob_witness_with_budget(
    model: &idealis_model::Model,
    question: &str,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    if let Some(skipped) = skipped_witness(model, question) {
        return Ok(skipped);
    }
    let asked = model.asking(question);
    let model = &asked;
    let result =
        rprob::witness_with_budget(model, question, budget).map_err(|error| error.to_string())?;
    Ok(question_witness(model, question, result))
}

/// The report for a question the model skips (#283): no search runs, and
/// the verdict is `skipped`, never one a search returns.
fn skipped_witness(model: &idealis_model::Model, question: &str) -> Option<Value> {
    model
        .skipped(question)
        .filter(|_| model.is_property(question))
        .map(|reason| serde_json::json!({"question": question, "verdict": "skipped", "reason": reason}))
}

fn question_witness(
    model: &idealis_model::Model,
    question: &str,
    result: idealis_model::reference::WitnessResult,
) -> Value {
    let declarations = result.declarations;
    let args: Map<String, Value> = arguments(model, question, &result.args).collect();
    let mut response = witness_payload(model, result);
    response["question"] = Value::String(question.to_owned());
    if !args.is_empty() {
        response["args"] = args.into();
    }
    add_declaration_diagnostic(&mut response, declarations);
    response
}

/// Encode the shortest matching finite transition path for replay.
pub fn transition_witness(
    model: &idealis_model::Model,
    action: &str,
    predicate: &str,
    budget: usize,
) -> Result<Value, String> {
    transition_witness_with_budget(
        model,
        action,
        predicate,
        idealis_model::reference::SearchBudget::for_states(budget),
    )
}

pub fn transition_witness_with_budget(
    model: &idealis_model::Model,
    action: &str,
    predicate: &str,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    let result =
        idealis_model::reference::transition_witness_with_budget(model, action, predicate, budget)?;
    let mut response = witness_payload(model, result);
    response["action"] = Value::String(action.to_owned());
    Ok(response)
}

/// Encode a path to a state without any enabled operation.
pub fn deadlock_witness(
    model: &idealis_model::Model,
    unless: Option<&str>,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    deadlock_witness_with_mode(
        model,
        unless,
        budget,
        idealis_model::reference::DeadlockMode::Guards,
    )
}

pub fn deadlock_witness_with_mode(
    model: &idealis_model::Model,
    unless: Option<&str>,
    budget: idealis_model::reference::SearchBudget,
    mode: idealis_model::reference::DeadlockMode,
) -> Result<Value, String> {
    let result = idealis_model::reference::deadlock_witness_with_mode(model, unless, budget, mode)?;
    let declarations = result.declarations;
    let mut response = witness_payload(model, result);
    add_declaration_diagnostic(&mut response, declarations);
    Ok(response)
}

/// Examine source-level update groups without repeating their conditions in a query.
pub fn update_branch_report(
    path: &str,
    action: &str,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    update_branch_report_with_map(path, action, budget, None)
}

pub fn update_branch_report_with_map(
    path: &str,
    action: &str,
    budget: idealis_model::reference::SearchBudget,
    map: Option<&str>,
) -> Result<Value, String> {
    use idealis_model::reference::Outcome;
    let (model, locations) = branch_map::load(path, map)?;
    // A property the model does not check takes no part in the search (#283, #304).
    let model = model.asking(idealis_model::DECLARATIONS);
    let locations = locations
        .ok_or("branches requires model source, a project manifest, or an IR with --branch-map")?;
    let branches = locations.groups.get(action).map_or(&[][..], Vec::as_slice);
    let result =
        idealis_model::reference::update_branch_witnesses(&model, action, branches, budget)?;
    let absent = match (result.complete, result.scope) {
        (true, Outcome::Empty) => crate::Verdict::Empty,
        (true, _) => crate::Verdict::Unreachable,
        (false, _) => crate::Verdict::Unknown,
    };
    let (branches, _) = encode_branches(
        &model,
        branches,
        &locations.positions,
        result.branches,
        &absent,
    );
    let mut response = serde_json::json!({
        "action": action,
        "complete": result.complete,
        "branches": branches,
    });
    let diagnostics = crate::reference_diagnostics(result.scope, result.stop.as_ref());
    if !diagnostics.is_empty() {
        response["diagnostics"] = serde_json::json!(diagnostics);
    }
    add_declaration_diagnostic(&mut response, result.declarations);
    Ok(response)
}

#[derive(Default)]
struct BranchFindings {
    unreachable: bool,
    expectation_mismatch: bool,
}

fn encode_branches(
    model: &idealis_model::Model,
    groups: &[idealis_model::UpdateBranch],
    positions: &std::collections::BTreeMap<usize, String>,
    paths: Vec<[Option<idealis_model::reference::Witness>; 2]>,
    absent: &crate::Verdict,
) -> (Vec<Value>, BranchFindings) {
    use crate::Verdict;
    let mut findings = BranchFindings::default();
    let mut arm = |witness: Option<_>, reason: Option<&str>| {
        let (verdict, trace) = match witness {
            Some(trace) => (&Verdict::Reachable, Some(encode_witness(model, trace))),
            None => (absent, None),
        };
        let mut row = serde_json::json!({"verdict": verdict, "trace": trace});
        if let Some(reason) = reason {
            let expectation = match verdict {
                Verdict::Unreachable => "matched",
                Verdict::Reachable => {
                    findings.expectation_mismatch = true;
                    "mismatch"
                }
                _ => "unknown",
            };
            row["expected"] = serde_json::json!(Verdict::Unreachable);
            row["reason"] = serde_json::json!(reason);
            row["expectation"] = serde_json::json!(expectation);
        } else {
            findings.unreachable |= *verdict == Verdict::Unreachable;
        }
        row
    };
    let rows = groups.iter().zip(paths).map(|(group, [yes, no])| {
        let [yes_reason, no_reason] = group.unreachable_reasons();
        let mut row = serde_json::json!({ "source": positions[&group.offset], "then": arm(yes, yes_reason.as_deref()), "else": arm(no, no_reason.as_deref()) });
        if group.is_value_conditional() {
            row["kind"] = "value".into();
        }
        if let Some(binding) = group.binding_name() {
            row["binding"] = binding.into();
        }
        row
    }).collect();
    (rows, findings)
}

/// Operation and source update-arm reachability with one shared search budget.
pub fn coverage_report(
    path: &str,
    budget: idealis_model::reference::SearchBudget,
) -> Result<Value, String> {
    coverage_report_with_map(path, budget, None)
}

pub fn coverage_report_with_map(
    path: &str,
    budget: idealis_model::reference::SearchBudget,
    map: Option<&str>,
) -> Result<Value, String> {
    coverage_report_with_instances(path, budget, map, false)
}

pub fn coverage_report_with_instances(
    path: &str,
    budget: idealis_model::reference::SearchBudget,
    map: Option<&str>,
    include_instances: bool,
) -> Result<Value, String> {
    use idealis_model::reference::{
        Outcome, analyze_actions_with_budget, update_coverage, update_coverage_with_instances,
    };
    let (model, locations) = branch_map::load(path, map)?;
    // A property the model does not check takes no part in the search (#283, #304).
    let model = model.asking(idealis_model::DECLARATIONS);
    let (report, paths, mut instances) = if include_instances {
        let empty = std::collections::BTreeMap::new();
        let groups = locations
            .as_ref()
            .map_or(&empty, |locations| &locations.groups);
        let instances = model.limits.get(idealis_model::Limit::Instances);
        let audit = update_coverage_with_instances(&model, groups, budget, instances)?;
        (audit.report, audit.paths, Some(audit.instances.into_iter()))
    } else if let Some(ref locations) = locations {
        let (report, paths) = update_coverage(&model, &locations.groups, budget)?;
        (report, paths, None)
    } else {
        (
            analyze_actions_with_budget(&model, budget),
            Vec::new(),
            None,
        )
    };
    let excluded_values = if locations
        .as_ref()
        .is_some_and(|locations| locations.includes_assigned_values)
    {
        "embedded_value_conditionals"
    } else {
        "value_conditionals"
    };
    let mut source = locations.map(|locations| (locations, paths.into_iter()));
    let (coverage, absent) = match (report.scope, report.declarations) {
        (_, Outcome::Violated { .. }) => ("unknown", crate::Verdict::Unknown),
        (Outcome::Holds, _) => ("complete", crate::Verdict::Unreachable),
        (Outcome::Empty, _) => ("empty", crate::Verdict::Empty),
        _ => ("unknown", crate::Verdict::Unknown),
    };
    let branch_coverage = if source.is_some() {
        coverage
    } else {
        "unsupported"
    };
    let mut dead = false;
    let mut expectation_mismatch = false;
    let mut catalogue_complete = true;
    let actions = report
        .enabled
        .into_iter()
        .map(|(name, enabled)| {
            let status = if enabled == Some(true) {
                &crate::Verdict::Reachable
            } else {
                &absent
            };
            dead |= *status == crate::Verdict::Unreachable;
            let branches = source.as_mut().map(|(locations, paths)| {
                let paths = paths.next().expect("one path list per action");
                let (rows, findings) = encode_branches(
                    &model,
                    locations.groups.get(&name).map_or(&[][..], Vec::as_slice),
                    &locations.positions,
                    paths,
                    &absent,
                );
                dead |= findings.unreachable;
                expectation_mismatch |= findings.expectation_mismatch;
                rows
            });
            let mut row = serde_json::json!({ "name": name, "status": status, "branches": branches });
            if let Some(instances) = &mut instances {
                match instances.next().expect("one instance catalogue per action") {
                    Ok(calls) => {
                        row["instances"] = serde_json::json!(calls.into_iter().map(|instance| {
                            let status = if instance.enabled == Some(true) {
                                &crate::Verdict::Reachable
                            } else {
                                &absent
                            };
                            dead |= *status == crate::Verdict::Unreachable;
                            serde_json::json!({
                                "action": instance.call.action,
                                "args": arguments(&model, &instance.call.action, &instance.call.args).collect::<serde_json::Map<_, _>>(),
                                "status": status,
                            })
                        }).collect::<Vec<_>>());
                    }
                    Err(reason) => {
                        catalogue_complete = false;
                        row["instances"] = Value::Null;
                        row["instanceDiagnostic"] = reason.into();
                    }
                }
            }
            row
        })
        .collect::<Vec<_>>();
    let status = match (
        coverage,
        branch_coverage,
        dead,
        expectation_mismatch,
        catalogue_complete,
    ) {
        (_, _, _, true, _) => "expectation_mismatch",
        ("complete", "complete", false, false, true) => "clear",
        (_, _, true, false, _) => "unreachable",
        _ => "inconclusive",
    };
    let mut response = serde_json::json!({
        "status": status,
        "coverage": coverage,
        "branchCoverage": branch_coverage,
        "actions": actions,
        "excluded": ["argument_instances", excluded_values],
    });
    if include_instances {
        response["instanceCoverage"] = if catalogue_complete {
            coverage
        } else {
            "partial"
        }
        .into();
        response["excluded"] = serde_json::json!([excluded_values]);
    }
    let diagnostics = crate::reference_diagnostics(report.scope, report.stop.as_ref());
    if !diagnostics.is_empty() {
        response["diagnostics"] = serde_json::json!(diagnostics);
    }
    add_declaration_diagnostic(&mut response, report.declarations);
    Ok(response)
}

fn add_declaration_diagnostic(
    response: &mut Value,
    declarations: idealis_model::reference::Outcome,
) {
    if let idealis_model::reference::Outcome::Violated { depth } = declarations {
        let diagnostic =
            serde_json::json!(crate::Diagnostic::DeclarationViolation { depth: Some(depth) });
        if let Some(diagnostics) = response["diagnostics"].as_array_mut() {
            diagnostics.push(diagnostic);
        } else {
            response["diagnostics"] = serde_json::json!([diagnostic]);
        }
    }
}

fn witness_payload(
    model: &idealis_model::Model,
    result: idealis_model::reference::WitnessResult,
) -> Value {
    use idealis_model::reference::Outcome;
    let verdict = match result.outcome {
        Outcome::Empty => crate::Verdict::Empty,
        Outcome::Holds => crate::Verdict::Holds,
        Outcome::Violated { .. } => crate::Verdict::Violated,
        Outcome::Reachable { .. } => crate::Verdict::Reachable,
        Outcome::Unreachable => crate::Verdict::Unreachable,
        // An evaluation error leaves no verdict (#320).
        Outcome::Unknown
            if matches!(
                result.stop,
                Some(idealis_model::reference::StopReason::Evaluation { .. })
            ) =>
        {
            crate::Verdict::Error
        }
        Outcome::Unknown => crate::Verdict::Unknown,
    };
    let trace = result.witness.map(|trace| encode_witness(model, trace));
    let mut response = serde_json::json!({
        "verdict": verdict, "complete": result.complete, "trace": trace
    });
    let diagnostics = crate::reference_diagnostics(result.scope, result.stop.as_ref());
    if !diagnostics.is_empty() {
        response["diagnostics"] = serde_json::json!(diagnostics);
    }
    response
}

/// Adds the state after each command to every trace of a witness report
/// (#314): `states[i]` after `commands[i]`, and `changes[i]`, the variables
/// whose value `commands[i]` changed. The commands are replayed, and a
/// trace whose replay does not end in its `finalState` is an error rather
/// than a list of states it does not have. A report without a trace is
/// left as it is.
pub fn add_states(model: &idealis_model::Model, report: &mut Value) -> Result<(), String> {
    if let Some(trace) = report.get_mut("trace").filter(|trace| trace.is_object()) {
        add_trace_states(model, trace)?;
    }
    if let Some(Value::Array(pair)) = report.get_mut("pair") {
        for trace in pair {
            add_trace_states(model, trace)?;
        }
    }
    Ok(())
}

fn add_trace_states(model: &idealis_model::Model, trace: &mut Value) -> Result<(), String> {
    let states = validation::trace_states(model, trace)?;
    // Without commands the trace ends in its initial state.
    let (end, what) = match states.last() {
        Some(last) => (last, "the replayed state after the last command"),
        None => (&trace["initial"], "with no commands, the initial state"),
    };
    if canonical(end) != canonical(&trace["finalState"]) {
        return Err(format!(
            "{what}, {end}, is not the trace's finalState {}",
            trace["finalState"]
        ));
    }
    let mut before = canonical(&trace["initial"]);
    let changes = states
        .iter()
        .map(|state| {
            let after = canonical(state);
            let changed = state
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(name, _)| before.get(name.as_str()) != after.get(name.as_str()))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            before = after;
            Value::Object(changed)
        })
        .collect();
    trace["states"] = Value::Array(states);
    trace["changes"] = Value::Array(changes);
    Ok(())
}

fn encode_witness(model: &idealis_model::Model, trace: idealis_model::reference::Witness) -> Value {
    let mut encoded = serde_json::json!({
        "config": relations(model, trace.config),
        "initial": relations(model, trace.initial),
        "commands": trace.commands.iter().map(|step| command(model, &step.action, &step.args)).collect::<Vec<_>>(),
        "finalState": relations(model, trace.final_state),
    });
    if let Some(events) = trace.events {
        encoded["events"] = Value::Array(events.into_iter().map(|event| serde_json::json!({
            "step": event.step, "event": event.event, "observation": observation_json(model, event.observation),
        })).collect());
    }
    encoded
}

fn observation_json(model: &idealis_model::Model, fields: Vec<(String, Vec<Vec<Data>>)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, tuples)| {
                let value = if model.relation(&name).is_some() {
                    relation_value(model, &name, &tuples)
                } else {
                    sorted_set(
                        tuples
                            .iter()
                            .map(|tuple| Value::Array(tuple.iter().map(element).collect()))
                            .collect(),
                    )
                };
                (name, value)
            })
            .collect(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationQuery {
    pub at: String,
    pub observe: Vec<String>,
    pub distinguish: Vec<String>,
    #[serde(default)]
    pub comparison: ObservationComparison,
    #[serde(default)]
    pub silent: Vec<String>,
    #[serde(default)]
    pub emit: Vec<ObservationEmission>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationEmission {
    pub action: String,
    pub event: String,
    #[serde(default)]
    pub when: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObservationComparison {
    #[default]
    Snapshot,
    History,
}

pub fn observation_pair(
    model: &idealis_model::Model,
    query: &ObservationQuery,
    budget: usize,
) -> Result<Value, String> {
    use idealis_model::reference::Outcome;
    let result = match query.comparison {
        ObservationComparison::Snapshot if !query.silent.is_empty() => {
            return Err("silent operations require history comparison".into());
        }
        ObservationComparison::Snapshot if !query.emit.is_empty() => {
            return Err("event rules require history comparison".into());
        }
        ObservationComparison::Snapshot => idealis_model::reference::observation_pair(
            model,
            &query.at,
            &query.observe,
            &query.distinguish,
            budget,
        ),
        ObservationComparison::History => idealis_model::reference::observation_history_pair(
            model,
            &query.at,
            &query.observe,
            &query.distinguish,
            &query.silent,
            &query
                .emit
                .iter()
                .map(|rule| idealis_model::reference::ObservationEvent {
                    action: &rule.action,
                    event: &rule.event,
                    when: rule.when.as_deref(),
                })
                .collect::<Vec<_>>(),
            budget,
        ),
    }?;
    if let Some(message) = result.error {
        let diagnostics = [crate::Diagnostic::EvaluationError { message }];
        return Ok(serde_json::json!({
            "verdict": crate::Verdict::Error, "complete": false, "pair": null,
            "diagnostics": diagnostics,
        }));
    }
    let verdict = match result.outcome {
        Outcome::Reachable { .. } => crate::Verdict::Reachable,
        Outcome::Unreachable => crate::Verdict::Unreachable,
        Outcome::Empty => crate::Verdict::Empty,
        Outcome::Unknown => crate::Verdict::Unknown,
        _ => unreachable!("observation-pair outcome"),
    };
    let pair = result
        .pair
        .map(|pair| pair.map(|trace| encode_witness(model, trace)));
    Ok(serde_json::json!({"verdict": verdict, "complete": result.complete, "pair": pair}))
}

struct Run<'d> {
    driver: &'d mut dyn Driver,
    schema: Value,
    calls: usize,
    budget: usize,
}

enum Stop {
    Failure(Status, Box<Failure>),
    Budget,
    Driver(String),
    /// The model failed to evaluate a step (#320): it has no expected
    /// behavior to compare with.
    Evaluation(String),
}

fn stop(status: Status, failure: Failure) -> Stop {
    Stop::Failure(status, Box::new(failure))
}

impl Run<'_> {
    fn spend(&mut self) -> Result<(), Stop> {
        self.calls += 1;
        if self.calls > self.budget {
            return Err(Stop::Budget);
        }
        Ok(())
    }
    fn valid(
        &self,
        projection: &Projection<'_>,
        state: &Value,
        config: &Value,
        path: &[Value],
    ) -> Result<(), Stop> {
        projection.validate(&self.schema, state).map_err(|reason| {
            let expected = match projection {
                Projection::State => "a State of the JSON Schema",
                Projection::Fields(_) => "an observation of the observed fields",
            };
            stop(
                Status::Invalid,
                Failure {
                    config: config.clone(),
                    path: path.to_vec(),
                    expected: Value::String(expected.into()),
                    actual: state.clone(),
                    reason,
                },
            )
        })
    }
    /// Whether a result fits its type in the JSON Schema.
    fn valid_result(
        &self,
        action: &str,
        result: &Value,
        config: &Value,
        path: &[Value],
    ) -> Result<(), Stop> {
        crate::schema::validate_at(
            &self.schema,
            &format!("/$defs/Results/properties/{action}"),
            "/result",
            result,
        )
        .map_err(|reason| {
            stop(
                Status::Invalid,
                Failure {
                    config: config.clone(),
                    path: path.to_vec(),
                    expected: Value::String(format!("the result of {action} in the JSON Schema")),
                    actual: result.clone(),
                    reason,
                },
            )
        })
    }
    /// A fresh instance moved along `path`, each command accepted as before.
    fn replay(&mut self, config: &Value, path: &[Value]) -> Result<(), Stop> {
        self.spend()?;
        self.driver.reset(config).map_err(Stop::Driver)?;
        for (index, step) in path.iter().enumerate() {
            self.spend()?;
            let accepted = self.driver.answer(step).map_err(Stop::Driver)?.accepted;
            if !accepted {
                return Err(stop(
                    Status::Mismatch,
                    Failure {
                        config: config.clone(),
                        path: path[..=index].to_vec(),
                        expected: Value::Bool(true),
                        actual: Value::Bool(false),
                        reason: "replaying an accepted command was refused: the implementation is not deterministic".into(),
                    },
                ));
            }
        }
        Ok(())
    }
}

/// What the comparison reads of a state: the whole state, or the named
/// fields of an observation (#310).
enum Projection<'m> {
    State,
    Fields(Vec<Field<'m>>),
}

enum Field<'m> {
    Var(&'m str),
    Derive(&'m str),
}

impl Projection<'_> {
    fn new<'m>(
        model: &'m idealis_model::Model,
        observe: &[String],
    ) -> Result<Projection<'m>, String> {
        if observe.is_empty() || observe.iter().collect::<BTreeSet<_>>().len() != observe.len() {
            return Err("observed fields must be nonempty and distinct".into());
        }
        let fields = observe
            .iter()
            .map(|name| {
                if let Some(relation) = model.vars().find(|relation| relation.name == *name) {
                    Ok(Field::Var(&relation.name))
                } else if let Some((derived, _)) = model
                    .derivations
                    .iter()
                    .find(|(derived, _)| derived == name)
                {
                    Ok(Field::Derive(derived))
                } else {
                    Err(format!("unknown state field or derive {name}"))
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(Projection::Fields(fields))
    }

    /// The model's side, in the JSON form a driver reports.
    fn model_side(
        &self,
        model: &idealis_model::Model,
        machine: &Machine<'_>,
        configuration: &Snapshot,
        state: &Snapshot,
    ) -> Value {
        let Projection::Fields(fields) = self else {
            return relations(model, machine.state_data(state));
        };
        let mut vars: Map<String, Value> = Map::new();
        if fields.iter().any(|field| matches!(field, Field::Var(_))) {
            for (name, tuples) in machine.state_data(state) {
                let value = relation_value(model, &name, &tuples);
                vars.insert(name, value);
            }
        }
        let derives: Vec<String> = fields
            .iter()
            .filter_map(|field| match field {
                Field::Derive(name) => Some((*name).to_owned()),
                Field::Var(_) => None,
            })
            .collect();
        let mut derived: Map<String, Value> = Map::new();
        if !derives.is_empty() {
            let data = machine
                .derived_data(configuration, state, &derives)
                .expect("derive names were resolved");
            for (name, tuples) in data {
                derived.insert(name, derived_value(&tuples));
            }
        }
        Value::Object(
            fields
                .iter()
                .map(|field| match field {
                    Field::Var(name) => ((*name).to_owned(), vars[*name].clone()),
                    Field::Derive(name) => ((*name).to_owned(), derived[*name].clone()),
                })
                .collect(),
        )
    }

    /// The driver's side, for comparison with `model_side`. A derive is a
    /// set; a scalar stands for the set of that one value, null for none.
    fn driver_side(&self, actual: &Value) -> Value {
        let (Projection::Fields(fields), Value::Object(object)) = (self, actual) else {
            return canonical(actual);
        };
        Value::Object(
            object
                .iter()
                .map(|(name, value)| {
                    let derive = fields
                        .iter()
                        .any(|field| matches!(field, Field::Derive(d) if d == name));
                    if !derive {
                        return (name.clone(), canonical(value));
                    }
                    // A derive is a set of tuples: only the set is sorted,
                    // a tuple keeps the order of its components.
                    let items = match value {
                        Value::Null => Vec::new(),
                        Value::Array(items) => items.clone(),
                        scalar => vec![scalar.clone()],
                    };
                    let tuples = items
                        .iter()
                        .map(|item| match item {
                            Value::Array(tuple) => {
                                Value::Array(tuple.iter().map(canonical).collect())
                            }
                            other => canonical(other),
                        })
                        .collect();
                    (name.clone(), sorted_set(tuples))
                })
                .collect(),
        )
    }

    /// The driver's answer fits the JSON form: a whole `State`, or an
    /// object with exactly the observed fields, a variable's as the
    /// `State` schema has it. A derive's value is any JSON.
    fn validate(&self, schema: &Value, actual: &Value) -> Result<(), String> {
        let Projection::Fields(fields) = self else {
            return crate::schema::validate(schema, "State", actual);
        };
        let object = actual
            .as_object()
            .ok_or("an observation is a JSON object")?;
        let names = |field: &Field<'_>| match field {
            Field::Var(name) | Field::Derive(name) => (*name).to_owned(),
        };
        let expected: BTreeSet<String> = fields.iter().map(names).collect();
        let reported: BTreeSet<String> = object.keys().cloned().collect();
        if expected != reported {
            return Err(format!(
                "an observation has the fields {expected:?}, not {reported:?}"
            ));
        }
        for field in fields {
            if let Field::Var(name) = field {
                crate::schema::validate_at(
                    schema,
                    &format!("/$defs/State/properties/{name}"),
                    &format!("/{name}"),
                    &object[*name],
                )?;
            }
        }
        Ok(())
    }
}

/// A derive's value as a set: its unary tuples as elements.
fn derived_value(tuples: &[Vec<Data>]) -> Value {
    sorted_set(
        tuples
            .iter()
            .map(|tuple| match tuple.as_slice() {
                [single] => element(single),
                tuple => Value::Array(tuple.iter().map(element).collect()),
            })
            .collect(),
    )
}

/// Compare the whole state the driver reports with the model's.
pub fn conform(model: &idealis_model::Model, driver: &mut dyn Driver, budget: Budget) -> Report {
    run_conform(model, driver, budget, Projection::State)
}

/// Compare only the observed fields (#310): state variables, in the JSON
/// form of the bindings, and model-level `derive` names, as sets. The
/// driver reports an object with exactly these fields. The search keeps
/// every model state the observations so far allow, so a hidden choice of
/// the implementation is compared with each model state it may be.
pub fn conform_observed(
    model: &idealis_model::Model,
    driver: &mut dyn Driver,
    budget: Budget,
    observe: &[String],
) -> Report {
    match Projection::new(model, observe) {
        Ok(projection) => run_conform(model, driver, budget, projection),
        Err(reason) => Report::error(reason),
    }
}

fn run_conform(
    model: &idealis_model::Model,
    driver: &mut dyn Driver,
    budget: Budget,
    projection: Projection<'_>,
) -> Report {
    let mut report = Report {
        status: Status::Matched,
        configurations: 0,
        states: 0,
        transitions: 0,
        calls: 0,
        failure: None,
        detail: None,
    };
    let machine = match Machine::new(model) {
        Ok(machine) => machine,
        Err(reason) => {
            report.status = Status::Error;
            report.detail = Some(reason);
            return report;
        }
    };
    let schema: Value = serde_json::from_str(&idealis_model::bindings::json_schema(model))
        .expect("the generated schema is JSON");
    let mut run = Run {
        driver,
        schema,
        calls: 0,
        budget: budget.calls,
    };
    let mut initial_seen = false;
    let mut complete = true;
    let outcome = (|| -> Result<(), Stop> {
        for configuration in machine.configurations() {
            let initial = machine.initial(&configuration);
            if let Some(message) = machine.evaluation_error() {
                return Err(Stop::Evaluation(message));
            }
            if initial.is_empty() {
                continue;
            }
            if report.configurations == budget.configurations {
                complete = false;
                break;
            }
            report.configurations += 1;
            initial_seen = true;
            let config = relations(model, machine.configuration_data(&configuration));
            let side = |state: &Snapshot| -> Result<Value, Stop> {
                let value = projection.model_side(model, &machine, &configuration, state);
                match machine.evaluation_error() {
                    Some(message) => Err(Stop::Evaluation(message)),
                    None => Ok(value),
                }
            };
            run.spend()?;
            let actual = run.driver.reset(&config).map_err(Stop::Driver)?;
            run.valid(&projection, &actual, &config, &[])?;
            let normalized = projection.driver_side(&actual);
            // Every initial state the observation allows (#310); the whole
            // state allows at most one.
            let mut start = BTreeSet::new();
            for state in initial {
                if side(&state)? == normalized {
                    start.insert(state);
                }
            }
            if start.is_empty() {
                return Err(stop(
                    Status::Mismatch,
                    Failure {
                        config,
                        path: Vec::new(),
                        expected: Value::String("an initial state of the model".into()),
                        actual,
                        reason: "the initial state is not one the model allows".into(),
                    },
                ));
            }
            let mut seen = BTreeSet::from([start.clone()]);
            let mut queue = VecDeque::from([(start, Vec::<Value>::new())]);
            while let Some((states, path)) = queue.pop_front() {
                report.states += 1;
                // Each command, in the order the first state lists it, with
                // each state's next state; a state without the command
                // does not enable it.
                let mut commands: Vec<(Value, Vec<Outcome>)> = Vec::new();
                for state in &states {
                    let steps = machine.steps(&configuration, state);
                    if let Some(message) = machine.evaluation_error() {
                        return Err(Stop::Evaluation(message));
                    }
                    for step in steps {
                        let cmd = command(model, &step.action, &step.args);
                        let result = step
                            .result
                            .map(|values| result_value(model, &step.action, &values));
                        let index = match commands.iter().position(|(c, _)| *c == cmd) {
                            Some(index) => index,
                            None => {
                                commands.push((cmd, Vec::new()));
                                commands.len() - 1
                            }
                        };
                        commands[index]
                            .1
                            .extend(step.next.map(|next| (next, result)));
                    }
                }
                for (cmd, enabled) in commands {
                    run.replay(&config, &path)?;
                    run.spend()?;
                    let Reply {
                        accepted,
                        state: actual,
                        result,
                    } = run.driver.answer(&cmd).map_err(Stop::Driver)?;
                    report.transitions += 1;
                    let returned = result_of(model, &cmd);
                    let mut trail = path.clone();
                    trail.push(cmd);
                    let fail = |expected: Value, actual: Value, reason: &str| {
                        stop(
                            Status::Mismatch,
                            Failure {
                                config: config.clone(),
                                path: trail.clone(),
                                expected,
                                actual,
                                reason: reason.to_owned(),
                            },
                        )
                    };
                    if enabled.is_empty() {
                        if accepted {
                            return Err(fail(
                                Value::Bool(false),
                                Value::Bool(true),
                                "accepted a command whose guards do not hold",
                            ));
                        }
                        continue;
                    }
                    if !accepted {
                        // A refusal fits a state that does not enable the
                        // command; the search does not narrow on it.
                        if enabled.len() == states.len() {
                            return Err(fail(
                                Value::Bool(true),
                                Value::Bool(false),
                                "refused a command whose guards hold",
                            ));
                        }
                        continue;
                    }
                    if enabled
                        .iter()
                        .all(|(next, _)| matches!(next, Next::State(_)))
                    {
                        run.valid(&projection, &actual, &config, &trail)?;
                    }
                    // A result is compared only where the model has one.
                    let result = match returned {
                        None => None,
                        Some((action, name)) => {
                            let Some(result) = result else {
                                return Err(Stop::Driver(format!(
                                    "{action} returns {name}, but the driver's answer has no result"
                                )));
                            };
                            run.valid_result(action, &result, &config, &trail)?;
                            Some(result)
                        }
                    };
                    let normalized_result = result.as_ref().map(canonical);
                    let normalized = projection.driver_side(&actual);
                    let mut matched = false;
                    let mut expected = Vec::new();
                    let mut following = BTreeSet::new();
                    // The results of the steps to the state shown.
                    let mut results = Vec::new();
                    for (next, returned) in enabled {
                        let snapshot = match &next {
                            Next::State(s) | Next::Broken(s) | Next::Outside(s) => s,
                        };
                        let value = side(snapshot)?;
                        if value == normalized {
                            if returned != normalized_result {
                                if !results.contains(&returned) {
                                    results.push(returned);
                                }
                                continue;
                            }
                            matched = true;
                            // Broken and outside states end the exploration
                            // there, as in the reference semantics.
                            if let Next::State(s) = next {
                                following.insert(s);
                            }
                        } else if !expected.contains(&value) {
                            expected.push(value);
                        }
                    }
                    if !matched {
                        if let (Some((_, name)), Some(actual), false) =
                            (returned, result, results.is_empty())
                        {
                            return Err(fail(
                                any_of(results.into_iter().flatten().collect()),
                                actual,
                                &format!("a different result {name}"),
                            ));
                        }
                        let expected = any_of(expected);
                        return Err(fail(expected, actual, "a different next state"));
                    }
                    if !following.is_empty() && seen.insert(following.clone()) {
                        queue.push_back((following, trail));
                    }
                }
            }
        }
        // Each search step checks its own evaluation; this one catches a
        // failure in a later comparison (#320).
        if let Some(message) = machine.evaluation_error() {
            return Err(Stop::Evaluation(message));
        }
        Ok(())
    })();
    report.calls = run.calls;
    match outcome {
        Ok(()) if !initial_seen => report.status = Status::Empty,
        Ok(()) if !complete => report.status = Status::Bounded,
        Ok(()) => {}
        Err(Stop::Failure(status, failure)) => {
            report.status = status;
            report.failure = Some(*failure);
        }
        Err(Stop::Budget) => report.status = Status::Unknown,
        Err(Stop::Driver(reason) | Stop::Evaluation(reason)) => {
            report.status = Status::Error;
            report.detail = Some(reason);
        }
    }
    report
}

/// A driver in another process speaking JSON Lines: `{"op":"reset",
/// "config":..}` answered by `{"state":..}`, and `{"op":"apply",
/// "command":..}` by `{"accepted":..,"state":..}`, with `"result":..` for an
/// accepted command of a behavior that has one (#395); `{"error":..}` fails.
pub struct Process {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: std::io::BufReader<std::process::ChildStdout>,
}

impl Process {
    pub fn spawn(program: &str, args: &[&str]) -> Result<Self, String> {
        use std::process::{Command, Stdio};
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;
        let input = child.stdin.take().expect("piped");
        let output = std::io::BufReader::new(child.stdout.take().expect("piped"));
        Ok(Self {
            child,
            input,
            output,
        })
    }
    fn ask(&mut self, message: Value) -> Result<Value, String> {
        use std::io::{BufRead, Write};
        writeln!(self.input, "{message}").map_err(|error| error.to_string())?;
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if line.is_empty() {
            return Err("the driver closed its output".into());
        }
        let reply: Value = serde_json::from_str(&line).map_err(|error| error.to_string())?;
        if let Some(error) = reply.get("error") {
            return Err(format!("driver: {error}"));
        }
        Ok(reply)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Driver for Process {
    fn reset(&mut self, config: &Value) -> Result<Value, String> {
        let reply = self.ask(serde_json::json!({ "op": "reset", "config": config }))?;
        reply.get("state").cloned().ok_or("no state".into())
    }
    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {
        let reply = self.answer(command)?;
        Ok((reply.accepted, reply.state))
    }
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        let reply = self.ask(serde_json::json!({ "op": "apply", "command": command }))?;
        let accepted = reply
            .get("accepted")
            .and_then(Value::as_bool)
            .ok_or("no accepted")?;
        Ok(Reply {
            accepted,
            state: reply.get("state").cloned().ok_or("no state")?,
            result: reply.get("result").cloned(),
        })
    }
}

/// Every distinct state the model reaches in any configuration, in the
/// JSON form, canonical and sorted: the states an implementation must be
/// able to show, and the schema must accept.
pub fn reachable_states(model: &idealis_model::Model) -> Result<Vec<Value>, String> {
    let mut states = BTreeSet::new();
    visit_reachable(model, |machine, _, state| {
        states.insert(relations(model, machine.state_data(state)).to_string());
    })?;
    Ok(states
        .into_iter()
        .map(|text| serde_json::from_str(&text).expect("JSON"))
        .collect())
}

/// Configuration and state pairs for a snapshot oracle. Check the model
/// and exploration budget with the reference evaluator before enumerating.
pub fn reachable_observations(model: &idealis_model::Model) -> Result<Vec<Value>, String> {
    let mut observations = Vec::new();
    visit_reachable(model, |machine, configuration, state| {
        observations.push(serde_json::json!({
            "config": relations(model, machine.configuration_data(configuration)),
            "state": relations(model, machine.state_data(state)),
        }));
    })?;
    Ok(observations)
}

fn visit_reachable(
    model: &idealis_model::Model,
    mut visit: impl FnMut(&Machine<'_>, &Snapshot, &Snapshot),
) -> Result<(), String> {
    let machine = Machine::new(model)?;
    for configuration in machine.configurations() {
        let mut seen: BTreeSet<Snapshot> = machine.initial(&configuration).into_iter().collect();
        if let Some(message) = machine.evaluation_error() {
            return Err(message);
        }
        let mut queue: VecDeque<Snapshot> = seen.iter().cloned().collect();
        while let Some(state) = queue.pop_front() {
            visit(&machine, &configuration, &state);
            let steps = machine.steps(&configuration, &state);
            if let Some(message) = machine.evaluation_error() {
                return Err(message);
            }
            for step in steps {
                if let Some(Next::State(next)) = step.next
                    && seen.insert(next.clone())
                {
                    queue.push_back(next);
                }
            }
        }
    }
    // `visit` may evaluate, such as an observed derive (#320).
    if let Some(message) = machine.evaluation_error() {
        return Err(message);
    }
    Ok(())
}
