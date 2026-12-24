use crate::Kind;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mult {
    Set,
    One,
    Lone,
    Some,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parent {
    /// `extends`: a disjoint part of the parent's atoms.
    Extends,
    /// `in`: any subset of the parent's atoms.
    In,
}
#[derive(Clone)]
pub(crate) struct Signature {
    pub name: String,
    pub mult: Mult,
    pub abstract_: bool,
    pub parent: Option<(Parent, String)>,
    /// `var sig`: the members change from state to state.
    pub var: bool,
}
/// `name: mult A` declares a binary field; `name: A m -> n B` and
/// `name: A -> B -> C` declare fields of arity three and four (plan 0079).
#[derive(Clone)]
pub(crate) struct Field {
    pub name: String,
    pub owner: String,
    /// Signatures of the columns after the owner.
    pub columns: Vec<String>,
    /// Multiplicity of a single-column field.
    pub mult: Mult,
    /// Multiplicities around the arrow of a two-column field.
    pub arrow: Option<(Mult, Mult)>,
    /// `var`: the field changes from state to state (plan 0090).
    pub var: bool,
    /// The declared range and its leading multiplicity, until
    /// `resolve_ranges` turns it into columns (and, unless it is a chain of
    /// signatures, a signature fact).
    pub range: Option<(Option<Mult>, Expr)>,
    /// The command whose skolemized quantifier this relation stands for;
    /// other commands do not see it.
    pub skolem: Option<usize>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unary {
    Not,
    No,
    Some,
    One,
    Lone,
    Transpose,
    Closure,
    Reflexive,
    /// `#e`, an integer (plan 0082).
    Cardinality,
    /// Temporal formulas over a lasso trace and the postfix prime `e'`,
    /// the value of `e` in the next state (plan 0090).
    Always,
    Eventually,
    After,
    Prime,
    /// Past operators: at some state so far, at every state so far, and in
    /// the state before (false in the first state).
    Once,
    Historically,
    Before,
}
impl Unary {
    pub fn temporal(self) -> bool {
        matches!(
            self,
            Self::Always
                | Self::Eventually
                | Self::After
                | Self::Prime
                | Self::Once
                | Self::Historically
                | Self::Before
        )
    }
    pub fn past(self) -> bool {
        matches!(self, Self::Once | Self::Historically | Self::Before)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Binary {
    And,
    Or,
    Implies,
    Iff,
    Equal,
    NotEqual,
    In,
    NotIn,
    Union,
    Difference,
    Intersection,
    Product,
    /// `A m -> n B` with a multiplicity other than `set` on a side. Only a
    /// field range or the right of `in` may hold one; `expand_arrows` turns
    /// both into products and constraints before analysis.
    Arrow(Mult, Mult),
    Join,
    Domain,
    Range,
    /// `a ++ b`: `b` and the rows of `a` whose first atom `b` does not
    /// relate.
    Override,
    /// Integer comparisons (plan 0082).
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    /// Binary temporal operators over a lasso: `a until b` (b at some state
    /// ahead, a at every state before it), `a releases b` (b at every state
    /// ahead up to and including one where a holds), and their past mirrors
    /// `since` and `triggered`.
    Until,
    Releases,
    Since,
    Triggered,
}
impl Binary {
    pub fn temporal(self) -> bool {
        matches!(
            self,
            Self::Until | Self::Releases | Self::Since | Self::Triggered
        )
    }
    pub fn past(self) -> bool {
        matches!(self, Self::Since | Self::Triggered)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quantifier {
    All,
    No,
    Some,
    One,
    Lone,
    /// `{x: A | f}`: not a formula but the relation of the bindings for
    /// which the body holds.
    Comprehension,
}
#[derive(Clone, PartialEq)]
pub(crate) struct Declaration {
    pub names: Vec<String>,
    pub domain: Expr,
    pub disjoint: bool,
}
#[derive(Clone, PartialEq)]
pub(crate) enum Expr {
    Name(String),
    /// `name[arguments]`: a pred/fun call, resolved after parsing; other
    /// names become box joins (plan 0081).
    Apply(String, Vec<Self>),
    /// An integer literal (plan 0082).
    Number(i64),
    Block(Vec<Self>),
    Unary(Unary, Box<Self>),
    Binary(Binary, Box<Self>, Box<Self>),
    Conditional(Box<Self>, Box<Self>, Box<Self>),
    Quantified(Quantifier, Vec<Declaration>, Box<Self>),
}
#[derive(Clone)]
pub(crate) struct RawScope {
    pub overall: Option<usize>,
    pub entries: Vec<(String, usize, bool)>,
    pub bitwidth: usize,
    /// `N steps`: the trace length (plan 0090).
    pub steps: Option<usize>,
}
#[derive(Clone)]
pub(crate) struct RawCommand {
    pub label: String,
    pub kind: Kind,
    pub body: Expr,
    pub scope: RawScope,
    pub expect: Option<u32>,
    /// The assertion a check names, once its body has been replaced by the
    /// assertion with relations skolemized.
    pub target: Option<String>,
}
/// A pred (formula body) or fun (relation body) with its parameters, each
/// of the default `one` multiplicity.
#[derive(Clone)]
pub(crate) struct Predicate {
    pub params: Vec<Declaration>,
    pub body: Expr,
    pub function: bool,
    /// Some parameter is `set`, `lone` or `some`.
    pub higher_order: bool,
    /// The columns of a fun's declared result type; 0 for a pred.
    pub result_columns: usize,
    /// The signature of the first column of a fun's declared result type,
    /// when it is one (`A -> B`).
    pub result_domain: Option<String>,
    /// The signature of the last column of a fun's declared result type,
    /// when it is one.
    pub result_range: Option<String>,
}
/// The height of a tree every pass may walk: the root is one level, and
/// the body of each pred or fun counts at each of its calls, as both
/// backends expand it there. Parsing, type checking, evaluation and the SAT
/// encoding all recurse once per level; on a 1 MiB stack (a Wasm module's
/// default) the SAT encoding overflowed at 87 levels. Each pass refuses a
/// higher tree with `too_high` (issue #307).
pub(crate) const MAX_HEIGHT: usize = 64;

pub(crate) fn too_high() -> crate::Error {
    crate::Error {
        kind: crate::ErrorKind::Resource,
        message: format!("expression height exceeds {MAX_HEIGHT}"),
    }
}

/// Whether an expression uses a temporal operator.
pub(crate) fn uses_temporal(expression: &Expr) -> bool {
    match expression {
        Expr::Name(_) | Expr::Number(_) => false,
        Expr::Apply(_, arguments) => arguments.iter().any(uses_temporal),
        Expr::Block(expressions) => expressions.iter().any(uses_temporal),
        Expr::Unary(operator, child) => operator.temporal() || uses_temporal(child),
        Expr::Binary(operator, left, right) => {
            operator.temporal() || uses_temporal(left) || uses_temporal(right)
        }
        Expr::Conditional(test, yes, no) => {
            [test, yes, no].into_iter().any(|part| uses_temporal(part))
        }
        Expr::Quantified(_, declarations, body) => {
            declarations
                .iter()
                .any(|declaration| uses_temporal(&declaration.domain))
                || uses_temporal(body)
        }
    }
}
/// The deepest nesting of past operators in the expression and the preds and
/// funs it calls. A lasso whose loop is unrolled this many times gives each
/// past operator its value: from that lap on, the past of a state of the
/// loop no longer changes.
pub(crate) fn past_depth(module: &Module, expression: &Expr) -> usize {
    fn depth(module: &Module, expression: &Expr, visiting: &mut Vec<String>) -> usize {
        let call = |name: &String, visiting: &mut Vec<String>| match module.predicates.get(name) {
            Some(predicate) if !visiting.contains(name) => {
                visiting.push(name.clone());
                let inner = depth(module, &predicate.body, visiting);
                visiting.pop();
                inner
            }
            _ => 0,
        };
        match expression {
            Expr::Number(_) => 0,
            Expr::Name(name) => call(name, visiting),
            Expr::Apply(name, arguments) => {
                let inner = call(name, visiting);
                arguments
                    .iter()
                    .map(|argument| depth(module, argument, visiting))
                    .fold(inner, usize::max)
            }
            Expr::Block(parts) => parts
                .iter()
                .map(|part| depth(module, part, visiting))
                .max()
                .unwrap_or(0),
            Expr::Unary(operator, child) => {
                usize::from(operator.past()) + depth(module, child, visiting)
            }
            Expr::Binary(operator, left, right) => {
                usize::from(operator.past())
                    + depth(module, left, visiting).max(depth(module, right, visiting))
            }
            Expr::Conditional(test, yes, no) => [test, yes, no]
                .into_iter()
                .map(|part| depth(module, part, visiting))
                .max()
                .unwrap_or(0),
            Expr::Quantified(_, declarations, body) => {
                let inner = depth(module, body, visiting);
                declarations
                    .iter()
                    .map(|declaration| depth(module, &declaration.domain, visiting))
                    .fold(inner, usize::max)
            }
        }
    }
    depth(module, expression, &mut Vec::new())
}
/// The laps of the loop a command unrolls: the past depth of its facts and
/// body.
pub(crate) fn laps(module: &Module, body: &Expr) -> usize {
    module
        .facts
        .iter()
        .chain([body])
        .map(|expression| past_depth(module, expression))
        .max()
        .unwrap_or(0)
}
impl Module {
    /// Temporal for every command: a var field, or a temporal fact or
    /// predicate (plan 0090).
    fn temporal_everywhere(&self) -> bool {
        self.fields.iter().any(|field| field.var)
            || self.signatures.iter().any(|signature| signature.var)
            || self.facts.iter().any(uses_temporal)
            || self.predicates.values().any(|predicate| {
                uses_temporal(&predicate.body)
                    || predicate
                        .params
                        .iter()
                        .any(|param| uses_temporal(&param.domain))
            })
    }
    /// Whether the command with this (resolved) body is temporal; a static
    /// command beside a temporal one stays static (review of #102).
    pub fn temporal_for(&self, body: &Expr) -> bool {
        self.temporal_everywhere() || uses_temporal(body)
    }
}
impl Predicate {
    pub fn arity(&self) -> usize {
        self.params.iter().map(|param| param.names.len()).sum()
    }
}
#[derive(Clone, Default)]
pub(crate) struct Module {
    pub signatures: Vec<Signature>,
    pub fields: Vec<Field>,
    pub facts: Vec<Expr>,
    /// Bodies of signature facts until `parse` turns them into facts.
    pub signature_facts: Vec<(String, Expr)>,
    /// Preds and funs by name.
    pub predicates: BTreeMap<String, Predicate>,
    pub assertions: BTreeMap<String, Expr>,
    pub commands: Vec<RawCommand>,
    /// Signature indices, parents first; set once by `Model::parse`.
    pub hierarchy: Vec<usize>,
    /// The opened module that declares a signature, field, pred, fun or
    /// assertion; declarations of the model itself have none.
    pub origins: BTreeMap<String, String>,
    /// Signatures bound to an `exactly` parameter of an opened module: their
    /// scope is exact in every command.
    pub exact_signatures: BTreeSet<String>,
    /// `sig S in A + B`: the parents of `S` after the first, which
    /// `Signature::parent` holds. Analysis refuses them; the outline lists
    /// them.
    pub other_parents: BTreeMap<String, Vec<String>>,
    /// The instances of `util/ordering` an enum opens: the prefixes of their
    /// names, which the outline shows only where the model reaches them.
    pub enum_orderings: BTreeSet<String>,
    /// `(elem, first, next)` of each `pred/totalOrder[elem, first, next]`
    /// that is the whole signature fact of a static `one sig` owning the
    /// fields `first` and `next`, as `util/ordering`'s `Ord` is. The fact
    /// holds unconditionally, so SAT may fix the order (plan 0183).
    pub total_orders: Vec<(String, String, String)>,
}
