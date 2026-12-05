//! Skolemization of quantifiers over relations, where Alloy does it.
//!
//! A quantifier over a domain of several columns (`some r: A -> B`) is
//! higher order. Alloy solves it when it is existential in what the solver
//! searches for: a `some` of a run, an `all` of a check (which looks for a
//! counterexample), and the parameters of a pred that a run names. There the
//! quantified relation is a free relation of the command; ralloy declares it
//! as a field `$label_name` owned by the domain's first column, which only
//! that command sees. Quantifiers elsewhere stay refused by the checker.
use crate::Kind;
use crate::parser::substitute;
use crate::syntax::{Binary, Declaration, Expr, Field, Module, Mult, Quantifier, Unary};
use std::collections::BTreeSet;

/// The column signatures of a domain of several columns that are each a
/// signature (or `univ`, `Int`, `String`).
fn relational(module: &Module, domain: &Expr) -> Option<Vec<String>> {
    fn columns(module: &Module, domain: &Expr, out: &mut Vec<String>) -> bool {
        match domain {
            Expr::Name(name)
                if ["univ", "Int", "String"].contains(&name.as_str())
                    || module
                        .signatures
                        .iter()
                        .any(|signature| signature.name == *name) =>
            {
                out.push(name.clone());
                true
            }
            Expr::Binary(Binary::Product, left, right) => {
                columns(module, left, out) && columns(module, right, out)
            }
            _ => false,
        }
    }
    let mut out = Vec::new();
    (columns(module, domain, &mut out) && out.len() > 1).then_some(out)
}

/// Whether a quantifier over several columns occurs in the expression or in
/// a pred it calls.
fn quantifies_relations(module: &Module, expression: &Expr, seen: &mut BTreeSet<String>) -> bool {
    match expression {
        Expr::Quantified(_, declarations, body) => {
            declarations
                .iter()
                .any(|declaration| relational(module, &declaration.domain).is_some())
                || quantifies_relations(module, body, seen)
        }
        Expr::Apply(name, arguments) => {
            arguments
                .iter()
                .any(|argument| quantifies_relations(module, argument, seen))
                || module.predicates.get(name).is_some_and(|predicate| {
                    seen.insert(name.clone()) && quantifies_relations(module, &predicate.body, seen)
                })
        }
        Expr::Name(name) => module.predicates.get(name).is_some_and(|predicate| {
            seen.insert(name.clone()) && quantifies_relations(module, &predicate.body, seen)
        }),
        Expr::Block(parts) => parts
            .iter()
            .any(|part| quantifies_relations(module, part, seen)),
        Expr::Unary(_, child) => quantifies_relations(module, child, seen),
        Expr::Binary(_, left, right) => {
            quantifies_relations(module, left, seen) || quantifies_relations(module, right, seen)
        }
        Expr::Conditional(test, yes, no) => [test, yes, no]
            .into_iter()
            .any(|part| quantifies_relations(module, part, seen)),
        Expr::Number(_) => false,
    }
}

struct Skolems<'a> {
    module: &'a Module,
    label: String,
    found: Vec<(String, Vec<String>)>,
    taken: BTreeSet<String>,
}

