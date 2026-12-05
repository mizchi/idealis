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
#[derive(Clone, Copy)]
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
}
#[derive(Clone, Copy)]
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
}
#[derive(Clone, Copy)]
pub(crate) enum Quantifier {
    All,
    No,
    Some,
    One,
    Lone,
}
#[derive(Clone)]
pub(crate) struct Declaration {
    pub names: Vec<String>,
    pub domain: Expr,
    pub disjoint: bool,
}
#[derive(Clone)]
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
}
/// Whether an expression uses a temporal operator.
pub(crate) fn uses_temporal(expression: &Expr) -> bool {
    match expression {
        Expr::Name(_) | Expr::Number(_) => false,
        Expr::Apply(_, arguments) => arguments.iter().any(uses_temporal),
        Expr::Block(expressions) => expressions.iter().any(uses_temporal),
        Expr::Unary(operator, child) => {
            matches!(
                operator,
                Unary::Always | Unary::Eventually | Unary::After | Unary::Prime
            ) || uses_temporal(child)
        }
        Expr::Binary(_, left, right) => uses_temporal(left) || uses_temporal(right),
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
impl Module {
    /// Temporal for every command: a var field, or a temporal fact or
    /// predicate (plan 0090).
    fn temporal_everywhere(&self) -> bool {
        self.fields.iter().any(|field| field.var)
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
}
