//! The kernel IR as JSON, version 1 (plan 0108): the contract every
//! adapter writes. It is the Idealis syntax tree before type checking;
//! `from_json` reads it and `idealis_model::validate` checks it, so an adapter
//! never decides typing. Expressions and formulas are trees tagged by
//! `op`; unknown tags and fields are rejected.
use idealis_model::{
    Arith, Compare, Expr, Extremum, Fold, Formula, Int, IntCompare, Model, Mult, Quantifier, SetOp,
    Shape,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ir {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub sigs: Vec<String>,
    /// Named members of a sig (#276), its first atoms in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sig_members: Vec<Named>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub entity_definitions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub entity_translations: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub enums: Vec<Named>,
    /// `sig Month = 1..maxMonth` (#271).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<RangeIr>,
    #[serde(default)]
    pub sums: Vec<Named>,
    #[serde(default)]
    pub records: Vec<RecordIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<SequenceIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantIr>,
    #[serde(default)]
    pub relations: Vec<RelationIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derivations: Vec<DerivationIr>,
    #[serde(default)]
    pub facts: Vec<F>,
    #[serde(default)]
    pub init: Vec<F>,
    #[serde(default)]
    pub actions: Vec<ActionIr>,
    #[serde(default)]
    pub checks: Vec<CheckIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temporal: Vec<TemporalIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<TransitionIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fairness: Vec<FairnessIr>,
    pub scope: ScopeIr,
    /// Verdicts written with `expect`, or restated by the config the IR
    /// was generated for, by property name (issue #245). A property not
    /// named here expects the default for its kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub expectations: BTreeMap<String, ExpectationIr>,
    /// The checks of the config the IR was generated for, when that config
    /// lists them (#283). The other properties are skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<SelectionIr>,
    /// Properties marked `unchecked` (#304): checked only when `selection`
    /// names them. An IR without the field checks every property.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
    /// Parts of the source the adapter could not write in the IR.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted: Vec<Omitted>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionIr {
    pub config: String,
    pub checks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub name: String,
    pub members: Vec<String>,
}

/// A sort of the integers from `low` to `high` (#271).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeIr {
    pub name: String,
    pub low: E,
    pub high: E,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub sort: String,
    /// The name the source writes for a parameter that a composition
    /// renamed (#227). Typing uses `name`; outputs show this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
}