impl Skolems<'_> {
    fn fresh(&mut self, name: &str) -> String {
        let mut candidate = format!("${}_{name}", self.label);
        let mut suffix = 1;
        while !self.taken.insert(candidate.clone()) {
            suffix += 1;
            candidate = format!("${}_{name}{suffix}", self.label);
        }
        candidate
    }
    /// `positive`: the solver searches for the expression to hold (a run);
    /// otherwise for it to fail (a check).
    fn walk(&mut self, expression: Expr, positive: bool, depth: usize) -> Expr {
        match expression {
            Expr::Quantified(quantifier, declarations, body)
                if matches!(
                    (quantifier, positive),
                    (Quantifier::Some, true) | (Quantifier::All, false)
                ) && !declarations.iter().any(|declaration| {
                    declaration.disjoint && relational(self.module, &declaration.domain).is_some()
                }) =>
            {
                // Existential where the solver searches: a relation of the
                // command stands for each relational variable, and the
                // others stay quantified (the same quantifiers commute).
                let mut body = *body;
                let mut rest: Vec<Declaration> = Vec::new();
                for declaration in declarations {
                    match relational(self.module, &declaration.domain) {
                        Some(columns) => {
                            for name in &declaration.names {
                                let skolem = self.fresh(name);
                                body = substitute(body, name, &Expr::Name(skolem.clone()));
                                self.found.push((skolem, columns.clone()));
                            }
                        }
                        None => rest.push(declaration),
                    }
                }
                let body = self.walk(body, positive, depth);
                if rest.is_empty() {
                    body
                } else {
                    Expr::Quantified(quantifier, rest, Box::new(body))
                }
            }
            Expr::Unary(Unary::Not, child) => {
                Expr::Unary(Unary::Not, Box::new(self.walk(*child, !positive, depth)))
            }
            Expr::Binary(operator @ (Binary::And | Binary::Or), left, right) => Expr::Binary(
                operator,
                Box::new(self.walk(*left, positive, depth)),
                Box::new(self.walk(*right, positive, depth)),
            ),
            Expr::Binary(Binary::Implies, left, right) => Expr::Binary(
                Binary::Implies,
                Box::new(self.walk(*left, !positive, depth)),
                Box::new(self.walk(*right, positive, depth)),
            ),
            Expr::Block(parts) => Expr::Block(
                parts
                    .into_iter()
                    .map(|part| self.walk(part, positive, depth))
                    .collect(),
            ),
            // A pred call is opened only when it quantifies over relations.
            Expr::Apply(name, arguments) if depth < 16 && self.opens(&name, &arguments) => {
                let predicate = &self.module.predicates[&name];
                let parameters: Vec<String> = predicate
                    .params
                    .iter()
                    .flat_map(|param| param.names.iter().cloned())
                    .collect();
                let mut body = predicate.body.clone();
                // Through fresh names first, so an argument that mentions a
                // parameter of the same name is not substituted twice.
                for (index, parameter) in parameters.iter().enumerate() {
                    body = substitute(body, parameter, &Expr::Name(format!("skolem$arg{index}")));
                }
                for (index, argument) in arguments.iter().enumerate() {
                    body = substitute(body, &format!("skolem$arg{index}"), argument);
                }
                self.walk(body, positive, depth + 1)
            }
            Expr::Name(name) if depth < 16 && self.opens(&name, &[]) => {
                let body = self.module.predicates[&name].body.clone();
                self.walk(body, positive, depth + 1)
            }
            other => other,
        }
    }
    fn opens(&self, name: &str, arguments: &[Expr]) -> bool {
        self.module.predicates.get(name).is_some_and(|predicate| {
            !predicate.function
                && predicate.arity() == arguments.len()
                && quantifies_relations(self.module, &predicate.body, &mut BTreeSet::new())
        })
    }
}

/// Replaces the skolemizable quantifiers over relations of each command by
/// relations of that command.
pub(crate) fn skolemize(module: &mut Module) {
    let mut taken: BTreeSet<String> = module
        .fields
        .iter()
        .map(|field| field.name.clone())
        .collect();
    for index in 0..module.commands.len() {
        let command = &module.commands[index];
        let (body, target) = match (command.kind, &command.body) {
            (Kind::Check, Expr::Name(name)) if module.assertions.contains_key(name) => {
                (module.assertions[name].clone(), Some(name.clone()))
            }
            (_, body) => (
                body.clone(),
                crate::outline::run_target(body).map(str::to_owned),
            ),
        };
        if !quantifies_relations(module, &body, &mut BTreeSet::new()) {
            continue;
        }
        let label = target.clone().unwrap_or_else(|| command.label.clone());
        let mut skolems = Skolems {
            module,
            label,
            found: Vec::new(),
            taken: std::mem::take(&mut taken),
        };
        let body = skolems.walk(body, command.kind == Kind::Run, 0);
        let Skolems {
            found,
            taken: names,
            ..
        } = skolems;
        taken = names;
        if found.is_empty() {
            continue;
        }
        for (name, columns) in found {
            module.fields.push(Field {
                name,
                owner: columns[0].clone(),
                columns: columns[1..].to_vec(),
                mult: Mult::Set,
                arrow: None,
                var: false,
                range: None,
                skolem: Some(index),
            });
        }
        let command = &mut module.commands[index];
        command.body = body;
        command.target = target;
    }
}

/// The module one command sees: without the relations of other commands.
pub(crate) fn for_command(module: &Module, command: usize) -> Option<Module> {
    module
        .fields
        .iter()
        .any(|field| field.skolem.is_some_and(|owner| owner != command))
        .then(|| {
            let mut module = module.clone();
            module
                .fields
                .retain(|field| field.skolem.is_none_or(|owner| owner == command));
            module
        })
}
