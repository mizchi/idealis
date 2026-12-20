//! The declarations of a checked model and the names each one refers to, and
//! lint findings that follow from them. The outline is read from the syntax
//! tree only; the one lint rule that needs the solver (a vacuous premise)
//! analyzes the premise as a run under the command's scope.
use crate::syntax::{Binary, Expr, Module, Mult, Parent, Quantifier};
use crate::{Command, Error, Kind, Stats, Status, search};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Signatures, fields and preds/funs an expression names. Bound variables
/// (quantified names, parameters and a signature fact's `this`) are not
/// references.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct References {
    pub signatures: Vec<String>,
    pub fields: Vec<String>,
    pub predicates: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineParent {
    /// `extends` or `in`.
    pub relation: String,
    pub name: String,
    /// `in A + B`: the parents after the first; left out when there are
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineSignature {
    /// The opened module that declares it; none for the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub name: String,
    /// `set`, `one`, `lone` or `some`.
    pub multiplicity: String,
    #[serde(rename = "abstract")]
    pub abstract_: bool,
    pub parent: Option<OutlineParent>,
    /// `var sig`; left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub var: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineField {
    /// The opened module that declares it; none for the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub name: String,
    pub owner: String,
    pub columns: Vec<String>,
    pub var: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlinePredicate {
    /// The opened module that declares it; none for the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub name: String,
    pub function: bool,
    pub references: References,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineAssertion {
    /// The opened module that declares it; none for the model's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub name: String,
    /// The body is `premise implies conclusion` at the top level.
    pub premise: bool,
    pub references: References,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineCommand {
    pub label: String,
    pub kind: Kind,
    /// The assertion of `check A` or the pred of `run P`; `None` for a block.
    pub target: Option<String>,
    /// What the command's own body names; for `check A` and `run P` that is
    /// the target, whose references are listed with it.
    pub references: References,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Outline {
    pub signatures: Vec<OutlineSignature>,
    pub fields: Vec<OutlineField>,
    pub predicates: Vec<OutlinePredicate>,
    pub assertions: Vec<OutlineAssertion>,
    /// Facts, including signature facts, in declaration order.
    pub facts: Vec<References>,
    pub commands: Vec<OutlineCommand>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    /// The model checks less than it appears to; fix it.
    Suspect,
    /// Worth a look; may be intended.
    Warn,
    /// Not established within the work budget. Not a pass.
    Unknown,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finding {
    pub rule: String,
    pub severity: Severity,
    /// A command label, an assertion, a signature or a field.
    pub subject: String,
    pub message: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lint {
    pub findings: Vec<Finding>,
    /// Work spent analyzing premises.
    pub stats: Stats,
}

const BUILTIN_NAMES: [&str; 5] = ["univ", "none", "iden", "Int", "String"];

/// The declared name of a pred or fun: a second definition of a name with
/// another number of parameters is kept as `name#arity`.
fn declared(name: &str) -> &str {
    name.split_once('#').map_or(name, |(name, _)| name)
}

struct Collector<'a> {
    module: &'a Module,
    signatures: BTreeSet<String>,
    fields: BTreeSet<String>,
    predicates: BTreeSet<String>,
}
impl<'a> Collector<'a> {
    fn new(module: &'a Module) -> Self {
        Self {
            module,
            signatures: BTreeSet::new(),
            fields: BTreeSet::new(),
            predicates: BTreeSet::new(),
        }
    }
    fn name(&mut self, name: &str, bound: &[String]) {
        if bound.iter().any(|b| b == name) || BUILTIN_NAMES.contains(&name) {
            return;
        }
        if self.module.signatures.iter().any(|s| s.name == name) {
            self.signatures.insert(name.to_owned());
        } else if self
            .module
            .fields
            .iter()
            .any(|f| f.name == name && f.skolem.is_none())
        {
            self.fields.insert(name.to_owned());
        } else if self.module.predicates.contains_key(name) {
            self.predicates.insert(declared(name).to_owned());
        }
    }
    fn expr(&mut self, expression: &Expr, bound: &mut Vec<String>) {
        match expression {
            Expr::Name(name) => self.name(name, bound),
            Expr::Number(_) => {}
            Expr::Apply(name, arguments) => {
                self.name(name, bound);
                arguments.iter().for_each(|a| self.expr(a, bound));
            }
            Expr::Block(items) => items.iter().for_each(|e| self.expr(e, bound)),
            Expr::Unary(_, child) => self.expr(child, bound),
            Expr::Binary(_, left, right) => {
                self.expr(left, bound);
                self.expr(right, bound);
            }
            Expr::Conditional(test, yes, no) => {
                for part in [test, yes, no] {
                    self.expr(part, bound);
                }
            }
            Expr::Quantified(_, declarations, body) => {
                let depth = bound.len();
                for declaration in declarations {
                    self.expr(&declaration.domain, bound);
                    bound.extend(declaration.names.iter().cloned());
                }
                self.expr(body, bound);
                bound.truncate(depth);
            }
        }
    }
    fn finish(self) -> References {
        References {
            signatures: self.signatures.into_iter().collect(),
            fields: self.fields.into_iter().collect(),
            predicates: self.predicates.into_iter().collect(),
        }
    }
}

fn references(module: &Module, expressions: &[&Expr], bound: &[String]) -> References {
    let mut collector = Collector::new(module);
    let mut bound = bound.to_vec();
    for expression in expressions {
        collector.expr(expression, &mut bound);
    }
    collector.finish()
}

/// The premise of `premise implies conclusion`, looking through blocks of
/// one formula.
pub(crate) fn premise(expression: &Expr) -> Option<&Expr> {
    match expression {
        Expr::Block(items) if items.len() == 1 => premise(&items[0]),
        Expr::Binary(Binary::Implies, left, _) => Some(left),
        _ => None,
    }
}

/// The pred of `run P`. A pred with parameters is lowered by the parser to
/// `some params | P[params]`.
pub(crate) fn run_target(expression: &Expr) -> Option<&str> {
    match expression {
        Expr::Name(name) => Some(name),
        Expr::Quantified(Quantifier::Some, declarations, body) => match body.as_ref() {
            Expr::Apply(name, arguments) => {
                let params: Vec<&String> = declarations.iter().flat_map(|d| &d.names).collect();
                let same = arguments.len() == params.len()
                    && arguments
                        .iter()
                        .zip(params)
                        .all(|(a, p)| matches!(a, Expr::Name(n) if n == p));
                same.then_some(name.as_str())
            }
            _ => None,
        },
        _ => None,
    }
}

fn multiplicity(mult: Mult) -> &'static str {
    match mult {
        Mult::Set => "set",
        Mult::One => "one",
        Mult::Lone => "lone",
        Mult::Some => "some",
    }
}

pub(crate) fn outline(module: &Module) -> Outline {
    let signatures = module
        .signatures
        .iter()
        .map(|s| OutlineSignature {
            name: s.name.clone(),
            module: module.origins.get(&s.name).cloned(),
            multiplicity: multiplicity(s.mult).into(),
            abstract_: s.abstract_,
            parent: s.parent.as_ref().map(|(relation, name)| OutlineParent {
                relation: match relation {
                    Parent::Extends => "extends",
                    Parent::In => "in",
                }
                .into(),
                name: name.clone(),
                others: module
                    .other_parents
                    .get(&s.name)
                    .cloned()
                    .unwrap_or_default(),
            }),
            var: s.var,
        })
        .collect();
    // A skolem relation belongs to its command, not to the model.
    let fields = module
        .fields
        .iter()
        .filter(|f| f.skolem.is_none())
        .map(|f| OutlineField {
            name: f.name.clone(),
            module: module.origins.get(&f.name).cloned(),
            owner: f.owner.clone(),
            columns: f.columns.clone(),
            var: f.var,
        })
        .collect();
    let mut predicates: Vec<OutlinePredicate> = module
        .predicates
        .iter()
        .map(|(name, p)| {
            let params: Vec<String> = p.params.iter().flat_map(|d| d.names.clone()).collect();
            let mut parts: Vec<&Expr> = p.params.iter().map(|d| &d.domain).collect();
            parts.push(&p.body);
            OutlinePredicate {
                name: declared(name).to_owned(),
                module: module.origins.get(declared(name)).cloned(),
                function: p.function,
                references: references(module, &parts, &params),
            }
        })
        .collect();
    let assertions: Vec<OutlineAssertion> = module
        .assertions
        .iter()
        .map(|(name, body)| OutlineAssertion {
            name: name.clone(),
            module: module.origins.get(name).cloned(),
            premise: premise(body).is_some(),
            references: references(module, &[body], &[]),
        })
        .collect();
    let facts: Vec<References> = module
        .facts
        .iter()
        .map(|fact| references(module, &[fact], &[]))
        .collect();
    let commands: Vec<OutlineCommand> = module
        .commands
        .iter()
        .map(|c| {
            let target = c.target.clone().or_else(|| match (c.kind, &c.body) {
                (Kind::Check, Expr::Name(name)) => Some(name.clone()),
                (Kind::Run, body) => run_target(body).map(str::to_owned),
                _ => None,
            });
            OutlineCommand {
                label: c.label.clone(),
                kind: c.kind,
                target,
                references: references(module, &[&c.body], &[]),
            }
        })
        .collect();
    // An enum's order is opened without the model asking: keep only the
    // preds and funs the model reaches through its own declarations.
    let implicit = |name: &str| {
        name.rsplit_once('/')
            .is_some_and(|(prefix, _)| module.enum_orderings.contains(prefix))
    };
    let mut pending: Vec<String> = predicates
        .iter()
        .filter(|p| !implicit(&p.name))
        .map(|p| &p.references)
        .chain(assertions.iter().map(|a| &a.references))
        .chain(facts.iter())
        .chain(commands.iter().map(|c| &c.references))
        .flat_map(|references| references.predicates.iter().cloned())
        .chain(commands.iter().filter_map(|c| c.target.clone()))
        .collect();
    let mut reached: BTreeSet<String> = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if reached.insert(name.clone())
            && let Some(p) = predicates.iter().find(|p| p.name == name)
        {
            pending.extend(p.references.predicates.iter().cloned());
        }
    }
    predicates.retain(|p| !implicit(&p.name) || reached.contains(&p.name));
    Outline {
        signatures,
        fields,
        predicates,
        assertions,
        facts,
        commands,
    }
}

fn finding(rule: &str, severity: Severity, subject: &str, message: String) -> Finding {
    Finding {
        rule: rule.into(),
        severity,
        subject: subject.into(),
        message,
    }
}

pub(crate) fn lint(module: &Module, commands: &[Command], max_work: u64) -> Result<Lint, Error> {
    let outline = outline(module);
    let mut findings = Vec::new();
    let mut stats = Stats::default();

    // A check whose premise no structure satisfies (under the facts and the
    // command's scope) holds trivially: it checks nothing.
    for (index, raw) in module.commands.iter().enumerate() {
        if raw.kind != Kind::Check {
            continue;
        }
        let body = match &raw.body {
            Expr::Name(name) => &module.assertions[name],
            body => body,
        };
        let Some(premise) = premise(body) else {
            continue;
        };
        let run = Command {
            kind: Kind::Run,
            ..commands[index].clone()
        };
        let analysis = search::analyze(module, &run, premise, max_work)?;
        stats.work += analysis.stats.work;
        stats.candidates += analysis.stats.candidates;
        stats.fact_instances += analysis.stats.fact_instances;
        match analysis.status {
            Status::NoInstance => findings.push(finding(
                "vacuous-premise",
                Severity::Suspect,
                &raw.label,
                "no structure within the command's scope satisfies the facts and the premise, \
                 so the check holds without testing its conclusion"
                    .into(),
            )),
            Status::Unknown => findings.push(finding(
                "premise-unknown",
                Severity::Unknown,
                &raw.label,
                format!("the premise was not decided within {max_work} work"),
            )),
            _ => {}
        }
    }

    // A command with `expect N` is analyzed and compared: 0 expects no
    // instance (for a check, no counterexample), anything else expects one.
    for (index, raw) in module.commands.iter().enumerate() {
        let Some(expect) = commands[index].expect else {
            continue;
        };
        let body = match (&raw.kind, &raw.body) {
            (Kind::Check, Expr::Name(name)) => &module.assertions[name],
            (_, body) => body,
        };
        let analysis = search::analyze(module, &commands[index], body, max_work)?;
        stats.work += analysis.stats.work;
        stats.candidates += analysis.stats.candidates;
        stats.fact_instances += analysis.stats.fact_instances;
        let found = match analysis.status {
            Status::Instance | Status::Counterexample => true,
            Status::NoInstance | Status::NoCounterexample => false,
            Status::Unknown => {
                findings.push(finding(
                    "expectation-unknown",
                    Severity::Unknown,
                    &raw.label,
                    format!("the command was not decided within {max_work} work"),
                ));
                continue;
            }
        };
        if found != (expect != 0) {
            let noun = if raw.kind == Kind::Check {
                "counterexample"
            } else {
                "instance"
            };
            findings.push(finding(
                "expectation-mismatch",
                Severity::Suspect,
                &raw.label,
                format!(
                    "expect {expect} asks for {} {noun}, but the analysis found {}",
                    if expect == 0 { "no" } else { "an" },
                    if found { "one" } else { "none" },
                ),
            ));
        }
    }

    let checked: BTreeSet<&str> = outline
        .commands
        .iter()
        .filter(|c| c.kind == Kind::Check)
        .filter_map(|c| c.target.as_deref())
        .collect();
    for assertion in &outline.assertions {
        if assertion.module.is_none() && !checked.contains(assertion.name.as_str()) {
            findings.push(finding(
                "unchecked-assertion",
                Severity::Warn,
                &assertion.name,
                "no check command uses this assertion".into(),
            ));
        }
    }

    // A signature is used when an expression names it, when it is a parent
    // or a field column, when it owns a used field, or when it is a `one`
    // atom of a used parent.
    let all_refs: Vec<&References> = outline
        .predicates
        .iter()
        .map(|p| &p.references)
        .chain(outline.assertions.iter().map(|a| &a.references))
        .chain(outline.facts.iter())
        .chain(outline.commands.iter().map(|c| &c.references))
        .collect();
    let used_fields: BTreeSet<&str> = all_refs
        .iter()
        .flat_map(|r| r.fields.iter().map(String::as_str))
        .collect();
    let mut used_signatures: BTreeSet<&str> = all_refs
        .iter()
        .flat_map(|r| r.signatures.iter().map(String::as_str))
        .collect();
    for signature in &outline.signatures {
        if let Some(parent) = &signature.parent {
            used_signatures.insert(&parent.name);
        }
    }
    for field in &outline.fields {
        used_signatures.extend(field.columns.iter().map(String::as_str));
        if used_fields.contains(field.name.as_str()) {
            used_signatures.insert(&field.owner);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for signature in &outline.signatures {
            if let Some(parent) = &signature.parent
                && signature.multiplicity == "one"
                && used_signatures.contains(parent.name.as_str())
                && used_signatures.insert(&signature.name)
            {
                changed = true;
            }
        }
    }
    for signature in &outline.signatures {
        if signature.module.is_none() && !used_signatures.contains(signature.name.as_str()) {
            findings.push(finding(
                "unreferenced-signature",
                Severity::Warn,
                &signature.name,
                "no expression, parent, field column or used field refers to this signature".into(),
            ));
        }
    }
    for field in &outline.fields {
        if field.module.is_none() && !used_fields.contains(field.name.as_str()) {
            findings.push(finding(
                "unreferenced-field",
                Severity::Warn,
                &field.name,
                "no expression refers to this field".into(),
            ));
        }
    }
    Ok(Lint { findings, stats })
}