/// A behavior parameter. `domain` (#321) is the set expression it ranges
/// over; its `sort` is the set's element sort, and the behavior's guards
/// hold `name in domain`, so a reader without domains ranges over the sort
/// and keeps the same steps. Reading an IR whose guards lack it adds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamIr {
    pub name: String,
    pub sort: String,
    /// The name the source writes for a parameter that a composition
    /// renamed (#227), as for `Field`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<E>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DerivationIr {
    pub name: String,
    pub value: E,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordIr {
    pub name: String,
    pub fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<DataKindIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "where")]
    pub refinements: Vec<RefinementIr>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefinementIr {
    pub left: RefinementOperandIr,
    pub op: String,
    pub right: RefinementOperandIr,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefinementOperandIr {
    Field(Vec<String>),
    Literal(i64),
}

impl From<&idealis_model::RefinementOperand> for RefinementOperandIr {
    fn from(operand: &idealis_model::RefinementOperand) -> Self {
        match operand {
            idealis_model::RefinementOperand::Field(path) => Self::Field(path.clone()),
            idealis_model::RefinementOperand::Literal(n) => Self::Literal(*n),
        }
    }
}

impl From<&RefinementOperandIr> for idealis_model::RefinementOperand {
    fn from(operand: &RefinementOperandIr) -> Self {
        match operand {
            RefinementOperandIr::Field(path) => Self::Field(path.clone()),
            RefinementOperandIr::Literal(n) => Self::Literal(*n),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataKindIr {
    Newtype,
    Record,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceIr {
    pub name: String,
    pub element: String,
    pub max: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantIr {
    pub name: String,
    pub cases: Vec<CaseIr>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseIr {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MultIr {
    Set,
    Lone,
    One,
    Some,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ShapeIr {
    Unary {
        sort: String,
        mult: MultIr,
    },
    Binary {
        from: String,
        to: String,
        mult: MultIr,
    },
}

/// The verdict a property is expected to have (`expect`, plan 0164).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExpectationIr {
    Holds,
    Violated,
    Reachable,
    Unreachable,
}

impl From<idealis_model::Expectation> for ExpectationIr {
    fn from(expectation: idealis_model::Expectation) -> Self {
        use idealis_model::Expectation;
        match expectation {
            Expectation::Holds => Self::Holds,
            Expectation::Violated => Self::Violated,
            Expectation::Reachable => Self::Reachable,
            Expectation::Unreachable => Self::Unreachable,
        }
    }
}

impl From<ExpectationIr> for idealis_model::Expectation {
    fn from(expectation: ExpectationIr) -> Self {
        match expectation {
            ExpectationIr::Holds => Self::Holds,
            ExpectationIr::Violated => Self::Violated,
            ExpectationIr::Reachable => Self::Reachable,
            ExpectationIr::Unreachable => Self::Unreachable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationIr {
    pub name: String,
    pub var: bool,
    /// `const` (#319): a fact must pin the rel. IR written before `const`
    /// has no field and reads as a plain rel.
    #[serde(default, rename = "const", skip_serializing_if = "is_false")]
    pub constant: bool,
    pub shape: ShapeIr,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionIr {
    pub name: String,
    /// The behavior that has this action as an alternative (#275), unless
    /// the action is the behavior. The alternatives of one behavior have
    /// one result, of which each may return a value of its own (#409).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior: Option<String>,
    #[serde(default)]
    pub params: Vec<ParamIr>,
    #[serde(default)]
    pub guards: Vec<F>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
    /// The value a step gives its caller (#395). It is no part of the
    /// state, so a reader that answers properties may ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ResultIr>,
}

/// `-> name: T` with `return value` (#395); `mult` is `one`, `lone` or
/// `set`. `value` is read in the state before the step, and `after` in it
/// reads the state after the step, as in a transition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultIr {
    pub name: String,
    /// As for a parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    pub sort: String,
    pub mult: MultIr,
    pub value: E,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub var: String,
    pub value: E,
    /// `value` with `after` of a variable where the source reads `x'`, what
    /// the same step assigns to `x` (#410). A reader that runs the step uses
    /// `value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<E>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckKind {
    Invariant,
    Reachable,
    /// `formula` is the `unless` condition, `false` without one (issue #272).
    Deadlock,
    /// `formula` is the condition that a path from every reachable state
    /// leads to (#441).
    #[serde(rename = "always_reachable")]
    AlwaysReachable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckIr {
    pub name: String,
    pub kind: CheckKind,
    /// What an `always_reachable` check asks of each value of (#443).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Field>,
    pub formula: F,
    /// The states an `always_reachable` check does not ask about (#442).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless: Option<F>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionIr {
    pub name: String,
    /// The one action the check is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// The actions of a check on a behavior with alternatives (#275).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    /// What a step of these actions has to satisfy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<F>,
    /// In place of `formula`, one for each of `actions`, in their order:
    /// the property reads the result, and the alternatives return different
    /// values (#409).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<F>,
    /// The formula with the behavior's result by its `name` where the source
    /// reads it (#400). A reader that answers the property uses `formula` or
    /// `formulas`; one that changes a behavior's `result` puts the new value
    /// here (#402).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<F>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemporalIr {
    pub name: String,
    pub formula: F,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Field>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<F>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fairness: Option<Vec<FairnessIr>>,
    /// `eventually always`: `<>[]formula` (plan 0166).
    #[serde(default, skip_serializing_if = "is_false")]
    pub always: bool,
    /// `until` and `unless`: the condition that lasts from the trigger (#323).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<UntilIr>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UntilIr {
    pub hold: F,
    /// `until`; false for `unless`.
    pub strong: bool,
}

/// `action` is the first operation; `or` holds the rest of a group,
/// `weak (a | b)` (plan 0166).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum FairnessIr {
    Weak {
        action: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        or: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        each: bool,
    },
    Strong {
        action: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        or: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        each: bool,
    },
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeIr {
    #[serde(default)]
    pub sizes: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ints: Option<(i64, i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Omitted {
    pub name: String,
    pub reason: String,
}

/// An expression: a set or relation, or one integer or record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum E {
    Name {
        name: String,
    },
    None,
    If {
        condition: Box<F>,
        then: Box<E>,
        otherwise: Box<E>,
    },
    Select {
        var: String,
        sort: String,
        /// The set expression bounding `var` (#242); absent: every atom of
        /// `sort`. With a domain, the checker derives `sort` again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        domain: Option<Box<E>>,
        predicate: Box<F>,
    },
    /// `sum(var: domain | body)` (plan 0166). The atom sort is the
    /// domain's, so the checker derives it again when loading.
    Sum {
        var: String,
        domain: Box<E>,
        body: Box<E>,
    },
    /// `map(var: domain | body)` (#318). The key sort is the domain's, so
    /// the checker derives it again when loading.
    Map {
        var: String,
        domain: Box<E>,
        body: Box<E>,
    },
    /// `fold(var: domain, acc = init | body)` (#386). The checker derives
    /// both sorts again when loading.
    Fold {
        var: String,
        acc: String,
        /// The type of `acc` where the source writes it, or where it is a
        /// relation or a set (#440); absent: one value, of the type of `init`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shape: Option<ShapeIr>,
        domain: Box<E>,
        init: Box<E>,
        body: Box<E>,
    },
    Union {
        left: Box<E>,
        right: Box<E>,
    },
    SetUnion {
        left: Box<E>,
        right: Box<E>,
    },
    Override {
        left: Box<E>,
        right: Box<E>,
    },
    WithoutKeys {
        relation: Box<E>,
        keys: Box<E>,
    },
    Difference {
        left: Box<E>,
        right: Box<E>,
    },
    SetDifference {
        left: Box<E>,
        right: Box<E>,
    },
    Intersection {
        left: Box<E>,
        right: Box<E>,
    },
    Product {
        left: Box<E>,
        right: Box<E>,
    },
    Join {
        left: Box<E>,
        right: Box<E>,
    },
    Literal {
        value: i64,
    },
    Count {
        of: Box<E>,
    },
    Add {
        left: Box<E>,
        right: Box<E>,
    },
    Sub {
        left: Box<E>,
        right: Box<E>,
    },
    Mul {
        left: Box<E>,
        right: Box<E>,
    },
    /// `left / right`, rounded down, and `left % right` (#384); the right
    /// side is a positive literal or a constant relation.
    Div {
        left: Box<E>,
        right: Box<E>,
    },
    Mod {
        left: Box<E>,
        right: Box<E>,
    },
    /// `low..high` (#267); unary minus is `sub` from 0.
    Range {
        low: Box<E>,
        high: Box<E>,
    },
    /// `max(of)` and `min(of)` of a set of integers (#267).
    Max {
        of: Box<E>,
    },
    Min {
        of: Box<E>,
    },
    /// `choose(var: of)` (#320): the least element of `of`. A `choose`
    /// with a predicate is written over its `select`. The element sort and
    /// whether the set is known nonempty are derived again when loading.
    Choose {
        of: Box<E>,
    },
    Sequence {
        name: String,
        items: Vec<E>,
    },
    Append {
        seq: Box<E>,
        item: Box<E>,
    },
    Tail {
        of: Box<E>,
    },
    Take {
        seq: Box<E>,
        count: Box<E>,
    },
    RemoveAt {
        seq: Box<E>,
        index: Box<E>,
    },
    Length {
        of: Box<E>,
    },
    Elements {
        of: Box<E>,
    },
    RemoveAll {
        seq: Box<E>,
        excluded: Box<E>,
    },
    Keys {
        of: Box<E>,
    },
    Closure {
        of: Box<E>,
    },
    ReachableFrom {
        roots: Box<E>,
        edges: Box<E>,
    },
    Index {
        seq: Box<E>,
        index: Box<E>,
    },
    Variant {
        tag: String,
        payload: Option<Box<E>>,
    },
    Before {
        of: Box<E>,
    },
    After {
        of: Box<E>,
    },
    Payload {
        of: Box<E>,
        tag: String,
    },
    Record {
        name: String,
        fields: Vec<E>,
    },
}

/// An integer in a comparison: `#e`, a literal, or one integer value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum I {
    Count { of: E },
    Literal { value: i64 },
    Value { of: E },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum F {
    In {
        left: E,
        right: E,
    },
    NotIn {
        left: E,
        right: E,
    },
    Eq {
        left: E,
        right: E,
    },
    Ne {
        left: E,
        right: E,
    },
    Lt {
        left: I,
        right: I,
    },
    Le {
        left: I,
        right: I,
    },
    Gt {
        left: I,
        right: I,
    },
    Ge {
        left: I,
        right: I,
    },
    IntEq {
        left: I,
        right: I,
    },
    IntNe {
        left: I,
        right: I,
    },
    HasTag {
        of: E,
        tag: String,
    },
    Some {
        of: E,
    },
    One {
        of: E,
    },
    Lone {
        of: E,
    },
    No {
        of: E,
    },
    Not {
        arg: Box<F>,
    },
    And {
        args: Vec<F>,
    },
    Or {
        left: Box<F>,
        right: Box<F>,
    },
    Implies {
        left: Box<F>,
        right: Box<F>,
    },
    All {
        var: String,
        sort: String,
        /// The set expression bounding `var` (#242); absent: every atom of
        /// `sort`. With a domain, the checker derives `sort` again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        domain: Option<Box<E>>,
        body: Box<F>,
    },
    Exists {
        var: String,
        sort: String,
        /// The set expression bounding `var` (#242); absent: every atom of
        /// `sort`. With a domain, the checker derives `sort` again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        domain: Option<Box<E>>,
        body: Box<F>,
    },
}

fn shape(shape: &Shape) -> ShapeIr {
    match shape {
        Shape::Unary { sig, mult: m } => ShapeIr::Unary {
            sort: sig.clone(),
            mult: mult(*m),
        },
        Shape::Binary { from, to, mult: m } => ShapeIr::Binary {
            from: from.clone(),
            to: to.clone(),
            mult: mult(*m),
        },
    }
}

fn shape_back(shape: &ShapeIr) -> Shape {
    match shape {
        ShapeIr::Unary { sort, mult: m } => Shape::Unary {
            sig: sort.clone(),
            mult: mult_back(*m),
        },
        ShapeIr::Binary { from, to, mult: m } => Shape::Binary {
            from: from.clone(),
            to: to.clone(),
            mult: mult_back(*m),
        },
    }
}

fn mult(m: Mult) -> MultIr {
    match m {
        Mult::Set => MultIr::Set,
        Mult::Lone => MultIr::Lone,
        Mult::One => MultIr::One,
        Mult::Some => MultIr::Some,
    }
}

fn mult_back(m: MultIr) -> Mult {
    match m {
        MultIr::Set => Mult::Set,
        MultIr::Lone => Mult::Lone,
        MultIr::One => Mult::One,
        MultIr::Some => Mult::Some,
    }
}

fn expr(e: &Expr) -> Result<E, String> {
    let pair =
        |l: &Expr, r: &Expr| -> Result<_, String> { Ok((Box::new(expr(l)?), Box::new(expr(r)?))) };
    Ok(match e {
        Expr::Name(name) => E::Name { name: name.clone() },
        Expr::Field(receiver, field) => E::Join {
            left: Box::new(expr(receiver)?),
            right: Box::new(E::Name {
                name: field.clone(),
            }),
        },
        Expr::None => E::None,
        Expr::If(condition, yes, no) => E::If {
            condition: Box::new(formula(condition)?),
            then: Box::new(expr(yes)?),
            otherwise: Box::new(expr(no)?),
        },
        Expr::Select(var, sort, domain, predicate) => E::Select {
            var: var.clone(),
            sort: sort.clone(),
            domain: domain.as_deref().map(expr).transpose()?.map(Box::new),
            predicate: Box::new(formula(predicate)?),
        },
        Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
        Expr::Call(..) => unreachable!("calls are removed by type checking"),
        Expr::With(..) => unreachable!("with is removed by type checking"),
        Expr::Match(..) => unreachable!("match is removed by type checking"),
        Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
        Expr::Sum(var, _, domain, body) => E::Sum {
            var: var.clone(),
            domain: Box::new(expr(domain)?),
            body: Box::new(expr(body)?),
        },
        Expr::Map(var, _, domain, body) => E::Map {
            var: var.clone(),
            domain: Box::new(expr(domain)?),
            body: Box::new(expr(body)?),
        },
        Expr::Fold(fold) => E::Fold {
            var: fold.element.clone(),
            acc: fold.accumulator.clone(),
            shape: fold.accumulator_type.as_ref().map(shape),
            domain: Box::new(expr(&fold.domain)?),
            init: Box::new(expr(&fold.init)?),
            body: Box::new(expr(&fold.body)?),
        },
        Expr::Binary(op, l, r) => {
            let (left, right) = pair(l, r)?;
            match op {
                SetOp::Union => E::Union { left, right },
                SetOp::SetUnion => E::SetUnion { left, right },
                SetOp::Override => E::Override { left, right },
                SetOp::WithoutKeys => E::WithoutKeys {
                    relation: left,
                    keys: right,
                },
                SetOp::Difference => E::Difference { left, right },
                SetOp::SetDifference => E::SetDifference { left, right },
                SetOp::Intersection => E::Intersection { left, right },
                SetOp::Product => E::Product { left, right },
                SetOp::Join => E::Join { left, right },
                SetOp::Multiply => E::Mul { left, right },
                SetOp::Divide => E::Div { left, right },
                SetOp::Remainder => E::Mod { left, right },
            }
        }
        Expr::Literal(value) => E::Literal { value: *value },
        Expr::Count(of) => E::Count {
            of: Box::new(expr(of)?),
        },
        Expr::Arith(op, l, r) => {
            let (left, right) = pair(l, r)?;
            match op {
                Arith::Add => E::Add { left, right },
                Arith::Sub => E::Sub { left, right },
                Arith::Mul => E::Mul { left, right },
                Arith::Div => E::Div { left, right },
                Arith::Mod => E::Mod { left, right },
            }
        }
        Expr::Range(low, high) => {
            let (low, high) = pair(low, high)?;
            E::Range { low, high }
        }
        Expr::Extremum(extremum, of) => {
            let of = Box::new(expr(of)?);
            match extremum {
                Extremum::Max => E::Max { of },
                Extremum::Min => E::Min { of },
            }
        }
        Expr::Choose(_, _, of) => E::Choose {
            of: Box::new(expr(of)?),
        },
        Expr::Sequence(name, items) => E::Sequence {
            name: name.clone(),
            items: items.iter().map(expr).collect::<Result<_, _>>()?,
        },
        Expr::Append(seq, item) => E::Append {
            seq: Box::new(expr(seq)?),
            item: Box::new(expr(item)?),
        },
        Expr::Tail(seq) => E::Tail {
            of: Box::new(expr(seq)?),
        },
        Expr::Take(seq, count) => E::Take {
            seq: Box::new(expr(seq)?),
            count: Box::new(expr(count)?),
        },
        Expr::RemoveAt(seq, index) => E::RemoveAt {
            seq: Box::new(expr(seq)?),
            index: Box::new(expr(index)?),
        },
        Expr::Length(seq) => E::Length {
            of: Box::new(expr(seq)?),
        },
        Expr::RemoveAll(seq, excluded) => E::RemoveAll {
            seq: Box::new(expr(seq)?),
            excluded: Box::new(expr(excluded)?),
        },
        Expr::Closure(edges) => E::Closure {
            of: Box::new(expr(edges)?),
        },
        Expr::Keys(relation) => E::Keys {
            of: Box::new(expr(relation)?),
        },
        Expr::ReachableFrom(roots, edges) => E::ReachableFrom {
            roots: Box::new(expr(roots)?),
            edges: Box::new(expr(edges)?),
        },
        Expr::Elements(seq) => E::Elements {
            of: Box::new(expr(seq)?),
        },
        Expr::Index(seq, index) => E::Index {
            seq: Box::new(expr(seq)?),
            index: Box::new(expr(index)?),
        },
        Expr::Variant(tag, payload) => E::Variant {
            tag: tag.clone(),
            payload: payload.as_deref().map(expr).transpose()?.map(Box::new),
        },
        Expr::Payload(of, tag) => E::Payload {
            of: Box::new(expr(of)?),
            tag: tag.clone(),
        },
        Expr::At(phase, value) => {
            let of = Box::new(expr(value)?);
            match phase {
                idealis_model::Phase::Before => E::Before { of },
                idealis_model::Phase::After => E::After { of },
            }
        }
        Expr::Record(name, fields) => E::Record {
            name: name.clone(),
            fields: fields.iter().map(expr).collect::<Result<_, _>>()?,
        },
    })
}

fn expr_back(e: &E) -> Expr {
    let pair = |l: &E, r: &E| (Box::new(expr_back(l)), Box::new(expr_back(r)));
    match e {
        E::Name { name } => Expr::Name(name.clone()),
        E::None => Expr::None,
        E::If {
            condition,
            then,
            otherwise,
        } => Expr::If(
            Box::new(formula_back(condition)),
            Box::new(expr_back(then)),
            Box::new(expr_back(otherwise)),
        ),
        E::Select {
            var,
            sort,
            domain,
            predicate,
        } => Expr::Select(
            var.clone(),
            sort.clone(),
            domain.as_deref().map(|domain| Box::new(expr_back(domain))),
            Box::new(formula_back(predicate)),
        ),
        E::Sum { var, domain, body } => Expr::Sum(
            var.clone(),
            String::new(),
            Box::new(expr_back(domain)),
            Box::new(expr_back(body)),
        ),
        E::Map { var, domain, body } => Expr::Map(
            var.clone(),
            String::new(),
            Box::new(expr_back(domain)),
            Box::new(expr_back(body)),
        ),
        E::Fold {
            var,
            acc,
            shape,
            domain,
            init,
            body,
        } => Expr::Fold(Box::new(Fold {
            element: var.clone(),
            element_sort: String::new(),
            accumulator: acc.clone(),
            accumulator_sort: String::new(),
            accumulator_type: shape.as_ref().map(shape_back),
            domain: expr_back(domain),
            init: expr_back(init),
            body: expr_back(body),
        })),
        E::Union { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Union, l, r)
        }
        E::SetUnion { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::SetUnion, l, r)
        }
        E::Override { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Override, l, r)
        }
        E::WithoutKeys { relation, keys } => {
            let (relation, keys) = pair(relation, keys);
            Expr::Binary(SetOp::WithoutKeys, relation, keys)
        }
        E::Difference { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Difference, l, r)
        }
        E::SetDifference { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::SetDifference, l, r)
        }
        E::Intersection { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Intersection, l, r)
        }
        E::Product { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Product, l, r)
        }
        E::Join { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Binary(SetOp::Join, l, r)
        }
        E::Literal { value } => Expr::Literal(*value),
        E::Count { of } => Expr::Count(Box::new(expr_back(of))),
        // Arithmetic stays explicit; the checker types it.
        E::Add { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Arith(Arith::Add, l, r)
        }
        E::Sub { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Arith(Arith::Sub, l, r)
        }
        E::Mul { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Arith(Arith::Mul, l, r)
        }
        E::Div { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Arith(Arith::Div, l, r)
        }
        E::Mod { left, right } => {
            let (l, r) = pair(left, right);
            Expr::Arith(Arith::Mod, l, r)
        }
        E::Range { low, high } => {
            let (low, high) = pair(low, high);
            Expr::Range(low, high)
        }
        E::Max { of } => Expr::Extremum(Extremum::Max, Box::new(expr_back(of))),
        E::Min { of } => Expr::Extremum(Extremum::Min, Box::new(expr_back(of))),
        E::Choose { of } => Expr::Choose(String::new(), false, Box::new(expr_back(of))),
        E::Sequence { name, items } => {
            Expr::Sequence(name.clone(), items.iter().map(expr_back).collect())
        }
        E::Append { seq, item } => {
            Expr::Append(Box::new(expr_back(seq)), Box::new(expr_back(item)))
        }
        E::Tail { of } => Expr::Tail(Box::new(expr_back(of))),
        E::Take { seq, count } => Expr::Take(Box::new(expr_back(seq)), Box::new(expr_back(count))),
        E::RemoveAt { seq, index } => {
            Expr::RemoveAt(Box::new(expr_back(seq)), Box::new(expr_back(index)))
        }
        E::Length { of } => Expr::Length(Box::new(expr_back(of))),
        E::RemoveAll { seq, excluded } => {
            Expr::RemoveAll(Box::new(expr_back(seq)), Box::new(expr_back(excluded)))
        }
        E::Closure { of } => Expr::Closure(Box::new(expr_back(of))),
        E::Keys { of } => Expr::Keys(Box::new(expr_back(of))),
        E::ReachableFrom { roots, edges } => {
            Expr::ReachableFrom(Box::new(expr_back(roots)), Box::new(expr_back(edges)))
        }
        E::Elements { of } => Expr::Elements(Box::new(expr_back(of))),
        E::Index { seq, index } => {
            Expr::Index(Box::new(expr_back(seq)), Box::new(expr_back(index)))
        }
        E::Variant { tag, payload } => Expr::Variant(
            tag.clone(),
            payload.as_ref().map(|v| Box::new(expr_back(v))),
        ),
        E::Payload { of, tag } => Expr::Payload(Box::new(expr_back(of)), tag.clone()),
        E::Before { of } => Expr::At(idealis_model::Phase::Before, Box::new(expr_back(of))),
        E::After { of } => Expr::At(idealis_model::Phase::After, Box::new(expr_back(of))),
        E::Record { name, fields } => {
            Expr::Record(name.clone(), fields.iter().map(expr_back).collect())
        }
    }
}

fn int(i: &Int) -> Result<I, String> {
    Ok(match i {
        Int::Count(e) => I::Count { of: expr(e)? },
        Int::Literal(value) => I::Literal { value: *value },
        Int::Value(e) | Int::LocatedValue(e, _) => I::Value { of: expr(e)? },
    })
}

fn int_back(i: &I) -> Int {
    match i {
        I::Count { of } => Int::Count(expr_back(of)),
        I::Literal { value } => Int::Literal(*value),
        I::Value { of } => Int::Value(expr_back(of)),
    }
}

fn formula(f: &Formula) -> Result<F, String> {
    Ok(match f {
        Formula::BesideConnective(..) => {
            unreachable!("comparisons beside a connective are removed by type checking")
        }
        Formula::Compare(op, l, r) => {
            let (left, right) = (expr(l)?, expr(r)?);
            match op {
                Compare::In => F::In { left, right },
                Compare::NotIn => F::NotIn { left, right },
                Compare::Equal => F::Eq { left, right },
                Compare::NotEqual => F::Ne { left, right },
            }
        }
        Formula::Ints(op, l, r) => {
            let (left, right) = (int(l)?, int(r)?);
            match op {
                IntCompare::Less => F::Lt { left, right },
                IntCompare::LessEqual => F::Le { left, right },
                IntCompare::Greater => F::Gt { left, right },
                IntCompare::GreaterEqual => F::Ge { left, right },
                IntCompare::Equal => F::IntEq { left, right },
                IntCompare::NotEqual => F::IntNe { left, right },
            }
        }
        Formula::Mult(m, e) => {
            let of = expr(e)?;
            match m {
                Mult::Some => F::Some { of },
                Mult::One => F::One { of },
                Mult::Lone => F::Lone { of },
                Mult::Set => return Err("a `set` multiplicity formula".into()),
            }
        }
        Formula::HasTag(of, tag) => F::HasTag {
            of: expr(of)?,
            tag: tag.clone(),
        },
        Formula::Empty(e) => F::No { of: expr(e)? },
        Formula::Not(inner) => F::Not {
            arg: Box::new(formula(inner)?),
        },
        Formula::And(parts) => F::And {
            args: parts.iter().map(formula).collect::<Result<_, _>>()?,
        },
        Formula::Or(l, r) => F::Or {
            left: Box::new(formula(l)?),
            right: Box::new(formula(r)?),
        },
        Formula::Implies(l, r) => F::Implies {
            left: Box::new(formula(l)?),
            right: Box::new(formula(r)?),
        },
        Formula::Quantified(q, var, sort, domain, body) => {
            let (var, sort, body) = (var.clone(), sort.clone(), Box::new(formula(body)?));
            let domain = domain.as_deref().map(expr).transpose()?.map(Box::new);
            match q {
                Quantifier::All => F::All {
                    var,
                    sort,
                    domain,
                    body,
                },
                Quantifier::Some => F::Exists {
                    var,
                    sort,
                    domain,
                    body,
                },
            }
        }
    })
}

fn formula_back(f: &F) -> Formula {
    let cmp = |op, l: &E, r: &E| Formula::Compare(op, expr_back(l), expr_back(r));
    let ints = |op, l: &I, r: &I| Formula::Ints(op, int_back(l), int_back(r));
    match f {
        F::In { left, right } => cmp(Compare::In, left, right),
        F::HasTag { of, tag } => Formula::HasTag(expr_back(of), tag.clone()),
        F::NotIn { left, right } => cmp(Compare::NotIn, left, right),
        F::Eq { left, right } => cmp(Compare::Equal, left, right),
        F::Ne { left, right } => cmp(Compare::NotEqual, left, right),
        F::Lt { left, right } => ints(IntCompare::Less, left, right),
        F::Le { left, right } => ints(IntCompare::LessEqual, left, right),
        F::Gt { left, right } => ints(IntCompare::Greater, left, right),
        F::Ge { left, right } => ints(IntCompare::GreaterEqual, left, right),
        F::IntEq { left, right } => ints(IntCompare::Equal, left, right),
        F::IntNe { left, right } => ints(IntCompare::NotEqual, left, right),
        F::Some { of } => Formula::Mult(Mult::Some, expr_back(of)),
        F::One { of } => Formula::Mult(Mult::One, expr_back(of)),
        F::Lone { of } => Formula::Mult(Mult::Lone, expr_back(of)),
        F::No { of } => Formula::Empty(expr_back(of)),
        F::Not { arg } => Formula::Not(Box::new(formula_back(arg))),
        F::And { args } => Formula::And(args.iter().map(formula_back).collect()),
        F::Or { left, right } => {
            Formula::Or(Box::new(formula_back(left)), Box::new(formula_back(right)))
        }
        F::Implies { left, right } => {
            Formula::Implies(Box::new(formula_back(left)), Box::new(formula_back(right)))
        }
        F::All {
            var,
            sort,
            domain,
            body,
        } => Formula::Quantified(
            Quantifier::All,
            var.clone(),
            sort.clone(),
            domain.as_deref().map(|domain| Box::new(expr_back(domain))),
            Box::new(formula_back(body)),
        ),
        F::Exists {
            var,
            sort,
            domain,
            body,
        } => Formula::Quantified(
            Quantifier::Some,
            var.clone(),
            sort.clone(),
            domain.as_deref().map(|domain| Box::new(expr_back(domain))),
            Box::new(formula_back(body)),
        ),
    }
}

/// The IR of a checked model. Bool, which the checker adds, is left out.
fn fairness(rule: &idealis_model::Fairness) -> FairnessIr {
    let (first, rest) = rule
        .actions
        .split_first()
        .expect("a checked fairness rule names an operation");
    let (action, or, each) = (first.clone(), rest.to_vec(), rule.each);
    match rule.kind {
        idealis_model::FairnessKind::Weak => FairnessIr::Weak { action, or, each },
        idealis_model::FairnessKind::Strong => FairnessIr::Strong { action, or, each },
    }
}

fn fairness_back(rule: &FairnessIr) -> idealis_model::Fairness {
    let (kind, action, or, each) = match rule {
        FairnessIr::Weak { action, or, each } => {
            (idealis_model::FairnessKind::Weak, action, or, each)
        }
        FairnessIr::Strong { action, or, each } => {
            (idealis_model::FairnessKind::Strong, action, or, each)
        }
    };
    idealis_model::Fairness {
        kind,
        actions: std::iter::once(action).chain(or).cloned().collect(),
        each: *each,
    }
}

fn fields_back(fields: &[Field]) -> Vec<(String, String)> {
    let pair = |field: &Field| (field.name.clone(), field.sort.clone());
    fields.iter().map(pair).collect()
}

/// The written name of a renamed parameter, when it differs.
fn written(model: &Model, declaration: &str, parameter: &str) -> Option<String> {
    let written = model.written_parameter(declaration, parameter);
    (written != parameter).then(|| written.to_owned())
}

pub fn to_ir(model: &Model) -> Result<Ir, String> {
    let named = |items: &[(String, Vec<String>)]| -> Vec<Named> {
        items
            .iter()
            .filter(|(name, _)| name != idealis_model::BOOL)
            .map(|(name, members)| Named {
                name: name.clone(),
                members: members.clone(),
            })
            .collect()
    };
    let fields = |property: &str, params: &[(String, String)]| -> Vec<Field> {
        params
            .iter()
            .map(|(name, sort)| Field {
                name: name.clone(),
                sort: sort.clone(),
                written: written(model, property, name),
            })
            .collect()
    };
    Ok(Ir {
        version: VERSION,
        name: model.name.clone(),
        sigs: model.sigs.clone(),
        sig_members: model
            .sig_members
            .iter()
            .map(|(name, members)| Named {
                name: name.clone(),
                members: members.clone(),
            })
            .collect(),
        entity_definitions: model.entity_definitions.clone(),
        entity_translations: model.entity_translations.clone(),
        enums: named(&model.enums),
        ranges: model
            .ranges
            .iter()
            .map(|range| {
                Ok(RangeIr {
                    name: range.name.clone(),
                    low: expr(&range.low)?,
                    high: expr(&range.high)?,
                })
            })
            .collect::<Result<_, String>>()?,
        sums: named(&model.sums),
        records: model
            .records
            .iter()
            .map(|r| RecordIr {
                name: r.name.clone(),
                data: r.data.map(|kind| match kind {
                    idealis_model::DataKind::Newtype => DataKindIr::Newtype,
                    idealis_model::DataKind::Record => DataKindIr::Record,
                }),
                refinements: r
                    .refinements
                    .iter()
                    .map(|clause| RefinementIr {
                        left: (&clause.left).into(),
                        op: clause.symbol().into(),
                        right: (&clause.right).into(),
                    })
                    .collect(),
                fields: r
                    .fields
                    .iter()
                    .map(|(name, sort)| Field {
                        name: name.clone(),
                        sort: sort.clone(),
                        written: None,
                    })
                    .collect(),
            })
            .collect(),
        sequences: model
            .sequences
            .iter()
            .map(|s| SequenceIr {
                name: s.name.clone(),
                element: s.element.clone(),
                max: s.max,
            })
            .collect(),
        variants: model
            .variants
            .iter()
            .map(|v| VariantIr {
                name: v.name.clone(),
                cases: v
                    .cases
                    .iter()
                    .map(|c| CaseIr {
                        tag: c.tag.clone(),
                        payload: c.payload.clone(),
                    })
                    .collect(),
            })
            .collect(),
        relations: model
            .relations
            .iter()
            .map(|r| RelationIr {
                name: r.name.clone(),
                var: r.var,
                constant: r.constant,
                shape: shape(&r.shape),
            })
            .collect(),
        derivations: model
            .derivations
            .iter()
            .map(|(name, value)| {
                Ok(DerivationIr {
                    name: name.clone(),
                    value: expr(value)?,
                })
            })
            .collect::<Result<_, String>>()?,
        facts: model.facts.iter().map(formula).collect::<Result<_, _>>()?,
        init: model.init.iter().map(formula).collect::<Result<_, _>>()?,
        actions: model
            .actions
            .iter()
            .map(|a| {
                Ok(ActionIr {
                    name: a.name.clone(),
                    behavior: (a.behavior != a.name).then(|| a.behavior.clone()),
                    params: a
                        .params
                        .iter()
                        .map(|(name, sort)| {
                            Ok(ParamIr {
                                name: name.clone(),
                                sort: sort.clone(),
                                written: written(model, &a.name, name),
                                domain: a.domains.get(name).map(expr).transpose()?,
                            })
                        })
                        .collect::<Result<_, String>>()?,
                    guards: a
                        .guards
                        .iter()
                        .map(formula)
                        .collect::<Result<_, String>>()?,
                    assignments: a
                        .assignments
                        .iter()
                        .map(|(var, value)| {
                            Ok(Assignment {
                                var: var.clone(),
                                value: expr(value)?,
                                named: a.named.get(var).map(expr).transpose()?,
                            })
                        })
                        .collect::<Result<_, String>>()?,
                    result: a
                        .result
                        .as_ref()
                        .map(|result| {
                            let Shape::Unary { sig, mult: m } = &result.shape else {
                                return Err(format!("{}: a result is no relation", a.name));
                            };
                            Ok(ResultIr {
                                name: result.name.clone(),
                                written: written(model, &a.name, &result.name),
                                sort: sig.clone(),
                                mult: mult(*m),
                                value: expr(&result.value)?,
                            })
                        })
                        .transpose()?,
                })
            })
            .collect::<Result<_, String>>()?,
        checks: model
            .checks
            .iter()
            .map(|c| {
                Ok(CheckIr {
                    name: c.name.clone(),
                    kind: match c.kind {
                        idealis_model::CheckKind::Invariant => CheckKind::Invariant,
                        idealis_model::CheckKind::Reachable => CheckKind::Reachable,
                        idealis_model::CheckKind::Deadlock => CheckKind::Deadlock,
                        idealis_model::CheckKind::AlwaysReachable => CheckKind::AlwaysReachable,
                    },
                    params: fields(&c.name, &c.params),
                    formula: formula(&c.formula)?,
                    unless: c.unless.as_ref().map(formula).transpose()?,
                })
            })
            .collect::<Result<_, String>>()?,
        temporal: model
            .temporal
            .iter()
            .map(|check| {
                Ok(TemporalIr {
                    name: check.name.clone(),
                    formula: formula(&check.formula)?,
                    params: fields(&check.name, &check.params),
                    trigger: check.trigger.as_ref().map(formula).transpose()?,
                    fairness: check
                        .fairness
                        .as_ref()
                        .map(|rules| rules.iter().map(fairness).collect()),
                    always: check.always,
                    until: check
                        .until
                        .as_ref()
                        .map(|until| {
                            Ok::<_, String>(UntilIr {
                                hold: formula(&until.hold)?,
                                strong: until.strong,
                            })
                        })
                        .transpose()?,
                })
            })
            .collect::<Result<_, String>>()?,
        transitions: model
            .transitions
            .iter()
            .map(|check| {
                let (action, actions) = match check.actions.as_slice() {
                    [action] => (Some(action.clone()), Vec::new()),
                    actions => (None, actions.to_vec()),
                };
                let mut formulas = (check.formulas.iter())
                    .map(formula)
                    .collect::<Result<Vec<_>, String>>()?;
                let one = (formulas.len() == 1).then(|| formulas.remove(0));
                Ok(TransitionIr {
                    name: check.name.clone(),
                    action,
                    actions,
                    formula: one,
                    formulas,
                    named: check.named.as_ref().map(formula).transpose()?,
                })
            })
            .collect::<Result<_, String>>()?,
        fairness: model.fairness.iter().map(fairness).collect(),
        scope: ScopeIr {
            sizes: model.scope.sizes.clone(),
            ints: model.scope.ints,
            steps: model.scope.steps,
        },
        // #304: a model without configs keeps the `expect` of an unchecked
        // property it never uses; the IR leaves it out, as reading it back
        // refuses an expectation for a skipped property.
        expectations: model
            .expectations
            .iter()
            .filter(|(name, _)| model.skipped(name).is_none())
            .map(|(name, expectation)| (name.clone(), (*expectation).into()))
            .collect(),
        selection: model.selection.as_ref().map(|selection| SelectionIr {
            config: selection.config.clone(),
            checks: selection.checks.iter().cloned().collect(),
        }),
        unchecked: model.unchecked.iter().cloned().collect(),
        omitted: Vec::new(),
    })
}

fn check_version(version: u32) -> Result<(), String> {
    if version != VERSION {
        return Err(format!("IR version {version} (want {VERSION})"));
    }
    Ok(())
}

/// A checked model from the IR, through the Idealis type checker.
/// The actions of one transition are the alternatives of one behavior
/// (#275): each named once, all with the same parameters, which the
/// transition's formula may read. A domain (#321) narrows the steps, not
/// the parameters, so it takes no part in the comparison.
fn transition_actions(ir: &Ir, check: &TransitionIr) -> Result<(), String> {
    let params = |name: &str| {
        ir.actions
            .iter()
            .find(|action| action.name == name)
            .map(|action| {
                action
                    .params
                    .iter()
                    .map(|param| (&param.name, &param.sort))
                    .collect::<Vec<_>>()
            })
    };
    let mut seen = std::collections::BTreeSet::new();
    for name in &check.actions {
        if !seen.insert(name) {
            return Err(format!("transition {} names {name} twice", check.name));
        }
    }
    if let [first, rest @ ..] = check.actions.as_slice() {
        for other in rest {
            // `params` compares names and sorts: a written name is
            // presentation (#227), not part of the type.
            if let (Some(a), Some(b)) = (params(first), params(other))
                && a != b
            {
                return Err(format!(
                    "transition {}: {first} and {other} take different parameters",
                    check.name
                ));
            }
        }
    }
    Ok(())
}

pub fn from_ir(ir: &Ir) -> Result<Model, String> {
    from_ir_checked(ir).map(idealis_model::CheckedModel::into_model)
}

/// A parameter's name and the name its source writes, if renamed.
type WrittenParameter<'a> = (&'a str, Option<&'a str>);

/// Each action and property with its parameters as `(name, written)`.
fn written_parameters(ir: &Ir) -> Vec<(&str, Vec<WrittenParameter<'_>>)> {
    let actions = ir.actions.iter().map(|action| {
        let params = action.params.iter();
        let params = params.map(|p| (p.name.as_str(), p.written.as_deref()));
        let result = action.result.iter();
        let params = params.chain(result.map(|r| (r.name.as_str(), r.written.as_deref())));
        (action.name.as_str(), params.collect())
    });
    let checks = (ir.checks.iter()).map(|check| (&check.name, &check.params));
    let temporal = (ir.temporal.iter()).map(|check| (&check.name, &check.params));
    let properties = checks.chain(temporal).map(|(name, params)| {
        let params = params.iter();
        let params = params.map(|p| (p.name.as_str(), p.written.as_deref()));
        (name.as_str(), params.collect())
    });
    actions.chain(properties).collect()
}

/// Each parameter of a declaration shows under its written name, or its
/// name without one; two whose command keys are alike (`kind` is `$kind`)
/// would be one argument. The source never writes such an IR, so it is
/// refused.
fn distinct_written_names(ir: &Ir) -> Result<(), String> {
    use idealis_model::bindings::command_argument_key;
    for (declaration, params) in written_parameters(ir) {
        let mut shown: BTreeMap<&str, &str> = BTreeMap::new();
        for (name, written) in params {
            let key = command_argument_key(written.unwrap_or(name));
            if let Some(other) = shown.insert(key, name) {
                return Err(format!(
                    "{declaration}: parameters {other} and {name} are both written {key}"
                ));
            }
        }
    }
    Ok(())
}

fn from_ir_checked(ir: &Ir) -> Result<idealis_model::CheckedModel, String> {
    check_version(ir.version)?;
    distinct_written_names(ir)?;
    let model = Model {
        name: ir.name.clone(),
        sigs: ir.sigs.clone(),
        sig_members: ir
            .sig_members
            .iter()
            .map(|n| (n.name.clone(), n.members.clone()))
            .collect(),
        entity_definitions: ir.entity_definitions.clone(),
        entity_translations: ir.entity_translations.clone(),
        enums: ir
            .enums
            .iter()
            .map(|n| (n.name.clone(), n.members.clone()))
            .collect(),
        // The order is written out as pairs in the checked model (#388).
        ordered: BTreeSet::new(),
        ranges: ir
            .ranges
            .iter()
            .map(|range| idealis_model::RangeSort {
                name: range.name.clone(),
                low: expr_back(&range.low),
                high: expr_back(&range.high),
            })
            .collect(),
        sums: ir
            .sums
            .iter()
            .map(|n| (n.name.clone(), n.members.clone()))
            .collect(),
        records: ir
            .records
            .iter()
            .map(|r| {
                Ok(idealis_model::Record {
                    name: r.name.clone(),
                    data: r.data.map(|kind| match kind {
                        DataKindIr::Newtype => idealis_model::DataKind::Newtype,
                        DataKindIr::Record => idealis_model::DataKind::Record,
                    }),
                    refinements: r
                        .refinements
                        .iter()
                        .map(|clause| {
                            let op = idealis_model::Refinement::operator(&clause.op).ok_or_else(
                                || format!("{}: unknown where operator {:?}", r.name, clause.op),
                            )?;
                            Ok(idealis_model::Refinement {
                                left: (&clause.left).into(),
                                op,
                                right: (&clause.right).into(),
                            })
                        })
                        .collect::<Result<_, String>>()?,
                    fields: r
                        .fields
                        .iter()
                        .map(|f| (f.name.clone(), f.sort.clone()))
                        .collect(),
                })
            })
            .collect::<Result<_, String>>()?,
        sequences: ir
            .sequences
            .iter()
            .map(|s| idealis_model::Sequence {
                name: s.name.clone(),
                element: s.element.clone(),
                max: s.max,
            })
            .collect(),
        variants: ir
            .variants
            .iter()
            .map(|v| idealis_model::Variant {
                name: v.name.clone(),
                cases: v
                    .cases
                    .iter()
                    .map(|c| idealis_model::Case {
                        tag: c.tag.clone(),
                        payload: c.payload.clone(),
                    })
                    .collect(),
            })
            .collect(),
        relations: ir
            .relations
            .iter()
            .map(|r| idealis_model::Relation {
                name: r.name.clone(),
                var: r.var,
                constant: r.constant,
                shape: shape_back(&r.shape),
            })
            .collect(),
        derivations: ir
            .derivations
            .iter()
            .map(|d| (d.name.clone(), expr_back(&d.value)))
            .collect(),
        facts: ir.facts.iter().map(formula_back).collect(),
        init: ir.init.iter().map(formula_back).collect(),
        actions: ir
            .actions
            .iter()
            .map(|a| idealis_model::Action {
                name: a.name.clone(),
                behavior: a.behavior.clone().unwrap_or_else(|| a.name.clone()),
                params: a
                    .params
                    .iter()
                    .map(|f| (f.name.clone(), f.sort.clone()))
                    .collect(),
                domains: a
                    .params
                    .iter()
                    .filter_map(|f| Some((f.name.clone(), expr_back(f.domain.as_ref()?))))
                    .collect(),
                guards: a.guards.iter().map(formula_back).collect(),
                assignments: a
                    .assignments
                    .iter()
                    .map(|x| (x.var.clone(), expr_back(&x.value)))
                    .collect(),
                named: a
                    .assignments
                    .iter()
                    .filter_map(|x| Some((x.var.clone(), expr_back(x.named.as_ref()?))))
                    .collect(),
                result: a.result.as_ref().map(|result| idealis_model::ActionResult {
                    name: result.name.clone(),
                    shape: Shape::Unary {
                        sig: result.sort.clone(),
                        mult: mult_back(result.mult),
                    },
                    value: expr_back(&result.value),
                }),
            })
            .collect(),
        checks: ir
            .checks
            .iter()
            .map(|c| idealis_model::Check {
                name: c.name.clone(),
                kind: match c.kind {
                    CheckKind::Invariant => idealis_model::CheckKind::Invariant,
                    CheckKind::Reachable => idealis_model::CheckKind::Reachable,
                    CheckKind::Deadlock => idealis_model::CheckKind::Deadlock,
                    CheckKind::AlwaysReachable => idealis_model::CheckKind::AlwaysReachable,
                },
                params: fields_back(&c.params),
                formula: formula_back(&c.formula),
                unless: c.unless.as_ref().map(formula_back),
            })
            .collect(),
        temporal: ir
            .temporal
            .iter()
            .map(|check| idealis_model::TemporalCheck {
                name: check.name.clone(),
                formula: formula_back(&check.formula),
                params: fields_back(&check.params),
                trigger: check.trigger.as_ref().map(formula_back),
                fairness: check
                    .fairness
                    .as_ref()
                    .map(|rules| rules.iter().map(fairness_back).collect()),
                always: check.always,
                until: check.until.as_ref().map(|until| idealis_model::Until {
                    hold: formula_back(&until.hold),
                    strong: until.strong,
                }),
            })
            .collect(),
        transitions: ir
            .transitions
            .iter()
            .map(|check| {
                if check.action.is_some() && !check.actions.is_empty() {
                    return Err(format!(
                        "transition {}: give action or actions, not both",
                        check.name
                    ));
                }
                transition_actions(ir, check)?;
                let formulas = match (&check.formula, check.formulas.as_slice()) {
                    (Some(formula), []) => std::slice::from_ref(formula),
                    (None, formulas) if formulas.len() > 1 => formulas,
                    _ => {
                        return Err(format!(
                            "transition {}: give one formula, or formulas for its actions",
                            check.name
                        ));
                    }
                };
                Ok(idealis_model::TransitionCheck {
                    name: check.name.clone(),
                    actions: check.action.iter().chain(&check.actions).cloned().collect(),
                    formulas: formulas.iter().map(formula_back).collect(),
                    named: check.named.as_ref().map(formula_back),
                })
            })
            .collect::<Result<_, String>>()?,
        fairness: ir.fairness.iter().map(fairness_back).collect(),
        scope: idealis_model::Scope {
            sizes: ir.scope.sizes.clone(),
            ints: ir.scope.ints,
            steps: ir.scope.steps,
        },
        expectations: Default::default(),
        configs: Vec::new(),
        selection: None,
        unchecked: unchecked_back(ir)?,
        shared_members: Default::default(),
        limits: crate::project::limits(),
        written_parameters: written_parameters(ir)
            .into_iter()
            .filter_map(|(declaration, params)| {
                let written: BTreeMap<String, String> = params
                    .into_iter()
                    .filter_map(|(name, written)| Some((name.to_owned(), written?.to_owned())))
                    .collect();
                (!written.is_empty()).then(|| (declaration.to_owned(), written))
            })
            .collect(),
    };
    let mut model = model;
    model.selection = ir
        .selection
        .as_ref()
        .map(|selection| selection_back(&model, selection))
        .transpose()?;
    model.expectations = expectations_back(&model, &ir.expectations)?;
    let written = model
        .transitions
        .iter()
        .any(|check| check.named.is_some())
        .then(|| model.clone());
    let checked = idealis_model::validate_checked(model).map_err(|e| e.to_string())?;
    // Checking derives an assigned value from `named` too, and a reader that
    // runs the step uses the written one alone (#410).
    for (derived, written) in checked.actions.iter().zip(&ir.actions) {
        for ((var, value), written) in derived.assignments.iter().zip(&written.assignments) {
            if written.named.is_some() && expr(value)? != written.value {
                return Err(format!(
                    "{}: the value of {var} is not named with the values that the step assigns",
                    derived.name
                ));
            }
        }
    }
    // Checking derives `formula` from `named`; the one written has to agree,
    // since a reader that answers the property uses it alone (#402).
    if let Some(mut written) = written {
        for check in &mut written.transitions {
            check.named = None;
        }
        let written = idealis_model::validate_checked(written).map_err(|e| e.to_string())?;
        for (derived, written) in checked.transitions.iter().zip(&written.transitions) {
            if derived.formulas != written.formulas {
                return Err(format!(
                    "transition {}: formula is not named with the result's value",
                    derived.name
                ));
            }
        }
    }
    Ok(checked)
}

/// Read the IR's unchecked properties: each once. `validate` checks that
/// each is a property.
fn unchecked_back(ir: &Ir) -> Result<std::collections::BTreeSet<String>, String> {
    let mut unchecked = std::collections::BTreeSet::new();
    for name in &ir.unchecked {
        if !unchecked.insert(name.clone()) {
            return Err(format!("unchecked: {name} is marked twice"));
        }
    }
    Ok(unchecked)
}

/// Read the IR's selection with the rules a config's `checks` follows: each
/// name is a property, once.
fn selection_back(
    model: &Model,
    selection: &SelectionIr,
) -> Result<idealis_model::CheckSelection, String> {
    let mut checks = std::collections::BTreeSet::new();
    for name in &selection.checks {
        if !checks.insert(name.clone()) {
            return Err(format!("selection: {name} is selected twice"));
        }
    }
    let selection = idealis_model::CheckSelection {
        config: selection.config.clone(),
        checks,
    };
    model.check_selection(&selection)?;
    Ok(selection)
}

/// Read the IR's expectations against the checked properties, with the
/// rules the source applies: each names a property, `reachable` properties
/// expect `reachable` or `unreachable`, the others `holds` or `violated`.
fn expectations_back(
    model: &Model,
    expectations: &BTreeMap<String, ExpectationIr>,
) -> Result<BTreeMap<String, idealis_model::Expectation>, String> {
    use idealis_model::Expectation;
    expectations
        .iter()
        .map(|(name, expectation)| {
            let expectation = Expectation::from(*expectation);
            if let Some(reason) = model.skipped(name)
                && model.is_property(name)
            {
                return Err(format!("expectations: {name} is {reason}"));
            }
            let default = model
                .expected(name)
                .ok_or_else(|| format!("expectations: unknown property {name}"))?;
            let allowed = if default == Expectation::Reachable {
                [Expectation::Reachable, Expectation::Unreachable]
            } else {
                [Expectation::Holds, Expectation::Violated]
            };
            if !allowed.contains(&expectation) {
                return Err(format!(
                    "expectations: {name} expects {} or {}, got {}",
                    allowed[0].as_str(),
                    allowed[1].as_str(),
                    expectation.as_str()
                ));
            }
            Ok((name.clone(), expectation))
        })
        .collect()
}

/// Reads IR JSON, rejecting unknown tags and fields, and checks the model.
pub fn parse(json: &str) -> Result<(Model, Vec<Omitted>), String> {
    parse_checked(json).map(|(model, omitted)| (model.into_model(), omitted))
}

/// Read versioned JSON into the same validated model boundary as source.
pub fn parse_checked(json: &str) -> Result<(idealis_model::CheckedModel, Vec<Omitted>), String> {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_str(json).map_err(|error| format!("IR: {error}"))?;
    check_version(header.version)?;
    let ir: Ir = serde_json::from_str(json).map_err(|e| format!("IR: {e}"))?;
    Ok((from_ir_checked(&ir)?, ir.omitted))
}
