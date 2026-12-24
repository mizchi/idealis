//! `derive name(p: T, s: set T) = e` (#266): a derive with parameters. Type
//! checking puts the checked arguments in place of the parameters at every
//! call and checks the body there, as it expands a `let` or a derive
//! without parameters. The checked model and the JSON IR hold no calls, so
//! every checker sees the expanded expression.
use super::{Expr, Formula, Int, OperatorParam};
use std::collections::BTreeSet;

/// A checked declaration: its parameters and its body as written.
pub(super) struct Operator {
    pub params: Vec<OperatorParam>,
    /// `let` before the value (#393), in order, as written.
    pub bindings: Vec<(String, Expr)>,
    pub body: Expr,
    /// Nodes of the bindings and the body, charged to the expansion budget at every call.
    pub nodes: usize,
}

/// The names an expression calls, binds, and reads without binding them.
#[derive(Default)]
pub(super) struct Names {
    pub calls: BTreeSet<String>,
    pub binders: BTreeSet<String>,
    pub free: BTreeSet<String>,
    /// The binders in the order each first stands.
    pub order: Vec<String>,
}

impl Names {
    pub fn of(expression: &Expr) -> Self {
        let mut names = Self::default();
        names.read(expression);
        names
    }

    pub fn of_formula(formula: &Formula) -> Self {
        let mut names = Self::default();
        names.read_formula(formula);
        names
    }

    /// Adds those of another expression.
    pub fn read(&mut self, expression: &Expr) {
        self.expr(expression, &mut Vec::new());
    }

    pub fn read_formula(&mut self, formula: &Formula) {
        self.formula(formula, &mut Vec::new());
    }

    fn bind(
        &mut self,
        variable: &str,
        scope: &mut Vec<String>,
        inner: impl FnOnce(&mut Self, &mut Vec<String>),
    ) {
        if self.binders.insert(variable.to_owned()) {
            self.order.push(variable.to_owned());
        }
        scope.push(variable.to_owned());
        inner(self, scope);
        scope.pop();
    }

    fn formula(&mut self, formula: &Formula, scope: &mut Vec<String>) {
        match formula {
            Formula::BesideConnective(comparison, _) => self.formula(comparison, scope),
            Formula::Compare(_, left, right) => {
                self.expr(left, scope);
                self.expr(right, scope);
            }
            Formula::Ints(_, left, right) => {
                self.int(left, scope);
                self.int(right, scope);
            }
            Formula::Mult(_, expression)
            | Formula::Empty(expression)
            | Formula::HasTag(expression, _) => self.expr(expression, scope),
            Formula::Not(inner) => self.formula(inner, scope),
            Formula::And(children) => {
                for child in children {
                    self.formula(child, scope);
                }
            }
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                self.formula(left, scope);
                self.formula(right, scope);
            }
            Formula::Quantified(_, variable, _, domain, body) => {
                if let Some(domain) = domain {
                    self.expr(domain, scope);
                }
                self.bind(variable, scope, |names, scope| names.formula(body, scope));
            }
        }
    }

    fn int(&mut self, int: &Int, scope: &mut Vec<String>) {
        match int {
            Int::Count(expression) | Int::Value(expression) | Int::LocatedValue(expression, _) => {
                self.expr(expression, scope);
            }
            Int::Literal(_) => {}
        }
    }

    fn expr(&mut self, expression: &Expr, scope: &mut Vec<String>) {
        match expression {
            Expr::Name(name) => {
                if !scope.contains(name) {
                    self.free.insert(name.clone());
                }
            }
            Expr::None | Expr::Literal(_) => {}
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right)
            | Expr::Range(left, right) => {
                self.expr(left, scope);
                self.expr(right, scope);
            }
            Expr::If(condition, yes, no) => {
                self.formula(condition, scope);
                self.expr(yes, scope);
                self.expr(no, scope);
            }
            Expr::Select(variable, _, domain, predicate) => {
                if let Some(domain) = domain {
                    self.expr(domain, scope);
                }
                self.bind(variable, scope, |names, scope| {
                    names.formula(predicate, scope);
                });
            }
            Expr::Sum(variable, _, domain, body) | Expr::Map(variable, _, domain, body) => {
                self.expr(domain, scope);
                self.bind(variable, scope, |names, scope| names.expr(body, scope));
            }
            Expr::Fold(fold) => {
                self.expr(&fold.domain, scope);
                self.expr(&fold.init, scope);
                self.bind(&fold.element, scope, |names, scope| {
                    names.bind(&fold.accumulator, scope, |names, scope| {
                        names.expr(&fold.body, scope);
                    });
                });
            }
            Expr::Row(relation, rows) => {
                if !scope.contains(relation) {
                    self.free.insert(relation.clone());
                }
                for (key, value) in rows {
                    self.expr(key, scope);
                    self.expr(value, scope);
                }
            }
            Expr::Call(name, arguments) => {
                self.calls.insert(name.clone());
                for argument in arguments {
                    self.expr(argument, scope);
                }
            }
            Expr::Record(_, values) | Expr::Sequence(_, values) | Expr::SetLiteral(values) => {
                for value in values {
                    self.expr(value, scope);
                }
            }
            Expr::Match(subject, arms) => {
                self.expr(subject, scope);
                for arm in arms {
                    match &arm.payload {
                        Some(name) => {
                            self.bind(name, scope, |names, scope| names.expr(&arm.value, scope));
                        }
                        None => self.expr(&arm.value, scope),
                    }
                }
            }
            Expr::With(receiver, fields) => {
                self.expr(receiver, scope);
                for (_, value) in fields {
                    self.expr(value, scope);
                }
            }
            Expr::Count(inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _)
            | Expr::At(_, inner)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner) => self.expr(inner, scope),
            Expr::Variant(_, payload) => {
                if let Some(payload) = payload {
                    self.expr(payload, scope);
                }
            }
        }
    }
}
