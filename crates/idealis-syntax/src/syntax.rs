//! The model language (plan 0091): tokens, syntax tree, parser and the
//! type and form checks every lowering relies on.
use crate::{Case, Error, Limit, Limits, ParseDiagnostic, Sequence, Variant};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mult {
    Set,
    Lone,
    One,
    Some,
}
impl Mult {
    fn word(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Lone => "lone",
            Self::One => "one",
            Self::Some => "some",
        }
    }
}
/// A relation's shape: a set of atoms of one sig, or a binary relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Unary {
        sig: String,
        mult: Mult,
    },
    Binary {
        from: String,
        to: String,
        mult: Mult,
    },
}
impl Shape {
    fn sorts(&self) -> Vec<&str> {
        match self {
            Self::Unary { sig, .. } => vec![sig],
            Self::Binary { from, to, .. } => vec![from, to],
        }
    }
    fn mult(&self) -> Mult {
        match self {
            Self::Unary { mult, .. } | Self::Binary { mult, .. } => *mult,
        }
    }
    /// As a source writes it after a name and `:`.
    fn written(&self) -> String {
        match self {
            Self::Unary {
                sig,
                mult: Mult::One,
            } => sig.clone(),
            Self::Unary { sig, mult } => format!("{} {sig}", mult.word()),
            Self::Binary { from, to, mult } => format!("{from} -> {} {to}", mult.word()),
        }
    }
}
/// `sig Month = 1..maxMonth` (#271): a sort whose atoms are the integers
/// from `low` to `high`. The ends are single integers that no state
/// changes: literals, derives, and rels that a fact or a config pins. A
/// model with configs knows the atoms only per config (`Model::configured`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeSort {
    pub name: String,
    pub low: Expr,
    pub high: Expr,
}
#[derive(Clone, Debug)]
pub struct Relation {
    pub name: String,
    /// `var`: part of the state; otherwise part of the configuration.
    pub var: bool,
    /// `const` (#319): a rel that every config, or a fact of a model
    /// without configs, pins to one value. A plain `rel` may stay free.
    pub constant: bool,
    pub shape: Shape,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOp {
    Union,
    SetUnion,
    Override,
    WithoutKeys,
    Difference,
    SetDifference,
    Intersection,
    Product,
    Join,
    /// `*`: only between integers; the checker rewrites it to arithmetic.
    Multiply,
    /// `/` and `%` (#384), rewritten like `*`.
    Divide,
    Remainder,
}
impl SetOp {
    /// The arithmetic that `.ideal` writes with the same sign, which the
    /// checker puts in its place between integers.
    fn between_integers(self) -> Option<Arith> {
        match self {
            Self::Union => Some(Arith::Add),
            Self::Difference => Some(Arith::Sub),
            Self::Multiply => Some(Arith::Mul),
            Self::Divide => Some(Arith::Div),
            Self::Remainder => Some(Arith::Mod),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    /// `a / b` rounds down and `a % b` is what is left, from 0 up to `b`
    /// (#384): TLA+'s `\div` and `%`. The checked divisor is positive.
    Div,
    Mod,
}

impl Arith {
    /// The operator as `.ideal` writes it.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
        }
    }
    /// The result, or `None` past `i64` and for a divisor that is not
    /// positive.
    pub fn apply(self, left: i64, right: i64) -> Option<i64> {
        match self {
            Self::Add => left.checked_add(right),
            Self::Sub => left.checked_sub(right),
            Self::Mul => left.checked_mul(right),
            // Euclidean division by a positive number rounds down.
            Self::Div if right > 0 => left.checked_div_euclid(right),
            Self::Mod if right > 0 => left.checked_rem_euclid(right),
            Self::Div | Self::Mod => None,
        }
    }
}
/// `max(S)` or `min(S)` of a set of integers (#267).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extremum {
    Max,
    Min,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// A sig, a relation, or a bound atom variable.
    Name(String),
    None,
    Binary(SetOp, Box<Expr>, Box<Expr>),
    If(Box<Formula>, Box<Expr>, Box<Expr>),
    /// The atoms of a finite sort that satisfy a predicate. Fields: the
    /// variable, its sort, the set expression bounding it (`None`: every
    /// atom of the sort; #242), and the predicate.
    Select(String, String, Option<Box<Expr>>, Box<Formula>),
    /// `sum(x: S | e)`: the set of one integer, the sum of `e` over every
    /// atom `x` of the domain `S` (plan 0166). Fields: the variable, the
    /// sort of the domain's atoms (filled in by the type checker), the
    /// domain, and the body. Each binding adds its value, so equal values
    /// of different atoms all count; an empty domain sums to 0.
    Sum(String, String, Box<Expr>, Box<Expr>),
    /// `map(k: K | e)` (#318): the binary relation of the rows `k -> v` for
    /// every key `k` of the domain `K` and every value `v` of `e`. Fields as
    /// in `Sum`: the variable, the sort of the keys (filled in by the type
    /// checker), the domain, and the body. A key whose `e` is empty gets no
    /// row, and a key outside `K` gets none either.
    Map(String, String, Box<Expr>, Box<Expr>),
    /// `fold(x: S, acc = init | e)` (#386).
    Fold(Box<Fold>),
    /// An integer literal, the set of one integer (plan 0103).
    Literal(i64),
    /// `e with { f: v, … }` (plan 0172): the record `e` with the named
    /// fields replaced. The type checker rewrites it into the record
    /// literal that copies every other field from `e`, so no checked
    /// model holds it.
    With(Box<Expr>, Vec<(String, Expr)>),
    /// `#e`, the set of one integer.
    Count(Box<Expr>),
    /// Arithmetic on two expressions of one integer each. The parser reads
    /// `+` and `-` as set operations; the checker rewrites them when both
    /// sides are integers. Unary minus `-e` is `0 - e` (#267).
    Arith(Arith, Box<Expr>, Box<Expr>),
    /// `lo..hi` (#267): the integers from one integer `lo` to one integer
    /// `hi`, empty when `lo > hi`.
    Range(Box<Expr>, Box<Expr>),
    /// `max(S)` / `min(S)` (#267): the set of the largest or smallest
    /// integer of `S`, empty when `S` is empty.
    Extremum(Extremum, Box<Expr>),
    /// `choose(x: S)` or `choose(x: S | P)` (#320): the set of one element
    /// of `S`, or of `select(x: S | P)`: the least atom in sig order, or
    /// the least integer. Fields: the sort of the elements and whether the
    /// set is known nonempty where it is evaluated, both filled in by the
    /// type checker, and the set. Choosing from an empty set is an
    /// evaluation error, as `CHOOSE` is in TLC.
    Choose(String, bool, Box<Expr>),
    /// `Money { amount: e, currency: c }`, the set of one record, fields in
    /// declaration order.
    Record(String, Vec<Expr>),
    /// A record field resolved from the receiver type by the checker.
    Field(Box<Expr>, String),
    Sequence(String, Vec<Expr>),
    Append(Box<Expr>, Box<Expr>),
    Tail(Box<Expr>),
    Take(Box<Expr>, Box<Expr>),
    RemoveAt(Box<Expr>, Box<Expr>),
    RemoveAll(Box<Expr>, Box<Expr>),
    ReachableFrom(Box<Expr>, Box<Expr>),
    /// The set of first components of a binary relation.
    Keys(Box<Expr>),
    /// Ordered pairs connected by paths of positive length.
    Closure(Box<Expr>),
    Length(Box<Expr>),
    Elements(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Variant(String, Option<Box<Expr>>),
    Payload(Box<Expr>, String),
    At(Phase, Box<Expr>),
    /// `{a, b}` as parsed (#242), removed by type checking: each element
    /// must be one value or atom, and the literal becomes their union.
    #[doc(hidden)]
    SetLiteral(Vec<Expr>),
    /// `clamp(x, 0, 3)` as parsed (#266), removed by type checking: the
    /// body of a `derive` with parameters, with the arguments in their place.
    #[doc(hidden)]
    Call(String, Vec<Expr>),
    /// `r[k] = e` in an update as parsed (#318), removed by type checking:
    /// the relation and each key with its new row, which become
    /// `withoutKeys(r, k) + k -> e`. Rows of one block are one assignment
    /// (plan 0172): `withoutKeys(r, k1 + k2) + k1 -> e1 + k2 -> e2`. No rows
    /// are the arm of a conditional that leaves the relation as it is.
    #[doc(hidden)]
    Row(String, Vec<(Expr, Expr)>),
    /// `match e { A | B => v, C(x) => w }` as parsed (#396), removed by type
    /// checking: conditionals on the member or the case of `e`, in the
    /// order written, the last arm being the last `else`.
    #[doc(hidden)]
    Match(Box<Expr>, Vec<MatchArm>),
}

/// An arm of `match` (#396).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchArm {
    /// Members of an enum or cases of a variant.
    pub cases: Vec<String>,
    /// The name of the payload in the value: `Paid(amount) => amount`.
    pub payload: Option<String>,
    pub value: Expr,
}

/// `fold(x: S, acc = init | e)` (#386): the value of `acc` after the
/// elements `x` of `S` are visited in order, each replacing `acc` with `e`.
/// It starts as `init`, which is the result for an empty `S`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub element: String,
    /// The sort of the elements, filled in by the type checker.
    pub element_sort: String,
    pub accumulator: String,
    /// The sort of an `acc` that is one value, filled in by the type checker.
    /// An integer is an `Int`, since a step may leave `Nat` or a range before
    /// the last one.
    pub accumulator_sort: String,
    /// The type written after `acc` (#440). Where `init` is a relation and no
    /// type is written, the type checker fills it in.
    pub accumulator_type: Option<Shape>,
    /// One sequence, `lo..hi`, or the name of a range sort.
    pub domain: Expr,
    pub init: Expr,
    pub body: Expr,
}

impl Fold {
    /// The first and last integer visited, unless the domain is a sequence.
    pub fn ends<'a>(&'a self, model: &'a Model) -> Option<(&'a Expr, &'a Expr)> {
        match &self.domain {
            Expr::Range(low, high) => Some((low, high)),
            Expr::Name(name) => model.range(name).map(|range| (&range.low, &range.high)),
            _ => None,
        }
    }

    /// The type of an accumulator that is a relation or a set (#440), in a
    /// checked fold; `None` for one value.
    pub fn carries_rows(&self) -> Option<&Shape> {
        self.accumulator_type.as_ref().filter(|shape| {
            !matches!(
                shape,
                Shape::Unary {
                    mult: Mult::One,
                    ..
                }
            )
        })
    }
}

impl Expr {
    /// Value operands evaluated in the current binding scope. Conditions and
    /// comprehension predicates have their own control flow.
    pub fn coverage_child(&self, index: usize) -> Option<&Self> {
        match (self, index) {
            (Self::Record(_, values) | Self::Sequence(_, values), index) => values.get(index),
            (
                Self::Binary(_, left, _)
                | Self::Arith(_, left, _)
                | Self::Range(left, _)
                | Self::Extremum(_, left)
                | Self::Choose(_, _, left)
                | Self::If(_, left, _)
                | Self::Append(left, _)
                | Self::Take(left, _)
                | Self::RemoveAt(left, _)
                | Self::RemoveAll(left, _)
                | Self::ReachableFrom(left, _)
                | Self::Index(left, _)
                | Self::Field(left, _)
                | Self::Count(left)
                | Self::Tail(left)
                | Self::Keys(left)
                | Self::Closure(left)
                | Self::Length(left)
                | Self::Elements(left)
                | Self::Variant(_, Some(left))
                | Self::Payload(left, _),
                0,
            ) => Some(left),
            (
                Self::Binary(_, _, right)
                | Self::Arith(_, _, right)
                | Self::Range(_, right)
                | Self::If(_, _, right)
                | Self::Append(_, right)
                | Self::Take(_, right)
                | Self::RemoveAt(_, right)
                | Self::RemoveAll(_, right)
                | Self::ReachableFrom(_, right)
                | Self::Index(_, right),
                1,
            ) => Some(right),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    In,
    NotIn,
    Equal,
    NotEqual,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntCompare {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Int {
    Count(Expr),
    Literal(i64),
    /// An expression of one integer (plan 0103).
    Value(Expr),
    /// A parsed value operand with its source offset, removed by type checking.
    #[doc(hidden)]
    LocatedValue(Expr, usize),
}
impl Int {
    /// The same value as an expression, undoing `Parser::int`.
    fn expression(self) -> Expr {
        match self {
            Int::Count(counted) => Expr::Count(Box::new(counted)),
            Int::Literal(value) => Expr::Literal(value),
            Int::Value(value) | Int::LocatedValue(value, _) => value,
        }
    }
    fn take(&mut self) -> Expr {
        std::mem::replace(self, Int::Literal(0)).expression()
    }
    fn start(&self) -> Option<usize> {
        match self {
            Int::LocatedValue(_, start) => Some(*start),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantifier {
    All,
    Some,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Formula {
    Compare(Compare, Expr, Expr),
    Ints(IntCompare, Int, Int),
    Mult(Mult, Expr),
    /// `no e`.
    Empty(Expr),
    HasTag(Expr, String),
    Not(Box<Formula>),
    And(Vec<Formula>),
    Or(Box<Formula>, Box<Formula>),
    Implies(Box<Formula>, Box<Formula>),
    /// `all x: S | p`: the variable, its sort, the set expression bounding
    /// it (`None`: every atom of the sort; #242), and the body.
    Quantified(Quantifier, String, String, Option<Box<Expr>>, Box<Formula>),
    /// The comparison `a = b` or `a != b` written beside `and`, `or` or
    /// `implies` without parentheses, as parsed (#323), with the offset of
    /// the operator. Removed by type checking: an ordinary comparison unless
    /// both sides are Bool, where it reads two ways and is an error.
    #[doc(hidden)]
    BesideConnective(Box<Formula>, usize),
}
impl Formula {
    /// `false`: the negated empty conjunction.
    pub fn falsum() -> Self {
        Self::Not(Box::new(Self::And(Vec::new())))
    }
}
#[derive(Clone, Debug)]
pub struct Action {
    pub name: String,
    /// The behavior the source writes: `name`, but for the alternatives
    /// (#275) of one, whose steps are actions named after what they include.
    pub behavior: String,
    /// Parameters and their sigs.
    pub params: Vec<(String, String)>,
    /// `step(d: -k..k)` (#321): the set expression a parameter ranges over,
    /// read in the state before the step, with the parameters before it.
    /// Its sort in `params` is the set's element sort, and `guards` holds
    /// `d in -k..k`, so a reader that ranges over the whole sort answers
    /// the same; the domain lets a reader enumerate only its members.
    pub domains: BTreeMap<String, Expr>,
    pub guards: Vec<Formula>,
    /// Simultaneous updates, at most one per var.
    pub assignments: Vec<(String, Expr)>,
    /// The assigned values that read `x'`, what the same step assigns to
    /// `x` (#312), with `x'` by name. Checking reads `x'` as `x` is declared
    /// (#410), puts the assigned value in its place and stores that in
    /// `assignments`, which is what a checker reads.
    pub named: BTreeMap<String, Expr>,
    /// `-> name: T` with `return e` (#395): what the step gives its caller.
    /// It is no part of the state: a transition on the behavior reads it
    /// (#400), and conformance compares it with the implementation's.
    pub result: Option<ActionResult>,
}
/// The value a step gives its caller (#395).
#[derive(Clone, Debug, PartialEq)]
pub struct ActionResult {
    pub name: String,
    /// `T`, `lone T` or `set T`: always unary.
    pub shape: Shape,
    /// Read in the state before the step, with `x'` for the value of `x`
    /// after it.
    pub value: Expr,
}

impl ActionResult {
    /// Whether two values are written alike. What the guards around each
    /// show about a set that `choose` reads is no part of the value.
    pub fn same_value(&self, other: &Self) -> bool {
        same_value(&self.value, &other.value)
    }
}

impl Action {
    /// Keep the guard's evaluation order while separating the clauses that
    /// can run before action arguments are bound.
    pub fn guard_parts(&self) -> (Vec<&Formula>, Vec<&Formula>) {
        if self.params.is_empty() {
            return (Vec::new(), self.guards.iter().collect());
        }

        fn conjuncts<'a>(formula: &'a Formula, clauses: &mut Vec<&'a Formula>) {
            match formula {
                Formula::And(children) => {
                    for child in children {
                        conjuncts(child, clauses);
                    }
                }
                _ => clauses.push(formula),
            }
        }

        let arguments = self.params.iter().map(|(name, _)| name.as_str()).collect();
        let mut clauses = Vec::new();
        for guard in &self.guards {
            conjuncts(guard, &mut clauses);
        }
        let prefix = clauses
            .iter()
            .take_while(|clause| !may_read_names(clause, &arguments))
            .count();
        let suffix = clauses.split_off(prefix);
        (clauses, suffix)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    /// Holds in every reachable state.
    Invariant,
    /// Holds in some reachable state.
    Reachable,
    /// `deadlock Name unless { … }` (issue #272): every reachable state
    /// either enables some behavior, under the guards alone, or satisfies
    /// the check's formula, the `unless` condition (`false` without one).
    Deadlock,
    /// `always reachable Name { … } unless { … }` (#441): from every
    /// reachable state, a path of zero or more steps leads to a state where
    /// the formula holds. A state where `unless` holds needs none (#442).
    AlwaysReachable,
}
/// The verdict a property is expected to have: `invariant X expect violated`
/// (plan 0164). Without `expect`, invariants, transitions and temporal
/// properties expect `holds` and `reachable` properties expect `reachable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Expectation {
    Holds,
    Violated,
    Reachable,
    Unreachable,
}
impl Expectation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holds => "holds",
            Self::Violated => "violated",
            Self::Reachable => "reachable",
            Self::Unreachable => "unreachable",
        }
    }
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "holds" => Self::Holds,
            "violated" => Self::Violated,
            "reachable" => Self::Reachable,
            "unreachable" => Self::Unreachable,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Check {
    pub name: String,
    pub kind: CheckKind,
    /// What an `always reachable` check asks of each value of (#443), which
    /// both conditions read; empty for every other kind.
    pub params: Vec<(String, String)>,
    pub formula: Formula,
    /// The states an `always reachable` check does not ask about (#442);
    /// `None` for every other kind, a deadlock's condition being `formula`.
    pub unless: Option<Formula>,
}

impl Check {
    /// Every condition the check reads.
    pub fn formulas(&self) -> impl Iterator<Item = &Formula> {
        std::iter::once(&self.formula).chain(&self.unless)
    }
    pub fn formulas_mut(&mut self) -> impl Iterator<Item = &mut Formula> {
        std::iter::once(&mut self.formula).chain(&mut self.unless)
    }
}

#[derive(Clone, Debug)]
pub struct TransitionCheck {
    pub name: String,
    /// The actions whose steps the formula judges; every step when empty.
    /// `on b` for a behavior with alternatives (#275) names each of them.
    pub actions: Vec<String>,
    /// What a checker judges: one formula for every step, or, where the
    /// alternatives return different values and the property reads the
    /// result (#409), one for each of `actions`, in their order.
    pub formulas: Vec<Formula>,
    /// The formula with the behavior's result by name, when the source reads
    /// it (#400). Checking puts the returned value in its place and stores
    /// that in `formulas`, so a model whose result is changed judges the
    /// changed one (#402). Where the name cannot stand for the value, this
    /// is the one formula, without the name, and `None` where each action
    /// has its own.
    pub named: Option<Formula>,
}

impl TransitionCheck {
    /// Whether a step of `action` is judged.
    pub fn judges(&self, action: &str) -> bool {
        self.actions.is_empty() || self.actions.iter().any(|name| name == action)
    }

    /// The formula that judges a step of `action`, if one does.
    pub fn formula_on(&self, action: &str) -> Option<&Formula> {
        match self.formulas.as_slice() {
            [formula] => self.judges(action).then_some(formula),
            formulas => {
                let at = self.actions.iter().position(|name| name == action)?;
                formulas.get(at)
            }
        }
    }
}

/// A temporal obligation over fair executions of the initial transition system.
#[derive(Clone, Debug)]
pub struct TemporalCheck {
    pub name: String,
    pub formula: Formula,
    pub params: Vec<(String, String)>,
    pub trigger: Option<Formula>,
    /// An override for this property; None uses the model defaults.
    pub fairness: Option<Vec<Fairness>>,
    /// `eventually always`: from some point on the formula holds in every
    /// state (TLA+ `<>[]P`). Never set together with a trigger (plan 0166).
    pub always: bool,
    /// `until` and `unless` (#323): from each trigger state, `hold` holds in
    /// every state before the first one where the formula does. Always set
    /// together with a trigger.
    pub until: Option<Until>,
}

/// The condition that must last, from a trigger state, until the formula of
/// a temporal property holds: LTL `[](trigger => (hold U formula))`.
#[derive(Clone, Debug)]
pub struct Until {
    pub hold: Formula,
    /// `until`: the formula must hold eventually, under the property's
    /// fairness. `unless` (weak until, `W`): it may never hold, and `hold`
    /// then lasts forever.
    pub strong: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FairnessKind {
    Weak,
    Strong,
}

#[derive(Clone, Debug)]
pub struct Fairness {
    pub kind: FairnessKind,
    /// The operations the rule is about. More than one is a group,
    /// `weak (a | b)`: TLA+ `WF_vars(A \/ B)`, enabled when any member is
    /// and taken when any member is (plan 0166). Never empty.
    pub actions: Vec<String>,
    /// Require fairness for every argument tuple, rather than their union.
    /// Only for a single operation.
    pub each: bool,
}

impl Fairness {
    /// The rule for one operation.
    pub fn single(kind: FairnessKind, action: impl Into<String>, each: bool) -> Self {
        Self {
            kind,
            actions: vec![action.into()],
            each,
        }
    }

    /// The operations as written after `weak` or `strong`.
    pub fn subject(&self) -> String {
        match self.actions.as_slice() {
            [action] if self.each => format!("{action}(*)"),
            [action] => action.clone(),
            actions => format!("({})", actions.join(" | ")),
        }
    }
}

impl std::fmt::Display for Fairness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.kind {
            FairnessKind::Weak => "weak",
            FairnessKind::Strong => "strong",
        };
        write!(f, "{kind} {}", self.subject())
    }
}

/// `record Money { amount: Int, currency: Currency }`: a value compared by
/// its fields (plan 0103).
#[derive(Clone, Debug)]
pub struct Record {
    pub name: String,
    /// Field names and their sorts.
    pub fields: Vec<(String, String)>,
    pub data: Option<DataKind>,
    pub refinements: Vec<crate::Refinement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataKind {
    Newtype,
    Record,
}

impl Record {
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|(field, _)| field == name)
    }
}
#[derive(Clone, Debug)]
pub struct Scope {
    /// Exactly this many atoms per sig.
    pub sizes: BTreeMap<String, usize>,
    /// `Int = lo..hi`: the integers enumerated for initial states,
    /// parameters and records. Values are mathematical; a state with an
    /// integer outside leaves the scope (plan 0103).
    pub ints: Option<(i64, i64)>,
    /// An optional legacy override of the SAT engine's trace length.
    pub steps: Option<usize>,
}
/// `config NAME { pins, scope … } expect { P verdict, … }` (plan 0166): one
/// check configuration. The model stays unconfigured; `Model::configured`
/// lowers a config to a model with the pins among its facts, the config's
/// scope and its expectations.
#[derive(Clone, Debug)]
pub struct Config {
    pub name: String,
    /// Checked pins, one `rel = value` per relation. A per-member pin
    /// `R1.seq = 1` is gathered into `seq = R1 -> 1 + …`, so every pin is
    /// a fixed value the checkers bind without enumerating subsets.
    pub pins: Vec<Formula>,
    /// The config's scope, or the model's when the config has none.
    pub scope: Scope,
    /// `checks { … }` (#283): the properties this config checks. `None`
    /// checks every property.
    pub checks: Option<BTreeSet<String>>,
    /// Verdicts that override the property's own for this config.
    pub expectations: BTreeMap<String, Expectation>,
}
/// The properties that the config a model was lowered from checks (#283).
/// The model's other properties are skipped, never answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckSelection {
    pub config: String,
    pub checks: BTreeSet<String>,
}
#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    pub sigs: Vec<String>,
    /// `sig Handler { H1, H2 }` (#276): the named members of a sig, by sig.
    /// They are its first atoms, in order, named by `sig_atom_names`; the scope
    /// counts them, and a sig with no scope has exactly these atoms.
    pub sig_members: BTreeMap<String, Vec<String>>,
    /// Glossary text keyed by the entity's checked sort name.
    pub entity_definitions: BTreeMap<String, String>,
    /// Translated glossary text keyed by sort name and normalized language tag.
    pub entity_translations: BTreeMap<String, BTreeMap<String, String>>,
    /// `enum Name = A | B`: named atoms, one each, with no scope (0093).
    pub enums: Vec<(String, Vec<String>)>,
    /// The enums declared `ordered enum` (#388), whose members `<` and
    /// `max` compare in declaration order. Only the type checker reads it:
    /// the checked model writes the order out as pairs of members.
    pub ordered: BTreeSet<String>,
    /// `sig Month = 1..maxMonth`: sorts of integer atoms (#271).
    pub ranges: Vec<RangeSort>,
    /// `type Party = Person + Org`: a union of signatures and enums with no
    /// atoms of its own (plan 0100).
    pub sums: Vec<(String, Vec<String>)>,
    pub records: Vec<Record>,
    pub sequences: Vec<Sequence>,
    pub variants: Vec<Variant>,
    pub relations: Vec<Relation>,
    /// Named, single-state expressions. Uses inside the kernel are expanded.
    pub derivations: Vec<(String, Expr)>,
    pub facts: Vec<Formula>,
    pub init: Vec<Formula>,
    pub actions: Vec<Action>,
    pub checks: Vec<Check>,
    pub temporal: Vec<TemporalCheck>,
    pub transitions: Vec<TransitionCheck>,
    pub fairness: Vec<Fairness>,
    pub scope: Scope,
    /// Verdicts written with `expect`, by property name (plan 0164).
    pub expectations: BTreeMap<String, Expectation>,
    /// Check configurations (plan 0166). When there are any, the model's
    /// own `scope` is only a default and the checkers take one config at a
    /// time from `configured`.
    pub configs: Vec<Config>,
    /// The checks of the config this model was lowered from, when that
    /// config lists them (#283).
    pub selection: Option<CheckSelection>,
    /// Properties marked `unchecked` (#304): checked only in a config whose
    /// `checks { … }` names them, and skipped everywhere else.
    pub unchecked: BTreeSet<String>,
    /// Members that several enums declare, with each enum's internal name
    /// (plan 0166), so predicates checked later resolve them like the source.
    pub shared_members: BTreeMap<String, Vec<(String, String)>>,
    /// Parameters that a composition renamed to keep them apart from its
    /// own declarations (#227): by action or property, the lowered name and
    /// the name the component writes. Only outputs read it; checking and
    /// evaluation use the lowered name.
    pub written_parameters: BTreeMap<String, BTreeMap<String, String>>,
    /// How large it may be, and how much of it the checkers write out.
    pub limits: Limits,
}
impl Model {
    /// The name the source writes for `parameter` of the action or
    /// property `declaration`.
    pub fn written_parameter<'a>(&'a self, declaration: &str, parameter: &'a str) -> &'a str {
        self.written_parameters
            .get(declaration)
            .and_then(|parameters| parameters.get(parameter))
            .map_or(parameter, String::as_str)
    }
    /// Whether a value can be evaluated before any relation is bound: the
    /// values that `fact`, `init` and `config` pins fix without enumerating
    /// candidates. `bound` names a quantified variable, which is not closed.
    pub fn closed_value(&self, expression: &Expr, bound: Option<&str>) -> bool {
        let closed = |expression| self.closed_value(expression, bound);
        match expression {
            Expr::None | Expr::Literal(_) => true,
            Expr::Name(name) => self.relation(name).is_none() && bound != Some(name.as_str()),
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => closed(left) && closed(right),
            Expr::Count(inner)
            | Expr::Extremum(_, inner)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Field(inner, _)
            | Expr::Payload(inner, _) => closed(inner),
            Expr::Record(_, fields) | Expr::Sequence(_, fields) | Expr::SetLiteral(fields) => {
                fields.iter().all(closed)
            }
            Expr::With(receiver, fields) => {
                closed(receiver) && fields.iter().all(|(_, value)| closed(value))
            }
            Expr::Variant(_, payload) => payload.as_deref().is_none_or(closed),
            // A call's body may read state. A `choose` from an empty set
            // fails where it is evaluated, which a fixed value would skip.
            Expr::If(..)
            | Expr::Select(..)
            | Expr::Sum(..)
            | Expr::Map(..)
            | Expr::Fold(..)
            | Expr::Choose(..)
            | Expr::At(..)
            | Expr::Call(..)
            | Expr::Row(..)
            | Expr::Match(..) => false,
        }
    }
    /// The names of the check configurations, in source order.
    pub fn config_names(&self) -> impl Iterator<Item = &str> {
        self.configs.iter().map(|config| config.name.as_str())
    }
    /// The model checked in one configuration: its pins conjoined to the
    /// facts, its scope, and its expectations over the model's. The result
    /// has no configs. `None` when the model has no such config.
    pub fn configured(&self, name: &str) -> Option<Model> {
        let config = self.configs.iter().find(|config| config.name == name)?;
        let mut model = self.clone();
        model.configs = Vec::new();
        model.facts.extend(config.pins.iter().cloned());
        model.scope = config.scope.clone();
        model.expectations.extend(
            config
                .expectations
                .iter()
                .map(|(name, expectation)| (name.clone(), *expectation)),
        );
        model.selection = config.checks.as_ref().map(|checks| CheckSelection {
            config: config.name.clone(),
            checks: checks.clone(),
        });
        // A model-level `expect` of a property the config skips has nothing
        // to apply to in this config.
        let skipped: Vec<String> = model
            .expectations
            .keys()
            .filter(|name| model.skipped(name).is_some())
            .cloned()
            .collect();
        for name in skipped {
            model.expectations.remove(&name);
        }
        Some(model)
    }
    /// Whether a check, `reachable`, temporal or transition property of
    /// this name is declared.
    pub fn is_property(&self, name: &str) -> bool {
        self.checks.iter().any(|check| check.name == name)
            || self.temporal.iter().any(|check| check.name == name)
            || self.transitions.iter().any(|check| check.name == name)
    }
    /// Whether a selection names properties of this model (#283): at least
    /// one, each declared, and not `Declarations`, which is always checked.
    /// The source and the IR select checks by the same rules.
    pub fn check_selection(&self, selection: &CheckSelection) -> Result<(), String> {
        if selection.checks.is_empty() {
            return Err("selection: checks names no property".into());
        }
        for name in &selection.checks {
            if name == crate::DECLARATIONS {
                return Err(format!(
                    "selection: {name} is always checked; checks names properties"
                ));
            }
            if !self.is_property(name) {
                return Err(format!("selection: unknown property {name}"));
            }
        }
        Ok(())
    }
    /// The model a checker answers `question` on (#283): the properties the
    /// model checks and the question itself. A skipped property cannot
    /// decide whether a checker answers, or add to what a whole-model search
    /// evaluates. A model that skips nothing is returned as it is.
    pub fn asking(&self, question: &str) -> Model {
        let mut model = self.clone();
        let kept = |name: &str| name == question || self.skipped(name).is_none();
        model.checks.retain(|check| kept(&check.name));
        model.temporal.retain(|check| kept(&check.name));
        model.transitions.retain(|check| kept(&check.name));
        model
    }
    /// Why the model does not check a question: the config it was lowered
    /// from selects other checks (#283), or the property is `unchecked` and
    /// no selection names it (#304). `Declarations` is always checked.
    pub fn skipped(&self, name: &str) -> Option<String> {
        if name == crate::DECLARATIONS {
            return None;
        }
        match &self.selection {
            Some(selection) => (!selection.checks.contains(name))
                .then(|| format!("not selected by config {}", selection.config)),
            None => self
                .unchecked
                .contains(name)
                .then(|| "unchecked, and no config's checks names it".to_owned()),
        }
    }
    /// The verdict expected of a property: its `expect`, or the default for
    /// its kind. `None` when the model has no such property or skips it
    /// (#283): a skipped property expects no verdict.
    pub fn expected(&self, name: &str) -> Option<Expectation> {
        if self.skipped(name).is_some() {
            return None;
        }
        if let Some(expectation) = self.expectations.get(name) {
            return Some(*expectation);
        }
        if let Some(check) = self.checks.iter().find(|check| check.name == name) {
            return Some(match check.kind {
                CheckKind::Invariant | CheckKind::Deadlock | CheckKind::AlwaysReachable => {
                    Expectation::Holds
                }
                CheckKind::Reachable => Expectation::Reachable,
            });
        }
        (name == crate::DECLARATIONS
            || self.transitions.iter().any(|check| check.name == name)
            || self.temporal.iter().any(|check| check.name == name))
        .then_some(Expectation::Holds)
    }
    pub fn relation(&self, name: &str) -> Option<&Relation> {
        self.relations.iter().find(|relation| relation.name == name)
    }
    pub fn term_target_kind(&self, name: &str) -> Option<&'static str> {
        if let Some(relation) = self.relation(name) {
            Some(if relation.var { "state" } else { "relation" })
        } else if self.sigs.iter().any(|sort| sort == name)
            || self.enums.iter().any(|(sort, _)| sort == name)
        {
            Some("entity")
        } else if self.actions.iter().any(|action| action.name == name) {
            Some("action")
        } else if self.checks.iter().any(|check| check.name == name)
            || self.transitions.iter().any(|check| check.name == name)
            || self.temporal.iter().any(|check| check.name == name)
        {
            Some("check")
        } else {
            None
        }
    }
    /// The enum, or the sig with named members, a member name belongs to.
    pub fn member(&self, name: &str) -> Option<&str> {
        self.enums
            .iter()
            .find(|(_, members)| members.iter().any(|member| member == name))
            .map(|(enumeration, _)| enumeration.as_str())
            .or_else(|| self.sig_member(name).map(|(sig, _)| sig))
    }
    /// The sig a named member belongs to and its atom's index (#276).
    pub fn sig_member(&self, name: &str) -> Option<(&str, usize)> {
        self.sig_members.iter().find_map(|(sig, members)| {
            members
                .iter()
                .position(|member| member == name)
                .map(|index| (sig.as_str(), index))
        })
    }
    /// The names of a sig's atoms, in the order every checker numbers them
    /// (#276): its named members, then `{sig}{n}` for each unnamed atom with
    /// the smallest `n` from 0 whose name no sig's named member takes
    /// (`sig H { H1 }` in scope 3 has `H1`, `H0`, `H2`).
    pub fn sig_atom_names(&self, sig: &str) -> Vec<String> {
        let named = self.sig_members.get(sig).map_or(&[][..], Vec::as_slice);
        let taken = |name: &str| self.sig_members.values().flatten().any(|m| m == name);
        let mut names = named.to_vec();
        let mut next = 0;
        while names.len() < self.scope.sizes[sig] {
            let name = format!("{sig}{next}");
            next += 1;
            if !taken(&name) {
                names.push(name);
            }
        }
        names.truncate(self.scope.sizes[sig]);
        names
    }
    /// A sig with named members and no size in `scope` gets exactly its
    /// named members (#276).
    pub fn scope_named_members(&self, scope: &mut Scope) {
        for (sig, members) in &self.sig_members {
            scope.sizes.entry(sig.clone()).or_insert(members.len());
        }
    }
    /// The sum sort a signature or enum belongs to.
    pub fn parent(&self, sort: &str) -> Option<&str> {
        self.sums
            .iter()
            .find(|(_, children)| children.iter().any(|child| child == sort))
            .map(|(sum, _)| sum.as_str())
    }
    /// Whether values of sort `a` are values of sort `b`.
    pub fn subsort(&self, a: &str, b: &str) -> bool {
        a == b
            || (a == NAT && b == INT)
            || (b == INT && self.range(a).is_some())
            || self.parent(a) == Some(b)
    }
    /// The smallest sort containing both, if any.
    pub fn join_sorts(&self, a: &str, b: &str) -> Option<String> {
        if self.subsort(a, b) {
            Some(b.to_owned())
        } else if self.subsort(b, a) {
            Some(a.to_owned())
        } else if self.is_integer_sort(a) && self.is_integer_sort(b) {
            // Two range sorts, or one and Nat, meet in the integers (#271).
            Some(INT.to_owned())
        } else {
            match (self.parent(a), self.parent(b)) {
                (Some(x), Some(y)) if x == y => Some(x.to_owned()),
                _ => None,
            }
        }
    }
    pub fn has_refinements(&self) -> bool {
        self.records
            .iter()
            .any(|record| !record.refinements.is_empty())
    }

    /// Whether an update can break a declaration: a state variable with a
    /// multiplicity other than `set`, or a data refinement.
    pub fn has_declarations(&self) -> bool {
        self.has_refinements()
            || self.vars().any(|relation| match &relation.shape {
                Shape::Unary { mult, .. } | Shape::Binary { mult, .. } => *mult != Mult::Set,
            })
            || self
                .vars()
                .any(|relation| self.reaches_range(&relation.shape))
    }

    /// Whether a relation holds atoms of a range sort, so that an update
    /// can store an integer outside the range (#271).
    pub fn reaches_range(&self, shape: &Shape) -> bool {
        match shape {
            Shape::Unary { sig, .. } => self.holds_range(sig),
            Shape::Binary { from, to, .. } => self.holds_range(from) || self.holds_range(to),
        }
    }

    /// Whether a sort is a range sort or a value with one inside (#385).
    pub fn holds_range(&self, sort: &str) -> bool {
        if self.ranges.is_empty() {
            return false;
        }
        if self.range(sort).is_some() {
            return true;
        }
        if let Some(record) = self.record(sort) {
            return record.fields.iter().any(|(_, sort)| self.holds_range(sort));
        }
        if let Some(seq) = self.sequence(sort) {
            return self.holds_range(&seq.element);
        }
        self.variant(sort).is_some_and(|variant| {
            variant
                .cases
                .iter()
                .filter_map(|case| case.payload.as_deref())
                .any(|sort| self.holds_range(sort))
        })
    }

    pub fn record(&self, name: &str) -> Option<&Record> {
        self.records.iter().find(|record| record.name == name)
    }
    /// The first declared record with this field, and its position there.
    pub fn field(&self, name: &str) -> Option<(&Record, usize)> {
        self.records
            .iter()
            .find_map(|record| record.field_index(name).map(|index| (record, index)))
    }
    /// Values are integers and records; atoms are everything else.
    pub fn is_value(&self, sort: &str) -> bool {
        numeric_sort(sort)
            || self.record(sort).is_some()
            || self.sequence(sort).is_some()
            || self.variant(sort).is_some()
    }
    /// Whether a relation may start at the values of a sort (#385): a
    /// record of atoms, integers and such records. A key is compared by its
    /// fields, like every record.
    pub fn is_record_key(&self, sort: &str) -> bool {
        self.record(sort).is_some_and(|record| {
            record.fields.iter().all(|(_, field)| {
                numeric_sort(field) || !self.is_value(field) || self.is_record_key(field)
            })
        })
    }
    /// The first field of a key record that holds any integer, as `Cell.x`:
    /// the reason that the record has no fixed set of values (#385). `None`
    /// for a finite record, whose values are every combination of its atoms.
    pub fn unbounded_field(&self, sort: &str) -> Option<String> {
        let record = self.record(sort)?;
        record.fields.iter().find_map(|(name, field)| {
            if numeric_sort(field) {
                Some(format!("{sort}.{name}"))
            } else {
                self.unbounded_field(field)
            }
        })
    }
    /// Whether a variable may range over every value of a record (#385).
    pub fn is_finite_record(&self, sort: &str) -> bool {
        self.is_record_key(sort) && self.unbounded_field(sort).is_none()
    }
    /// Whether the model has integer or record values (plan 0103).
    pub fn has_values(&self) -> bool {
        self.scope.ints.is_some() || !self.records.is_empty() || self.has_structures()
    }
    pub fn uses_nat(&self) -> bool {
        self.declared_sorts().any(|sort| sort == NAT)
    }
    fn declared_sorts(&self) -> impl Iterator<Item = &str> {
        self.records
            .iter()
            .flat_map(|record| record.fields.iter().map(|(_, sort)| sort.as_str()))
            .chain(self.sequences.iter().map(|s| s.element.as_str()))
            .chain(
                self.variants
                    .iter()
                    .flat_map(|v| v.cases.iter().filter_map(|c| c.payload.as_deref())),
            )
            .chain(self.relations.iter().map(|relation| match &relation.shape {
                Shape::Unary { sig, .. } => sig.as_str(),
                Shape::Binary { to, .. } => to.as_str(),
            }))
            .chain(
                self.actions
                    .iter()
                    .flat_map(|action| action.params.iter().map(|(_, sort)| sort.as_str())),
            )
            .chain(
                self.actions
                    .iter()
                    .filter_map(|action| match &action.result.as_ref()?.shape {
                        Shape::Unary { sig, .. } => Some(sig.as_str()),
                        Shape::Binary { .. } => None,
                    }),
            )
    }
    /// The range sort with this name (#271).
    pub fn range(&self, name: &str) -> Option<&RangeSort> {
        self.ranges.iter().find(|range| range.name == name)
    }
    /// Whether the atoms of a sort are integers: `Int`, `Nat` or a range
    /// sort (#271).
    pub fn is_integer_sort(&self, sort: &str) -> bool {
        numeric_sort(sort) || self.range(sort).is_some()
    }
    /// The first and last integer of a range sort, once its ends are fixed
    /// (#271): literals, derives, and rels pinned by `rel = value` in a
    /// fact, which is where `Model::configured` puts a config's pins.
    /// `None` when an end is not fixed, as in a model whose configs pin it.
    pub fn range_bounds(&self, name: &str) -> Option<(i64, i64)> {
        let range = self.range(name)?;
        Some((
            self.fixed_integer(&range.low, 0)?,
            self.fixed_integer(&range.high, 0)?,
        ))
    }
    /// The integer an expression is fixed to before any state, as a range
    /// sort's ends are: how a checker reads the divisor of `/` and `%`
    /// (#384). `None` when it is not fixed, as before a config is chosen.
    pub fn divisor(&self, expression: &Expr) -> Option<i64> {
        self.fixed_integer(expression, 0)
    }
    fn fixed_integer(&self, expression: &Expr, depth: usize) -> Option<i64> {
        // Pins that refer to each other in a cycle fix nothing.
        if depth > 32 {
            return None;
        }
        match expression {
            Expr::Literal(value) => Some(*value),
            Expr::Arith(op, left, right) => {
                let left = self.fixed_integer(left, depth + 1)?;
                let right = self.fixed_integer(right, depth + 1)?;
                op.apply(left, right)
            }
            // The source before its types are checked, as for the ends of a
            // range sort while the rest of the model is (#433).
            Expr::Binary(op, left, right) => {
                let op = op.between_integers()?;
                let left = self.fixed_integer(left, depth + 1)?;
                let right = self.fixed_integer(right, depth + 1)?;
                op.apply(left, right)
            }
            Expr::Name(name) => {
                if let Some((_, value)) = self.derivations.iter().find(|(n, _)| n == name) {
                    return self.fixed_integer(value, depth + 1);
                }
                self.relation(name).filter(|relation| !relation.var)?;
                self.facts
                    .iter()
                    .find_map(|fact| self.pinned_integer(fact, name, depth + 1))
            }
            _ => None,
        }
    }
    fn pinned_integer(&self, formula: &Formula, name: &str, depth: usize) -> Option<i64> {
        let named = |expression: &Expr| matches!(expression, Expr::Name(n) if n == name);
        match formula {
            Formula::And(parts) => parts
                .iter()
                .find_map(|part| self.pinned_integer(part, name, depth)),
            Formula::Compare(Compare::Equal, left, right) if named(left) => {
                self.fixed_integer(right, depth)
            }
            Formula::Compare(Compare::Equal, left, right) if named(right) => {
                self.fixed_integer(left, depth)
            }
            Formula::Ints(IntCompare::Equal, left, right) => {
                let value = |int: &Int| match int {
                    Int::Literal(value) => Some(*value),
                    Int::Value(expression) | Int::LocatedValue(expression, _) => {
                        self.fixed_integer(expression, depth)
                    }
                    Int::Count(_) => None,
                };
                let is_name =
                    |int: &Int| matches!(int, Int::Value(e) | Int::LocatedValue(e, _) if named(e));
                if is_name(left) {
                    value(right)
                } else if is_name(right) {
                    value(left)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    pub fn is_sum(&self, name: &str) -> bool {
        self.sums.iter().any(|(sum, _)| sum == name)
    }
    pub fn is_enum(&self, name: &str) -> bool {
        self.enums
            .iter()
            .any(|(enumeration, _)| enumeration == name)
    }
    pub fn vars(&self) -> impl Iterator<Item = &Relation> {
        self.relations.iter().filter(|relation| relation.var)
    }
    /// The atoms of an atom sort, in the order every checker numbers them:
    /// a signature's `Sig0`, `Sig1`, ..., an enum's members, and the
    /// children of a sum in declaration order. `None` for a value sort.
    pub fn sort_atoms(&self, sort: &str) -> Option<Vec<AtomName>> {
        if let Some(size) = self.scope.sizes.get(sort) {
            return Some(
                (0..*size)
                    .map(|index| AtomName::Sig(sort.to_owned(), index))
                    .collect(),
            );
        }
        if let Some((_, members)) = self.enums.iter().find(|(name, _)| name == sort) {
            return Some(
                members
                    .iter()
                    .map(|member| AtomName::Member(sort.to_owned(), member.clone()))
                    .collect(),
            );
        }
        let (_, children) = self.sums.iter().find(|(name, _)| name == sort)?;
        let mut atoms = Vec::new();
        for child in children {
            atoms.extend(self.sort_atoms(child)?);
        }
        Some(atoms)
    }
}

impl Model {
    /// Whether the sort has an atom in the model's scope and in every
    /// config's: an enum has its members, a sum its parts' atoms.
    fn sort_nonempty(&self, sort: &str) -> bool {
        if let Some((_, members)) = self.enums.iter().find(|(name, _)| name == sort) {
            return !members.is_empty();
        }
        if let Some((_, children)) = self.sums.iter().find(|(name, _)| name == sort) {
            return children.iter().any(|child| self.sort_nonempty(child));
        }
        std::iter::once(&self.scope)
            .chain(self.configs.iter().map(|config| &config.scope))
            .all(|scope| scope.sizes.get(sort).is_some_and(|&size| size > 0))
    }
}

/// One atom of a signature (by index) or of an enum (by member name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtomName {
    Sig(String, usize),
    Member(String, String),
}

/// The built-in sorts (plan 0103). Bool is an enum of `true` and `false`,
/// added when the model mentions it.
pub const INT: &str = "Int";
pub const NAT: &str = "Nat";

pub(crate) fn numeric_sort(sort: &str) -> bool {
    matches!(sort, INT | NAT)
}

pub const BOOL: &str = "Bool";
/// Words that are never names. `action` and `steps` are not among them
/// (#241): `action` starts a declaration only at the top level, and
/// `steps` is the step bound only inside `scope`.
const KEYWORDS: &[&str] = &[
    "model",
    "record",
    "true",
    "false",
    "enum",
    "type",
    "sig",
    "rel",
    "var",
    "fact",
    "init",
    "invariant",
    "reachable",
    "scope",
    "set",
    "lone",
    "one",
    "some",
    "no",
    "all",
    "not",
    "and",
    "or",
    "implies",
    "iff",
    "in",
    "none",
];
/// Tokens that start a top-level declaration; a trailing `|` before one of
/// them (or the end) ends an `enum` or `variant` (plan 0164).
const DECLARATION_STARTS: &[&str] = &[
    "ordered",
    "model",
    "rule",
    "description",
    "belongs_to",
    "term",
    "derive",
    "enum",
    "type",
    "sequence",
    "variant",
    "record",
    "data",
    "sig",
    "entity",
    "rel",
    "const",
    "var",
    "fact",
    "init",
    "action",
    "behavior",
    "fairness",
    "not",
    "eventually",
    "leads_to",
    "until",
    "unless",
    "transition",
    "invariant",
    "reachable",
    "deadlock",
    "scope",
    "config",
];

/// Whether the token at `at`, after `eventually`, is the `always` of
/// `eventually always Name`. `always` is not reserved: before `{`, `(`,
/// `with` or `expect` it is still the property's name (plan 0166).
fn always_at(tokens: &[String], at: usize) -> bool {
    tokens.get(at).is_some_and(|token| token == "always")
        && !matches!(
            tokens.get(at + 1).map_or("", String::as_str),
            "" | "(" | "{" | "with" | "expect"
        )
}

/// Whether the token at `at` is the `always` of `always reachable Name`
/// (#441). `always` is a name everywhere else.
fn always_reachable_at(tokens: &[String], at: usize) -> bool {
    tokens.get(at).is_some_and(|token| token == "always")
        && tokens.get(at + 1).is_some_and(|token| token == "reachable")
}

/// How many integers `low..high` holds.
fn width(low: i64, high: i64) -> i128 {
    i128::from(high) - i128::from(low) + 1
}

/// Why a scope or a range of `width` integers is refused, if it is.
fn wide(limits: &Limits, width: i128) -> Option<String> {
    let most = limits.get(Limit::Integers);
    let needed = u128::try_from(width).unwrap_or(0);
    (needed > most as u128).then(|| {
        format!(
            "{most} integers{}",
            Limits::allowing(Limit::Integers, needed)
        )
    })
}
const TRIPLE_QUOTE: &[char] = &['"', '"', '"'];
// No ordinary token can begin with a newline. Keep block strings distinct
// from quoted reasons and the legacy one-line entity syntax.
const BLOCK_STRING_TOKEN: char = '\n';
const LINE_STRING_TOKEN: char = '\r';
const LINE_STRING_START: &[char] = &['#', '|'];

fn line_string_token(characters: &[char], position: &mut usize) -> String {
    let mut token = String::from(LINE_STRING_TOKEN);
    loop {
        *position += LINE_STRING_START.len();
        if characters.get(*position) == Some(&' ') {
            *position += 1;
        }
        let start = *position;
        while characters.get(*position).is_some_and(|&c| c != '\n') {
            *position += 1;
        }
        let line = &characters[start..*position];
        token.extend(line.strip_suffix(&['\r']).unwrap_or(line));
        if *position == characters.len() {
            break;
        }
        let mut next = *position + 1;
        while matches!(characters.get(next), Some(' ' | '\t')) {
            next += 1;
        }
        if !characters[next..].starts_with(LINE_STRING_START) {
            break;
        }
        token.push('\n');
        *position = next;
    }
    token
}

fn line_width(line: &str) -> usize {
    if (line.starts_with('/') || line.starts_with("./") || line.starts_with("../"))
        && !line.contains(char::is_whitespace)
    {
        return 0;
    }
    let mut rest = line;
    let mut width = 0;
    while let Some(start) = rest.find("://") {
        let scheme = rest[..start]
            .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if scheme.len() == start {
            width += rest[..start + 3].chars().count();
            rest = &rest[start + 3..];
            continue;
        }
        width += scheme.chars().count();
        let url = &rest[start + 3..];
        let end = url.find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"'));
        rest = end.map_or("", |end| &url[end..]);
    }
    width + rest.chars().count()
}

fn warn_text(characters: &[char], start: usize, end: usize, warnings: &mut Vec<(usize, usize)>) {
    let source: String = characters[start..end].iter().collect();
    let line_literal = source.starts_with("#|");
    let delimiter = if source.starts_with("\"\"\"") { 3 } else { 1 };
    let (body, mut offset) = if line_literal {
        (source.as_str(), start)
    } else {
        (
            &source[delimiter..source.len() - delimiter],
            start + delimiter,
        )
    };
    for original in body.split('\n') {
        let line = original.strip_suffix('\r').unwrap_or(original);
        let body = if line_literal {
            let content = line
                .trim_start_matches([' ', '\t'])
                .strip_prefix("#|")
                .unwrap_or(line);
            content.strip_prefix(' ').unwrap_or(content)
        } else {
            line
        };
        let width = line_width(body.trim());
        if width > 140 {
            let prefix = line.len() - body.len();
            warnings.push((offset + line[..prefix].chars().count(), width));
        }
        offset += original.chars().count() + 1;
    }
}

pub fn text_width_warnings(source: &str) -> Result<Vec<(usize, usize)>, ParseDiagnostic> {
    let mut warnings = Vec::new();
    lex(source, Some(&mut warnings))?;
    Ok(warnings)
}

fn definition_token(characters: &[char], position: &mut usize) -> Result<String, Error> {
    if characters[*position..].starts_with(TRIPLE_QUOTE) {
        *position += TRIPLE_QUOTE.len();
        let mut token = String::from(BLOCK_STRING_TOKEN);
        while let Some(&character) = characters.get(*position) {
            if characters[*position..].starts_with(TRIPLE_QUOTE) {
                *position += TRIPLE_QUOTE.len();
                return Ok(token);
            }
            *position += 1;
            if character == '\r' && characters.get(*position) == Some(&'\n') {
                continue;
            }
            token.push(character);
        }
        return Err(Error::syntax("unterminated triple-quoted description"));
    }
    *position += 1;
    // The prefix distinguishes a definition token from syntax and names.
    let mut token = String::from("\"");
    while let Some(&character) = characters.get(*position) {
        *position += 1;
        match character {
            '"' => return Ok(token),
            '\\' => {
                let Some(&escaped @ ('"' | '\\')) = characters.get(*position) else {
                    return Err(Error::syntax("invalid entity definition escape"));
                };
                token.push(escaped);
                *position += 1;
            }
            c if !definition_character(c) => {
                return Err(Error::syntax("entity definitions must be on one line"));
            }
            c => token.push(c),
        }
    }
    Err(Error::syntax("unterminated entity definition"))
}

fn definition_character(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')
}

fn valid_definition(text: &str) -> bool {
    !text.trim().is_empty()
        && text
            .chars()
            .all(|c| c == '\n' || c == '\t' || definition_character(c))
}

pub fn valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let first = parts.next().unwrap_or_default();
    (1..=8).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_lowercase())
        && parts.all(|part| {
            (1..=8).contains(&part.len())
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// IDs shared by `.ideal` terms and the specification vocabulary.
pub fn valid_term_id(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn tokens(source: &str) -> Result<(Vec<String>, Vec<usize>), ParseDiagnostic> {
    lex(source, None)
}

fn lex(
    source: &str,
    mut warnings: Option<&mut Vec<(usize, usize)>>,
) -> Result<(Vec<String>, Vec<usize>), ParseDiagnostic> {
    let mut tokens = Vec::new();
    let mut offsets = Vec::new();
    let characters: Vec<char> = source.chars().collect();
    let mut position = 0;
    while position < characters.len() {
        let character = characters[position];
        if character.is_whitespace() {
            position += 1;
            continue;
        }
        if character == '/' && characters.get(position + 1) == Some(&'/') {
            while position < characters.len() && characters[position] != '\n' {
                position += 1;
            }
            continue;
        }
        let start = position;
        offsets.push(start);
        if character == '"' || characters[position..].starts_with(LINE_STRING_START) {
            let token = if character == '"' {
                definition_token(&characters, &mut position).map_err(|error| ParseDiagnostic {
                    error,
                    offset: Some(start),
                })?
            } else {
                line_string_token(&characters, &mut position)
            };
            if let Some(warnings) = warnings.as_deref_mut() {
                warn_text(&characters, start, position, warnings);
            }
            tokens.push(token);
            continue;
        }
        if character.is_ascii_alphanumeric() || character == '_' {
            while position < characters.len()
                && (characters[position].is_ascii_alphanumeric() || characters[position] == '_')
            {
                position += 1;
            }
        } else if let Some(operator) =
            ["=>", "->", "!=", "<=", ">=", "++"]
                .into_iter()
                .find(|operator| {
                    characters[position..].starts_with(&operator.chars().collect::<Vec<_>>())
                })
        {
            position += operator.len();
        } else if "{}[]():,.+-*/%&#=<>'|".contains(character) {
            position += 1;
        } else {
            return Err(ParseDiagnostic {
                error: Error::syntax(format!("unexpected character {character:?}")),
                offset: Some(start),
            });
        }
        tokens.push(characters[start..position].iter().collect());
    }
    Ok((tokens, offsets))
}

#[derive(Default)]
struct Locations {
    named: BTreeMap<String, usize>,
    descriptions: BTreeMap<usize, BTreeMap<String, String>>,
    model_offset: usize,
    spec_symbols: Vec<specification::Symbol>,
    facts: Vec<usize>,
    init: Vec<usize>,
    scope: Option<usize>,
    bindings: BTreeMap<String, LocalDefinitions>,
    /// `let` at the start of a behavior's `guard` (#282), by behavior: read by the
    /// rest of the guard, the `when` conditions and arguments, and the update.
    guard_bindings: BTreeMap<String, LocalDefinitions>,
    /// The names of each behavior's guard bindings, which the binders of an
    /// included behavior may not take (#282).
    guard_names: BTreeMap<String, Vec<String>>,
    update_branches: BTreeMap<String, Vec<crate::UpdateBranch>>,
    binding_branches: BTreeMap<String, BTreeMap<String, Vec<BindingBranch>>>,
    /// What the bindings of each behavior's update read as `x'`.
    primed: BTreeMap<String, PrimedBindings>,
    /// The relations of which each behavior's update changes rows (#416).
    rows: BTreeMap<String, BTreeSet<String>>,
    /// Conditionals in guard bindings (#282), branches of the update that
    /// reads them.
    guard_binding_branches: BTreeMap<String, BTreeMap<String, Vec<BindingBranch>>>,
    /// The source offset of each condition of a behavior's guard (#282).
    guard_offsets: BTreeMap<String, Vec<usize>>,
    /// The offset of each behavior's `return` (#395).
    returns: BTreeMap<String, usize>,
    /// `includes` clauses by including behavior (issue #247), expanded after
    /// type checking.
    includes: BTreeMap<String, Vec<Include>>,
    /// `when { … } includes …` alternatives by behavior (#275), expanded
    /// with the includes.
    alternatives: BTreeMap<String, Vec<Alternative>>,
    /// The results of included behaviors that the updates read (#404), put
    /// there with the includes.
    results: includes::Results,
    /// The parameters of each `derive` with parameters (#266); the body is
    /// among the model's derivations until type checking expands its calls.
    operators: BTreeMap<String, Vec<OperatorParam>>,
    /// `not step a, b`: behaviors that run only through `includes`, the
    /// lowered form of `instance … steps` (issue #270).
    not_steps: Vec<(String, usize)>,
    /// The binders read so far (#227), with the token ranges they bind in.
    binders: Vec<BinderSite>,
    /// Token positions of the names read as expressions.
    reads: Vec<usize>,
    /// Token positions right of a `.` join, where a name may also be a
    /// record field. The second `.` of a range `lo..hi` is not one.
    joined: Vec<usize>,
    /// Token positions of a binder domain written as one bare name, which
    /// the type checker reads as the sort of that name if there is one.
    domain_names: Vec<usize>,
    /// `transition … on b` (#227): the token range that reads b's
    /// parameters.
    on_scopes: Vec<(String, std::ops::Range<usize>)>,
    /// The offset of each behavior's `guard`.
    guards: BTreeMap<String, usize>,
    // The current source declaration, if checking a model read from text.
    current: Cell<Option<usize>>,
    operand_error: Cell<Option<usize>>,
}

/// A scope still open: it ends where its declaration ends.
const OPEN: usize = usize::MAX;

/// A binder as the parser reads it (#227), by token position.
#[derive(Clone)]
struct BinderSite {
    name: String,
    at: usize,
    scope: std::ops::Range<usize>,
    parameter_of: Option<String>,
}

/// A name that a parameter, quantifier, `select`, `sum` or `let` binds
/// (#227), with the names it binds in its scope as the parser reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binder {
    pub name: String,
    /// The character offset of the binder.
    pub offset: usize,
    /// The character offsets of the names it binds.
    pub uses: Vec<usize>,
    /// The character offsets of names right of `.` that are also a record
    /// field: the type of the left side decides which one they read.
    pub ambiguous: Vec<usize>,
    /// The declaration whose parameter it is.
    pub parameter_of: Option<String>,
    /// Whether a declaration of the model has the same name, which the
    /// type checker refuses as shadowing.
    pub shadows: bool,
}

/// A parameter of a `derive` with parameters (#266): one value of a sort,
/// with `set`, any set of them, or a relation `A -> one B` (#387).
#[derive(Clone, Debug)]
struct OperatorParam {
    name: String,
    shape: Shape,
}

/// `includes a(x, e)`: the behavior, its arguments, and the source offset.
/// An argument is an expression of one value (#275), type checked in the
/// including behavior before the expansion substitutes it.
struct Include {
    behavior: String,
    arguments: Vec<Expr>,
    offset: usize,
}

/// `when { condition } includes a(…), … { return e }` in a behavior's body
/// (#275): one alternative step, which shares the behavior's guard and
/// update.
struct Alternative {
    condition: Vec<Formula>,
    includes: Vec<Include>,
    /// `{ return e }`, the value of its own steps (#409): every alternative
    /// of a behavior has one, or none does.
    returned: Option<Expr>,
    /// `{ update { … } }`, which only its own steps do, next to the shared
    /// one (#413).
    update: Option<Update>,
    /// What its steps show to be one value, once it is checked.
    known: Vec<Expr>,
    /// The value of each `a.r` that its steps have, once it is checked.
    results: BTreeMap<String, Expr>,
    offset: usize,
    /// Where its `return` is.
    return_offset: usize,
}

/// `let` bindings as parsed, with the source offset of each.
type Definitions = (Vec<(String, Expr)>, Vec<usize>);

#[derive(Clone)]
struct LocalDefinitions {
    definitions: Vec<(String, Expr)>,
    /// The source offset of each `let`, where an error in its value points.
    offsets: Vec<usize>,
    remaining: usize,
}

/// The bindings, if there are any, whose expansion may take `remaining`.
fn local_definitions(
    (definitions, offsets): Definitions,
    remaining: usize,
) -> Option<LocalDefinitions> {
    (!definitions.is_empty()).then_some(LocalDefinitions {
        definitions,
        offsets,
        remaining,
    })
}

/// `update { … }` as parsed: its bindings, its assignments, and the
/// conditionals in both.
struct Update {
    definitions: Definitions,
    binding_branches: BTreeMap<String, Vec<BindingBranch>>,
    assignments: Vec<(String, Expr)>,
    branches: Vec<crate::UpdateBranch>,
    /// What its bindings read as `x'`, once it is checked.
    primed: PrimedBindings,
    /// The relations of which it changes rows, once it is checked.
    rows: BTreeSet<String>,
    /// The size its expansion may take.
    remaining: usize,
    offset: usize,
}

/// Each `x` that a `let` of an update reads as `x'` (#417), and the offset of
/// the `let`.
type PrimedBindings = Vec<(String, usize)>;

#[derive(Clone)]
struct BindingBranch {
    branch: crate::UpdateBranch,
    path: Vec<usize>,
}

/// The path of item `item` of an `items`-element set literal in the
/// left-nested unions it is lowered to: item 0 is the leftmost leaf, and
/// item i > 0 is the right operand of the union that adds it.
fn literal_item_path(items: usize, item: usize) -> Vec<usize> {
    if item == 0 {
        return vec![0; items - 1];
    }
    let mut path = vec![0; items - 1 - item];
    path.push(1);
    path
}

fn record_binding_sites<'a>(
    mut source: &'a Expr,
    checked: &Expr,
    definitions: &BTreeMap<&str, &'a Expr>,
    bindings: &mut BTreeMap<String, Vec<BindingBranch>>,
    assignment: (&str, Option<(&rows::Combined, usize)>),
    path: &mut Vec<usize>,
) {
    // A source binding may be an alias of an earlier binding. Resolve
    // aliases at the same position without recursing through the chain.
    while let Expr::Name(name) = source {
        let Some(value) = definitions.get(name.as_str()) else {
            return;
        };
        if let Some(branches) = bindings.get_mut(name) {
            for entry in branches {
                let mut site = path.clone();
                site.extend(&entry.path);
                let (var, part) = assignment;
                if let Some((combined, part)) = part {
                    site = combined.place(part, &site);
                }
                entry.branch.sites.push((var.to_owned(), site));
            }
        }
        source = value;
    }
    if let Expr::SetLiteral(items) = source {
        for (index, item) in items.iter().enumerate() {
            let steps = literal_item_path(items.len(), index);
            let Some(lowered) = steps
                .iter()
                .try_fold(checked, |node, &step| node.coverage_child(step))
            else {
                continue;
            };
            let depth = path.len();
            path.extend(&steps);
            record_binding_sites(item, lowered, definitions, bindings, assignment, path);
            path.truncate(depth);
        }
        return;
    }
    // `r[k] = e` is checked as `withoutKeys(r, k) + k -> e`: `k` is at
    // [1, 0] and `e` at [1, 1]; with more rows, row `i` of `n` sits under
    // `n - 1 - i` left operands. The copy of `k` inside `withoutKeys` holds
    // the same bindings, so it adds no sites.
    if let Expr::Row(_, rows) = source {
        for (index, (key, value)) in rows.iter().enumerate() {
            let lefts = rows.len() - 1 - index;
            let mut union = Some(checked);
            for _ in 0..lefts {
                union = union.and_then(|union| union.coverage_child(0));
            }
            for (step, source) in [(0, key), (1, value)] {
                let Some(lowered) = union
                    .and_then(|union| union.coverage_child(1))
                    .and_then(|product| product.coverage_child(step))
                else {
                    continue;
                };
                let depth = path.len();
                path.extend(std::iter::repeat_n(0, lefts));
                path.extend([1, step]);
                record_binding_sites(source, lowered, definitions, bindings, assignment, path);
                path.truncate(depth);
            }
        }
        return;
    }
    for (index, (source, checked)) in (0..)
        .map_while(|index| {
            source
                .coverage_child(index)
                .zip(checked.coverage_child(index))
        })
        .enumerate()
    {
        path.push(index);
        record_binding_sites(source, checked, definitions, bindings, assignment, path);
        path.pop();
    }
}

/// What a conditional assigns, from what each of its arms does: each variable
/// with its value in every arm, the present one where an arm gives none. A
/// relation whose rows an arm changes in several parts is there for each part.
fn assigned_in_arms(
    arms: impl IntoIterator<Item = Vec<(String, Expr)>>,
) -> Result<Vec<(String, Vec<Expr>)>, Error> {
    let mut targets = BTreeMap::<String, Vec<Vec<Expr>>>::new();
    let mut count = 0;
    for arm in arms {
        for (target, value) in arm {
            let values = targets.entry(target.clone()).or_default();
            values.resize(count + 1, Vec::new());
            let own = &mut values[count];
            own.push(value);
            if own.len() > 1 && !own.iter().all(rows::only) {
                return Err(Error::kind(format!("duplicate update of {target}")));
            }
        }
        count += 1;
    }
    let mut assigned = Vec::new();
    for (target, mut arms) in targets {
        arms.resize(count, Vec::new());
        for part in 0..arms.iter().map(Vec::len).max().unwrap_or(0) {
            let values: Vec<Option<&Expr>> = arms.iter().map(|arm| arm.get(part)).collect();
            let unchanged = rows::unchanged(&target, values.iter().copied());
            let values = (values.into_iter())
                .map(|value| value.unwrap_or(&unchanged).clone())
                .collect();
            assigned.push((target.clone(), values));
        }
    }
    Ok(assigned)
}

struct ValueBranches<'a> {
    assignee: &'a str,
    path: Vec<usize>,
    embedded: bool,
    branches: &'a mut Vec<crate::UpdateBranch>,
    allow_expectations: bool,
}

impl ValueBranches<'_> {
    /// The type checker lowers `{e0, e1, e2}` to `(e0 + e1) + e2`, so a
    /// conditional recorded under item `i` of the literal moves to that
    /// item's position in the left-nested unions. Paths are rewritten here,
    /// where the parser still knows the literal's items, rather than when
    /// lowering, which no longer sees the recorded branches.
    fn lower_literal_items(&mut self, first_branch: usize, depth: usize, items: usize) {
        for branch in &mut self.branches[first_branch..] {
            for (_, path) in &mut branch.sites {
                let Some(&item) = path.get(depth) else {
                    continue;
                };
                path.splice(depth..=depth, literal_item_path(items, item));
            }
        }
    }

    fn wrap_left_operand(&mut self, first_branch: usize) -> Result<(), Error> {
        for branch in &mut self.branches[first_branch..] {
            if branch.unreachable_reasons().iter().any(Option::is_some) {
                return Err(Error::syntax(
                    "an unreachable expectation needs a direct conditional assignment",
                ));
            }
            if branch.sites.is_empty() {
                let path = std::mem::take(&mut branch.ancestors)
                    .into_iter()
                    .map(|yes| usize::from(!yes))
                    .collect();
                branch.sites.push((self.assignee.to_owned(), path));
            }
            branch.sites[0].1.insert(self.path.len(), 0);
        }
        Ok(())
    }
}

impl Locations {
    fn enter(&self, name: &str) {
        self.current.set(self.named.get(name).copied());
    }

    /// How many binders and reads are recorded so far.
    fn recorded(&self) -> LocationCounts {
        LocationCounts {
            binders: self.binders.len(),
            reads: self.reads.len(),
            joined: self.joined.len(),
            domain_names: self.domain_names.len(),
        }
    }

    /// The binders and reads recorded since `counts`.
    fn since(&self, counts: LocationCounts) -> RecordedLocations {
        RecordedLocations {
            binders: self.binders[counts.binders..].to_vec(),
            reads: self.reads[counts.reads..].to_vec(),
            joined: self.joined[counts.joined..].to_vec(),
            domain_names: self.domain_names[counts.domain_names..].to_vec(),
        }
    }

    /// Drops the binders and reads recorded since `counts`.
    fn forget_since(&mut self, counts: LocationCounts) {
        self.binders.truncate(counts.binders);
        self.reads.truncate(counts.reads);
        self.joined.truncate(counts.joined);
        self.domain_names.truncate(counts.domain_names);
    }

    /// Records again what a remembered reading recorded.
    fn replay(&mut self, recorded: RecordedLocations) {
        self.binders.extend(recorded.binders);
        self.reads.extend(recorded.reads);
        self.joined.extend(recorded.joined);
        self.domain_names.extend(recorded.domain_names);
    }
}

mod constants;
mod includes;
mod operators;
mod rows;
pub(crate) mod specification;
pub(crate) mod vocabulary;
pub mod walk;

#[derive(Default)]
struct Parser {
    /// Reading a behavior's `update`, where the state after the step is
    /// written `x'` only (#312).
    in_update: bool,
    /// Reading the body of this transition, where the state after the step
    /// is written `after(x)` only (plan 0172, the user's decision).
    in_transition: Option<String>,
    tokens: Vec<String>,
    offsets: Vec<usize>,
    locations: Locations,
    track_locations: bool,
    uses_bool: bool,
    position: usize,
    /// Nesting of formulas and expressions being parsed (review of #102).
    depth: usize,
    /// Formulas and expressions parsed in the current declaration (issue
    /// #106): bounds the tree the checker and Drop recurse over.
    nodes: usize,
    /// The deepest `depth` reached, for replaying a remembered reading.
    peak: usize,
    /// Conditions and values already read in the current declaration, by
    /// start position (#323). A parenthesis is read as a condition and
    /// read again as a value when a comparison follows it, and the value
    /// is read again as a condition; without these, nested parenthesized
    /// comparisons take time exponential in their depth.
    formulas: BTreeMap<usize, Reading<Formula>>,
    expressions: BTreeMap<usize, Reading<Expr>>,
    /// Declared records and their field names, for record literals.
    records: BTreeMap<String, Vec<String>>,
    newtypes: BTreeSet<String>,
    /// Names of the `derive`s with parameters (#266): `name(` calls them.
    operators: BTreeSet<String>,
    /// `config` blocks as written, checked after the whole model is read.
    configs: Vec<RawConfig>,
    /// Character offsets of the line breaks in the source, for the rules
    /// that read layout (#304).
    newlines: Vec<usize>,
    limits: Limits,
}

/// A finished reading kept by its start position: the result, where it
/// ended, and the nodes, nesting and `bool` use it charged, so a second
/// reading costs what the first did without parsing again.
#[derive(Clone)]
struct Reading<T> {
    result: Result<T, Error>,
    end: usize,
    nodes: usize,
    peak: usize,
    uses_bool: bool,
    /// The binders and reads the reading recorded (#227).
    locations: RecordedLocations,
}

/// The parser state that a speculative reading returns to.
#[derive(Clone, Copy)]
struct Checkpoint {
    position: usize,
    depth: usize,
    nodes: usize,
    recorded: LocationCounts,
}

/// How many binders and reads `Locations` held at one point.
#[derive(Clone, Copy)]
struct LocationCounts {
    binders: usize,
    reads: usize,
    joined: usize,
    domain_names: usize,
}

/// The binders and reads recorded since a `LocationCounts`.
#[derive(Clone, Default)]
struct RecordedLocations {
    binders: Vec<BinderSite>,
    reads: Vec<usize>,
    joined: Vec<usize>,
    domain_names: Vec<usize>,
}

/// A `config` block before checking, with the source offsets of its parts.
struct RawConfig {
    name: String,
    offset: usize,
    pins: Vec<(Formula, usize)>,
    scope: Option<(Scope, usize)>,
    /// `checks { … }`: the selected names and the offset of the list.
    checks: Option<(Vec<(String, usize)>, usize)>,
    expectations: Vec<(String, Expectation, usize)>,
}
/// Nesting and operator chains are bounded, so neither the parser nor the
/// checks after it can exhaust the stack.
const MAX_DEPTH: usize = 64;
const MAX_CHAIN: usize = 256;
/// How many times larger a declaration may be once its derives and bindings
/// are expanded than as written.
const EXPANSION: usize = 16;

/// The nodes counted in one tree, and the most it may have.
struct Nodes {
    used: usize,
    most: usize,
}

impl Nodes {
    fn of(limits: &Limits) -> Self {
        Self {
            used: 0,
            most: limits.get(Limit::Nodes) * EXPANSION,
        }
    }

    fn unlimited() -> Self {
        Self {
            used: 0,
            most: usize::MAX,
        }
    }

    /// How many nodes an expansion may take.
    fn budget(limits: &Limits) -> Cell<usize> {
        Cell::new(Self::of(limits).most)
    }

    fn spend(&mut self, depth: usize) -> Result<(), Error> {
        self.used += 1;
        if self.used > self.most || depth > MAX_DEPTH {
            return Err(Error::syntax(format!(
                "the IR exceeds the parser's size limits{}",
                self.more()
            )));
        }
        Ok(())
    }

    /// The end of a refusal, where a larger limit may help: none does where
    /// the tree is too deep.
    fn more(&self) -> String {
        if self.used > self.most {
            Limits::more_than(Limit::Nodes, self.most / EXPANSION)
        } else {
            String::new()
        }
    }
}
impl Parser {
    /// Record the name just read as a binder (#227); its scope opens with
    /// `open_scopes`.
    fn binder(&mut self, name: &str, parameter_of: Option<&str>) {
        self.locations.binders.push(BinderSite {
            name: name.to_owned(),
            at: self.position - 1,
            scope: OPEN..OPEN,
            parameter_of: parameter_of.map(str::to_owned),
        });
    }
    /// Open at the cursor the scopes of the binders from `first` on.
    fn open_scopes(&mut self, first: usize) {
        let start = self.position;
        for binder in &mut self.locations.binders[first..] {
            if binder.scope.start == OPEN {
                binder.scope.start = start;
            }
        }
    }
    /// End at the cursor the open scopes of the binders from `first` on.
    fn close_scopes(&mut self, first: usize) {
        let end = self.position;
        for binder in &mut self.locations.binders[first..] {
            if binder.scope.end == OPEN {
                binder.scope.end = end;
            }
        }
    }
    fn peek(&self) -> &str {
        self.tokens.get(self.position).map_or("", String::as_str)
    }
    fn peek_at(&self, offset: usize) -> &str {
        self.tokens
            .get(self.position + offset)
            .map_or("", String::as_str)
    }
    fn take(&mut self, token: &str) -> bool {
        if self.peek() == token {
            self.position += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, token: &str) -> Result<(), Error> {
        if self.take(token) {
            Ok(())
        } else {
            Err(Error::syntax(format!(
                "expected {token}, got {:?}",
                self.peek()
            )))
        }
    }
    /// A binder's domain after `x:` (#242): a sort name, or a set
    /// expression. A plain name stays a sort name here; the type checker
    /// reads a name that is not a sort as a set expression.
    fn binder_domain(&mut self) -> Result<(String, Option<Box<Expr>>), Error> {
        if self.peek() == "#" {
            let name = self.symbol_name()?;
            // Read before the binder's scope opens, so `x: #x` reads the
            // outer `x`.
            self.locations.reads.push(self.position - 1);
            self.locations.domain_names.push(self.position - 1);
            return Ok((name, None));
        }
        let start = self.position;
        Ok(match self.expression(0)? {
            Expr::Name(name) => {
                // `(p)` is the same domain as `p`: the name is the first
                // token after any parentheses.
                let at = (start..self.position).find(|&at| self.tokens[at] != "(");
                if let Some(at) = at {
                    self.locations.domain_names.push(at);
                }
                (name, None)
            }
            domain => (String::new(), Some(Box::new(domain))),
        })
    }
    /// Whether a condition starting with `{` is a set literal compared
    /// with something (`{1, 2} = s`) rather than a group of conditions:
    /// the token after the matching `}` continues an expression.
    fn set_literal_compared(&self) -> bool {
        let mut depth = 0usize;
        for (offset, token) in self.tokens[self.position..].iter().enumerate() {
            match token.as_str() {
                "{" => depth += 1,
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        let next = self.peek_at(offset + 1);
                        return matches!(
                            next,
                            "=" | "!="
                                | "in"
                                | "&"
                                | "+"
                                | "++"
                                | "->"
                                | "."
                                | "<"
                                | "<="
                                | ">"
                                | ">="
                        ) || (next == "not" && self.peek_at(offset + 2) == "in");
                    }
                }
                _ => {}
            }
        }
        false
    }
    /// `x:` or `x, y, …:` follows the quantifier word (names may carry `#`).
    fn binders_ahead(&self) -> bool {
        let mut offset = 1;
        loop {
            offset += usize::from(self.peek_at(offset) == "#");
            let name = self.peek_at(offset);
            if name.is_empty()
                || !(name.as_bytes()[0].is_ascii_alphabetic() || name.starts_with('_'))
            {
                return false;
            }
            match self.peek_at(offset + 1) {
                ":" => return true,
                "," => offset += 2,
                _ => return false,
            }
        }
    }
    /// `expect VERDICT` after a property's name (plan 0164).
    fn expectation(
        &mut self,
        name: &str,
        reachable: bool,
        expectations: &mut BTreeMap<String, Expectation>,
    ) -> Result<(), Error> {
        if !self.take("expect") {
            return Ok(());
        }
        let word = self.peek().to_owned();
        let allowed: &[Expectation] = if reachable {
            &[Expectation::Reachable, Expectation::Unreachable]
        } else {
            &[Expectation::Holds, Expectation::Violated]
        };
        match Expectation::parse(&word).filter(|expectation| allowed.contains(expectation)) {
            Some(expectation) => {
                self.position += 1;
                expectations.insert(name.to_owned(), expectation);
                Ok(())
            }
            None => Err(Error::syntax(format!(
                "{name}: expect needs {} or {}, got {word:?}",
                allowed[0].as_str(),
                allowed[1].as_str()
            ))),
        }
    }
    /// After a separator: the list ends here.
    /// After a separator: whether the list ended with a trailing one. A word
    /// that starts declarations is still a member when what follows it is
    /// what follows a member (the end, `|`, a payload, or the next
    /// declaration), because older models use such words as names.
    fn declaration_ends(&self) -> bool {
        let next = self
            .tokens
            .get(self.position + 1)
            .map_or("", String::as_str);
        self.peek().is_empty()
            || self.marker_on_line()
            || self.always_reachable_on_line()
            // `ordered` starts a declaration only before `enum` (#388), so a
            // member may have the name.
            || (self.peek() == "ordered" && next == "enum")
            || (DECLARATION_STARTS.contains(&self.peek())
                && self.peek() != "ordered"
                && !(next.is_empty()
                    || matches!(next, "|" | "(")
                    || (DECLARATION_STARTS.contains(&next)
                        && (next != "ordered" || self.peek_at(2) == "enum"))
                    || always_reachable_at(&self.tokens, self.position + 1)
                    || self.marker_on_line_at(1)))
    }
    fn name(&mut self) -> Result<String, Error> {
        let token = self.peek().to_owned();
        if token.is_empty()
            || !(token.as_bytes()[0].is_ascii_alphabetic() || token.starts_with('_'))
            || KEYWORDS.contains(&token.as_str())
        {
            return Err(Error::syntax(format!("expected a name, got {token:?}")));
        }
        self.position += 1;
        Ok(token)
    }

    fn symbol_name(&mut self) -> Result<String, Error> {
        if self.take("#")
            && self.offsets.get(self.position) != Some(&(self.offsets[self.position - 1] + 1))
        {
            return Err(Error::syntax("expected a name immediately after #"));
        }
        self.name()
    }

    fn hash_id(&mut self) -> Result<String, Error> {
        self.expect("#")?;
        let mut end = self.offsets[self.position - 1] + 1;
        let mut id = String::new();
        while self.offsets.get(self.position) == Some(&end) {
            let token = self.peek();
            if !token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_'))
            {
                break;
            }
            end += token.len();
            id.push_str(token);
            self.position += 1;
        }
        if id.is_empty() {
            return Err(Error::syntax("expected an ID after #"));
        }
        Ok(id)
    }

    fn term_id(&mut self) -> Result<String, Error> {
        if self.peek() == "#" {
            let id = self.hash_id()?;
            if valid_term_id(&id) {
                return Ok(id);
            }
            return Err(Error::syntax("expected an ID such as #delivery.queue"));
        }
        let id = self
            .peek()
            .strip_prefix('"')
            .filter(|id| valid_term_id(id))
            .ok_or_else(|| Error::syntax("expected a quoted term ID"))?
            .to_owned();
        self.position += 1;
        Ok(id)
    }

    fn declared_name(&mut self) -> Result<String, Error> {
        let offset = self.offsets.get(self.position).copied();
        let name = self.symbol_name()?;
        self.locations
            .named
            .insert(name.clone(), offset.expect("name was read"));
        Ok(name)
    }
    fn number(&mut self) -> Result<i64, Error> {
        let value = self
            .peek()
            .parse()
            .map_err(|_| Error::syntax(format!("expected a number, got {:?}", self.peek())))?;
        self.position += 1;
        Ok(value)
    }
    fn mult(&mut self) -> Mult {
        for (word, mult) in [
            ("set", Mult::Set),
            ("lone", Mult::Lone),
            ("one", Mult::One),
            ("some", Mult::Some),
        ] {
            if self.take(word) {
                return mult;
            }
        }
        Mult::One
    }

    fn model(&mut self) -> Result<Model, Error> {
        if matches!(self.peek(), "specification" | "vocabulary") {
            return Err(Error::syntax(format!(
                "a {} is not a model: write it in a .spec.ideal file",
                self.peek()
            )));
        }
        self.expect("model")?;
        self.locations.model_offset = self.offsets[self.position - 1];
        let mut model = Model {
            name: self.symbol_name()?,
            sigs: Vec::new(),
            entity_definitions: BTreeMap::new(),
            entity_translations: BTreeMap::new(),
            enums: Vec::new(),
            ordered: BTreeSet::new(),
            ranges: Vec::new(),
            sums: Vec::new(),
            records: Vec::new(),
            sequences: Vec::new(),
            variants: Vec::new(),
            relations: Vec::new(),
            derivations: Vec::new(),
            facts: Vec::new(),
            init: Vec::new(),
            actions: Vec::new(),
            checks: Vec::new(),
            temporal: Vec::new(),
            transitions: Vec::new(),
            fairness: Vec::new(),
            scope: Scope {
                sizes: BTreeMap::new(),
                ints: None,
                steps: None,
            },
            expectations: BTreeMap::new(),
            configs: Vec::new(),
            selection: None,
            unchecked: BTreeSet::new(),
            shared_members: BTreeMap::new(),
            sig_members: BTreeMap::new(),
            written_parameters: BTreeMap::new(),
            limits: self.limits.clone(),
        };
        let mut scoped = false;
        // The first binder of the current declaration: earlier ones were
        // closed at an earlier boundary, so each boundary checks only its own.
        let mut first_binder = 0;
        while !self.peek().is_empty() {
            // The node bound applies to each declaration (issue #106).
            self.nodes = 0;
            self.formulas.clear();
            self.expressions.clear();
            self.close_scopes(first_binder);
            first_binder = self.locations.binders.len();
            // `unchecked` before a property (#304); the declaration starts
            // after it.
            let unchecked = self.unchecked_marker()?;
            let start = self.position;
            // Shared declarations precede the header (issue #248).
            if self.offsets[start] < self.locations.model_offset
                && !SHARED_DECLARATIONS.contains(&self.peek())
            {
                return Err(Error::syntax(format!(
                    "{} before the first model: only types ({}) precede `model`, and every model in the file shares them",
                    self.peek(),
                    SHARED_DECLARATIONS.join(", ")
                )));
            }
            match self.peek() {
                // The specification layer refers to models, never the
                // reverse (#326): these were model-side links into it.
                "rule" => {
                    return Err(Error::syntax(
                        "a rule belongs to the specification: write it with its claims in a .spec.ideal file",
                    ));
                }
                "description" => {
                    self.position += 1;
                    self.expect("=")?;
                    let descriptions = self.localized_text()?;
                    self.locations
                        .descriptions
                        .insert(self.offsets[start], descriptions);
                }
                "belongs_to" => {
                    return Err(Error::syntax(
                        "belongs_to is no longer read: list the instance in `models` of its context in the specification",
                    ));
                }
                "term" => {
                    return Err(Error::syntax(
                        "a term binding belongs to the specification: add `model = [{ path: \"FILE\", name: \"NAME\" }]` to the term in a .spec.ideal file",
                    ));
                }
                "derive" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    if self.peek() == "(" {
                        let params = self.operator_params(&name)?;
                        self.locations.operators.insert(name.clone(), params);
                    }
                    self.expect("=")?;
                    // `let` stays a name of the model where no binding
                    // follows it: `derive same = let`.
                    let binds = self.peek_at(2) == "=" || self.peek_at(1) == "#";
                    if binds {
                        let bindings = self.local_definitions(None)?;
                        if !bindings.0.is_empty() && (self.declaration_ends() || self.peek() == "}")
                        {
                            return Err(Error::syntax(format!(
                                "derive {name} has bindings but no value after them; put a comma before a value that starts with -"
                            )));
                        }
                        self.save_bindings(&name, bindings);
                    }
                    let value = self.value(false, None)?;
                    model.derivations.push((name, value));
                }
                "enum" | "ordered" => {
                    // `ordered enum` (#388) gives the members their order.
                    let ordered = self.take("ordered");
                    self.expect("enum")?;
                    let name = self.symbol_name()?;
                    if ordered {
                        model.ordered.insert(name.clone());
                    }
                    self.expect("=")?;
                    self.take("|");
                    let mut members = vec![self.declared_name()?];
                    while self.take("|") && !self.declaration_ends() {
                        members.push(self.declared_name()?);
                    }
                    model.enums.push((name, members));
                }
                "type" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expect("=")?;
                    let mut children = vec![self.symbol_name()?];
                    while self.take("+") {
                        children.push(self.symbol_name()?);
                    }
                    model.sums.push((name, children));
                }
                "sequence" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expect("=")?;
                    let element = self.symbol_name()?;
                    self.expect(",")?;
                    self.expect("max")?;
                    self.expect("=")?;
                    let max = self.size(Limit::Sequence)?;
                    model.sequences.push(Sequence { name, element, max });
                }
                "variant" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expect("=")?;
                    self.take("|");
                    let mut cases = Vec::new();
                    loop {
                        let tag = self.declared_name()?;
                        let payload = if self.take("(") {
                            let t = self.symbol_name()?;
                            self.expect(")")?;
                            Some(t)
                        } else {
                            None
                        };
                        cases.push(Case { tag, payload });
                        if !self.take("|") || self.declaration_ends() {
                            break;
                        }
                    }
                    model.variants.push(Variant { name, cases });
                }
                // The older spellings `record X { … }` and `sig X` (#326) are
                // rejected once the grammar is settled; `upgrade` rewrites them.
                "record" => {
                    return Err(Error::syntax(
                        "record is no longer a declaration: write data NAME = { … } \
                         (idealis-check upgrade FILE rewrites a file)",
                    ));
                }
                "sig" => {
                    return Err(Error::syntax(
                        "sig is no longer a declaration: write entity NAME \
                         (idealis-check upgrade FILE rewrites a file)",
                    ));
                }
                "data" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expect("=")?;
                    let mut fields = Vec::new();
                    let kind = if self.peek() != "{" {
                        fields.push(("value".into(), self.symbol_name()?));
                        self.newtypes.insert(name.clone());
                        Some(DataKind::Newtype)
                    } else {
                        self.expect("{")?;
                        while !self.take("}") {
                            if !fields.is_empty() {
                                self.expect(",")?;
                                if self.take("}") {
                                    break;
                                }
                            }
                            let field = self.symbol_name()?;
                            self.expect(":")?;
                            fields.push((field, self.symbol_name()?));
                        }
                        Some(DataKind::Record)
                    };
                    if fields.is_empty() {
                        return Err(Error::syntax(format!("data {name} has no fields")));
                    }
                    self.records.insert(
                        name.clone(),
                        fields.iter().map(|(field, _)| field.clone()).collect(),
                    );
                    let refinements = if self.take("where") {
                        self.refinements()?
                    } else {
                        Vec::new()
                    };
                    model.records.push(Record {
                        refinements,
                        name,
                        fields,
                        data: kind,
                    });
                }
                "entity" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    if name == "steps" {
                        return Err(Error::syntax(
                            "an entity cannot be named steps: scope steps = n is the step bound",
                        ));
                    }
                    self.entity_description(&name, &mut model)?;
                    if self.take("=") {
                        if model.entity_definitions.contains_key(&name)
                            || model.entity_translations.contains_key(&name)
                        {
                            return Err(Error::syntax(format!(
                                "entity {name} = lo..hi: a range sort takes no description"
                            )));
                        }
                        let Expr::Range(low, high) = self.expression(0)? else {
                            return Err(Error::syntax(format!(
                                "entity {name} = lo..hi: a sort of integers is a range"
                            )));
                        };
                        if self.peek() == "{" {
                            return Err(Error::syntax(format!(
                                "entity {name} = lo..hi: a range sort has no named members"
                            )));
                        }
                        model.ranges.push(RangeSort {
                            name,
                            low: *low,
                            high: *high,
                        });
                    } else {
                        if self.take("{") {
                            let mut members = Vec::new();
                            while !self.take("}") {
                                members.push(self.declared_name()?);
                                if !self.take(",") {
                                    self.expect("}")?;
                                    break;
                                }
                            }
                            if members.is_empty() {
                                return Err(Error::syntax(format!(
                                    "entity {name} {{}} names no members; write entity {name}"
                                )));
                            }
                            // The scope counts the named members, so it can be
                            // no smaller than they are; no valid scope remains
                            // above the cap.
                            self.sized(members.len() as i64, Limit::Entity)?;
                            if self.peek() == "=" {
                                return Err(Error::syntax(format!(
                                    "entity {name}: an entity with named members is not a range sort"
                                )));
                            }
                            model.sig_members.insert(name.clone(), members);
                        }
                        model.sigs.push(name);
                    }
                }
                "rel" | "var" | "const" => {
                    let constant = self.peek() == "const";
                    let var = self.take("var") || {
                        self.position += 1;
                        false
                    };
                    let name = self.symbol_name()?;
                    self.expect(":")?;
                    let shape = if ["set", "lone", "one", "some"].contains(&self.peek()) {
                        let mult = self.mult();
                        Shape::Unary {
                            sig: self.symbol_name()?,
                            mult,
                        }
                    } else {
                        let from = self.symbol_name()?;
                        if self.peek() != "->" {
                            return Err(Error::syntax(format!(
                                "{} {name}: write a multiplicity: one {from}, lone {from} or set {from}",
                                if var {
                                    "var"
                                } else if constant {
                                    "const"
                                } else {
                                    "rel"
                                }
                            )));
                        }
                        self.position += 1;
                        // An omitted multiplicity read as `one`, which no
                        // document said and readers took for `set` (plan
                        // 0172, the user's decision).
                        if !["set", "lone", "one", "some"].contains(&self.peek()) {
                            let to = self.peek().to_owned();
                            if self.peek_at(1) == "->" {
                                return Err(Error::syntax(format!(
                                    "{name}: a relation has two sides; for a key of several values, declare data Key = {{ a: {from}, b: {to} }} and write Key -> … (#385)"
                                )));
                            }
                            return Err(Error::syntax(format!(
                                "{} {name}: write the multiplicity of the right side: {from} -> one {to}, \
                                 {from} -> lone {to} or {from} -> set {to}",
                                if var {
                                    "var"
                                } else if constant {
                                    "const"
                                } else {
                                    "rel"
                                }
                            )));
                        }
                        let mult = self.mult();
                        Shape::Binary {
                            from,
                            to: self.symbol_name()?,
                            mult,
                        }
                    };
                    model.relations.push(Relation {
                        name,
                        var,
                        constant,
                        shape,
                    });
                }
                "fact" | "init" => {
                    let initial = self.peek() == "init";
                    self.position += 1;
                    let formulas = self.block()?;
                    if initial {
                        model.init.extend(formulas);
                    } else {
                        model.facts.extend(formulas);
                    }
                }
                "action" | "behavior" => {
                    let explicit = self.peek() == "behavior";
                    self.position += 1;
                    model.actions.push(self.action(explicit)?);
                }
                "fairness" => {
                    self.position += 1;
                    model.fairness.push(self.fairness()?);
                }
                "not"
                    if self
                        .tokens
                        .get(self.position + 1)
                        .is_some_and(|t| t == "step") =>
                {
                    self.position += 2;
                    loop {
                        let offset = self.offsets.get(self.position).copied();
                        let name = self.symbol_name()?;
                        let offset = offset.expect("a name has an offset");
                        if self.locations.not_steps.iter().any(|(n, _)| *n == name) {
                            return Err(Error::kind(format!("not step names {name} twice")));
                        }
                        self.locations.not_steps.push((name, offset));
                        if !self.take(",") {
                            break;
                        }
                    }
                }
                "unless" if self.peek_at(1) == "{" => {
                    return Err(Error::syntax(
                        "unless { … } follows deadlock Name or always reachable Name { … }; \
                         a property of its own is unless Name { … } { … } { … }",
                    ));
                }
                "eventually" | "leads_to" | "until" | "unless" => {
                    // `until` and `unless` take a trigger like `leads_to`,
                    // then the condition that lasts (#323).
                    let strong = match self.peek() {
                        "until" => Some(true),
                        "unless" => Some(false),
                        _ => None,
                    };
                    let leads_to = strong.is_some() || self.take("leads_to");
                    if strong.is_some() {
                        self.position += 1;
                    } else if !leads_to {
                        self.expect("eventually")?;
                    }
                    let always = !leads_to && self.take_always();
                    let name = self.symbol_name()?;
                    let params = if self.peek() == "(" {
                        self.params(&name)?
                    } else {
                        Vec::new()
                    };
                    self.expectation(&name, false, &mut model.expectations)?;
                    let fairness = if self.take("with") {
                        self.expect("{")?;
                        let mut rules = Vec::new();
                        while !self.take("}") {
                            rules.push(self.fairness()?);
                            // Items separate like every other block's (#326).
                            self.take(",");
                        }
                        Some(rules)
                    } else {
                        None
                    };
                    let trigger = if leads_to {
                        Some(Formula::And(self.block()?))
                    } else {
                        None
                    };
                    let until = match strong {
                        Some(strong) => Some(Until {
                            hold: Formula::And(self.block()?),
                            strong,
                        }),
                        None => None,
                    };
                    let formula = Formula::And(self.block()?);
                    model.temporal.push(TemporalCheck {
                        name,
                        formula,
                        params,
                        trigger,
                        fairness,
                        always,
                        until,
                    });
                }
                "transition" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expectation(&name, false, &mut model.expectations)?;
                    let actions = if self.take("on") {
                        vec![self.symbol_name()?]
                    } else {
                        Vec::new()
                    };
                    if self.peek() == "expect" {
                        let on = actions
                            .first()
                            .map_or(String::new(), |a| format!(" on {a}"));
                        return Err(Error::syntax(format!(
                            "{name}: expect comes right after the name: transition {name} expect … {}{{ … }}",
                            if on.is_empty() {
                                String::new()
                            } else {
                                format!("{} ", on.trim_start())
                            }
                        )));
                    }
                    let body = self.position;
                    self.expect("{")?;
                    self.in_transition = Some(name.clone());
                    let parsed = self
                        .local_definitions(None)
                        .and_then(|definitions| Ok((definitions, self.block_body()?)));
                    self.in_transition = None;
                    let (definitions, conditions) = parsed?;
                    let formula = Formula::And(conditions);
                    for action in &actions {
                        self.locations
                            .on_scopes
                            .push((action.clone(), body..self.position));
                    }
                    self.save_bindings(&name, definitions);
                    model.transitions.push(TransitionCheck {
                        name,
                        actions,
                        formulas: vec![formula],
                        named: None,
                    });
                }
                "invariant" | "reachable" | "always" => {
                    let kind = if self.take("invariant") {
                        CheckKind::Invariant
                    } else if self.take("always") {
                        if !self.take("reachable") {
                            return Err(Error::syntax(format!(
                                "always starts always reachable Name {{ … }} here, not always {:?}; \
                                 eventually always Name {{ … }} asks for a condition that lasts",
                                self.peek()
                            )));
                        }
                        CheckKind::AlwaysReachable
                    } else {
                        self.position += 1;
                        CheckKind::Reachable
                    };
                    let name = self.symbol_name()?;
                    if kind == CheckKind::Reachable
                        && name == "always"
                        && !matches!(self.peek(), "{" | "expect")
                    {
                        return Err(Error::syntax(format!(
                            "write always reachable {} {{ … }}, with always first",
                            self.peek()
                        )));
                    }
                    let params = if kind == CheckKind::AlwaysReachable && self.peek() == "(" {
                        self.params(&name)?
                    } else {
                        Vec::new()
                    };
                    let reachable = kind == CheckKind::Reachable;
                    self.expectation(&name, reachable, &mut model.expectations)?;
                    if kind == CheckKind::AlwaysReachable && self.peek() == "unless" {
                        return Err(Error::syntax(format!(
                            "unless comes after the condition: always reachable {name} {{ … }} unless {{ … }}"
                        )));
                    }
                    let formula = Formula::And(self.block()?);
                    let unless = if kind == CheckKind::AlwaysReachable {
                        self.unless_condition()?
                    } else {
                        None
                    };
                    model.checks.push(Check {
                        name,
                        kind,
                        params,
                        formula,
                        unless,
                    });
                }
                "deadlock" => {
                    self.position += 1;
                    let name = self.symbol_name()?;
                    self.expectation(&name, false, &mut model.expectations)?;
                    let formula = self.unless_condition()?.unwrap_or_else(Formula::falsum);
                    model.checks.push(Check {
                        name,
                        kind: CheckKind::Deadlock,
                        params: Vec::new(),
                        formula,
                        unless: None,
                    });
                }
                "scope" => {
                    self.position += 1;
                    if scoped {
                        return Err(Error::syntax("a second scope"));
                    }
                    scoped = true;
                    loop {
                        self.scope_entry(&mut model.scope)?;
                        // A trailing comma may precede `unchecked invariant …` (#304).
                        if !self.take(",") || self.declaration_ends() || self.property_starts() {
                            break;
                        }
                    }
                }
                "config" => {
                    self.position += 1;
                    let config = self.config(self.offsets[start])?;
                    self.configs.push(config);
                }
                "expect" => {
                    return Err(Error::syntax(
                        "expect comes right after a property's name, before its body: \
                         invariant Name expect holds { … }",
                    ));
                }
                other => return Err(Error::syntax(format!("unexpected {other:?}"))),
            }
            let offset = self.offsets[start];
            match self.tokens[start].as_str() {
                "fact" => self.locations.facts.resize(model.facts.len(), offset),
                "init" => self.locations.init.resize(model.init.len(), offset),
                "scope" => self.locations.scope = Some(offset),
                // Config names are a namespace of their own (`config atomic`
                // may pin `rel atomic`).
                "fairness" | "description" | "config" | "not" => {}
                kind => {
                    let mut name = start + 1;
                    if kind == "eventually" && always_at(&self.tokens, name)
                        || always_reachable_at(&self.tokens, start)
                    {
                        name += 1;
                    }
                    if self.tokens[name] == "#" {
                        name += 1;
                    }
                    let name = self.tokens[name].clone();
                    if unchecked {
                        model.unchecked.insert(name.clone());
                    }
                    self.locations.named.insert(name, offset);
                }
            }
        }
        Ok(model)
    }

    /// The `unless { … }` that ends a property, when it is here. `unless`
    /// before a name starts a temporal property (#323).
    fn unless_condition(&mut self) -> Result<Option<Formula>, Error> {
        if self.peek() != "unless" || self.peek_at(1) != "{" {
            return Ok(None);
        }
        self.position += 1;
        Ok(Some(Formula::And(self.block()?)))
    }

    /// One `scope` entry: `Sig = n`, `Int = lo..hi` or `steps = n`.
    fn scope_entry(&mut self, scope: &mut Scope) -> Result<(), Error> {
        if self.take("steps") {
            self.expect("=")?;
            if scope.steps.is_some() {
                return Err(Error::syntax("duplicate scope for steps"));
            }
            let steps = self.number()?;
            let steps = usize::try_from(steps).ok().filter(|&steps| steps > 0);
            scope.steps = Some(steps.ok_or_else(|| Error::syntax("steps must be positive"))?);
        } else if self.peek() == INT {
            self.position += 1;
            self.expect("=")?;
            let low = self.signed()?;
            self.expect(".")?;
            self.expect(".")?;
            let high = self.signed()?;
            let refused = |most| {
                let reason = format!("Int = {low}..{high}: at most one range of at most {most}");
                Err(Error::syntax(reason))
            };
            if let Some(most) = wide(&self.limits, width(low, high)) {
                return refused(most);
            }
            if low > high || scope.ints.is_some() {
                return refused(format!("{} integers", self.limits.get(Limit::Integers)));
            }
            scope.ints = Some((low, high));
        } else {
            let sig = self.symbol_name()?;
            self.expect("=")?;
            let size = self.size(Limit::Entity)?;
            if scope.sizes.insert(sig.clone(), size).is_some() {
                return Err(Error::syntax(format!("duplicate scope for {sig}")));
            }
        }
        Ok(())
    }

    /// `config NAME { pin, …, scope entry, … } expect { P verdict, … }`
    /// after the keyword (plan 0166). The pins come first and the scope, if
    /// any, last; both lists may end with a comma.
    fn config(&mut self, offset: usize) -> Result<RawConfig, Error> {
        let name = self.symbol_name()?;
        self.expect("{")?;
        let mut pins = Vec::new();
        let mut scope = None;
        let mut checks = None;
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::syntax(format!("config {name} is not closed")));
            }
            if self.checks_next() {
                let at = self.offsets[self.position];
                if checks.is_some() {
                    return Err(Error::kind(format!("config {name} has two checks lists")));
                }
                checks = Some(self.config_checks(at)?);
                if self.take(",") {
                    continue;
                }
                if self.peek() != "}" {
                    return Err(self.config_comma(&name));
                }
                continue;
            }
            if scope.is_some() {
                self.expect("}")?;
                break;
            }
            if self.peek() == "scope" {
                let at = self.offsets[self.position];
                self.position += 1;
                let mut entries = Scope {
                    sizes: BTreeMap::new(),
                    ints: None,
                    steps: None,
                };
                let mut separated = true;
                while self.peek() != "}" && !self.checks_next() {
                    self.scope_entry(&mut entries)?;
                    if !self.take(",") {
                        separated = false;
                        break;
                    }
                }
                scope = Some((entries, at));
                if separated {
                    continue;
                }
            } else {
                let at = self.offsets[self.position];
                pins.push((self.formula()?, at));
                if self.take(",") {
                    continue;
                }
            }
            if self.checks_next() {
                return Err(self.config_comma(&name));
            }
            self.expect("}")?;
            break;
        }
        let mut expectations = Vec::new();
        if self.take("expect") {
            self.expect("{")?;
            while !self.take("}") {
                let at = self.offsets.get(self.position).copied().unwrap_or(offset);
                let property = self.symbol_name()?;
                let word = self.peek().to_owned();
                let verdict = Expectation::parse(&word).ok_or_else(|| {
                    Error::syntax(format!(
                        "config {name}: expected a verdict after {property}, got {word:?}"
                    ))
                })?;
                self.position += 1;
                expectations.push((property, verdict, at));
                if !self.take(",") {
                    self.expect("}")?;
                    break;
                }
            }
        }
        Ok(RawConfig {
            name,
            offset,
            pins,
            scope,
            checks,
            expectations,
        })
    }

    /// The error for a config item followed by another without a comma,
    /// where `checks { … }` is one of them (#283).
    fn config_comma(&self, name: &str) -> Error {
        Error::syntax(format!(
            "config {name}: separate checks {{ … }} from the other items with a comma"
        ))
    }

    /// Whether `checks {` starts here. `checks` is not reserved: a pin of a
    /// relation named `checks` is followed by `=`.
    fn checks_next(&self) -> bool {
        self.peek() == "checks" && self.peek_at(1) == "{"
    }

    /// `checks { P, … }` in a config (#283), at `offset`: the properties
    /// the config checks, each with its offset.
    fn config_checks(&mut self, offset: usize) -> Result<(Vec<(String, usize)>, usize), Error> {
        self.position += 1;
        self.expect("{")?;
        let mut names = Vec::new();
        while !self.take("}") {
            let at = self.offsets.get(self.position).copied().unwrap_or(offset);
            names.push((self.symbol_name()?, at));
            if !self.take(",") {
                self.expect("}")?;
                break;
            }
        }
        Ok((names, offset))
    }

    /// Whether a line break separates this token from the one before it.
    fn line_break_before(&self) -> bool {
        let (Some(&before), Some(&at)) = (
            self.position
                .checked_sub(1)
                .and_then(|previous| self.offsets.get(previous)),
            self.offsets.get(self.position),
        ) else {
            return false;
        };
        let first_break = self.newlines.partition_point(|&line| line < before);
        self.newlines
            .get(first_break)
            .is_some_and(|&line| line < at)
    }

    fn entity_description(&mut self, name: &str, model: &mut Model) -> Result<(), Error> {
        if let Some(definition) = self.peek().strip_prefix('"') {
            model
                .entity_definitions
                .insert(name.to_owned(), definition.to_owned());
            self.position += 1;
            return Ok(());
        }
        // A `description` on a later line starts the model's description:
        // that is how it read after a `sig` before `sig` took one (#326).
        if self.peek() != "description" || self.line_break_before() {
            return Ok(());
        }
        self.position += 1;
        self.expect("=")?;
        if !self.take("{") {
            model
                .entity_definitions
                .insert(name.to_owned(), self.description_text()?);
            return Ok(());
        }
        let mut descriptions = self.description_entries()?;
        if let Some(default) = descriptions.remove("default") {
            model.entity_definitions.insert(name.to_owned(), default);
        }
        if !descriptions.is_empty() {
            model
                .entity_translations
                .insert(name.to_owned(), descriptions);
        }
        Ok(())
    }

    fn description_entries(&mut self) -> Result<BTreeMap<String, String>, Error> {
        let mut descriptions = BTreeMap::new();
        loop {
            let tag = if let Some(tag) = self.peek().strip_prefix('"') {
                let tag = tag.to_owned();
                self.position += 1;
                tag
            } else {
                self.name()?
            };
            let tag = tag.to_ascii_lowercase();
            self.expect(":")?;
            let line_literal = self.peek().starts_with(LINE_STRING_TOKEN);
            let text = self.description_text()?;
            if descriptions.insert(tag.clone(), text).is_some() {
                return Err(Error::syntax(format!("duplicate description for {tag}")));
            }
            if self.take("}") {
                break;
            }
            if !line_literal || self.peek() == "," {
                self.expect(",")?;
            }
            if self.take("}") {
                break;
            }
        }
        Ok(descriptions)
    }

    fn description_text(&mut self) -> Result<String, Error> {
        let text = self
            .peek()
            .strip_prefix(['"', BLOCK_STRING_TOKEN, LINE_STRING_TOKEN])
            .ok_or_else(|| Error::syntax("expected a quoted description"))?
            .to_owned();
        self.position += 1;
        Ok(text)
    }

    fn signed(&mut self) -> Result<i64, Error> {
        if !self.take("-") {
            return self.number();
        }
        let token = self.peek();
        let value = format!("-{token}")
            .parse()
            .map_err(|_| Error::syntax(format!("expected a signed integer, got -{token}")))?;
        self.position += 1;
        Ok(value)
    }
    fn size(&mut self, limit: Limit) -> Result<usize, Error> {
        let at = self.position;
        let value = self.number()?;
        // The refusal points at the number.
        self.sized(value, limit).inspect_err(|_| self.position = at)
    }

    fn sized(&self, value: i64, limit: Limit) -> Result<usize, Error> {
        within(&self.limits, value, limit).map_err(Error::syntax)
    }

    fn refinements(&mut self) -> Result<Vec<crate::Refinement>, Error> {
        self.expect("{")?;
        let mut clauses = Vec::new();
        loop {
            self.charge_nodes(1)?;
            let mut left = self.refinement_operand()?;
            let mut op = crate::Refinement::operator(self.peek())
                .ok_or_else(|| Error::syntax("expected a numeric comparison in where"))?;
            self.position += 1;
            let mut right = self.refinement_operand()?;
            // `0 <= value <= 2` is one clause per comparison (#323).
            while let Some(next) = crate::Refinement::operator(self.peek()) {
                let upward =
                    |op: IntCompare| matches!(op, IntCompare::Less | IntCompare::LessEqual);
                let downward =
                    |op: IntCompare| matches!(op, IntCompare::Greater | IntCompare::GreaterEqual);
                if [op, next]
                    .iter()
                    .any(|op| matches!(op, IntCompare::Equal | IntCompare::NotEqual))
                {
                    return Err(Error::syntax(
                        "= and != stand alone in where; separate other comparisons with commas",
                    ));
                }
                if !(upward(op) && upward(next) || downward(op) && downward(next)) {
                    return Err(Error::syntax(
                        "a chain of comparisons goes in one direction, with < and <= or with > and >=; \
                         separate other comparisons with commas",
                    ));
                }
                self.charge_nodes(1)?;
                clauses.push(crate::Refinement {
                    left,
                    op,
                    right: right.clone(),
                });
                left = right;
                op = next;
                self.position += 1;
                right = self.refinement_operand()?;
            }
            clauses.push(crate::Refinement { left, op, right });
            if self.take("}") {
                return Ok(clauses);
            }
            if !self.take("and") {
                self.expect(",")?;
                if self.take("}") {
                    return Ok(clauses);
                }
            }
        }
    }

    fn refinement_operand(&mut self) -> Result<crate::RefinementOperand, Error> {
        use crate::RefinementOperand;
        if self.peek().starts_with(|c: char| c.is_ascii_digit()) || self.peek() == "-" {
            let negative = self.take("-");
            let n = self.number()?;
            return Ok(RefinementOperand::Literal(if negative { -n } else { n }));
        }
        let mut path = vec![self.symbol_name()?];
        while self.take(".") {
            Self::chain(path.len() + 1)?;
            self.charge_nodes(1)?;
            path.push(self.symbol_name()?);
        }
        Ok(RefinementOperand::Field(path))
    }

    fn block(&mut self) -> Result<Vec<Formula>, Error> {
        self.expect("{")?;
        self.block_body()
    }

    fn block_body(&mut self) -> Result<Vec<Formula>, Error> {
        let mut formulas = Vec::new();
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::syntax("unterminated block"));
            }
            formulas.push(self.formula()?);
            self.take(",");
        }
        Ok(formulas)
    }

    fn local_definitions(
        &mut self,
        mut binding_branches: Option<&mut BTreeMap<String, Vec<BindingBranch>>>,
    ) -> Result<Definitions, Error> {
        let mut definitions = Vec::new();
        let mut offsets = Vec::new();
        while self.peek() == "let" && self.peek_at(1) != "=" {
            offsets.push(self.offsets[self.position]);
            self.expect("let")?;
            let name = self.symbol_name()?;
            let first = self.locations.binders.len();
            self.binder(&name, None);
            self.expect("=")?;
            let value = if let Some(bindings) = &mut binding_branches
                && self.track_locations
            {
                let mut branches = Vec::new();
                let mut locations = ValueBranches {
                    assignee: &name,
                    path: Vec::new(),
                    embedded: false,
                    branches: &mut branches,
                    allow_expectations: false,
                };
                let value = self.value(false, Some(&mut locations))?;
                if !branches.is_empty() {
                    let branches = branches
                        .into_iter()
                        .map(|mut branch| {
                            let path = branch.sites.pop().map_or_else(
                                || {
                                    branch
                                        .ancestors
                                        .iter()
                                        .map(|&yes| usize::from(!yes))
                                        .collect()
                                },
                                |(_, path)| path,
                            );
                            branch.binding = true;
                            BindingBranch { branch, path }
                        })
                        .collect();
                    bindings.insert(name.clone(), branches);
                }
                value
            } else {
                self.value(false, None)?
            };
            // The rest of the declaration reads it.
            self.open_scopes(first);
            definitions.push((name, value));
            self.take(",");
        }
        Ok((definitions, offsets))
    }

    fn save_bindings(&mut self, declaration: &str, definitions: Definitions) {
        if let Some(definitions) =
            local_definitions(definitions, self.limits.get(Limit::Nodes) - self.nodes)
        {
            self.locations
                .bindings
                .insert(declaration.to_owned(), definitions);
        }
    }
    /// After `eventually`, take `always` when a name follows.
    fn take_always(&mut self) -> bool {
        let always = always_at(&self.tokens, self.position);
        if always {
            self.position += 1;
        }
        always
    }

    fn fairness(&mut self) -> Result<Fairness, Error> {
        let kind = if self.take("weak") {
            FairnessKind::Weak
        } else {
            self.expect("strong")?;
            FairnessKind::Strong
        };
        if self.take("(") {
            // A group, `weak (a | b)` (plan 0166). `(*)` on a member would
            // pair each of its argument tuples with every other member, a
            // rule nobody reads that way, so it stays a single-operation form.
            let mut group = Fairness {
                kind,
                actions: Vec::new(),
                each: false,
            };
            loop {
                let action = self.symbol_name()?;
                if self.peek() == "(" {
                    let single = Fairness::single(kind, action, true);
                    return Err(Error::syntax(format!(
                        "a fairness group cannot use (*): write {single} on its own"
                    )));
                }
                group.actions.push(action);
                if self.take(")") {
                    return Ok(group);
                }
                self.expect("|")?;
            }
        }
        let action = self.symbol_name()?;
        let each = self.take("(");
        if each {
            self.expect("*")?;
            self.expect(")")?;
        }
        Ok(Fairness::single(kind, action, each))
    }

    /// A behavior's parameters (#321): each after `name:` is a sort name or
    /// a set expression. A plain name stays a sort name here; the type
    /// checker reads one that is not a sort as a set expression. Each
    /// parameter's scope opens after its own domain (#227), so a domain
    /// reads the earlier parameters but not its own.
    fn behavior_params(
        &mut self,
        declaration: &str,
    ) -> Result<(Params, BTreeMap<String, Expr>), Error> {
        let mut params = Vec::new();
        let mut domains = BTreeMap::new();
        let first = self.locations.binders.len();
        self.expect("(")?;
        if !self.take(")") {
            loop {
                let param = self.symbol_name()?;
                self.binder(&param, Some(declaration));
                self.expect(":")?;
                let (sort, domain) = self.binder_domain()?;
                self.open_scopes(first);
                if let Some(domain) = domain {
                    domains.insert(param.clone(), *domain);
                }
                params.push((param, sort));
                if !self.take(",") || self.peek() == ")" {
                    break;
                }
            }
            self.expect(")")?;
        }
        Ok((params, domains))
    }

    fn params(&mut self, declaration: &str) -> Result<Vec<(String, String)>, Error> {
        let mut params = Vec::new();
        let first = self.locations.binders.len();
        self.expect("(")?;
        if !self.take(")") {
            loop {
                let param = self.symbol_name()?;
                self.binder(&param, Some(declaration));
                self.expect(":")?;
                let sort = self.symbol_name()?;
                if matches!(self.peek(), "+" | "-" | "&" | "." | "[" | "(") {
                    return Err(Error::syntax(format!(
                        "{declaration}: parameter {param} needs a type, not a set expression: write {param}: {sort}"
                    )));
                }
                params.push((param, sort));
                if !self.take(",") || self.peek() == ")" {
                    break;
                }
            }
            self.expect(")")?;
        }
        self.open_scopes(first);
        Ok(params)
    }

    /// `Int`, `set Slot` or `Slot -> lone Int` after a name and `:`: the type
    /// of a parameter of a derive, or of the accumulator of a fold (#440).
    fn parameter_type(&mut self, name: &str) -> Result<Shape, Error> {
        let set = self.take("set");
        let sort = self.symbol_name()?;
        if set || !self.take("->") {
            return Ok(Shape::Unary {
                sig: sort,
                mult: if set { Mult::Set } else { Mult::One },
            });
        }
        if !["set", "lone", "one", "some"].contains(&self.peek()) {
            let to = self.peek().to_owned();
            return Err(Error::syntax(format!(
                "{name}: {sort} -> {to} needs a multiplicity: {sort} -> one {to}, {sort} -> lone {to}, {sort} -> some {to} or {sort} -> set {to}"
            )));
        }
        let mult = self.mult();
        Ok(Shape::Binary {
            from: sort,
            to: self.symbol_name()?,
            mult,
        })
    }

    /// `(x: Int, s: set Slot, r: Slot -> lone Int)` after a derive's name
    /// (#266, #387).
    fn operator_params(&mut self, name: &str) -> Result<Vec<OperatorParam>, Error> {
        self.expect("(")?;
        if self.peek() == ")" {
            return Err(Error::syntax(format!(
                "derive {name}() has no parameters; write derive {name} = …"
            )));
        }
        let mut params = Vec::new();
        let first = self.locations.binders.len();
        loop {
            let param = self.symbol_name()?;
            self.binder(&param, None);
            self.expect(":")?;
            let shape = self.parameter_type(&format!("derive {name}: {param}"))?;
            params.push(OperatorParam { name: param, shape });
            if !self.take(",") || self.peek() == ")" {
                break;
            }
        }
        self.expect(")")?;
        self.open_scopes(first);
        Ok(params)
    }

    fn action(&mut self, explicit: bool) -> Result<Action, Error> {
        let name = self.symbol_name()?;
        let (params, domains) = self.behavior_params(&name)?;
        if self.take("includes") {
            let includes = self.include_list()?;
            self.locations.includes.insert(name.clone(), includes);
        }
        let declared = if explicit && self.take("->") {
            Some(self.result_type(&name)?)
        } else {
            None
        };
        let mut action = Action {
            behavior: name.clone(),
            name,
            params,
            domains,
            guards: Vec::new(),
            assignments: Vec::new(),
            named: BTreeMap::new(),
            result: None,
        };
        self.expect("{")?;
        if explicit {
            if self.peek() == "guard" {
                self.locations
                    .guards
                    .insert(action.name.clone(), self.offsets[self.position]);
            }
            if self.take("guard") {
                self.expect("{")?;
                let mut binding_branches = BTreeMap::new();
                let (definitions, offsets) = self.local_definitions(Some(&mut binding_branches))?;
                if !binding_branches.is_empty() {
                    self.locations
                        .guard_binding_branches
                        .insert(action.name.clone(), binding_branches);
                }
                let mut conditions = Vec::new();
                action.guards = self.conditions(
                    "let bindings come at the start of guard, before its conditions",
                    &mut conditions,
                )?;
                self.locations
                    .guard_offsets
                    .insert(action.name.clone(), conditions);
                if !definitions.is_empty() {
                    self.locations.guard_names.insert(
                        action.name.clone(),
                        definitions.iter().map(|(name, _)| name.clone()).collect(),
                    );
                    self.locations.guard_bindings.insert(
                        action.name.clone(),
                        LocalDefinitions {
                            definitions,
                            offsets,
                            remaining: self.limits.get(Limit::Nodes) - self.nodes,
                        },
                    );
                }
            }
            let mut chosen = None;
            if self.peek() == "when" {
                let alternatives = self.alternatives(&action.name, declared.as_ref())?;
                chosen.clone_from(&alternatives[0].returned);
                self.locations
                    .alternatives
                    .insert(action.name.clone(), alternatives);
            }
            if self.peek() == "update" {
                let update = self.update()?;
                if !update.binding_branches.is_empty() {
                    self.locations
                        .binding_branches
                        .insert(action.name.clone(), update.binding_branches);
                }
                action.assignments = update.assignments;
                self.save_branches(&action.name, update.branches);
                self.save_bindings(&action.name, update.definitions);
            }
            action.result = match (declared, chosen) {
                (Some((name, shape)), Some(value)) => {
                    if self.peek() == "return" {
                        return Err(Error::syntax(format!(
                            "{}: each alternative returns its own value; remove the return after them",
                            action.name
                        )));
                    }
                    // The first alternative's, until each has its own action.
                    Some(ActionResult { name, shape, value })
                }
                (declared, _) => self.returned(&action.name, declared)?,
            };
            self.expect("}")?;
            return Ok(action);
        }
        let mut branches = Vec::new();
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::syntax("unterminated action"));
            }
            if self.peek_at(1 + usize::from(self.peek() == "#")) == "'" {
                action
                    .assignments
                    .push(self.assignment(true, &[], &mut branches)?);
            } else {
                action.guards.push(self.formula()?);
            }
        }
        self.save_branches(&action.name, branches);
        Ok(action)
    }

    /// `name: T`, `name: lone T` or `name: set T` after `->` (#395).
    fn result_type(&mut self, behavior: &str) -> Result<(String, Shape), Error> {
        let name = self.symbol_name()?;
        // Named like a parameter, so that a composition may rename it. No
        // expression of the behavior reads it.
        self.binder(&name, Some(behavior));
        let binder = self.locations.binders.len() - 1;
        self.locations.binders[binder].scope = self.position..self.position;
        self.expect(":")?;
        let mult = match self.peek() {
            "set" => Mult::Set,
            "lone" => Mult::Lone,
            "one" | "some" => {
                return Err(Error::syntax(format!(
                    "{behavior}: a result is {name}: T, {name}: lone T or {name}: set T"
                )));
            }
            _ => Mult::One,
        };
        if mult != Mult::One {
            self.position += 1;
        }
        let sig = self.symbol_name()?;
        Ok((name, Shape::Unary { sig, mult }))
    }

    /// `return e` at the end of a behavior's body, with the type its header
    /// declares (#395).
    fn returned(
        &mut self,
        behavior: &str,
        declared: Option<(String, Shape)>,
    ) -> Result<Option<ActionResult>, Error> {
        let Some((name, shape)) = declared else {
            if self.peek() == "return" {
                return Err(undeclared_result(behavior));
            }
            return Ok(None);
        };
        let offset = self.offset("unterminated behavior")?;
        if !self.take("return") {
            if self.peek() != "}" {
                self.expect("return")?;
            }
            return Err(Error::syntax(format!(
                "{behavior} declares the result {name} but returns nothing; end its body with return"
            )));
        }
        self.locations.returns.insert(behavior.to_owned(), offset);
        let value = self.returned_value()?;
        if matches!(self.peek(), "guard" | "when" | "update" | "return") {
            return Err(Error::syntax(format!(
                "{behavior}: return comes last in a behavior"
            )));
        }
        Ok(Some(ActionResult { name, shape, value }))
    }

    /// The value after `return`, where `x'` is the state after the step.
    fn returned_value(&mut self) -> Result<Expr, Error> {
        self.in_update = true;
        let value = self.value(false, None);
        self.in_update = false;
        value
    }

    /// The source offset of the next token, or `missing` at the end.
    fn offset(&self, missing: &str) -> Result<usize, Error> {
        self.offsets
            .get(self.position)
            .copied()
            .ok_or_else(|| Error::syntax(missing))
    }

    /// `a(e, …), b(…)` after `includes`.
    fn include_list(&mut self) -> Result<Vec<Include>, Error> {
        let mut includes = Vec::new();
        loop {
            let offset = self.offset("expected a behavior after includes")?;
            let behavior = self.symbol_name()?;
            let mut arguments = Vec::new();
            self.expect("(")?;
            if !self.take(")") {
                loop {
                    arguments.push(self.value(false, None)?);
                    if !self.take(",") || self.peek() == ")" {
                        break;
                    }
                }
                self.expect(")")?;
            }
            includes.push(Include {
                behavior,
                arguments,
                offset,
            });
            if !self.take(",") {
                return Ok(includes);
            }
        }
    }

    /// The conditions of a block after its `{` and any `let` (#282), with
    /// the offset of each; a `let` among them is the error `misplaced`.
    fn conditions(
        &mut self,
        misplaced: &str,
        offsets: &mut Vec<usize>,
    ) -> Result<Vec<Formula>, Error> {
        let mut formulas = Vec::new();
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::syntax("unterminated block"));
            }
            if self.peek() == "let" && self.peek_at(1) != "=" {
                return Err(Error::syntax(misplaced));
            }
            offsets.push(self.offsets[self.position]);
            formulas.push(self.formula()?);
            self.take(",");
        }
        Ok(formulas)
    }

    /// `update { let n = e  x = f … }`.
    fn update(&mut self) -> Result<Update, Error> {
        let offset = self.offset("expected update")?;
        self.expect("update")?;
        self.expect("{")?;
        let mut binding_branches = BTreeMap::new();
        let mut branches = Vec::new();
        self.in_update = true;
        let definitions = self.local_definitions(Some(&mut binding_branches))?;
        let assignments = self.update_assignments(&mut Vec::new(), &mut branches)?;
        self.in_update = false;
        Ok(Update {
            definitions,
            binding_branches,
            assignments,
            branches,
            primed: Vec::new(),
            rows: BTreeSet::new(),
            remaining: self.limits.get(Limit::Nodes) - self.nodes,
            offset,
        })
    }

    /// `when { c } includes a(…) or when { d } includes b(…) …` (#275), each
    /// with a `return` of its own or none of them (#409), and any of them
    /// with an `update` of its own (#413).
    fn alternatives(
        &mut self,
        behavior: &str,
        declared: Option<&(String, Shape)>,
    ) -> Result<Vec<Alternative>, Error> {
        let mut alternatives: Vec<Alternative> = Vec::new();
        loop {
            let offset = self.offset("expected when")?;
            self.expect("when")?;
            self.expect("{")?;
            let condition = self.conditions(
                "a when condition cannot bind names; put let bindings at the start of guard",
                &mut Vec::new(),
            )?;
            if self.peek() == "{" {
                return Err(Error::syntax(format!(
                    "{behavior}: an alternative includes a behavior, which gives its step a name; declare a behavior with this update and include it"
                )));
            }
            self.expect("includes")?;
            let includes = self.include_list()?;
            let mut return_offset = offset;
            let (mut update, mut returned) = (None, None);
            if self.take("{") {
                if self.peek() == "update" {
                    update = Some(self.update()?);
                }
                return_offset = self.offset("unterminated behavior")?;
                if self.peek() == "return" || update.is_none() {
                    returned = Some(self.alternative_return(behavior, declared)?);
                }
                self.expect("}")?;
            }
            if (alternatives.first())
                .is_some_and(|one| one.returned.is_some() != returned.is_some())
            {
                return Err(Error::syntax(format!(
                    "{behavior}: one alternative returns a value and another does not; end each with {{ return … }}, or write one return after them all"
                )));
            }
            alternatives.push(Alternative {
                condition,
                includes,
                returned,
                update,
                known: Vec::new(),
                results: BTreeMap::new(),
                offset,
                return_offset,
            });
            if !(self.peek() == "or" && self.peek_at(1) == "when") {
                break;
            }
            self.position += 1;
        }
        Ok(alternatives)
    }

    /// `return e` in the braces of an alternative.
    fn alternative_return(
        &mut self,
        behavior: &str,
        declared: Option<&(String, Shape)>,
    ) -> Result<Expr, Error> {
        if self.peek() == "guard" {
            return Err(Error::syntax(format!(
                "{behavior}: an alternative has no guard of its own; write its conditions in when {{ … }}"
            )));
        }
        if !self.take("return") {
            return Err(Error::syntax(format!(
                "{behavior}: an alternative with {{ … }} has an update, a return or both; write one in it, or leave the braces out"
            )));
        }
        if declared.is_none() {
            return Err(undeclared_result(behavior));
        }
        let value = self.returned_value()?;
        if matches!(self.peek(), "guard" | "update" | "return") {
            return Err(Error::syntax(format!(
                "{behavior}: return comes last in an alternative"
            )));
        }
        Ok(value)
    }

    fn save_branches(&mut self, action: &str, mut branches: Vec<crate::UpdateBranch>) {
        if !branches.is_empty() {
            branches.sort_by_key(|branch| branch.offset);
            self.locations
                .update_branches
                .insert(action.to_owned(), branches);
        }
    }

    fn update_assignments(
        &mut self,
        ancestors: &mut Vec<bool>,
        branches: &mut Vec<crate::UpdateBranch>,
    ) -> Result<Vec<(String, Expr)>, Error> {
        let mut assignments: Vec<(String, Expr)> = Vec::new();
        // The row assignments of this block that stand in no conditional, by
        // relation, and which part each is of those the block assigns it.
        let mut rows: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let block = branches.len();
        while !self.take("}") {
            let first_branch = branches.len();
            let part = |var: &str| assignments.iter().filter(|(other, _)| other == var).count();
            let conditional = self.peek() == "if" && self.peek_at(1) == "{";
            if conditional || self.starts_match() {
                self.enter()?;
                let group = if conditional {
                    self.conditional_updates(ancestors, branches)
                } else {
                    self.matched_updates(ancestors, branches)
                };
                self.depth -= 1;
                let group = group?;
                for branch in &mut branches[first_branch..] {
                    branch.part += part(&branch.assignee);
                }
                assignments.extend(group);
            } else {
                let (var, value) = self.assignment(false, ancestors, branches)?;
                let earlier = rows.get(&var).copied();
                let part = earlier.map_or_else(|| part(&var), |(_, part)| part);
                for branch in &mut branches[first_branch..] {
                    branch.part = part;
                }
                match (value, earlier) {
                    // A second row of the relation in this block joins the
                    // first assignment (plan 0172). Its rows move one left
                    // operand down, so their conditionals' paths gain a 0.
                    (Expr::Row(_, mut new), Some((index, _))) => {
                        let Expr::Row(_, rows) = &mut assignments[index].1 else {
                            unreachable!("rows index a row assignment")
                        };
                        let depth = ancestors.len();
                        for branch in &mut branches[block..first_branch] {
                            if branch.assignee == var && branch.part == part {
                                for (_, path) in &mut branch.sites {
                                    path.insert(depth, 0);
                                }
                            }
                        }
                        rows.append(&mut new);
                    }
                    (value, _) => {
                        if matches!(value, Expr::Row(..)) {
                            rows.insert(var.clone(), (assignments.len(), part));
                        }
                        assignments.push((var, value));
                    }
                }
            }
            // Commas separate statements as they separate conditions (#323).
            self.take(",");
        }
        Ok(assignments)
    }

    fn conditional_updates(
        &mut self,
        ancestors: &mut Vec<bool>,
        branches: &mut Vec<crate::UpdateBranch>,
    ) -> Result<Vec<(String, Expr)>, Error> {
        let offset = self.offsets[self.position];
        self.expect("if")?;
        let start = self.nodes;
        let condition = Formula::And(self.block()?);
        let condition_nodes = self.nodes - start;
        self.expect("then")?;
        let then_unreachable = self.arm_expectation()?;
        self.expect("{")?;
        ancestors.push(true);
        let yes = self.update_assignments(ancestors, branches)?;
        ancestors.pop();
        if self.peek() == "," && self.peek_at(1) == "else" {
            return Err(Error::syntax(
                "a comma cannot come before else; the else arm continues the if statement",
            ));
        }
        let (no, else_unreachable) =
            if self.peek() == "else" && self.peek_at(1) == "if" && self.peek_at(2) == "{" {
                // `else if` is `else { if … }` (#313): the nested group is the
                // else arm, so every lowering and the IR see the nested form.
                self.position += 1;
                ancestors.push(false);
                self.enter()?;
                let no = self.conditional_updates(ancestors, branches);
                self.depth -= 1;
                ancestors.pop();
                (no?, None)
            } else if self.peek() == "else" && matches!(self.peek_at(1), "{" | "expect") {
                self.position += 1;
                let expectation = self.arm_expectation()?;
                self.expect("{")?;
                ancestors.push(false);
                let no = self.update_assignments(ancestors, branches)?;
                ancestors.pop();
                (no, expectation)
            } else {
                (Vec::new(), None)
            };
        let pairs = assigned_in_arms([yes, no])?;
        let Some((assignee, _)) = pairs.first() else {
            return Err(Error::syntax("conditional update needs an assignment"));
        };
        if self.track_locations {
            branches.push(crate::UpdateBranch {
                offset,
                assignee: assignee.clone(),
                ancestors: ancestors.clone(),
                part: 0,
                sites: Vec::new(),
                binding: false,
                value_conditional: false,
                unreachable_reasons: [then_unreachable, else_unreachable],
            });
        }
        // Every expanded assignment carries the condition, a conditional
        // expression, and possibly a reference to its previous value.
        self.charge_nodes((condition_nodes + 3).saturating_mul(pairs.len()))?;
        Ok(pairs
            .into_iter()
            .map(|(target, values)| {
                let [yes, no] = <[Expr; 2]>::try_from(values).expect("a value for each arm");
                let value = Expr::If(Box::new(condition.clone()), Box::new(yes), Box::new(no));
                (target, value)
            })
            .collect())
    }

    /// Whether `match` starts a match here (#396) and is not a name: braces
    /// follow its subject, and the first of them holds an arm.
    fn starts_match(&self) -> bool {
        if self.peek() != "match" {
            return false;
        }
        let word = |at: usize| {
            let token = self.peek_at(at);
            token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && !KEYWORDS.contains(&token)
                && !matches!(token, "then" | "else" | "with" | "when" | "where")
        };
        if word(1) && self.peek_at(2) == "{" {
            return true;
        }
        if !word(1) && self.peek_at(1) != "(" {
            return false;
        }
        let mut depth = 0usize;
        for at in 1.. {
            match self.peek_at(at) {
                "{" if depth == 0 && word(at + 1) => {
                    let mut end = at + 2;
                    while matches!(self.peek_at(end), "|" | "(" | ")") || word(end) {
                        end += 1;
                    }
                    if self.peek_at(end) == "=>" {
                        return true;
                    }
                    depth += 1;
                }
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" if depth == 0 => return false,
                ")" | "]" | "}" => depth -= 1,
                "" => return false,
                "," if depth == 0 => return false,
                _ => {}
            }
        }
        false
    }

    /// `match e {`, and the number of arms that follow: `=>` stands once in
    /// each, and those of an inner match are inside its own braces.
    fn match_head(&mut self) -> Result<(Expr, usize), Error> {
        self.expect("match")?;
        let start = self.nodes;
        let subject = self.expression(0)?;
        let nodes = self.nodes - start;
        self.expect("{")?;
        let mut arms = 0;
        let mut depth = 0usize;
        for token in &self.tokens[self.position..] {
            match token.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" if depth == 0 => break,
                ")" | "]" | "}" => depth -= 1,
                "=>" if depth == 0 => arms += 1,
                _ => {}
            }
        }
        if self.peek() == "}" {
            return Err(Error::syntax(
                "match needs an arm for each member: match e { A => 1 B => 2 }",
            ));
        }
        // Each conditional of the chain repeats the subject.
        self.charge_nodes((nodes + 3).saturating_mul(arms))?;
        Ok((subject, arms))
    }

    /// `A | B =>` or `Paid(amount) =>`: the cases, the name of the payload,
    /// and the position of the first case. The payload's scope is open.
    fn match_cases(&mut self) -> Result<(Vec<String>, Option<String>, usize), Error> {
        let offset = self.offsets[self.position];
        if matches!(self.peek(), "else" | "_" | "default") && self.peek_at(1) == "=>" {
            return Err(Error::syntax(format!(
                "match has no {} arm, so that a new member is not taken by it: list the members, A | B => value",
                self.peek()
            )));
        }
        let mut cases = vec![self.symbol_name()?];
        let mut payload = None;
        if self.take("(") {
            if self.peek() == ")" {
                return Err(Error::syntax(format!(
                    "a case without a payload is written {} =>",
                    cases[0]
                )));
            }
            let first = self.locations.binders.len();
            let name = self.symbol_name()?;
            if name != "_" {
                self.binder(&name, None);
                payload = Some(name);
            }
            self.expect(")")?;
            self.open_scopes(first);
            if self.peek() == "|" {
                return Err(Error::syntax(format!(
                    "a case listed with others cannot name its payload; give {} its own arm",
                    cases[0]
                )));
            }
        }
        while self.take("|") {
            cases.push(self.symbol_name()?);
            if self.peek() == "(" {
                return Err(Error::syntax(format!(
                    "a case listed with others cannot name its payload; give {} its own arm",
                    cases[cases.len() - 1]
                )));
            }
        }
        self.expect("=>")?;
        Ok((cases, payload, offset))
    }

    /// The conditionals of a match, for the branch diagnostics: one for each
    /// arm but the last, which is the `else` of the one before it.
    fn match_branches(
        assignee: &str,
        prefix: &[bool],
        arms: Vec<(usize, Option<String>)>,
    ) -> Result<Vec<crate::UpdateBranch>, Error> {
        if let [(_, Some(_))] = arms.as_slice() {
            return Err(Error::syntax(
                "the only arm of a match is always reached, so it cannot be expected unreachable",
            ));
        }
        let mut reasons: Vec<Option<String>> =
            arms.iter().map(|(_, reason)| reason.clone()).collect();
        let last = arms.len() - 1;
        Ok((0..last)
            .map(|index| {
                let otherwise = if index + 1 == last {
                    reasons[last].take()
                } else {
                    None
                };
                let mut ancestors = prefix.to_vec();
                ancestors.resize(prefix.len() + index, false);
                crate::UpdateBranch {
                    offset: arms[index].0,
                    assignee: assignee.to_owned(),
                    ancestors,
                    part: 0,
                    sites: Vec::new(),
                    binding: false,
                    value_conditional: false,
                    unreachable_reasons: [reasons[index].take(), otherwise],
                }
            })
            .collect())
    }

    /// `match e { A => { … } B => { … } }` in an update (#396): each state
    /// variable an arm assigns gets a match over the values the arms give
    /// it, its present value where an arm gives none.
    fn matched_updates(
        &mut self,
        ancestors: &mut Vec<bool>,
        branches: &mut Vec<crate::UpdateBranch>,
    ) -> Result<Vec<(String, Expr)>, Error> {
        let start = self.nodes;
        let (subject, count) = self.match_head()?;
        let subject_nodes = self.nodes - start;
        let mut arms = Vec::new();
        let mut heads = Vec::new();
        let mut updates = Vec::new();
        let depth = ancestors.len();
        while !self.take("}") {
            let first = self.locations.binders.len();
            let (cases, payload, offset) = self.match_cases()?;
            let reason = self.arm_expectation()?;
            self.expect("{")?;
            let index = arms.len();
            ancestors.resize(depth + index, false);
            if index + 1 < count {
                ancestors.push(true);
            }
            let values = self.update_assignments(ancestors, branches);
            ancestors.truncate(depth);
            updates.push(values?);
            self.close_scopes(first);
            arms.push((cases, payload));
            heads.push((offset, reason));
            self.take(",");
        }
        let targets = assigned_in_arms(updates)?;
        let Some((assignee, _)) = targets.first() else {
            return Err(Error::syntax("match in an update needs an assignment"));
        };
        let recorded = Self::match_branches(assignee, ancestors, heads)?;
        if self.track_locations {
            branches.extend(recorded);
        }
        self.charge_nodes(
            (subject_nodes + 3)
                .saturating_mul(arms.len())
                .saturating_mul(targets.len()),
        )?;
        Ok(targets
            .into_iter()
            .map(|(target, values)| {
                let arms = arms
                    .iter()
                    .zip(values)
                    .map(|((cases, payload), value)| MatchArm {
                        cases: cases.clone(),
                        payload: payload.clone(),
                        value,
                    })
                    .collect();
                (target, Expr::Match(Box::new(subject.clone()), arms))
            })
            .collect())
    }

    /// `match e { A => v B => w }` as a value (#396).
    fn matched_value(
        &mut self,
        mut locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        let (subject, count) = self.match_head()?;
        let mut arms = Vec::new();
        let mut heads = Vec::new();
        while !self.take("}") {
            let first = self.locations.binders.len();
            let (cases, payload, offset) = self.match_cases()?;
            let index = arms.len();
            let last = index + 1 == count;
            let depth = locations.as_deref_mut().map(|locations| {
                let depth = locations.path.len();
                // `value_arm` adds the step into this arm.
                let above = if last { index.saturating_sub(1) } else { index };
                locations.path.resize(depth + above, 1);
                depth
            });
            // A match of one arm has no conditional to step into.
            let arm = if count == 1 {
                self.value(true, locations.as_deref_mut())
                    .map(|value| (value, None))
            } else {
                self.arm_value(!last, true, locations.as_deref_mut())
            };
            if let (Some(locations), Some(depth)) = (locations.as_deref_mut(), depth) {
                locations.path.truncate(depth);
            }
            let (value, reason) = arm?;
            self.close_scopes(first);
            arms.push(MatchArm {
                cases,
                payload,
                value,
            });
            heads.push((offset, reason));
            self.take(",");
        }
        if let Some(locations) = locations
            && (self.track_locations || heads.iter().any(|(_, reason)| reason.is_some()))
        {
            let prefix: Vec<bool> = locations.path.iter().map(|&index| index == 0).collect();
            for (index, branch) in Self::match_branches(locations.assignee, &prefix, heads)?
                .into_iter()
                .enumerate()
            {
                let mut branch = branch.with_value_conditional(true);
                if locations.embedded {
                    let mut path = locations.path.clone();
                    path.resize(path.len() + index, 1);
                    branch.ancestors = Vec::new();
                    branch.sites.push((locations.assignee.to_owned(), path));
                }
                locations.branches.push(branch);
            }
        }
        Ok(Expr::Match(Box::new(subject), arms))
    }

    fn arm_expectation(&mut self) -> Result<Option<String>, Error> {
        if !self.take("expect") {
            return Ok(None);
        }
        self.expect("unreachable")?;
        let Some(reason) = self
            .peek()
            .strip_prefix('"')
            .filter(|reason| !reason.trim().is_empty())
        else {
            return Err(Error::syntax(
                "expected a nonempty quoted reason for the unreachable arm",
            ));
        };
        let reason = reason.to_owned();
        self.position += 1;
        Ok(Some(reason))
    }

    fn assignment(
        &mut self,
        primed: bool,
        ancestors: &[bool],
        branches: &mut Vec<crate::UpdateBranch>,
    ) -> Result<(String, Expr), Error> {
        if !primed && matches!(self.peek(), "no" | "some") {
            let word = self.peek().to_owned();
            let var = self.peek_at(1).to_owned();
            return Err(Error::syntax(if word == "no" {
                format!(
                    "update assigns: write {var} = none to empty {var} (no {var} is a condition, for guard and init)"
                )
            } else {
                format!(
                    "update assigns: write {var} = value; some {var} is a condition, for guard and init"
                )
            }));
        }
        let var = self.symbol_name()?;
        if !primed && self.peek() == "." {
            let field = self.peek_at(1).to_owned();
            return Err(Error::syntax(format!(
                "update assigns whole variables: write {var} = {var} with {{ {field}: value }}"
            )));
        }
        if primed {
            self.expect("'")?;
        }
        let key = if !primed && self.take("[") {
            // The key is not an update-branch site: the lowering repeats it.
            let start = self.nodes;
            let key = self.expression(0)?;
            if self.peek() == "," {
                return Err(Error::syntax(format!(
                    "{var}[a, b] = …: relations have at most two columns, so a row assignment takes one key"
                )));
            }
            self.expect("]")?;
            // `withoutKeys(r, k) + k -> e` repeats the key and adds three nodes.
            self.charge_nodes(self.nodes - start + 3)?;
            Some(key)
        } else {
            None
        };
        self.expect("=")?;
        let mut path: Vec<usize> = ancestors.iter().map(|&yes| usize::from(!yes)).collect();
        if key.is_some() {
            // The new row is the right operand of the product on the right
            // of the union that the row assignment becomes, so a conditional
            // in it sits inside an operand, as in `k -> if … else …`.
            path.extend([1, 1]);
        }
        let mut locations = ValueBranches {
            assignee: &var,
            path,
            embedded: key.is_some(),
            branches,
            allow_expectations: true,
        };
        // The primed assignments of `action` sit among its conditions, so
        // only `update` reads a condition as a value (#323).
        let value = if primed {
            self.expression_located(0, Some(&mut locations))?
        } else {
            self.value(false, Some(&mut locations))?
        };
        let value = match key {
            Some(key) => Expr::Row(var.clone(), vec![(key, value)]),
            None => value,
        };
        Ok((var, value))
    }

    fn charge_nodes(&mut self, count: usize) -> Result<(), Error> {
        self.nodes += count;
        let most = self.limits.get(Limit::Nodes);
        if self.nodes > most {
            return Err(Error::syntax(format!(
                "a declaration with more than {most} nodes{}",
                self.limits.allowing_more(Limit::Nodes)
            )));
        }
        Ok(())
    }

    /// The state a speculative reading returns to.
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            position: self.position,
            depth: self.depth,
            nodes: self.nodes,
            recorded: self.locations.recorded(),
        }
    }

    /// Returns to `start` after a speculative reading, dropping the
    /// binders and reads it recorded (#227).
    fn backtrack(&mut self, start: Checkpoint) {
        (self.position, self.depth, self.nodes) = (start.position, start.depth, start.nodes);
        self.locations.forget_since(start.recorded);
    }

    /// Reads with `parse` once per start position and replays the reading
    /// afterwards. The replay charges the same nodes and nesting from the
    /// current counts, so the limits see every reading. A failed reading
    /// is not kept: its error may come from those limits.
    fn remembered<T: Clone>(
        &mut self,
        table: fn(&mut Self) -> &mut BTreeMap<usize, Reading<T>>,
        parse: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let start = self.position;
        if let Some(reading) = table(self).get(&start).cloned() {
            if self.depth + reading.peak > MAX_DEPTH {
                return Err(Error::syntax(format!("nesting deeper than {MAX_DEPTH}")));
            }
            self.charge_nodes(reading.nodes)?;
            self.peak = self.peak.max(self.depth + reading.peak);
            self.uses_bool |= reading.uses_bool;
            self.position = reading.end;
            // A backtrack may have dropped what the first reading recorded.
            self.locations.replay(reading.locations);
            return reading.result;
        }
        let (depth, nodes, peak, uses_bool) = (self.depth, self.nodes, self.peak, self.uses_bool);
        let recorded = self.locations.recorded();
        self.peak = depth;
        self.uses_bool = false;
        let result = parse(self);
        let reading = Reading {
            result: result.clone(),
            end: self.position,
            nodes: self.nodes - nodes,
            peak: self.peak - depth,
            uses_bool: self.uses_bool,
            locations: self.locations.since(recorded),
        };
        self.peak = self.peak.max(peak);
        self.uses_bool |= uses_bool;
        if result.is_ok() {
            table(self).insert(start, reading);
        }
        result
    }

    fn enter(&mut self) -> Result<(), Error> {
        self.charge_nodes(1)?;
        self.depth += 1;
        self.peak = self.peak.max(self.depth);
        if self.depth > MAX_DEPTH {
            return Err(Error::syntax(format!("nesting deeper than {MAX_DEPTH}")));
        }
        Ok(())
    }
    fn chain(length: usize) -> Result<(), Error> {
        if length > MAX_CHAIN {
            return Err(Error::syntax(format!(
                "more than {MAX_CHAIN} operands in a chain"
            )));
        }
        Ok(())
    }
    /// iff (non-associative) < implies (right) < or < and < not < atoms.
    fn formula(&mut self) -> Result<Formula, Error> {
        self.remembered(
            |parser| &mut parser.formulas,
            |parser| {
                parser.enter()?;
                let formula = parser.equivalence();
                parser.depth -= 1;
                formula
            },
        )
    }
    fn equivalence(&mut self) -> Result<Formula, Error> {
        let start = self.nodes;
        let left = self.implication()?;
        if !self.take("iff") {
            return Ok(left);
        }
        let right = self.implication()?;
        if self.peek() == "iff" {
            return Err(Error::syntax(
                "use parentheses to group multiple iff operators",
            ));
        }
        self.charge_nodes(self.nodes - start + 3)?;
        Ok(Formula::And(vec![
            Formula::Implies(Box::new(left.clone()), Box::new(right.clone())),
            Formula::Implies(Box::new(right), Box::new(left)),
        ]))
    }
    fn implication(&mut self) -> Result<Formula, Error> {
        let left = self.disjunction()?;
        if self.take("implies") {
            let right = self.disjunction()?;
            // `p implies q and q implies p` read as `p implies ((q and q)
            // implies p)`; like `iff`, a chain needs parentheses (plan
            // 0172, the user's decision).
            if self.peek() == "implies" {
                return Err(Error::syntax(
                    "a chain of implies needs parentheses: write (p implies q) and (q implies p), \
                     or p implies (q implies r)",
                ));
            }
            return Ok(Formula::Implies(Box::new(left), Box::new(right)));
        }
        Ok(left)
    }
    fn disjunction(&mut self) -> Result<Formula, Error> {
        let mut left = self.conjunction()?;
        let mut length = 1;
        while self.take("or") {
            length += 1;
            Self::chain(length)?;
            left = Formula::Or(Box::new(left), Box::new(self.conjunction()?));
        }
        Ok(left)
    }
    fn conjunction(&mut self) -> Result<Formula, Error> {
        let mut parts = vec![self.negation()?];
        while self.take("and") {
            Self::chain(parts.len() + 1)?;
            parts.push(self.negation()?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Formula::And(parts)
        })
    }
    fn negation(&mut self) -> Result<Formula, Error> {
        if self.take("not") {
            // A chain of `not` counts against the nesting bound (review of
            // #110).
            self.enter()?;
            let inner = self.negation();
            self.depth -= 1;
            return Ok(Formula::Not(Box::new(inner?)));
        }
        self.atom()
    }
    fn atom(&mut self) -> Result<Formula, Error> {
        if self.peek() == "{" && !self.set_literal_compared() {
            return Ok(Formula::And(self.block()?));
        }
        if self.peek() == "is" && self.peek_at(1) == "(" {
            self.position += 2;
            let value = self.expression(0)?;
            self.expect(",")?;
            let tag = self.symbol_name()?;
            self.expect(")")?;
            return Ok(Formula::HasTag(value, tag));
        }
        if ["all", "some"].contains(&self.peek()) && self.binders_ahead() {
            let quantifier = if self.take("all") {
                Quantifier::All
            } else {
                self.position += 1;
                Quantifier::Some
            };
            // `x: A, y: B` and `x, y: T` bind in order; the body is nested
            // inside one quantifier per variable (plan 0164).
            let mut binders = Vec::new();
            let first = self.locations.binders.len();
            loop {
                let mut names = vec![self.symbol_name()?];
                self.binder(&names[0], None);
                while self.take(",") {
                    let name = self.symbol_name()?;
                    self.binder(&name, None);
                    names.push(name);
                }
                self.expect(":")?;
                let (sig, domain) = self.binder_domain()?;
                // A later group's domain reads the earlier names.
                self.open_scopes(first);
                binders.extend(
                    names
                        .into_iter()
                        .map(|name| (name, sig.clone(), domain.clone())),
                );
                if !self.take(",") {
                    break;
                }
            }
            self.expect("|")?;
            let mut body = self.formula()?;
            self.close_scopes(first);
            for (variable, sig, domain) in binders.into_iter().rev() {
                body = Formula::Quantified(quantifier, variable, sig, domain, Box::new(body));
            }
            return Ok(body);
        }
        for (word, make) in [
            ("no", None),
            ("some", Some(Mult::Some)),
            ("one", Some(Mult::One)),
            ("lone", Some(Mult::Lone)),
        ] {
            if self.take(word) {
                let expression = self.expression(0)?;
                return Ok(match make {
                    None => Formula::Empty(expression),
                    Some(mult) => Formula::Mult(mult, expression),
                });
            }
        }
        // A parenthesis opens a formula, or a set expression compared after
        // it, as in `(A + B) in C`: try the formula and fall back (plan 0097,
        // found by the generated models).
        if self.peek() == "(" {
            let start = self.checkpoint();
            self.position += 1;
            let formula = self.formula().and_then(|formula| {
                self.expect(")")?;
                Ok(formula)
            });
            // Integer comparisons and `*` follow parenthesized integers
            // (plan 0103, found by the generated models).
            let comparison_follows = matches!(
                self.peek(),
                "in" | "=" | "!=" | "<" | "<=" | ">" | ">=" | "'"
            ) || Self::infix(self.peek()).is_some()
                || self.peek() == "not" && self.peek_at(1) == "in";
            match formula {
                Ok(formula) if !comparison_follows => return Ok(formula),
                _ => self.backtrack(start),
            }
        }
        let integer = self.peek() == "#"
            || self.peek() == "-"
            || self.peek().bytes().all(|byte| byte.is_ascii_digit());
        let start_nodes = self.nodes;
        let left_index = self.position;
        let left_start = self.offsets.get(self.position).copied();
        let left = self.expression(0)?;
        // `0..2 = s` and `3 - (0..1) = {3}` compare sets, not integers: a
        // `+` or `-` with a range operand is a set operation (#267).
        let ranged = |side: &Expr| matches!(side, Expr::Range(..));
        let integer = integer
            && !match &left {
                Expr::Range(..) => true,
                Expr::Binary(SetOp::Union | SetOp::Difference, a, b) => ranged(a) || ranged(b),
                _ => false,
            };
        // What a key reads need not be an integer: `1.held = Tea`, and
        // `1.on` on its own (#431).
        let keyed = matches!(left, Expr::Binary(SetOp::Join, ..));
        let ordering = match self.peek() {
            "<" => Some(IntCompare::Less),
            "<=" => Some(IntCompare::LessEqual),
            ">" => Some(IntCompare::Greater),
            ">=" => Some(IntCompare::GreaterEqual),
            "=" if integer => Some(IntCompare::Equal),
            "!=" if integer => Some(IntCompare::NotEqual),
            _ => None,
        };
        if let Some(operator) = ordering {
            let operator_at = self.offsets[self.position];
            self.position += 1;
            let right_start = self.offsets.get(self.position).copied();
            if matches!(operator, IntCompare::Equal | IntCompare::NotEqual) {
                let right = self.compared_value()?;
                let comparison = Formula::Ints(
                    operator,
                    Self::int(left, left_start),
                    Self::int(right, right_start),
                );
                return Ok(if keyed && self.beside_connective(left_index) {
                    Formula::BesideConnective(Box::new(comparison), operator_at)
                } else {
                    comparison
                });
            }
            let right_nodes = self.nodes;
            let right = self.expression(0)?;
            return self.order_chain(
                operator,
                Self::int(left, left_start),
                (right, right_start, self.nodes - right_nodes),
            );
        }
        if integer
            && !keyed
            && self.peek() != "in"
            && !(self.peek() == "not" && self.peek_at(1) == "in")
        {
            return Err(Error::syntax(format!(
                "expected an integer comparison, got {:?}",
                self.peek()
            )));
        }
        let operator = match self.peek() {
            "in" => Compare::In,
            "=" => Compare::Equal,
            "!=" => Compare::NotEqual,
            "not" if self.peek_at(1) == "in" => {
                self.position += 1;
                Compare::NotIn
            }
            // Only a standalone call is a preservation condition. In a
            // comparison, the same spelling can still be a variant tag.
            // A Bool expression on its own holds when it is true (plan
            // 0103); the checker rejects any other expression here.
            _ => {
                let left = match left {
                    Expr::Variant(name, Some(value)) if name == "unchanged" => {
                        // Reuse the phase checker and charge for both operands.
                        self.charge_nodes(self.nodes - start_nodes)?;
                        return Ok(Formula::Compare(
                            Compare::Equal,
                            Expr::At(Phase::Before, value.clone()),
                            Expr::At(Phase::After, value),
                        ));
                    }
                    other => other,
                };
                return Ok(Formula::Compare(
                    Compare::Equal,
                    left,
                    Expr::Name("true".into()),
                ));
            }
        };
        let equality_at = self.offsets[self.position];
        self.position += 1;
        let right = match operator {
            Compare::Equal | Compare::NotEqual => self.compared_value()?,
            _ => self.expression(0)?,
        };
        let equality = matches!(operator, Compare::Equal | Compare::NotEqual);
        let comparison = Formula::Compare(operator, left, right);
        Ok(if equality && self.beside_connective(left_index) {
            Formula::BesideConnective(Box::new(comparison), equality_at)
        } else {
            comparison
        })
    }

    /// Whether the comparison just read, from the token at `first`, has a
    /// connective beside it. `flag = a or b` assigns `a or b` in `update` but
    /// reads `(flag = a) or b` here. Only the type checker knows whether both
    /// sides are Bool, so it decides (#323). `iff` is left out: for Bool
    /// values `=` is `iff`, so both groupings agree.
    fn beside_connective(&self, first: usize) -> bool {
        let connective = |token: &str| matches!(token, "and" | "or" | "implies");
        connective(self.peek()) || first > 0 && connective(self.tokens[first - 1].as_str())
    }

    /// `a < b <= c` (#323): the comparisons of a chain in one direction,
    /// joined by `and`, each inner operand read by the comparisons on both
    /// sides of it.
    fn order_chain(
        &mut self,
        first: IntCompare,
        left: Int,
        (mut middle, mut middle_start, mut middle_nodes): (Expr, Option<usize>, usize),
    ) -> Result<Formula, Error> {
        let upward =
            |operator: IntCompare| matches!(operator, IntCompare::Less | IntCompare::LessEqual);
        let mut parts = Vec::new();
        let mut operator = first;
        let mut left = left;
        loop {
            let next = match self.peek() {
                "<" => IntCompare::Less,
                "<=" => IntCompare::LessEqual,
                ">" => IntCompare::Greater,
                ">=" => IntCompare::GreaterEqual,
                "=" | "!=" | "in" | "not" if self.peek() != "not" || self.peek_at(1) == "in" => {
                    let written = if self.peek() == "not" {
                        "not in"
                    } else {
                        self.peek()
                    };
                    return Err(Error::syntax(format!(
                        "{written} cannot follow a comparison without parentheses: \
                         write (a < b) {written} c, or join the comparisons with and"
                    )));
                }
                _ => {
                    parts.push(Formula::Ints(
                        operator,
                        left,
                        Self::int(middle, middle_start),
                    ));
                    break;
                }
            };
            if upward(next) != upward(first) {
                return Err(Error::syntax(
                    "a chain of comparisons goes in one direction, with < and <= or with > and >=; \
                     join other comparisons with and",
                ));
            }
            self.charge_nodes(middle_nodes)?;
            parts.push(Formula::Ints(
                operator,
                left,
                Self::int(middle.clone(), middle_start),
            ));
            Self::chain(parts.len() + 1)?;
            left = Self::int(middle, middle_start);
            operator = next;
            self.position += 1;
            middle_start = self.offsets.get(self.position).copied();
            let start = self.nodes;
            middle = self.expression(0)?;
            middle_nodes = self.nodes - start;
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Formula::And(parts)
        })
    }
    /// A record literal: every declared field once, in any order.
    fn record(
        &mut self,
        name: String,
        declared: &[String],
        mut locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        self.expect("{")?;
        let mut given: BTreeMap<String, Expr> = BTreeMap::new();
        while !self.take("}") {
            if !given.is_empty() {
                self.expect(",")?;
                if self.take("}") {
                    break;
                }
            }
            let field = self.name()?;
            self.expect(":")?;
            let index = declared.iter().position(|candidate| candidate == &field);
            let value = match index {
                Some(index) => self.value_item(index, locations.as_deref_mut())?,
                None => self.value(false, None)?,
            };
            if index.is_none() || given.insert(field.clone(), value).is_some() {
                return Err(Error::syntax(format!("{name}: unexpected field {field}")));
            }
        }
        let values = declared
            .iter()
            .map(|field| {
                given
                    .remove(field)
                    .ok_or_else(|| Error::syntax(format!("{name}: missing field {field}")))
            })
            .collect::<Result<_, _>>()?;
        Ok(Expr::Record(name, values))
    }
    /// `#e` and literals keep their own forms, which the Alloy lowering
    /// writes as Alloy integers.
    fn int(expression: Expr, offset: Option<usize>) -> Int {
        match expression {
            Expr::Count(counted) => Int::Count(*counted),
            Expr::Literal(value) => Int::Literal(value),
            other => match offset {
                Some(offset) => Int::LocatedValue(other, offset),
                None => Int::Value(other),
            },
        }
    }
    fn infix(token: &str) -> Option<(SetOp, u8)> {
        Some(match token {
            "+" => (SetOp::Union, 1),
            "++" => (SetOp::Override, 1),
            "-" => (SetOp::Difference, 1),
            "&" => (SetOp::Intersection, 2),
            "*" => (SetOp::Multiply, 2),
            "/" => (SetOp::Divide, 2),
            "%" => (SetOp::Remainder, 2),
            "->" => (SetOp::Product, 3),
            "." => (SetOp::Join, 4),
            _ => return None,
        })
    }

    fn expression(&mut self, minimum: u8) -> Result<Expr, Error> {
        self.expression_located(minimum, None)
    }

    fn expression_located(
        &mut self,
        minimum: u8,
        locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        // Only a whole value read without branch records is kept: the
        // records of a value `if` belong to the reading that made them.
        if minimum == 0 && locations.is_none() {
            return self.remembered(
                |parser| &mut parser.expressions,
                |parser| {
                    parser.enter()?;
                    let expression = parser.operand_chain(0, None);
                    parser.depth -= 1;
                    expression
                },
            );
        }
        self.enter()?;
        let expression = self.operand_chain(minimum, locations);
        self.depth -= 1;
        expression
    }

    fn value_arm(
        &mut self,
        taken: bool,
        locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<(Expr, Option<String>), Error> {
        self.arm_value(taken, false, locations)
    }

    /// An arm whose end is `delimited`, as in a match, may be a condition
    /// also where it is the `else`.
    fn arm_value(
        &mut self,
        taken: bool,
        delimited: bool,
        locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<(Expr, Option<String>), Error> {
        let expectation = if self.peek() == "expect" && self.peek_at(1) == "unreachable" {
            if !locations
                .as_ref()
                .is_some_and(|locations| locations.allow_expectations && !locations.embedded)
            {
                return Err(Error::syntax(
                    "an unreachable expectation needs a direct conditional assignment",
                ));
            }
            self.arm_expectation()?
        } else {
            None
        };
        let Some(locations) = locations else {
            let value = if delimited {
                self.value(true, None)
            } else if taken {
                self.value(false, None)
            } else {
                self.else_arm(None)
            };
            return Ok((value?, expectation));
        };
        locations.path.push(usize::from(!taken));
        let value = if delimited {
            self.value(true, Some(locations))
        } else if taken {
            self.value(false, Some(locations))
        } else {
            self.else_arm(Some(locations))
        };
        locations.path.pop();
        value.map(|value| (value, expectation))
    }

    /// The `else` arm of a value `if`: a value, or one condition standing
    /// for its Bool (#323). A connective or comparison after it is an
    /// error: `if { a } then b else c or d` reads `(if … else c) or d`
    /// where a condition goes and `if … else (c or d)` where a value goes,
    /// and either reading alone would change the other place's meaning.
    fn else_arm(&mut self, locations: Option<&mut ValueBranches<'_>>) -> Result<Expr, Error> {
        let value = if self.condition_starts() {
            let first = self.position;
            let condition = self.negation()?;
            self.reject_bare_equality(first)?;
            self.bool_value(vec![condition])?
        } else {
            self.expression_located(0, locations)?
        };
        if self.condition_follows() {
            let operator = if self.peek() == "not" {
                "not in"
            } else {
                self.peek()
            };
            return Err(Error::syntax(format!(
                "{operator} after the else arm of an if value reads two ways, \
                 (if ... else a) {operator} b and if ... else (a {operator} b); add parentheses"
            )));
        }
        Ok(value)
    }

    /// An `=` outside brackets between `first` and the current token, where
    /// a condition written as a value cannot compare with `=`.
    fn reject_bare_equality(&mut self, first: usize) -> Result<(), Error> {
        let mut depth = 0usize;
        for at in first..self.position {
            match self.tokens[at].as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                "=" if depth == 0 => {
                    self.position = at;
                    return Err(Self::bare_equality());
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn value_operand(
        &mut self,
        minimum: u8,
        index: usize,
        locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        let Some(locations) = locations else {
            return self.expression(minimum);
        };
        let embedded = std::mem::replace(&mut locations.embedded, true);
        locations.path.push(index);
        let value = self.expression_located(minimum, Some(locations));
        locations.path.pop();
        locations.embedded = embedded;
        value
    }
    fn starts_conditional(&self) -> bool {
        if self.peek() != "if" || self.peek_at(1) != "{" || self.records.contains_key("if") {
            return false;
        }
        let mut braces = 0;
        for (offset, token) in self.tokens[self.position + 1..].iter().enumerate() {
            match token.as_str() {
                "{" => braces += 1,
                "}" => {
                    braces -= 1;
                    if braces == 0 {
                        return self.peek_at(offset + 2) == "then";
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// A word that starts a condition and never an expression.
    fn condition_starts(&self) -> bool {
        matches!(self.peek(), "not" | "no" | "lone" | "one")
            || self.peek() == "some"
            || self.peek() == "all" && self.binders_ahead()
            || self.peek() == "is" && self.peek_at(1) == "("
    }

    /// A comparison or connective after an expression: what follows is a
    /// condition, not the end of the value.
    fn condition_follows(&self) -> bool {
        matches!(
            self.peek(),
            "and" | "or" | "implies" | "iff" | "in" | "=" | "!=" | "<" | "<=" | ">" | ">="
        ) || self.peek() == "not" && self.peek_at(1) == "in"
    }

    fn bare_equality() -> Error {
        Error::syntax(
            "a condition written as a value compares with = only inside parentheses: \
             write (a = b) or bool { a = b }",
        )
    }

    /// A value where a condition may stand for its Bool (#323): the
    /// condition is the value of `bool { … }`. The expression is read
    /// first, and read again as a condition when a comparison or connective
    /// follows it. Outside `parenthesized`, an `=` in the condition is an
    /// error, since `x = a = b` and `x = a and y = b` read as assignments.
    fn value(
        &mut self,
        parenthesized: bool,
        mut locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        if !self.condition_starts() {
            let start = self.checkpoint();
            let first_branch = locations.as_ref().map(|locations| locations.branches.len());
            let expression = self.expression_located(0, locations.as_deref_mut())?;
            if !self.condition_follows() {
                return Ok(expression);
            }
            self.backtrack(start);
            if let (Some(locations), Some(first_branch)) = (locations, first_branch) {
                locations.branches.truncate(first_branch);
            }
        }
        let first = self.position;
        let condition = self.formula()?;
        if !parenthesized {
            self.reject_bare_equality(first)?;
        }
        self.bool_value(vec![condition])
    }

    /// `bool { conditions }`: `true` when every condition holds.
    fn bool_value(&mut self, conditions: Vec<Formula>) -> Result<Expr, Error> {
        self.uses_bool = true;
        self.charge_nodes(2)?;
        Ok(Expr::If(
            Box::new(Formula::And(conditions)),
            Box::new(Expr::Name("true".into())),
            Box::new(Expr::Name("false".into())),
        ))
    }

    /// An item of a record, a variant or a set as a [`Self::value`].
    fn value_item(
        &mut self,
        index: usize,
        locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        let Some(locations) = locations else {
            return self.value(false, None);
        };
        let embedded = std::mem::replace(&mut locations.embedded, true);
        locations.path.push(index);
        let value = self.value(false, Some(locations));
        locations.path.pop();
        locations.embedded = embedded;
        value
    }

    /// The right side of `=` or `!=` in a condition. `and`, `or` and
    /// `implies` bind looser than `=`, so a condition there is one
    /// comparison or one negated condition (#323): `flag = n < 1`.
    fn compared_value(&mut self) -> Result<Expr, Error> {
        if !self.condition_starts() {
            let start = self.checkpoint();
            let right = self.expression(0)?;
            if self.peek() == "=" {
                return Err(Self::bare_equality());
            }
            if !(matches!(self.peek(), "!=" | "<" | "<=" | ">" | ">=" | "in")
                || self.peek() == "not" && self.peek_at(1) == "in")
            {
                return Ok(right);
            }
            self.backtrack(start);
        }
        let condition = self.negation()?;
        self.bool_value(vec![condition])
    }

    fn operand_chain(
        &mut self,
        minimum: u8,
        mut locations: Option<&mut ValueBranches<'_>>,
    ) -> Result<Expr, Error> {
        let first_branch = locations.as_ref().map(|locations| locations.branches.len());
        let mut length = 1;
        let mut left = if self.starts_conditional() {
            let offset = self.offsets[self.position];
            self.expect("if")?;
            let condition = Formula::And(self.block()?);
            self.expect("then")?;
            let (yes, then_unreachable) = self.value_arm(true, locations.as_deref_mut())?;
            self.expect("else")?;
            let (no, else_unreachable) = self.value_arm(false, locations.as_deref_mut())?;
            if let Some(locations) = &mut locations
                && (self.track_locations
                    || then_unreachable.is_some()
                    || else_unreachable.is_some())
            {
                let ancestors = if locations.embedded {
                    Vec::new()
                } else {
                    locations.path.iter().map(|&index| index == 0).collect()
                };
                let mut branch = crate::UpdateBranch::from_selector(
                    offset,
                    locations.assignee.to_owned(),
                    ancestors,
                )
                .with_value_conditional(true)
                .with_unreachable_reasons([then_unreachable, else_unreachable]);
                if locations.embedded {
                    branch
                        .sites
                        .push((locations.assignee.to_owned(), locations.path.clone()));
                }
                locations.branches.push(branch);
            }
            Expr::If(Box::new(condition), Box::new(yes), Box::new(no))
        } else if self.starts_match() {
            self.matched_value(locations.as_deref_mut())?
        } else if self.peek() == "bool"
            && self.peek_at(1) == "{"
            && !self.records.contains_key("bool")
        {
            self.position += 1;
            let conditions = self.block()?;
            self.bool_value(conditions)?
        } else if self.peek() == "select"
            && self.peek_at(1) == "("
            && self.peek_at(3 + usize::from(self.peek_at(2) == "#")) == ":"
        {
            self.position += 2;
            let first = self.locations.binders.len();
            let variable = self.symbol_name()?;
            self.binder(&variable, None);
            self.expect(":")?;
            let (sort, domain) = self.binder_domain()?;
            self.open_scopes(first);
            self.expect("|")?;
            let predicate = self.formula()?;
            self.expect(")")?;
            self.close_scopes(first);
            Expr::Select(variable, sort, domain, Box::new(predicate))
        } else if self.peek() == "choose"
            && self.peek_at(1) == "("
            && self.peek_at(3 + usize::from(self.peek_at(2) == "#")) == ":"
        {
            // `choose(x: S)` or `choose(x: S | P)` (#320). Only this form
            // reads `choose` as the operator, so it stays a name elsewhere.
            self.position += 2;
            let variable = self.symbol_name()?;
            let at = self.position - 1;
            self.expect(":")?;
            let domain_names = self.locations.domain_names.len();
            let (sort, domain) = self.binder_domain()?;
            let predicate = self.peek() == "|";
            if !predicate {
                // Without a predicate the domain is the set itself, an
                // ordinary expression: a name in it is a read even where it
                // also names a sort.
                self.locations.domain_names.truncate(domain_names);
            }
            let set = if self.take("|") {
                // Only the predicate reads the binder: without one there
                // is nothing to bind, so `choose(x: S)` records none.
                let first = self.locations.binders.len();
                self.locations.binders.push(BinderSite {
                    name: variable.clone(),
                    at,
                    scope: self.position..OPEN,
                    parameter_of: None,
                });
                let predicate = self.formula()?;
                self.close_scopes(first);
                Expr::Select(variable, sort, domain, Box::new(predicate))
            } else {
                domain.map_or(Expr::Name(sort), |domain| *domain)
            };
            self.expect(")")?;
            // The type checker fills in the sort and whether the set is
            // known nonempty.
            Expr::Choose(String::new(), false, Box::new(set))
        } else if matches!(self.peek(), "sum" | "map")
            && self.peek_at(1) == "("
            && self.peek_at(3 + usize::from(self.peek_at(2) == "#")) == ":"
        {
            let sum = self.peek() == "sum";
            self.position += 2;
            let first = self.locations.binders.len();
            let variable = self.symbol_name()?;
            self.binder(&variable, None);
            self.expect(":")?;
            let domain = Box::new(self.expression(0)?);
            self.open_scopes(first);
            self.expect("|")?;
            let body = Box::new(self.expression(0)?);
            self.expect(")")?;
            self.close_scopes(first);
            // The type checker fills in the sort of the domain's atoms.
            if sum {
                Expr::Sum(variable, String::new(), domain, body)
            } else {
                Expr::Map(variable, String::new(), domain, body)
            }
        } else if self.peek() == "fold"
            && self.peek_at(1) == "("
            && self.peek_at(3 + usize::from(self.peek_at(2) == "#")) == ":"
        {
            // `fold(x: S, acc = init | e)` (#386).
            self.position += 2;
            let first = self.locations.binders.len();
            let element = self.symbol_name()?;
            self.binder(&element, None);
            self.expect(":")?;
            let domain = self.expression(0)?;
            self.expect(",")?;
            let accumulator = self.symbol_name()?;
            self.binder(&accumulator, None);
            // `acc: set S = init` (#440), as for a parameter of a derive.
            let accumulator_type = if self.take(":") {
                Some(self.parameter_type(&format!("fold: {accumulator}"))?)
            } else {
                None
            };
            self.expect("=")?;
            let init = self.expression(0)?;
            // Neither the domain nor the first value reads the binders.
            self.open_scopes(first);
            self.expect("|")?;
            let body = self.value(true, None)?;
            self.expect(")")?;
            self.close_scopes(first);
            // The type checker fills in both sorts.
            Expr::Fold(Box::new(Fold {
                element,
                element_sort: String::new(),
                accumulator,
                accumulator_sort: String::new(),
                accumulator_type,
                domain,
                init,
                body,
            }))
        } else if self.take("(") {
            let inner = self.value(true, locations.as_deref_mut())?;
            self.expect(")")?;
            inner
        } else if self.take("{") {
            // A set literal (#242); `{}` is the empty set, like `none`.
            let start = locations
                .as_ref()
                .map(|locations| (locations.branches.len(), locations.path.len()));
            let mut items = Vec::new();
            while !self.take("}") {
                Self::chain(items.len() + 1)?;
                items.push(self.value_item(items.len(), locations.as_deref_mut())?);
                if !self.take(",") {
                    self.expect("}")?;
                    break;
                }
            }
            if let (Some(locations), Some((first_branch, depth))) =
                (locations.as_deref_mut(), start)
            {
                locations.lower_literal_items(first_branch, depth, items.len());
            }
            Expr::SetLiteral(items)
        } else if self.take("none") {
            Expr::None
        } else if self.take("true") {
            Expr::Name("true".into())
        } else if self.take("false") {
            Expr::Name("false".into())
        } else if self.take("#") {
            Expr::Count(Box::new(self.value_operand(
                4,
                0,
                locations.as_deref_mut(),
            )?))
        } else if self.peek() == "-" && !self.peek_at(1).bytes().all(|byte| byte.is_ascii_digit()) {
            // Unary minus on any integer expression is `0 - e` (#267); a
            // signed literal stays a literal.
            self.position += 1;
            let operand = self.value_operand(4, 1, locations.as_deref_mut())?;
            Expr::Arith(Arith::Sub, Box::new(Expr::Literal(0)), Box::new(operand))
        } else if self.peek() == "-" || self.peek().bytes().all(|byte| byte.is_ascii_digit()) {
            Expr::Literal(self.signed()?)
        } else {
            let name = self.name()?;
            let at = self.position - 1;
            if self.operators.contains(&name) && self.take("(") {
                // Arguments are not update-branch sites: the body moves them.
                let mut arguments = Vec::new();
                while !self.take(")") {
                    Self::chain(arguments.len() + 1)?;
                    arguments.push(self.value(false, None)?);
                    if !self.take(",") {
                        self.expect(")")?;
                        break;
                    }
                }
                Expr::Call(name, arguments)
            } else if self.take("[") {
                let mut items = Vec::new();
                if !self.take("]") {
                    loop {
                        Self::chain(items.len() + 1)?;
                        items.push(self.value_item(items.len(), locations.as_deref_mut())?);
                        if self.take("]") {
                            break;
                        }
                        self.expect(",")?;
                        if self.take("]") {
                            break;
                        }
                    }
                }
                Expr::Sequence(name, items)
            } else if self.take("(") {
                let argument = if self.peek() == ")" {
                    None
                } else {
                    Some(Box::new(self.value_item(0, locations.as_deref_mut())?))
                };
                let required = |arg: Option<Box<Expr>>| {
                    arg.ok_or_else(|| Error::syntax("expected an argument"))
                };
                let call = match name.as_str() {
                    _ if self.newtypes.contains(&name) => {
                        let value = argument
                            .ok_or_else(|| Error::syntax(format!("{name} expects one argument")))?;
                        Expr::Record(name, vec![*value])
                    }
                    "len" => Expr::Length(required(argument)?),
                    "before" | "after" if self.in_update => {
                        let read = match argument.as_deref() {
                            Some(Expr::Name(var)) => var.as_str(),
                            _ => "x",
                        };
                        return Err(Error::syntax(format!(
                            "{name}(…) is for transition properties; in an update, write {read}' for the value an included behavior assigns"
                        )));
                    }
                    "before" => Expr::At(Phase::Before, required(argument)?),
                    "after" => Expr::At(Phase::After, required(argument)?),
                    "append" | "at" => {
                        let first = required(argument)?;
                        self.expect(",")?;
                        let second = Box::new(self.value_item(1, locations.as_deref_mut())?);
                        if name == "append" {
                            Expr::Append(first, second)
                        } else {
                            Expr::Index(first, second)
                        }
                    }
                    operation @ ("take" | "removeAt" | "removeAll") if self.take(",") => {
                        let seq = required(argument)?;
                        let value = Box::new(self.value_item(1, locations.as_deref_mut())?);
                        match operation {
                            "take" => Expr::Take(seq, value),
                            "removeAt" => Expr::RemoveAt(seq, value),
                            _ => Expr::RemoveAll(seq, value),
                        }
                    }
                    "reachableFrom" if self.take(",") => Expr::ReachableFrom(
                        required(argument)?,
                        Box::new(self.value_item(1, locations.as_deref_mut())?),
                    ),
                    "union" | "difference" | "withoutKeys" if self.take(",") => {
                        let operator = match name.as_str() {
                            "union" => SetOp::SetUnion,
                            "difference" => SetOp::SetDifference,
                            _ => SetOp::WithoutKeys,
                        };
                        Expr::Binary(
                            operator,
                            required(argument)?,
                            Box::new(self.value_item(1, locations.as_deref_mut())?),
                        )
                    }
                    "payload" => {
                        let first = required(argument)?;
                        self.expect(",")?;
                        Expr::Payload(first, self.symbol_name()?)
                    }
                    _ => Expr::Variant(name, argument),
                };
                self.expect(")")?;
                call
            } else {
                match self.records.get(&name).cloned() {
                    Some(declared) if self.peek() == "{" => {
                        self.record(name, &declared, locations.as_deref_mut())?
                    }
                    _ => {
                        // Only a bare name reads a value: `len(xs)`,
                        // `Tag(x)`, `Seq[…]` and `f(x)` name a function,
                        // constructor or operator.
                        self.locations.reads.push(at);
                        Expr::Name(name)
                    }
                }
            }
        };
        if self.peek() == "'" {
            if let Some(transition) = &self.in_transition {
                let previous = &self.tokens[self.position - 1];
                let name = if previous.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    previous.as_str()
                } else {
                    "…"
                };
                return Err(Error::syntax(format!(
                    "{transition}: write after({name}) for the value after the step; x' is not read in a transition"
                )));
            }
            self.position += 1;
            left = Expr::At(Phase::After, Box::new(left));
        }
        while let Some((operator, precedence)) = Self::infix(self.peek()) {
            if precedence < minimum || self.range_ahead() {
                break;
            }
            self.position += 1;
            let operand = self.position;
            if matches!(operator, SetOp::Join) {
                self.locations.joined.push(operand);
            }
            length += 1;
            Self::chain(length)?;
            if let (Some(locations), Some(first_branch)) = (locations.as_deref_mut(), first_branch)
            {
                locations.wrap_left_operand(first_branch)?;
            }
            let right = self.value_operand(precedence + 1, 1, locations.as_deref_mut())?;
            // `x.(p)` parses to the bare name `p`, which field resolution
            // reads as `x.p`: its name is right of the join as well.
            if matches!(operator, SetOp::Join) && matches!(right, Expr::Name(_)) {
                let name = (operand..self.position).find(|&at| self.tokens[at] != "(");
                if let Some(name) = name.filter(|&at| at != operand) {
                    self.locations.joined.push(name);
                }
            }
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        // `lo..hi` binds looser than every set and arithmetic operator, as
        // in TLA+, so `0..n + 1` is `0..(n + 1)`; it does not chain (#267).
        if minimum == 0 && self.range_ahead() {
            self.position += 2;
            Self::chain(length + 1)?;
            if let (Some(locations), Some(first_branch)) = (locations.as_deref_mut(), first_branch)
            {
                locations.wrap_left_operand(first_branch)?;
            }
            let high = self.value_operand(1, 1, locations)?;
            left = Expr::Range(Box::new(left), Box::new(high));
        }
        if minimum == 0 && self.peek() == "with" && self.peek_at(1) == "{" {
            self.position += 2;
            let mut fields = Vec::new();
            while !self.take("}") {
                if !fields.is_empty() {
                    self.expect(",")?;
                    if self.take("}") {
                        break;
                    }
                }
                let field = self.name()?;
                self.expect(":")?;
                fields.push((field, self.value(false, None)?));
            }
            left = Expr::With(Box::new(left), fields);
        }
        Ok(left)
    }
    /// `..`, lexed as two `.` tokens, as in `scope Int = lo..hi`.
    fn range_ahead(&self) -> bool {
        self.peek() == "." && self.peek_at(1) == "."
    }
}

/// The type of an expression: a set of one sort, or a binary relation
/// between two sorts (plan 0099). `none` fits any type.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Type {
    Any,
    Set(String),
    Pair(String, String),
}
impl Type {
    fn arity(&self) -> Option<usize> {
        match self {
            Type::Any => None,
            Type::Set(_) => Some(1),
            Type::Pair(..) => Some(2),
        }
    }
    /// A set of integers: of `Int`, `Nat` or a range sort (#271).
    fn numeric(&self, model: &Model) -> bool {
        matches!(self, Self::Set(sort) if model.is_integer_sort(sort))
    }
    fn describe(&self) -> String {
        match self {
            Type::Any => "none".into(),
            Type::Set(sort) => format!("Set[{sort}]"),
            Type::Pair(from, to) => format!("{from} -> {to}"),
        }
    }
}
fn literal_type(value: i64) -> Type {
    Type::Set(if value >= 0 { NAT } else { INT }.to_owned())
}
/// Names bound by parameters and quantifiers, with their sorts.
type Bound = BTreeMap<String, String>;
/// Parameters and their sorts, in order.
type Params = Vec<(String, String)>;

/// How a message calls a written expression, and what it writes in place of
/// it: its name, or `…` for one without.
fn named(written: &Expr) -> (&str, &str) {
    match written {
        Expr::Name(name) => (name, name),
        _ => ("this value", "…"),
    }
}

/// The keys that a part of a relation gives its rows (#435).
enum RowKeys<'e> {
    /// Any atom of the sort.
    Of(String),
    /// The values of a set: the keys of `set -> e`.
    In(&'e Expr),
}

/// What the parts of a relation say of a number as a key (#436).
struct Lacking {
    /// No row has it.
    missing: bool,
    /// The range sorts without it that key the relations giving the rows.
    sorts: Vec<String>,
    /// The numbers written in pairs, each as the ends of a range.
    numbers: Vec<(i64, i64)>,
}

/// What is known of the values a relation holds for a key (#387).
struct Rows {
    /// Every key of this sort has a value.
    every: Option<String>,
    /// No key has several.
    lone: bool,
}

type BindingScope<'a> = (&'a BTreeMap<String, BindingValue>, &'a Cell<usize>);

#[derive(Clone, Copy)]
enum BindingSite {
    Update,
    /// `let` in a behavior's guard (#282).
    Guard,
    Transition,
    Derivation,
    /// The arguments of a call, bound to the parameters of its derive (#266).
    Argument,
}

impl BindingSite {
    fn expansion_limit(self, limits: &Limits) -> Error {
        let reason = match self {
            Self::Update => "expanded update bindings exceed the declaration size limit",
            Self::Guard => "expanded guard bindings exceed the declaration size limit",
            Self::Transition => "expanded transition bindings exceed the declaration size limit",
            Self::Derivation | Self::Argument => "expanded derivations exceed the model size limit",
        };
        Error::syntax(format!("{reason}{}", limits.allowing_more(Limit::Nodes)))
    }
}

#[derive(Clone)]
struct BindingValue {
    expression: Expr,
    nodes: usize,
}

type StateReads = RefCell<BTreeMap<usize, BTreeSet<String>>>;

#[derive(Clone, Copy)]
struct ReadLocation<'a> {
    offset: &'a Cell<Option<usize>>,
    reads: &'a StateReads,
}

impl ReadLocation<'_> {
    fn record(self, name: &str) {
        if let Some(offset) = self.offset.get() {
            self.reads
                .borrow_mut()
                .entry(offset)
                .or_default()
                .insert(name.to_owned());
        }
    }
}

#[derive(Clone)]
struct Checker<'a> {
    model: &'a Model,
    transition: bool,
    /// Checking the right side of an update, which may read `x'` for a
    /// state variable that an included update assigns (#312).
    primed: bool,
    source_calls: bool,
    /// Checking a source as it is written: not the same model again with the
    /// pins of a config, nor an IR.
    written: bool,
    sigs: &'a BTreeSet<&'a str>,
    singletons: Vec<Expr>,
    /// Values of a variant with a case they are known not to have (#396).
    ruled_out: Vec<(Expr, String)>,
    local_bindings: Option<(BindingScope<'a>, BindingSite)>,
    /// A behavior's guard bindings (#282), read after the guard by its update,
    /// which has bindings of its own.
    guard_bindings: Option<BindingScope<'a>>,
    /// The result of the behavior a `transition … on b` names (#400).
    result_bindings: Option<BindingScope<'a>>,
    /// The behaviors whose result `a.r` reads here (#404): those that the
    /// behavior includes, in its update and `return`.
    readings: Option<&'a BTreeMap<String, includes::Reading>>,
    derived_bindings: Option<BindingScope<'a>>,
    /// The relation parameters of the derive whose declaration is checked
    /// (#387), which a call puts the argument in place of, and the relations
    /// and sets that the folds around the expression carry (#440).
    relation_params: Option<&'a BTreeMap<String, Shape>>,
    /// The parameters `s: set T` of that derive, which is checked as if they
    /// were one value (#459).
    set_params: Option<&'a BTreeSet<String>>,
    /// The `derive`s with parameters checked so far (#266), and the budget
    /// their expansions share with the other derivations.
    operators: Option<(&'a BTreeMap<String, operators::Operator>, &'a Cell<usize>)>,
    // Set only while checking an already resolved expression expanded at a use site.
    expanded_binders: Option<BTreeMap<String, String>>,
    read_location: Option<ReadLocation<'a>>,
    operand_error: &'a Cell<Option<usize>>,
    /// Members declared by several enums, resolved by the expected type.
    shared: &'a SharedMembers,
}

/// An enum member name declared by more than one enum (plan 0166), with
/// each enum and the internal name its member gets in the checked model.
type SharedMembers = BTreeMap<String, Vec<(String, String)>>;

impl Checker<'_> {
    /// The enums a member name shared by several enums may mean, unless a
    /// parameter, quantifier or binding of that name hides it.
    fn shared_member(&self, expression: &Expr, bound: &Bound) -> Option<&[(String, String)]> {
        let Expr::Name(name) = expression else {
            return None;
        };
        if bound.contains_key(name) || self.binding(name).is_some() {
            return None;
        }
        self.shared.get(name).map(Vec::as_slice)
    }

    /// Whether an expression needs the expected type to resolve: a shared
    /// member, or a pair `a -> b` (#240) or a set literal (#242) with one.
    fn awaits_type(&self, expression: &Expr, bound: &Bound) -> bool {
        match expression {
            Expr::Binary(SetOp::Product, left, right) => {
                self.awaits_type(left, bound) || self.awaits_type(right, bound)
            }
            Expr::SetLiteral(items) => items.iter().any(|item| self.awaits_type(item, bound)),
            _ => self.shared_member(expression, bound).is_some(),
        }
    }

    fn ambiguous_member(name: &str, owners: &[(String, String)], expected: &Type) -> Error {
        let owners: Vec<&str> = owners.iter().map(|(owner, _)| owner.as_str()).collect();
        let context = match expected {
            Type::Any => "the expected type is not known here".to_owned(),
            _ => format!("the expected type is {}", expected.describe()),
        };
        Error::kind(format!(
            "{name} is a member of both {}, and {context}. Use {name} where a value of one of these enums is expected: compare it with, assign it to, or pass it as a value of that enum",
            owners.join(" and ")
        ))
    }

    /// Checks an expression whose type the context expects. A member name
    /// shared by several enums means the member of the one enum that fits
    /// (plan 0166); other expressions are checked as usual.
    fn expecting(
        &self,
        expression: &mut Expr,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        if let Some(owners) = self.shared_member(expression, bound) {
            let fitting: Vec<&(String, String)> = owners
                .iter()
                .filter(|(owner, _)| {
                    matches!(expected, Type::Set(sort) if self.model.subsort(owner, sort))
                })
                .collect();
            let Expr::Name(name) = expression else {
                unreachable!("a shared member is a name")
            };
            if let [(owner, internal)] = fitting.as_slice() {
                name.clone_from(internal);
                return Ok(Type::Set(owner.clone()));
            }
            return Err(Self::ambiguous_member(name, owners, expected));
        }
        if matches!(expression, Expr::SetLiteral(_)) {
            return self.set_literal(expression, expected, bound, vars);
        }
        // A literal where a number-wrapping `data` is expected is that
        // value: `Claim { paid: 2 }` (plan 0172, the user's decision).
        if let (Expr::Literal(literal), Type::Set(sort)) = (&*expression, expected)
            && self.wrapped_base(sort).is_some()
        {
            *expression = Expr::Record(sort.clone(), vec![Expr::Literal(*literal)]);
        }
        // A pair expected to be `A -> B` takes `A` on its left and `B` on its right.
        if let Type::Pair(from, to) = expected
            && self.awaits_type(expression, bound)
            && let Expr::Binary(SetOp::Product, left, right) = expression
        {
            let left = self.expecting(left, &Type::Set(from.clone()), bound, vars)?;
            let right = self.expecting(right, &Type::Set(to.clone()), bound, vars)?;
            return match (left, right) {
                (Type::Pair(..), _) | (_, Type::Pair(..)) => {
                    Err(Error::kind("product above arity two"))
                }
                (Type::Set(a), Type::Set(b)) => Ok(Type::Pair(a, b)),
                _ => Ok(Type::Any),
            };
        }
        if !matches!(expected, Type::Any)
            && let Expr::If(condition, yes, no) = expression
        {
            let mut branch = self.clone();
            branch.guard(condition, bound, vars)?;
            let yes = branch.expecting(yes, expected, bound, vars)?;
            let no = self
                .otherwise(condition, bound)
                .expecting(no, expected, bound, vars)?;
            return self.same(yes, no, "conditional branches");
        }
        if let Expr::Fold(fold) = expression {
            return self.fold(fold, expected, bound, vars);
        }
        if matches!(expression, Expr::Call(..)) {
            return self.call(expression, expected, bound, vars);
        }
        if matches!(expression, Expr::Match(..)) {
            return self.matched(expression, expected, bound, vars);
        }
        self.expression(expression, bound, vars)
    }

    /// `r ++ k -> e` replaces `k`'s row only where `e` has a value: an empty
    /// `e` leaves no row of `k` on the right, so the old row stays. Readers
    /// take it for the row assignment `r[k] = e` (#318), so it is rejected
    /// unless `e` is known nonempty. Other right sides, such as a relation,
    /// say which keys they replace by their rows and are left alone.
    fn override_keeps_rows(&self, left: &Expr, right: &Expr, bound: &Bound) -> Result<(), Error> {
        match right {
            Expr::Binary(SetOp::Product, _, value) if !self.known_nonempty(value, bound) => {
                let mut relation = left;
                while let Expr::Binary(SetOp::Override, inner, _) | Expr::At(_, inner) = relation {
                    relation = inner;
                }
                let relation = match relation {
                    Expr::Name(name) => name.as_str(),
                    _ => "r",
                };
                Err(Error::kind(format!(
                    "{relation} ++ k -> e keeps k's old row when e is empty; \
                     write {relation}[k] = e in an update to replace the whole row, \
                     or show e nonempty with a guard or `if {{ some e }}`"
                )))
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion, first, second) => {
                self.override_keeps_rows(left, first, bound)?;
                self.override_keeps_rows(left, second, bound)
            }
            _ => Ok(()),
        }
    }

    /// Replaces `r[k] = e` with `withoutKeys(r, k) + k -> e` (#318): every
    /// row of `k` goes, also when `e` is empty, unlike `r ++ k -> e`.
    fn row(&self, expression: &mut Expr, bound: &Bound, vars: bool) -> Result<Type, Error> {
        let Expr::Row(relation, rows) = expression else {
            unreachable!("only a row assignment is lowered")
        };
        let Some(Shape::Binary { from, to, .. }) = self
            .model
            .relation(relation)
            .map(|declared| &declared.shape)
        else {
            return Err(Error::kind(format!(
                "{relation}[…] = … replaces one key's row of a binary relation; {relation} is not one"
            )));
        };
        let expected = Type::Pair(from.clone(), to.clone());
        let relation = relation.clone();
        let rows = std::mem::take(rows);
        let count = rows.len();
        let key_union = rows::key_union(self.model, &relation);
        *expression = rows::lowered(&relation, rows, key_union);
        let ty = self.expecting(expression, &expected, bound, vars)?;
        let mut union = &*expression;
        for _ in 0..count {
            let Expr::Binary(_, left, product) = union else {
                unreachable!("a lowered row assignment is a union")
            };
            let Expr::Binary(_, key, _) = product.as_ref() else {
                unreachable!("its right side is a product")
            };
            if !self.singular(key, bound) {
                return Err(Error::kind(format!(
                    "the key of {relation}[…] = … must be exactly one value; \
                     to replace the rows of a set of keys, write withoutKeys({relation}, keys) + keys -> e"
                )));
            }
            union = left;
        }
        Ok(ty)
    }

    /// Replaces `name(arguments)` with the body of the derive `name`, each
    /// parameter bound to its checked argument (#266). The body sees only
    /// its parameters and the model's names, never the caller's.
    fn call(
        &self,
        expression: &mut Expr,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        let Expr::Call(name, arguments) = expression else {
            unreachable!("only a call is expanded")
        };
        let Some((operator, remaining)) = self
            .operators
            .and_then(|(operators, remaining)| Some((operators.get(name.as_str())?, remaining)))
        else {
            return Err(Error::kind(format!(
                "{name}: a derive with parameters cannot be called here"
            )));
        };
        if arguments.len() != operator.params.len() {
            let count = operator.params.len();
            return Err(Error::kind(format!(
                "{name} takes {count} argument{}, got {}",
                if count == 1 { "" } else { "s" },
                arguments.len()
            )));
        }
        let mut values = BTreeMap::new();
        for (index, (argument, param)) in arguments.iter_mut().zip(&operator.params).enumerate() {
            let position = index + 1;
            let wanted = Self::shape(&param.shape);
            let found = self.expecting(argument, &wanted, bound, vars)?;
            let fits = self.fits_argument(argument, &found, &wanted, bound);
            if let Some(outside) = self.outside(argument, &wanted, fits, bound) {
                return Err(Error::kind(format!(
                    "{name}: argument {position} {outside}"
                )));
            }
            if !fits {
                // An expanded derive has no state to check the argument
                // against, unlike storing the integer.
                let hint = match (&found, &param.shape) {
                    (
                        Type::Set(sort) | Type::Pair(_, sort),
                        Shape::Unary { sig: target, .. } | Shape::Binary { to: target, .. },
                    ) if self.model.is_integer_sort(sort)
                        && self.model.is_integer_sort(target)
                        && !self.model.subsort(sort, target)
                        && found.arity() == wanted.arity() =>
                    {
                        let integers = match &param.shape {
                            Shape::Unary {
                                mult: Mult::One, ..
                            } => INT.to_owned(),
                            Shape::Unary { mult, .. } => format!("{} {INT}", mult.word()),
                            Shape::Binary { from, mult, .. } => {
                                format!("{from} -> {} {INT}", mult.word())
                            }
                        };
                        let declare =
                            format!("declare {}: {integers} to pass any integer", param.name);
                        // `Int` alone is no help to a body that reads a row.
                        if self.model.range(target).is_some() && wanted.arity() == Some(1) {
                            format!("; check that it is in {target} first, or {declare}")
                        } else {
                            format!(
                                "; only storage checks an integer against {target}, so {declare}"
                            )
                        }
                    }
                    _ => String::new(),
                };
                return Err(Error::kind(format!(
                    "{name}: argument {position} is {}, but {} is {}{hint}",
                    found.describe(),
                    param.name,
                    wanted.describe()
                )));
            }
            match &param.shape {
                Shape::Unary { sig, mult } => {
                    if *mult == Mult::One && !self.singular(argument, bound) {
                        return Err(Error::kind(format!(
                            "{name}: argument {position} needs one value of {sig}; declare {}: set {sig} to pass a set",
                            param.name
                        )));
                    }
                }
                Shape::Binary { from, to, mult } => {
                    if let Some((shown, known)) = self.lacking(argument, from, *mult, bound) {
                        return Err(Error::kind(format!(
                            "{name}: argument {position} is not known to hold {shown}, and {} is {from} -> {} {to}; declare {}: {from} -> {} {to} to pass it",
                            param.name,
                            mult.word(),
                            param.name,
                            known.word(),
                        )));
                    }
                }
            }
            let nodes = binding_value_nodes(argument, &self.model.limits, "derivation")?;
            values.insert(
                param.name.clone(),
                BindingValue {
                    expression: argument.clone(),
                    nodes,
                },
            );
        }
        remaining.set(
            remaining
                .get()
                .checked_sub(operator.nodes)
                .ok_or_else(|| BindingSite::Derivation.expansion_limit(&self.model.limits))?,
        );
        // The body's own binders get other names where the caller's scope
        // holds theirs, so none captures a name an argument reads (#394).
        fn scoped<'a>(
            caller: &Checker<'a>,
            values: &'a BTreeMap<String, BindingValue>,
            remaining: &'a Cell<usize>,
        ) -> Checker<'a> {
            Checker {
                local_bindings: Some(((values, remaining), BindingSite::Argument)),
                guard_bindings: None,
                result_bindings: None,
                expanded_binders: Some(BTreeMap::new()),
                ..caller.clone()
            }
        }
        for (name, value) in &operator.bindings {
            let mut expression = value.clone();
            scoped(self, &values, remaining).expression(&mut expression, bound, vars)?;
            let nodes = binding_value_nodes(&expression, &self.model.limits, "derivation")?;
            values.insert(name.clone(), BindingValue { expression, nodes });
        }
        let mut body = operator.body.clone();
        let found = scoped(self, &values, remaining).expecting(&mut body, expected, bound, vars)?;
        *expression = body;
        Ok(found)
    }

    /// Checks each argument of `includes target(…)` in `behavior` against
    /// the parameter it replaces: one value of its type (#275). `header` is
    /// an include after the parameters, checked before the own guard. An
    /// unknown target or a wrong count is reported by the expansion.
    fn include_arguments(
        &self,
        behavior: &str,
        include: &mut Include,
        bound: &Bound,
        header: bool,
    ) -> Result<(), Error> {
        let target = &include.behavior;
        let Some(params) = self
            .model
            .actions
            .iter()
            .find(|action| action.name == *target)
            .map(|action| &action.params)
            .filter(|params| params.len() == include.arguments.len())
        else {
            return Ok(());
        };
        for (index, (argument, (param, sort))) in
            include.arguments.iter_mut().zip(params).enumerate()
        {
            let position = index + 1;
            let wanted = Type::Set(sort.clone());
            let found = self.expecting(argument, &wanted, bound, true)?;
            let fits = self.fits_argument(argument, &found, &wanted, bound);
            if let Some(outside) = self.outside(argument, &wanted, fits, bound) {
                return Err(Error::kind(format!(
                    "{behavior}: argument {position} of {target} {outside}"
                )));
            }
            if !fits {
                let hint = match &found {
                    Type::Set(found)
                        if self.integers(found, sort) && !self.model.subsort(found, sort) =>
                    {
                        let place = if header {
                            format!("`when {{ … }} includes {target}(…)`")
                        } else {
                            "the guard or the `when` condition".to_owned()
                        };
                        format!("; check that it is in {sort} in {place}")
                    }
                    _ => String::new(),
                };
                return Err(Error::kind(format!(
                    "{behavior}: argument {position} of {target} is {}, but {param} is {}{hint}",
                    found.describe(),
                    wanted.describe()
                )));
            }
            if !self.singular(argument, bound) {
                let advice = if header {
                    format!(
                        "{behavior}'s own guard is checked after its includes, so check it with `some` in `when {{ … }} includes {target}(…)`"
                    )
                } else {
                    "check it with `some` in the guard or the `when` condition".to_owned()
                };
                return Err(Error::kind(format!(
                    "{behavior}: argument {position} of {target} needs one value of {sort}; {advice}"
                )));
            }
            crate::numeric::validate_binding(self.model, argument)?;
        }
        Ok(())
    }

    /// Whether an expression reads a name a transition's `let` binds.
    fn reads_transition_binding(&self, expression: &Expr) -> bool {
        let mut names = BTreeSet::new();
        let mut nodes = Nodes::of(&self.model.limits);
        inspect_expression(expression, &mut nodes, 0, &mut names).is_ok()
            && names
                .iter()
                .any(|name| matches!(self.binding(name), Some((_, _, BindingSite::Transition))))
    }
    /// `after(e)` with `after` around each part of `e` that reads no let
    /// name, which keeps its value before the step; `None` for a form it
    /// does not go into.
    fn after_around_bindings(&self, expression: &Expr) -> Option<Expr> {
        if !self.reads_transition_binding(expression) {
            // A field or member name is the same before and after the step,
            // and `x.value` resolves the field only on a bare name.
            if matches!(expression, Expr::Name(name) if self.model.relation(name).is_none()) {
                return Some(expression.clone());
            }
            return Some(Expr::At(Phase::After, Box::new(expression.clone())));
        }
        Some(match expression {
            Expr::Name(_) => expression.clone(),
            Expr::Binary(operator, left, right) => Expr::Binary(
                *operator,
                Box::new(self.after_around_bindings(left)?),
                Box::new(self.after_around_bindings(right)?),
            ),
            Expr::Count(inner) => Expr::Count(Box::new(self.after_around_bindings(inner)?)),
            Expr::Field(receiver, field) => Expr::Field(
                Box::new(self.after_around_bindings(receiver)?),
                field.clone(),
            ),
            Expr::Arith(operator, left, right) => Expr::Arith(
                *operator,
                Box::new(self.after_around_bindings(left)?),
                Box::new(self.after_around_bindings(right)?),
            ),
            _ => return None,
        })
    }
    fn binding(&self, name: &str) -> Option<(&BindingValue, &Cell<usize>, BindingSite)> {
        [
            self.local_bindings,
            self.guard_bindings.map(|scope| (scope, BindingSite::Guard)),
            self.result_bindings
                .map(|scope| (scope, BindingSite::Transition)),
            self.derived_bindings
                .map(|scope| (scope, BindingSite::Derivation)),
        ]
        .into_iter()
        .flatten()
        .find_map(|((values, remaining), site)| Some((values.get(name)?, remaining, site)))
    }

    fn local_values(
        &self,
        definitions: Option<LocalDefinitions>,
        bound: &Bound,
        remaining: &Cell<usize>,
        site: BindingSite,
        current: &Cell<Option<usize>>,
    ) -> Result<BTreeMap<String, BindingValue>, Error> {
        let mut locals = BTreeMap::new();
        if let Some(LocalDefinitions {
            definitions,
            offsets,
            remaining: budget,
        }) = definitions
        {
            remaining.set(budget);
            // An error in a value points at its `let`; the declaration's
            // location is restored after the last one.
            let declaration = current.get();
            for ((name, mut expression), offset) in definitions.into_iter().zip(offsets) {
                current.set(Some(offset));
                let scoped = Checker {
                    local_bindings: Some(((&locals, remaining), site)),
                    ..self.clone()
                };
                scoped.fresh(&name, bound)?;
                scoped.expression(&mut expression, bound, true)?;
                let context = match site {
                    BindingSite::Transition => "transition expression",
                    BindingSite::Guard => "guard expression",
                    BindingSite::Derivation => "derivation",
                    _ => "update expression",
                };
                let nodes = binding_value_nodes(&expression, &self.model.limits, context)?;
                crate::numeric::validate_binding(self.model, &expression)?;
                locals.insert(name, BindingValue { expression, nodes });
            }
            current.set(declaration);
        }
        Ok(locals)
    }

    /// Checks the body of a transition, with the values of `results` in
    /// place of their names (#400).
    fn transition_formula(
        &self,
        formula: &mut Formula,
        definitions: Option<LocalDefinitions>,
        bound: &Bound,
        results: &BTreeMap<String, BindingValue>,
        current: &Cell<Option<usize>>,
    ) -> Result<(), Error> {
        let expansions = Nodes::budget(&self.model.limits);
        let checker = Checker {
            result_bindings: (!results.is_empty()).then_some((results, &expansions)),
            ..self.clone()
        };
        let remaining = Cell::new(0);
        let locals = checker.local_values(
            definitions,
            bound,
            &remaining,
            BindingSite::Transition,
            current,
        )?;
        Checker {
            local_bindings: Some(((&locals, &remaining), BindingSite::Transition)),
            ..checker
        }
        .formula(formula, bound, true)?;
        if !locals.is_empty() || !results.is_empty() {
            fits_formula(formula, &self.model.limits, "transition formula")?;
        }
        Ok(())
    }

    /// The checked `formula` with the result by name (#402), or `None` when
    /// it does not read the result. Checking `source` again with a marked
    /// value shows where the name stands, and checking the outcome has to
    /// give `formula` back. Where it does not, as where `fold` visits a
    /// range the behavior returns, this is `formula` itself.
    fn named_results(
        &self,
        formula: &Formula,
        source: Formula,
        definitions: Option<LocalDefinitions>,
        bound: &Bound,
        results: &BTreeMap<String, BindingValue>,
    ) -> Option<Formula> {
        // One behavior is named, so one result.
        let (name, value) = results.first_key_value()?;
        let marked = walk::marked(&value.expression);
        let Ok(nodes) = binding_value_nodes(&marked, &self.model.limits, "return value") else {
            return Some(formula.clone());
        };
        let marked = BindingValue {
            nodes,
            expression: marked,
        };
        let checker = Checker {
            read_location: None,
            ..self.clone()
        };
        // These checks report nothing.
        let reported = self.operand_error.get();
        let check = |formula: &mut Formula, definitions, results: &_| {
            let current = Cell::new(None);
            let checked =
                checker.transition_formula(formula, definitions, bound, results, &current);
            self.operand_error.set(reported);
            checked.ok()
        };
        let mut named = source;
        let marked = BTreeMap::from([(name.clone(), marked)]);
        if check(&mut named, definitions, &marked).is_none() {
            return Some(formula.clone());
        }
        if !walk::name_marked(&mut named, name) {
            return None;
        }
        let mut expanded = named.clone();
        let same = check(&mut expanded, None, results).is_some() && expanded == *formula;
        Some(if same { named } else { formula.clone() })
    }

    /// Sorts a join may connect: one is a subsort of the other.
    fn compatible(&self, a: &str, b: &str) -> bool {
        self.model.subsort(a, b) || self.model.subsort(b, a) || self.integers(a, b)
    }
    /// Both sorts are integers and one is a range sort (#271): an integer
    /// fits where a range sort is expected, and an update that stores one
    /// outside the range breaks the declaration.
    fn integers(&self, a: &str, b: &str) -> bool {
        self.model.is_integer_sort(a)
            && self.model.is_integer_sort(b)
            && (self.model.range(a).is_some() || self.model.range(b).is_some())
    }
    /// Whether a value of type `value` fits a variable of type `expected`.
    fn fits(&self, value: &Type, expected: &Type) -> bool {
        match (value, expected) {
            (Type::Any, _) => true,
            (Type::Set(a), Type::Set(b)) => self.model.subsort(a, b),
            (Type::Pair(a, b), Type::Pair(c, d)) => {
                self.model.subsort(a, c) && self.model.subsort(b, d)
            }
            _ => false,
        }
    }
    /// Whether an argument fits a parameter: by its type, or as integers
    /// known to be in the range sort of the parameter (#438), as they are
    /// where a row is read. The body is checked again with the argument in
    /// it, so what it reads is known there, too.
    fn fits_argument(&self, argument: &Expr, found: &Type, wanted: &Type, bound: &Bound) -> bool {
        self.fits(found, wanted)
            || matches!((found, wanted), (Type::Set(from), Type::Set(sort))
                if self.integers(from, sort)
                    && self.model.range(sort).is_some()
                    && self.inside(argument, sort, bound))
    }
    /// What an argument has that its parameter never takes: a fixed number
    /// outside the range sort. Like a key (#433), it is refused whatever is
    /// checked around it, unless another call has put it there.
    fn outside(&self, argument: &Expr, wanted: &Type, fits: bool, bound: &Bound) -> Option<String> {
        let Type::Set(sort) = wanted else {
            return None;
        };
        if fits && !self.as_written() {
            return None;
        }
        let (low, high) = self.model.range_bounds(sort)?;
        let mut numbers = Vec::new();
        self.written_numbers(argument, bound, &mut numbers);
        let number = numbers.into_iter().find_map(|(first, last)| {
            if first < low || first > high {
                Some(first)
            } else {
                (last > high).then_some(high + 1)
            }
        })?;
        Some(format!(
            "has {number}, which is outside entity {sort} = {low}..{high}"
        ))
    }
    fn fits_storage(&self, value: &Type, expected: &Type) -> bool {
        self.fits(value, expected)
            || match (value, expected) {
                (Type::Set(a), Type::Set(b)) => a == INT && b == NAT || self.integers(a, b),
                (Type::Pair(a, b), Type::Pair(c, d)) => {
                    (self.model.subsort(a, c) || self.integers(a, c))
                        && (self.model.subsort(b, d) || b == INT && d == NAT || self.integers(b, d))
                }
                _ => false,
            }
    }
    fn shape(shape: &Shape) -> Type {
        match shape {
            Shape::Unary { sig, .. } => Type::Set(sig.clone()),
            Shape::Binary { from, to, .. } => Type::Pair(from.clone(), to.clone()),
        }
    }
    /// Both sides of a set operation or comparison have one type, up to
    /// the sum sorts both belong to (plan 0100).
    fn same(&self, left: Type, right: Type, what: &str) -> Result<Type, Error> {
        let wrapped = self.wrapped_number(&left, &right);
        Self::combine_types(left, right, what, |a, b| self.model.join_sorts(a, b)).map_err(|error| {
            match wrapped {
                Some((data, base)) => Error::kind(format!(
                    "{}: {data} wraps {base}, so read its number as x.value, or make one with {data}(n)",
                    error.message
                )),
                None => error,
            }
        })
    }
    /// The number a `data` wraps (`Int` or `Nat`), if it wraps one.
    fn wrapped_base(&self, sort: &str) -> Option<String> {
        self.model
            .records
            .iter()
            .find_map(|record| match record.fields.as_slice() {
                [(field, base)]
                    if record.name == sort
                        && record.data == Some(DataKind::Newtype)
                        && field == "value"
                        && matches!(base.as_str(), "Int" | "Nat") =>
                {
                    Some(base.clone())
                }
                _ => None,
            })
    }
    /// A `data` that wraps a number on one side and a number on the other:
    /// readers compare `claim.paid = 2` and need `.value` (plan 0172).
    fn wrapped_number(&self, left: &Type, right: &Type) -> Option<(String, String)> {
        let (Type::Set(a), Type::Set(b)) = (left, right) else {
            return None;
        };
        let number = |sort: &str| matches!(sort, "Int" | "Nat");
        let wrapper = |sort: &str| self.wrapped_base(sort).map(|base| (sort.to_owned(), base));
        if number(b) {
            wrapper(a)
        } else if number(a) {
            wrapper(b)
        } else {
            None
        }
    }

    fn intersection(&self, left: Type, right: Type) -> Result<Type, Error> {
        Self::combine_types(left, right, "set operation", |a, b| {
            if self.model.subsort(a, b) {
                Some(a.to_owned())
            } else if self.model.subsort(b, a) {
                Some(b.to_owned())
            } else {
                self.model.join_sorts(a, b)
            }
        })
    }

    fn combine_types(
        left: Type,
        right: Type,
        what: &str,
        sort: impl Fn(&str, &str) -> Option<String>,
    ) -> Result<Type, Error> {
        let combined = match (&left, &right) {
            (Type::Any, _) => return Ok(right),
            (_, Type::Any) => return Ok(left),
            (Type::Set(a), Type::Set(b)) => sort(a, b).map(Type::Set),
            (Type::Pair(a, b), Type::Pair(c, d)) => sort(a, c)
                .zip(sort(b, d))
                .map(|(from, to)| Type::Pair(from, to)),
            _ => return Err(Error::kind(format!("{what} of different arities"))),
        };
        combined.ok_or_else(|| {
            Error::kind(format!(
                "{what} of different sorts: {} and {}",
                left.describe(),
                right.describe()
            ))
        })
    }
    /// The shape of a relation, or of the result `a.r` of an included
    /// behavior (#404).
    fn declared_shape(&self, name: &str) -> Option<&Shape> {
        match name.split_once('.') {
            Some((behavior, _)) => self.returned_by(behavior).map(|result| &result.shape),
            None => self.model.relation(name).map(|relation| &relation.shape),
        }
    }
    fn returned_by(&self, behavior: &str) -> Option<&ActionResult> {
        let action = (self.model.actions.iter()).find(|action| action.name == behavior)?;
        action.result.as_ref()
    }
    /// The one name `a.r` for `left.right`, if it reads the result of the
    /// behavior `a` (#404).
    fn included_result(
        &self,
        left: &Expr,
        right: &Expr,
        bound: &Bound,
    ) -> Result<Option<String>, Error> {
        let (read, primed) = match right {
            Expr::At(Phase::After, read) => (read.as_ref(), true),
            read => (read, false),
        };
        let (Expr::Name(behavior), Expr::Name(read)) = (left, read) else {
            return Ok(None);
        };
        // A parameter or a binder may have the name of a behavior.
        if bound.contains_key(behavior) || self.binding(behavior).is_some() {
            return Ok(None);
        }
        let result = self.returned_by(behavior).map(|result| &result.name);
        let Some(reading) = self.readings.and_then(|readings| readings.get(behavior)) else {
            return match result {
                Some(result) if result == read => Err(Error::kind(format!(
                    "{behavior}.{read} is what {behavior} returns: the update and return of a behavior that includes {behavior} read it, and a transition on {behavior} reads it as {read}"
                ))),
                _ => Ok(None),
            };
        };
        let problem = match (result, reading) {
            (None, _) => format!(
                "{behavior} returns nothing; declare it after the parameters: behavior {behavior}(…) -> {read}: Type"
            ),
            (Some(result), _) if result != read => {
                format!("{behavior} returns {result}, not {read}")
            }
            _ if primed => {
                format!("{behavior}.{read} is one value of the step; read it without '")
            }
            (_, includes::Reading::Several) => format!(
                "{behavior} is included more than once, so {behavior}.{read} may be the result of either"
            ),
            (_, includes::Reading::Alternative) => format!(
                "{behavior}.{read}: an alternative includes {behavior}, and all alternatives share the update and the return after them; read it in the update or the return of the alternative: includes {behavior}(…) {{ return {behavior}.{read} }}"
            ),
            (_, includes::Reading::Another) => {
                format!("{behavior}.{read}: another alternative includes {behavior}, not this one")
            }
            (_, includes::Reading::One) => return Ok(Some(format!("{behavior}.{read}"))),
        };
        Err(Error::kind(problem))
    }
    /// Whether an expression has exactly one element under the checked guards.
    fn singular(&self, expression: &Expr, bound: &Bound) -> bool {
        if includes::holds(&self.singletons, expression) {
            return true;
        }
        match expression {
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Choose(..) => true,
            Expr::Fold(fold) => fold.carries_rows().is_none(),
            Expr::Extremum(_, set) => self.known_nonempty(set, bound),
            Expr::Binary(SetOp::Difference, ..) => self
                .extreme_of(expression)
                .is_some_and(|set| self.known_nonempty(set, bound)),
            Expr::At(phase, expr) => self.state_checker(*phase).singular(expr, bound),
            Expr::If(condition, yes, no) => {
                let mut branch = self.clone();
                branch.assume(condition, bound);
                branch.singular(yes, bound) && self.otherwise(condition, bound).singular(no, bound)
            }
            Expr::Sequence(_, items) => items.iter().all(|item| self.singular(item, bound)),
            Expr::Append(left, right) | Expr::Take(left, right) | Expr::RemoveAt(left, right) => {
                self.singular(left, bound) && self.singular(right, bound)
            }
            Expr::Tail(value) | Expr::Length(value) | Expr::RemoveAll(value, _) => {
                self.singular(value, bound)
            }
            Expr::Variant(_, value) => value.as_ref().is_none_or(|v| self.singular(v, bound)),
            Expr::Name(name) => {
                bound.contains_key(name)
                    || self.model.member(name).is_some()
                    || matches!(
                        self.declared_shape(name),
                        Some(Shape::Unary {
                            mult: Mult::One,
                            ..
                        })
                    )
            }
            Expr::Record(_, values) => values.iter().all(|value| self.singular(value, bound)),
            Expr::Field(receiver, _) => self.singular(receiver, bound),
            Expr::Binary(SetOp::Join, key, relation) => {
                self.singular(key, bound) && self.one_row(key, relation, bound)
            }
            _ => false,
        }
    }
    /// Whether the relation is known to hold exactly one value for the key
    /// `key`, which is one value (#387).
    fn one_row(&self, key: &Expr, relation: &Expr, bound: &Bound) -> bool {
        let rows = self.rows(relation, bound);
        rows.lone && self.key_covered(&rows, key, bound)
    }
    /// Whether the relation holds a value for the key `key`: every value the
    /// key may have has a row (#387, #390).
    fn key_covered(&self, rows: &Rows, key: &Expr, bound: &Bound) -> bool {
        (rows.every.as_deref()).is_some_and(|every| self.inside(key, every, bound))
    }
    /// What a relation is not known to hold as a `from -> mult`, and the
    /// multiplicity it is known to have.
    fn lacking(
        &self,
        relation: &Expr,
        from: &str,
        mult: Mult,
        bound: &Bound,
    ) -> Option<(String, Mult)> {
        let rows = self.rows(relation, bound);
        let missing = matches!(mult, Mult::One | Mult::Some) && !self.covers(&rows, from);
        let several = matches!(mult, Mult::One | Mult::Lone) && !rows.lone;
        let shown = match (missing, several) {
            (false, false) => return None,
            (true, true) => format!("a value for every {from} and at most one"),
            (true, false) => format!("a value for every {from}"),
            (false, true) => format!("at most one value for each {from}"),
        };
        Some((shown, if several { Mult::Set } else { Mult::Lone }))
    }
    fn covers(&self, rows: &Rows, sort: &str) -> bool {
        (rows.every.as_deref()).is_some_and(|every| self.model.subsort(sort, every))
    }
    /// Whether every value of `set` is known to be one of `sort`: by its
    /// sort, by fixed integers within a range sort, or by a condition
    /// `set in domain` around it, which `lies_in` records.
    fn inside(&self, set: &Expr, sort: &str, bound: &Bound) -> bool {
        // A field may be given an integer outside its range sort.
        if let Expr::Record(name, values) = set {
            return name == sort
                && self.model.record(name).is_some_and(|record| {
                    (record.fields.iter().zip(values))
                        .all(|((_, field), value)| self.inside(value, field, bound))
                });
        }
        // A branch is chosen where the condition says so (#440).
        if let Expr::If(condition, yes, no) = set {
            let mut branch = self.clone();
            branch.assume(condition, bound);
            if branch.inside(yes, sort, bound)
                && self.otherwise(condition, bound).inside(no, sort, bound)
            {
                return true;
            }
        }
        // Neither does the sort of a set say that of a record built in it.
        let parts: &[&Expr] = match set {
            Expr::If(_, yes, no) | Expr::Binary(SetOp::Union | SetOp::SetUnion, yes, no) => {
                &[yes, no]
            }
            Expr::Binary(SetOp::Difference | SetOp::SetDifference, left, _)
            | Expr::Select(_, _, Some(left), _)
            | Expr::Extremum(_, left)
            | Expr::Choose(_, _, left) => &[left],
            _ => &[],
        };
        if !parts.is_empty() && parts.iter().all(|part| self.inside(part, sort, bound)) {
            return true;
        }
        if (parts.is_empty() || self.model.record(sort).is_none())
            && self
                .sort_of(set, bound)
                .is_some_and(|found| self.within(&found, sort))
        {
            return true;
        }
        let part = match set {
            Expr::Range(low, high) => self.model.range(sort).is_some_and(|range| {
                (**low == range.low && **high == range.high)
                    || self.fixed_inside(low, sort, bound) && self.fixed_inside(high, sort, bound)
            }),
            Expr::Binary(SetOp::Intersection, left, right) => {
                self.inside(left, sort, bound) || self.inside(right, sort, bound)
            }
            Expr::Literal(_) | Expr::Arith(..) | Expr::Name(_) => {
                self.fixed_inside(set, sort, bound)
            }
            Expr::Keys(relation) if self.model.range(sort).is_some() => {
                self.every_key(relation, bound, &mut |checker, keys| match keys {
                    RowKeys::Of(from) => self.within(&from, sort),
                    RowKeys::In(keys) => checker.inside(keys, sort, bound),
                })
            }
            _ => false,
        };
        part || self.singletons.iter().any(|known| {
            matches!(known, Expr::Binary(SetOp::Intersection, value, domain)
                if includes::holds(std::slice::from_ref(value), set)
                    && self.inside(domain, sort, bound))
        })
    }
    /// The sort of which each atom is a key with a value, when that of one
    /// side is known to be: the wider one.
    fn either(&self, left: Option<String>, right: Option<String>) -> Option<String> {
        match (left, right) {
            (Some(left), Some(right)) if self.within(&left, &right) => Some(right),
            (left, right) => left.or(right),
        }
    }
    /// Whether every atom of `sort` is one of `other`: by the sorts, or by
    /// the ends of two range sorts that are fixed (#437).
    fn within(&self, sort: &str, other: &str) -> bool {
        self.model.subsort(sort, other)
            || (self
                .model
                .range_bounds(sort)
                .zip(self.model.range_bounds(other)))
            .is_some_and(|((low, high), (first, last))| first <= low && high <= last)
    }
    /// Whether the key of every row of a relation is known to be as `holds`
    /// says of the keys that its parts give their rows (#435). The type of a
    /// relation does not say it: a pair `1 -> e` has an integer for its key,
    /// and so does a union of relations with different range sorts.
    fn every_key<'e>(
        &self,
        relation: &'e Expr,
        bound: &Bound,
        holds: &mut dyn FnMut(&Checker, RowKeys<'e>) -> bool,
    ) -> bool {
        match relation {
            Expr::None => true,
            Expr::Name(name)
                if let Some(Shape::Binary { from, .. }) = (self.relation_params)
                    .and_then(|params| params.get(name))
                    .or_else(|| self.declared_shape(name)) =>
            {
                holds(self, RowKeys::Of(from.clone()))
            }
            Expr::Fold(fold) if let Some(Shape::Binary { from, .. }) = fold.carries_rows() => {
                holds(self, RowKeys::Of(from.clone()))
            }
            Expr::At(phase, inner) => (self.state_checker(*phase)).every_key(inner, bound, holds),
            Expr::Closure(edges) => self.every_key(edges, bound, holds),
            // These keep some rows of the left relation. A join that is a
            // relation has one on its left.
            Expr::Binary(
                SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys | SetOp::Join,
                left,
                _,
            ) => self.every_key(left, bound, holds),
            // Both sides are asked, whatever the first says: `holds` also
            // notes the sorts it sees.
            Expr::Binary(SetOp::Intersection, left, right) => {
                self.every_key(left, bound, holds) | self.every_key(right, bound, holds)
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion | SetOp::Override, left, right)
            | Expr::If(_, left, right) => {
                self.every_key(left, bound, holds) & self.every_key(right, bound, holds)
            }
            Expr::Binary(SetOp::Product, keys, _) | Expr::Map(_, _, keys, _) => {
                holds(self, RowKeys::In(keys))
            }
            _ => match self.type_of(relation, bound) {
                Some(Type::Pair(from, _)) => holds(self, RowKeys::Of(from)),
                _ => false,
            },
        }
    }
    /// Whether what is checked stands in the source as it is: a call puts
    /// its arguments in the body of a derive, and a config its values.
    fn as_written(&self) -> bool {
        self.written && self.expanded_binders.is_none()
    }
    /// Refuses a key fixed to a number (#439) outside the range sort that the
    /// keys of `relation` have by their type `from` (#433) or by how the
    /// relation is built (#435, #437): the row it reads or removes is never
    /// there. A number that a call puts in a derive is not written as a key.
    /// Nor is a key looked at again with the ends that a config pins:
    /// another config may have its row.
    fn check_written_keys(
        &self,
        key: &Expr,
        relation: &Expr,
        from: &str,
        bound: &Bound,
    ) -> Result<(), Error> {
        if !self.as_written() {
            return Ok(());
        }
        self.written_keys(key, from, bound)?;
        let mut keys = Vec::new();
        if self.model.is_integer_sort(from) {
            self.written_numbers(key, bound, &mut keys);
        }
        for (first, last) in keys {
            let mut parts = self.keys_lacking(relation, first, bound);
            // Going up from `first`, a number that has no row after one that
            // may have it comes just after the last number of a part (#436).
            let ranges = (self.model.ranges.iter())
                .filter_map(|range| Some(self.model.range_bounds(&range.name)?.1));
            let ends: BTreeSet<i64> = (parts.numbers.iter().map(|(_, end)| *end).chain(ranges))
                .filter(|end| (first..last).contains(end))
                .collect();
            let mut number = first;
            for end in ends {
                if parts.missing && !parts.sorts.is_empty() {
                    break;
                }
                number = end + 1;
                parts = self.keys_lacking(relation, number, bound);
            }
            if parts.missing && !parts.sorts.is_empty() {
                return Err(self.no_such_key(number, &parts));
            }
        }
        Ok(())
    }
    /// Whether no row of a relation has the number for its key, and what the
    /// parts of the relation say of it (#436).
    fn keys_lacking(&self, relation: &Expr, number: i64, bound: &Bound) -> Lacking {
        let excludes = |sort: &str| {
            (self.model.range_bounds(sort))
                .is_some_and(|(low, high)| !(low..=high).contains(&number))
        };
        let mut sorts: Vec<String> = Vec::new();
        let mut numbers = Vec::new();
        let missing = self.every_key(relation, bound, &mut |checker, keys| {
            let (sort, missing) = match keys {
                RowKeys::Of(from) => {
                    let missing = excludes(&from);
                    (Some(from), missing)
                }
                RowKeys::In(keys) => (
                    checker.sort_of(keys, bound),
                    checker.lacks(keys, number, bound, &mut numbers),
                ),
            };
            if let Some(sort) = sort
                && excludes(&sort)
                && !sorts.contains(&sort)
            {
                sorts.push(sort);
            }
            missing
        });
        Lacking {
            missing,
            sorts,
            numbers,
        }
    }
    /// Whether a set is known not to hold a number: by the fixed numbers in
    /// it, which it adds to `numbers`, or by a range sort it lies in.
    fn lacks(&self, set: &Expr, number: i64, bound: &Bound, numbers: &mut Vec<(i64, i64)>) -> bool {
        if let Some(value) = self.fixed(set, bound) {
            numbers.push((value, value));
            return value != number;
        }
        match set {
            Expr::None => true,
            Expr::Range(low, high)
                if let Some((first, last)) =
                    self.fixed(low, bound).zip(self.fixed(high, bound)) =>
            {
                numbers.push((first, last));
                !(first..=last).contains(&number)
            }
            Expr::If(_, left, right)
            | Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                self.lacks(left, number, bound, numbers) & self.lacks(right, number, bound, numbers)
            }
            _ => self.model.ranges.iter().any(|range| {
                (self.model.range_bounds(&range.name))
                    .is_some_and(|(low, high)| !(low..=high).contains(&number))
                    && self.inside(set, &range.name, bound)
            }),
        }
    }
    /// Refuses the numbers written in a key that are outside a range sort.
    fn written_keys(&self, key: &Expr, sort: &str, bound: &Bound) -> Result<(), Error> {
        if let Expr::Record(name, values) = key
            && let Some(record) = self.model.record(name)
        {
            for ((field, sort), value) in record.fields.iter().zip(values) {
                self.written_keys(value, sort, bound)
                    .map_err(|error| match value {
                        Expr::Record(..) => error,
                        _ => Error::kind(format!("{field}: {}", error.message)),
                    })?;
            }
            return Ok(());
        }
        if let Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) = key {
            self.written_keys(left, sort, bound)?;
            return self.written_keys(right, sort, bound);
        }
        let Some((low, high)) = self.model.range_bounds(sort) else {
            return Ok(());
        };
        let mut numbers = Vec::new();
        self.written_numbers(key, bound, &mut numbers);
        let outside = (numbers.into_iter())
            .flat_map(|(first, last)| [first, last])
            .find(|number| !(low..=high).contains(number));
        match outside {
            Some(number) => Err(self.no_such_key(
                number,
                &Lacking {
                    missing: true,
                    sorts: vec![sort.to_owned()],
                    numbers: Vec::new(),
                },
            )),
            None => Ok(()),
        }
    }
    /// The fixed numbers in a set of integers, each as the ends of a range.
    fn written_numbers(&self, set: &Expr, bound: &Bound, numbers: &mut Vec<(i64, i64)>) {
        match set {
            Expr::Range(low, high) => {
                if let Some((first, last)) = self.fixed(low, bound).zip(self.fixed(high, bound))
                    && first <= last
                {
                    numbers.push((first, last));
                }
            }
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                self.written_numbers(left, bound, numbers);
                self.written_numbers(right, bound, numbers);
            }
            _ => numbers.extend(self.fixed(set, bound).map(|value| (value, value))),
        }
    }
    /// Why no row has a number for its key: it is outside the range sorts of
    /// the relations that give the rows, and is none of the numbers that
    /// pairs add to them.
    fn no_such_key(&self, number: i64, parts: &Lacking) -> Error {
        let ranges: Vec<(&String, i64, i64)> = (parts.sorts.iter())
            .filter_map(|sort| {
                let (low, high) = self.model.range_bounds(sort)?;
                Some((sort, low, high))
            })
            .collect();
        let outside: Vec<String> = (ranges.iter())
            .map(|(sort, low, high)| format!("entity {sort} = {low}..{high}"))
            .collect();
        // Single numbers first; one within a range sort says nothing more.
        let added: BTreeSet<(bool, i64, i64)> = (parts.numbers.iter())
            .filter(|(first, last)| first <= last && !(first..=last).contains(&&number))
            .filter(|(first, last)| {
                !(ranges.iter()).any(|(_, low, high)| low <= first && last <= high)
            })
            .map(|(first, last)| (first != last, *first, *last))
            .collect();
        let mut added: Vec<String> = (added.into_iter())
            .map(|(range, first, last)| match range {
                true => format!("in {first}..{last}"),
                false => first.to_string(),
            })
            .collect();
        if added.len() > 5 {
            added.truncate(4);
            added.push("another added key".into());
        }
        let added = match added.split_last() {
            Some((last, [])) => format!(" and is not {last}"),
            Some((last, others)) => format!(" and is not {} or {last}", others.join(", ")),
            None => String::new(),
        };
        Error::kind(format!(
            "{number} is outside {}{added}, so no row has this key",
            outside.join(" and ")
        ))
    }
    /// Whether an integer fixed before any state is one of a range sort.
    fn fixed_inside(&self, value: &Expr, sort: &str, bound: &Bound) -> bool {
        (self.fixed(value, bound).zip(self.model.range_bounds(sort)))
            .is_some_and(|(value, (low, high))| low <= value && value <= high)
    }
    /// The integer that a checked expression is before any state (#439): a
    /// number, or arithmetic on numbers, derives and rels that a fact pins.
    /// `None` with a bound variable in it, or a rel that only a config pins.
    fn fixed(&self, value: &Expr, bound: &Bound) -> Option<i64> {
        match value {
            Expr::Literal(value) => Some(*value),
            Expr::Arith(operator, left, right) => {
                operator.apply(self.fixed(left, bound)?, self.fixed(right, bound)?)
            }
            Expr::Name(name) if !bound.contains_key(name) => self.model.divisor(value),
            _ => None,
        }
    }
    /// The sort of a checked expression that holds atoms or values, with
    /// every name in it resolved.
    fn sort_of(&self, expression: &Expr, bound: &Bound) -> Option<String> {
        // Names and reads of relations answer without checking the keys in
        // them once more at each level.
        let target = |name: &str| {
            let relation = self.model.relation(name)?;
            Some(match &relation.shape {
                Shape::Unary { sig, .. } => (None, sig.clone()),
                Shape::Binary { from, to, .. } => (Some(from), to.clone()),
            })
        };
        match expression {
            Expr::Name(name) if let Some(sort) = bound.get(name) => return Some(sort.clone()),
            Expr::Name(name) if let Some((None, sort)) = target(name) => return Some(sort),
            Expr::Binary(SetOp::Join, _, relation)
                if let Expr::Name(name) = relation.as_ref()
                    && let Some((Some(_), sort)) = target(name) =>
            {
                return Some(sort);
            }
            _ => {}
        }
        match self.type_of(expression, bound) {
            Some(Type::Set(sort)) => Some(sort),
            _ => None,
        }
    }
    /// The type of a checked expression, with every name in it resolved.
    fn type_of(&self, expression: &Expr, bound: &Bound) -> Option<Type> {
        let resolved = Checker {
            local_bindings: None,
            guard_bindings: None,
            result_bindings: None,
            derived_bindings: None,
            read_location: None,
            expanded_binders: Some(BTreeMap::new()),
            ..self.clone()
        };
        (resolved.expression(&mut expression.clone(), bound, true)).ok()
    }
    /// Records that one value lies in a set, as the one value of their
    /// intersection.
    fn lies_in(&mut self, value: &Expr, domain: &Expr) {
        self.singletons.push(Expr::Binary(
            SetOp::Intersection,
            Box::new(value.clone()),
            Box::new(domain.clone()),
        ));
    }
    /// Why a value that is at most one may be missing, and what to do.
    fn may_be_empty(&self, expression: &Expr, bound: &Bound) -> String {
        let advice = "Check presence with `some` before using it";
        if let Expr::Binary(SetOp::Join, key, relation) = expression
            && self.singular(key, bound)
            && let Some(every) = self.rows(relation, bound).every
        {
            return format!(
                "This value may be empty, because the key may be outside {every}. {advice}"
            );
        }
        format!("This value may be empty. {advice}")
    }
    /// Whether a set is known to hold some value, and to hold no more than
    /// one. A relation built in several steps asks once at each.
    fn values(&self, set: &Expr, bound: &Bound) -> (bool, bool) {
        match set {
            Expr::None => (false, true),
            Expr::If(condition, yes, no) if !includes::holds(&self.singletons, set) => {
                let mut branch = self.clone();
                branch.assume(condition, bound);
                let yes = branch.values(yes, bound);
                let no = self.otherwise(condition, bound).values(no, bound);
                (yes.0 && no.0, yes.1 && no.1)
            }
            Expr::Binary(SetOp::Join, key, relation)
                if !matches!(relation.as_ref(), Expr::Name(_))
                    && !includes::holds(&self.singletons, set) =>
            {
                if !self.singular(key, bound) {
                    return (false, false);
                }
                let rows = self.rows(relation, bound);
                (self.key_covered(&rows, key, bound), rows.lone)
            }
            _ if self.singular(set, bound) => (true, true),
            _ => (
                self.known_nonempty(set, bound),
                self.at_most_one(set, bound),
            ),
        }
    }
    /// How many values a relation is known to hold for a key (#387), so that
    /// a relation built from others keeps their multiplicity.
    fn rows(&self, relation: &Expr, bound: &Bound) -> Rows {
        let unknown = Rows {
            every: None,
            lone: false,
        };
        let declared = |shape: &Shape| match shape {
            Shape::Binary { from, mult, .. } => Rows {
                every: matches!(mult, Mult::One | Mult::Some).then(|| from.clone()),
                lone: matches!(mult, Mult::One | Mult::Lone),
            },
            Shape::Unary { .. } => Rows {
                every: None,
                lone: false,
            },
        };
        // A sort by its name stands for all of its values.
        let whole = |keys: &Expr| match keys {
            Expr::Name(name)
                if !bound.contains_key(name)
                    && (self.sigs.contains(name.as_str()) || self.model.is_finite_record(name)) =>
            {
                Some(name.clone())
            }
            _ => None,
        };
        match relation {
            Expr::None => Rows {
                every: None,
                lone: true,
            },
            Expr::Name(name) => (self.relation_params.and_then(|params| params.get(name)))
                .or_else(|| self.model.relation(name).map(|relation| &relation.shape))
                .map_or(unknown, declared),
            Expr::Fold(fold) => fold.carries_rows().map_or(unknown, declared),
            Expr::At(phase, inner) => self.state_checker(*phase).rows(inner, bound),
            Expr::If(condition, yes, no) => {
                let mut branch = self.clone();
                branch.assume(condition, bound);
                let yes = branch.rows(yes, bound);
                let no = self.otherwise(condition, bound).rows(no, bound);
                Rows {
                    lone: yes.lone && no.lone,
                    every: match (yes.every, no.every) {
                        (Some(a), Some(b)) if self.within(&a, &b) => Some(a),
                        (Some(a), Some(b)) if self.within(&b, &a) => Some(b),
                        _ => None,
                    },
                }
            }
            Expr::Map(variable, sort, keys, body) => {
                let mut inner = bound.clone();
                inner.insert(variable.clone(), sort.clone());
                let (some, lone) = self.values(body, &inner);
                Rows {
                    every: whole(keys).filter(|_| some),
                    lone,
                }
            }
            Expr::Binary(operator, left, right) => match operator {
                SetOp::Product => {
                    let (some, lone) = self.values(right, bound);
                    Rows {
                        every: whole(left).filter(|_| some),
                        lone,
                    }
                }
                // The rows of a key the right side has replace the left's.
                SetOp::Override => {
                    let (left, right) = (self.rows(left, bound), self.rows(right, bound));
                    Rows {
                        every: self.either(left.every, right.every),
                        lone: left.lone && right.lone,
                    }
                }
                SetOp::WithoutKeys | SetOp::Difference | SetOp::SetDifference => Rows {
                    every: None,
                    ..self.rows(left, bound)
                },
                SetOp::Intersection => Rows {
                    every: None,
                    lone: self.rows(left, bound).lone || self.rows(right, bound).lone,
                },
                SetOp::Union | SetOp::SetUnion => {
                    // `withoutKeys(r, k) + k -> e` replaces the rows of `k`.
                    if let Expr::Binary(SetOp::WithoutKeys, base, removed) = left.as_ref()
                        && let Expr::Binary(SetOp::Product, keys, value) = right.as_ref()
                        && removed == keys
                    {
                        let base = self.rows(base, bound);
                        let (some, lone) = self.values(value, bound);
                        return Rows {
                            every: base.every.filter(|_| some),
                            lone: base.lone && lone,
                        };
                    }
                    let (left, right) = (self.rows(left, bound), self.rows(right, bound));
                    Rows {
                        every: self.either(left.every, right.every),
                        lone: false,
                    }
                }
                _ => unknown,
            },
            _ => unknown,
        }
    }
    /// Whether `expression` holds at least one value: one value, a set a
    /// guard showed nonempty (`assume`), or a union with such a side, as
    /// the set literal `{a, b}` is (#267).
    fn known_nonempty(&self, expression: &Expr, bound: &Bound) -> bool {
        let assumed = || {
            let shown = |value: &Expr| includes::holds(&self.singletons, value);
            shown(expression) || shown(&Expr::Extremum(Extremum::Max, Box::new(expression.clone())))
        };
        // Not through `singular`, which would prove the arms once more: a
        // singular arm is nonempty, so the arms alone decide, and nested
        // conditionals would otherwise double the work at each level.
        if let Expr::If(condition, yes, no) = expression {
            let mut branch = self.clone();
            branch.assume(condition, bound);
            return assumed()
                || (branch.known_nonempty(yes, bound)
                    && self.otherwise(condition, bound).known_nonempty(no, bound));
        }
        self.singular(expression, bound)
            || assumed()
            || match expression {
                Expr::At(phase, inner) => self.state_checker(*phase).known_nonempty(inner, bound),
                Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                    self.known_nonempty(left, bound) || self.known_nonempty(right, bound)
                }
                Expr::Binary(SetOp::Join, key, relation) => {
                    // One key of a set with a value is enough (#388):
                    // `max(Unit.rank)` over a whole `Unit`.
                    self.known_nonempty(key, bound)
                        && self.key_covered(&self.rows(relation, bound), key, bound)
                }
                Expr::Name(name) => {
                    !bound.contains_key(name)
                        && self.sigs.contains(name.as_str())
                        && self.model.sort_nonempty(name)
                }
                _ => false,
            }
    }
    fn state_checker(&self, phase: Phase) -> Self {
        let singletons = self
            .singletons
            .iter()
            .filter_map(|value| match (phase, value) {
                (Phase::After, Expr::At(Phase::After, inner)) => Some(inner.as_ref().clone()),
                (Phase::Before, Expr::At(Phase::After, _)) | (Phase::After, _) => None,
                (Phase::Before, value) => Some(value.clone()),
            })
            .collect();
        Self {
            transition: false,
            singletons,
            ruled_out: Vec::new(),
            expanded_binders: self.expanded_binders.clone(),
            ..*self
        }
    }

    fn at_most_one(&self, expression: &Expr, bound: &Bound) -> bool {
        match expression {
            Expr::At(phase, expr) => self.state_checker(*phase).at_most_one(expr, bound),
            Expr::Field(receiver, _) => self.values(receiver, bound).1,
            Expr::Name(name) => matches!(
                self.declared_shape(name),
                Some(Shape::Unary {
                    mult: Mult::Lone,
                    ..
                })
            ),
            Expr::Binary(SetOp::Join, key, relation) => {
                self.singular(key, bound) && self.rows(relation, bound).lone
            }
            Expr::Index(..) | Expr::Extremum(..) | Expr::Choose(..) => true,
            Expr::Binary(SetOp::Difference, ..) => self.extreme_of(expression).is_some(),
            _ => false,
        }
    }

    fn assume(&mut self, formula: &Formula, bound: &Bound) {
        match formula {
            Formula::And(parts) => {
                for part in parts {
                    self.assume(part, bound);
                }
            }
            Formula::Mult(Mult::Some, expression) => self.nonempty(expression, bound),
            Formula::Mult(Mult::One, expression) => {
                self.singletons.push(expression.clone());
            }
            Formula::Compare(Compare::In, value, domain) if self.singular(value, bound) => {
                self.lies_in(value, domain);
            }
            // A value of the case has its payload (#396).
            Formula::HasTag(value, tag) => self.has_case(value, tag),
            _ => {}
        }
    }
    fn has_case(&mut self, value: &Expr, tag: &str) {
        if self
            .model
            .case(tag)
            .is_some_and(|(_, case)| case.payload.is_some())
        {
            self.singletons
                .push(Expr::Payload(Box::new(value.clone()), tag.to_owned()));
        }
    }
    /// `value` is not of the case `tag`. Once one case is left, `value` is
    /// of that case. With none left the place is not reached, as the last
    /// arm of a match inside an arm that already excluded its case, and
    /// every payload may be read there.
    fn rule_out(&mut self, value: &Expr, tag: &str) {
        self.ruled_out.push((value.clone(), tag.to_owned()));
        let Some((variant, _)) = self.model.case(tag) else {
            return;
        };
        let left: Vec<&str> = variant
            .cases
            .iter()
            .map(|case| case.tag.as_str())
            .filter(|case| {
                !self
                    .ruled_out
                    .iter()
                    .any(|(other, tag)| other == value && tag == case)
            })
            .collect();
        match left.as_slice() {
            [case] => self.has_case(value, case),
            [] => {
                for case in &variant.cases {
                    self.has_case(value, &case.tag);
                }
            }
            _ => {}
        }
    }
    /// What holds where `condition` is false: the else branch of
    /// `if { no S } then … else max(S)` has a nonempty `S` (#267).
    fn otherwise(&self, condition: &Formula, bound: &Bound) -> Self {
        let mut branch = self.clone();
        let condition = match condition {
            Formula::And(parts) if parts.len() == 1 => &parts[0],
            condition => condition,
        };
        if let Formula::Empty(expression) = condition {
            branch.nonempty(expression, bound);
        }
        let mut alternatives = vec![condition];
        while let Some(alternative) = alternatives.pop() {
            match alternative {
                Formula::Or(left, right) => alternatives.extend([&**left, &**right]),
                Formula::HasTag(value, tag) => branch.rule_out(value, tag),
                _ => {}
            }
        }
        branch
    }
    /// `expression` is known nonempty: one value when it holds at most
    /// one, and its `max` and `min` are one integer each (#267). A
    /// nonempty `max(S)` or `min(S)` has a nonempty `S`.
    fn nonempty(&mut self, expression: &Expr, bound: &Bound) {
        // As `result` asks for a `lone` result, which stands in the place of
        // its value once includes are expanded (#404).
        if self.at_most_one(expression, bound) || self.values(expression, bound).1 {
            self.singletons.push(expression.clone());
        }
        if let Expr::Extremum(_, set) = expression {
            self.nonempty(set, bound);
        } else if let Some(set) = self.extreme_of(expression) {
            self.nonempty(set, bound);
        }
        for extremum in [Extremum::Max, Extremum::Min] {
            // `max(x')` and `after(max(x))` name the same value.
            if let Expr::At(Phase::After, inner) = expression {
                self.singletons.push(Expr::At(
                    Phase::After,
                    Box::new(Expr::Extremum(extremum, inner.clone())),
                ));
            }
            self.singletons
                .push(Expr::Extremum(extremum, Box::new(expression.clone())));
        }
    }

    /// What the guards of an included behavior show holds after it (#412).
    /// `conditions` are those of each behavior; gives those it adds.
    fn include_guards(
        &mut self,
        include: &Include,
        conditions: &BTreeMap<String, Vec<Formula>>,
        bound: &Bound,
    ) -> Vec<Formula> {
        let target = (self.model.actions.iter()).find(|action| action.name == include.behavior);
        let Some(target) = target else {
            return Vec::new();
        };
        let Some(conditions) = (conditions.get(&target.name))
            .filter(|_| target.params.len() == include.arguments.len())
        else {
            return Vec::new();
        };
        let mut conditions = includes::conditions(target, include, conditions, &self.model.limits);
        for condition in &mut conditions {
            // The guards before this one may show what `choose` reads.
            walk::formula_expressions(condition, &mut |expression| {
                if let Expr::Choose(_, nonempty, set) = expression {
                    *nonempty |= self.known_nonempty(set, bound);
                }
                true
            });
            self.assume(condition, bound);
        }
        conditions
    }
    fn guard(&mut self, formula: &mut Formula, bound: &Bound, vars: bool) -> Result<(), Error> {
        if let Formula::And(parts) = formula {
            for part in parts {
                self.guard(part, bound, vars)?;
            }
        } else {
            self.formula(formula, bound, vars)?;
            self.assume(formula, bound);
        }
        Ok(())
    }

    /// The result of a behavior (#395). No checker stores it, so the
    /// type decides what a stored value is checked for in the state: how
    /// many values it has, and which integers. A model built outside the
    /// parser only needs the sort: a mutant that drops the guard which shows
    /// that the value is there is still a model (#402).
    fn result(
        &mut self,
        behavior: &str,
        result: &mut ActionResult,
        bound: &Bound,
    ) -> Result<(), Error> {
        let name = &result.name;
        let Shape::Unary { sig, mult } = &result.shape else {
            return Err(Error::kind(format!(
                "{behavior}: a result is {name}: T, {name}: lone T or {name}: set T"
            )));
        };
        self.fresh(name, bound)?;
        if !self.sigs.contains(sig.as_str()) {
            return Err(Error::kind(format!("{behavior}: unknown entity {sig}")));
        }
        let wanted = Self::shape(&result.shape);
        self.primed = true;
        let found = self.expecting(&mut result.value, &wanted, bound, true);
        self.primed = false;
        let found = found?;
        if !self.source_calls && self.fits_storage(&found, &wanted) {
            return Ok(());
        }
        if !self.fits(&found, &wanted) {
            let hint = if self.fits_storage(&found, &wanted) {
                let written = match mult {
                    Mult::Set => format!("set {INT}"),
                    Mult::Lone => format!("lone {INT}"),
                    _ => INT.to_owned(),
                };
                format!(
                    "; only storage checks an integer against {sig}, so declare {name}: {written} to return any integer"
                )
            } else {
                String::new()
            };
            return Err(Error::kind(format!(
                "{behavior}: {name} is {}, but the value is {}{hint}",
                wanted.describe(),
                found.describe()
            )));
        }
        let one = self.singular(&result.value, bound);
        let lone = one || self.values(&result.value, bound).1;
        match mult {
            Mult::One if !one => Err(Error::kind(format!(
                "{behavior}: {name} needs one value of {sig}; declare {name}: {} {sig} to return {}",
                if lone { "lone" } else { "set" },
                if lone { "none too" } else { "a set" }
            ))),
            Mult::Lone if !lone => Err(Error::kind(format!(
                "{behavior}: {name} needs at most one value of {sig}; declare {name}: set {sig} to return a set"
            ))),
            _ => Ok(()),
        }
    }

    /// `result` for a `return`, with the bindings of the guard in place.
    /// Those of the `updates` are unknown here.
    fn returned(
        &mut self,
        behavior: &str,
        result: &mut ActionResult,
        bound: &Bound,
        updates: &[&Option<LocalDefinitions>],
    ) -> Result<(), Error> {
        let reads = operators::Names::of(&result.value).free;
        self.result(behavior, result, bound).map_err(|error| {
            // A field or a result right of `.` may have the name of one.
            (updates.iter().copied().flatten())
                .flat_map(|update| &update.definitions)
                .find(|(name, _)| reads.contains(name))
                .map_or(error, |(name, _)| {
                    Error::kind(format!(
                        "{behavior}: return reads {name}, a binding of {behavior}'s update; bind it in guard"
                    ))
                })
        })?;
        if self.guard_bindings.is_some() {
            binding_value_nodes(&result.value, &self.model.limits, "return value")?;
        }
        Ok(())
    }

    fn integer(&self, expression: &Expr, bound: &Bound, what: &str) -> Result<(), Error> {
        if !self.singular(expression, bound) {
            let detail = if self.at_most_one(expression, bound) {
                self.may_be_empty(expression, bound)
            } else {
                "This value may be empty or contain several integers".to_owned()
            };
            return Err(Error::kind(format!(
                "{what} needs exactly one integer on each side. {detail}"
            )));
        }
        Ok(())
    }
    /// The divisor of `/` and `%` is a positive literal or a `const`, so no
    /// state divides by zero (#384). A const's value is checked once it is
    /// pinned, by `check_divisors`.
    fn divisor(&self, operator: Arith, divisor: &Expr, bound: &Bound) -> Result<(), Error> {
        if !matches!(operator, Arith::Div | Arith::Mod) {
            return Ok(());
        }
        let fixed = match divisor {
            Expr::Literal(value) => *value > 0,
            Expr::Name(name) => {
                !bound.contains_key(name)
                    && self
                        .model
                        .relation(name)
                        .is_some_and(|relation| relation.constant)
            }
            _ => false,
        };
        if fixed {
            return Ok(());
        }
        Err(Error::kind(format!(
            "{} needs a positive integer literal or a const as its divisor",
            operator.symbol()
        )))
    }
    /// Whether one side of a comparison is `#e`, written or bound (#282).
    fn counts(&self, int: &Int) -> bool {
        match int {
            Int::Count(_) => true,
            Int::Value(Expr::Name(name)) | Int::LocatedValue(Expr::Name(name), _) => self
                .binding(name)
                .is_some_and(|(value, ..)| matches!(value.expression, Expr::Count(_))),
            _ => false,
        }
    }
    /// Checks one side of a comparison that is a count or an integer
    /// literal; `None`, unchecked, for any other. A literal compared with a
    /// count needs no `scope Int`.
    fn count_or_literal(
        &self,
        int: &mut Int,
        counts: bool,
        bound: &Bound,
        vars: bool,
    ) -> Result<Option<Type>, Error> {
        // A literal argument (#266), or a binding or parameterless derive of
        // a literal or a count (#282), compared in place of its name reads as
        // the literal or count written there, so the checked model is the one
        // written out by hand.
        if let Int::Value(Expr::Name(name)) | Int::LocatedValue(Expr::Name(name), _) = int
            && let Some((value, _, _)) = self.binding(name)
        {
            match value.expression {
                Expr::Literal(literal) => *int = Int::Literal(literal),
                Expr::Count(_) => {
                    // The binding expands, charged to its budget, to the
                    // checked `#e`.
                    let mut value = int.take();
                    self.comparison_operand(&mut value, bound, vars)?;
                    let Expr::Count(counted) = value else {
                        unreachable!("a count binding expands to a count");
                    };
                    *int = Int::Count(*counted);
                    return Ok(Some(Type::Set(INT.to_owned())));
                }
                _ => {}
            }
        }
        match int {
            Int::Count(expression) => {
                self.counted(expression, bound, vars)?;
                Ok(Some(Type::Set(INT.to_owned())))
            }
            Int::Literal(_) if !counts && self.model.scope.ints.is_none() => {
                Err(Error::kind("an integer value needs a scope Int = lo..hi"))
            }
            Int::Literal(value) => Ok(Some(literal_type(*value))),
            Int::Value(_) | Int::LocatedValue(..) => Ok(None),
        }
    }
    /// The set of `#e`. One sequence is refused (#459): the count tells
    /// whether there is one, not how long it is.
    fn counted(&self, counted: &mut Expr, bound: &Bound, vars: bool) -> Result<(), Error> {
        let written = counted.clone();
        let ty = self.expression(counted, bound, vars)?;
        let Some((sequence, always)) = self.lone_sequence(&ty, counted, bound) else {
            return Ok(());
        };
        let (shown, name) = named(&written);
        Err(Error::kind(if always {
            format!(
                "# counts the values of a set, and {shown} is one {sequence}, so this is always \
                 1: write len({name}) for its length"
            )
        } else {
            format!(
                "# counts the values of a set, and {shown} is at most one {sequence}, so this is \
                 0 or 1: write len({name}) for its length, or some {name} to ask whether there \
                 is one"
            )
        }))
    }
    /// `some e`, `no e`, `one e` and `lone e`, which ask how many values
    /// `e` has. Where it is one sequence the answer is always the same, so
    /// the question is about its length (#459).
    fn multiplicity(&self, formula: &mut Formula, bound: &Bound, vars: bool) -> Result<(), Error> {
        let (asks, length, expression) = match formula {
            Formula::Empty(expression) => ("no", " = 0 to ask whether it is empty", expression),
            Formula::Mult(mult, expression) => match mult {
                Mult::Some => ("some", " > 0 to ask whether it has an element", expression),
                Mult::One => ("one", " for its length", expression),
                Mult::Lone => ("lone", " for its length", expression),
                Mult::Set => ("set", " for its length", expression),
            },
            _ => unreachable!("a question about the number of values"),
        };
        let written = expression.clone();
        let ty = self.expression(expression, bound, vars)?;
        let Some((sequence, true)) = self.lone_sequence(&ty, expression, bound) else {
            return Ok(());
        };
        let (shown, name) = named(&written);
        Err(Error::kind(format!(
            "{asks} asks how many values a set has, and {shown} is always one {sequence}: write \
             len({name}){length}"
        )))
    }
    /// The sort of an expression that is at most one sequence as it is
    /// written, and whether it is always one. What a guard shows is left
    /// out: `some at(rows, 0)` asks something the first time and may stand
    /// twice.
    fn lone_sequence(&self, ty: &Type, value: &Expr, bound: &Bound) -> Option<(String, bool)> {
        if !self.as_written() {
            return None;
        }
        let Type::Set(sort) = ty else { return None };
        self.model.sequence(sort)?;
        let unguarded = Checker {
            singletons: Vec::new(),
            ..self.clone()
        };
        let mut bound = bound.clone();
        bound.retain(|name, _| self.set_params.is_none_or(|sets| !sets.contains(name)));
        let always = unguarded.singular(value, &bound);
        (always || unguarded.at_most_one(value, &bound) || unguarded.values(value, &bound).1)
            .then(|| (sort.clone(), always))
    }
    /// `error` about the side of a comparison that starts at `start`.
    fn at_operand(&self, start: Option<usize>, error: Error) -> Error {
        if start.is_some() && self.operand_error.get().is_none() {
            self.operand_error.set(start);
        }
        error
    }
    /// `=` or `!=` with a left side that starts as an integer does (`1.r`,
    /// `1 + n`, `#s`). Between two integers it stays as it is, and each side
    /// is exactly one. Of other values, or where a side may hold several
    /// integers, it compares sets as after a left side that starts with a
    /// name: that comparison is returned (#431).
    fn integer_equality(
        &self,
        operator: IntCompare,
        left: &mut Int,
        right: &mut Int,
        bound: &Bound,
        vars: bool,
    ) -> Result<Option<Formula>, Error> {
        let operator = match operator {
            IntCompare::Equal => Compare::Equal,
            _ => Compare::NotEqual,
        };
        if let Int::Value(value) | Int::LocatedValue(value, _) = left
            && self.awaits_type(value, bound)
        {
            let mut sets = Formula::Compare(operator, left.take(), right.take());
            self.formula(&mut sets, bound, vars)?;
            return Ok(Some(sets));
        }
        let starts = [left.start(), right.start()];
        let counts = self.counts(left) || self.counts(right);
        let left_type = self.equal_side(left, None, counts, bound, vars)?;
        let right_type = self.equal_side(right, Some(&left_type), counts, bound, vars)?;
        let mut integers = left_type.numeric(self.model) && right_type.numeric(self.model);
        for side in [&*left, &*right] {
            if let Int::Value(value) = side {
                integers &= self.singular(value, bound) || self.at_most_one(value, bound);
            }
        }
        if !integers {
            self.same(left_type, right_type, "comparison")
                .map_err(|error| self.at_operand(starts[0].or(starts[1]), error))?;
            return Ok(Some(Formula::Compare(operator, left.take(), right.take())));
        }
        for (side, start) in [&*left, &*right].into_iter().zip(starts) {
            if let Int::Value(value) = side {
                self.integer(value, bound, "an integer comparison")
                    .map_err(|error| self.at_operand(start, error))?;
            }
        }
        Ok(None)
    }
    /// The type of one side of `=` or `!=`, the right one with that of the
    /// left. The side is a count, a literal or a `Value` after it.
    fn equal_side(
        &self,
        side: &mut Int,
        left: Option<&Type>,
        counts: bool,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        // `1.price = 2` makes the literal a value of the `data` on the left.
        if left.is_none_or(|left| left.numeric(self.model))
            && let Some(ty) = self.count_or_literal(side, counts, bound, vars)?
        {
            return Ok(ty);
        }
        let start = side.start();
        let mut value = side.take();
        let ty = match left {
            Some(left) => self.expecting(&mut value, left, bound, vars),
            None => self.expression(&mut value, bound, vars),
        };
        let ty = ty.map_err(|error| self.at_operand(start, error))?;
        *side = Int::Value(value);
        Ok(ty)
    }
    /// Checks one side of an order comparison; `Some` with the enum when it
    /// is a member of an ordered one (#388).
    fn comparison_operand(
        &self,
        expression: &mut Expr,
        bound: &Bound,
        vars: bool,
    ) -> Result<Option<String>, Error> {
        let operand = self.expression(expression, bound, vars)?;
        if let Some(name) = self.ordered_enum(&operand)? {
            self.one_member(expression, bound)?;
            return Ok(Some(name));
        }
        if !operand.numeric(self.model) {
            if let Some((data, base)) = self.wrapped_number(&operand, &Type::Set("Int".into())) {
                return Err(Error::kind(format!(
                    "an integer comparison needs integers: {data} wraps {base}, so read its number as x.value"
                )));
            }
            return Err(Error::kind("an integer comparison needs integers"));
        }
        self.integer(expression, bound, "an integer comparison")?;
        Ok(None)
    }
    /// The enum of a type whose members have an order (#388): `None` for a
    /// type that is no enum, an error for an enum without `ordered`.
    fn ordered_enum(&self, ty: &Type) -> Result<Option<String>, Error> {
        let Type::Set(sort) = ty else {
            return Ok(None);
        };
        if self.model.ordered.contains(sort) {
            return Ok(Some(sort.clone()));
        }
        if sort != BOOL && self.model.enums.iter().any(|(name, _)| name == sort) {
            return Err(Error::kind(format!(
                "the members of {sort} have no order: declare it as `ordered enum {sort} = …` \
                 to compare them in declaration order"
            )));
        }
        Ok(None)
    }
    /// The members of the enum `sort`, in declaration order.
    fn declared_members(&self, sort: &str) -> &[String] {
        (self.model.enums.iter())
            .find(|(name, _)| name == sort)
            .map_or(&[], |(_, members)| members)
    }
    /// An order comparison with a member that several enums declare, which
    /// takes its enum from the other side.
    fn shared_comparison(
        &self,
        operator: IntCompare,
        left: &mut Int,
        right: &mut Int,
        bound: &Bound,
        vars: bool,
    ) -> Result<Formula, Error> {
        let (
            Int::Value(left) | Int::LocatedValue(left, _),
            Int::Value(right) | Int::LocatedValue(right, _),
        ) = (left, right)
        else {
            return Err(Error::kind("an integer comparison needs integers"));
        };
        let ty = if self.awaits_type(left, bound) {
            let ty = self.expression(right, bound, vars)?;
            self.expecting(left, &ty, bound, vars)?;
            ty
        } else {
            let ty = self.expression(left, bound, vars)?;
            self.expecting(right, &ty, bound, vars)?;
            ty
        };
        let Some(sort) = self.ordered_enum(&ty)? else {
            return Err(Error::kind(format!(
                "a comparison needs integers or members of an ordered enum, got {}",
                ty.describe()
            )));
        };
        self.one_member(left, bound)?;
        self.one_member(right, bound)?;
        let left = std::mem::replace(left, Expr::None);
        let right = std::mem::replace(right, Expr::None);
        Ok(self.compare_members(&sort, operator, left, right))
    }
    fn one_member(&self, expression: &Expr, bound: &Bound) -> Result<(), Error> {
        if self.singular(expression, bound) {
            return Ok(());
        }
        let detail = if self.at_most_one(expression, bound) {
            self.may_be_empty(expression, bound)
        } else {
            "This value may be empty or contain several members".to_owned()
        };
        Err(Error::kind(format!(
            "a comparison needs exactly one member on each side. {detail}"
        )))
    }
    /// `left < right` between two members of the ordered enum `sort`, as a
    /// membership in the members on that side of `right` (#388).
    fn compare_members(
        &self,
        sort: &str,
        operator: IntCompare,
        left: Expr,
        right: Expr,
    ) -> Formula {
        let flipped = match operator {
            IntCompare::Less => IntCompare::Greater,
            IntCompare::LessEqual => IntCompare::GreaterEqual,
            IntCompare::Greater => IntCompare::Less,
            IntCompare::GreaterEqual => IntCompare::LessEqual,
            IntCompare::Equal | IntCompare::NotEqual => unreachable!("only an order is read"),
        };
        let members = self.declared_members(sort);
        let named = |expression: &Expr| match expression {
            Expr::Name(name) => members.iter().position(|member| member == name),
            _ => None,
        };
        // Against a written member, the members on its side are a plain set.
        if let Some(at) = named(&right) {
            let side = Self::members_beside(members, at, operator);
            return Formula::Compare(Compare::In, left, side);
        }
        if let Some(at) = named(&left) {
            let side = Self::members_beside(members, at, flipped);
            return Formula::Compare(Compare::In, right, side);
        }
        let pairs = Self::member_order(members, operator);
        Formula::Compare(
            Compare::In,
            left,
            Expr::Binary(SetOp::Join, Box::new(right), Box::new(pairs)),
        )
    }
    /// The members `m` with `m operator members[at]`.
    fn members_beside(members: &[String], at: usize, operator: IntCompare) -> Expr {
        let side = match operator {
            IntCompare::Less => &members[..at],
            IntCompare::LessEqual => &members[..=at],
            IntCompare::Greater => &members[at + 1..],
            IntCompare::GreaterEqual => &members[at..],
            IntCompare::Equal | IntCompare::NotEqual => unreachable!("only an order is read"),
        };
        side.iter()
            .map(|member| Expr::Name(member.clone()))
            .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)))
            .unwrap_or(Expr::None)
    }
    /// From each member `m`, the members `n` with `n operator m`.
    fn member_order(members: &[String], operator: IntCompare) -> Expr {
        (0..members.len())
            .map(|at| (at, Self::members_beside(members, at, operator)))
            // A member with none is left out, but for an enum of one.
            .filter(|(_, side)| members.len() == 1 || *side != Expr::None)
            .map(|(at, side)| {
                Expr::Binary(
                    SetOp::Product,
                    Box::new(Expr::Name(members[at].clone())),
                    Box::new(side),
                )
            })
            .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)))
            .expect("an enum has a member")
    }
    /// `max(S)` over an ordered enum is `S` without the members below one of
    /// `S`, and `min(S)` without those above (#388): empty when `S` is.
    fn extreme_member(&self, sort: &str, extremum: Extremum, set: Expr) -> Expr {
        let operator = match extremum {
            Extremum::Max => IntCompare::Less,
            Extremum::Min => IntCompare::Greater,
        };
        let pairs = Self::member_order(self.declared_members(sort), operator);
        let beaten = Expr::Binary(SetOp::Join, Box::new(set.clone()), Box::new(pairs));
        Expr::Binary(SetOp::Difference, Box::new(set), Box::new(beaten))
    }
    /// The `S` of an expression that `extreme_member` wrote. It holds at most
    /// one member, and one when `S` is not empty.
    fn extreme_of<'e>(&self, expression: &'e Expr) -> Option<&'e Expr> {
        let Expr::Binary(SetOp::Difference, set, beaten) = expression else {
            return None;
        };
        let Expr::Binary(SetOp::Join, from, pairs) = beaten.as_ref() else {
            return None;
        };
        let mut first = pairs.as_ref();
        while let Expr::Binary(SetOp::Union, left, _) = first {
            first = left;
        }
        let Expr::Binary(SetOp::Product, member, _) = first else {
            return None;
        };
        let Expr::Name(member) = member.as_ref() else {
            return None;
        };
        if set != from {
            return None;
        }
        let (_, members) =
            (self.model.enums.iter()).find(|(_, members)| members.contains(member))?;
        [IntCompare::Less, IntCompare::Greater]
            .into_iter()
            .any(|operator| **pairs == Self::member_order(members, operator))
            .then_some(set.as_ref())
    }
    fn sequence_type(
        &self,
        expression: &mut Expr,
        bound: &Bound,
        vars: bool,
    ) -> Result<&Sequence, Error> {
        let ty = self.expression(expression, bound, vars)?;
        if let Type::Set(name) = ty
            && self.singular(expression, bound)
            && let Some(seq) = self.model.sequence(&name)
        {
            return Ok(seq);
        }
        Err(Error::kind("expected one named sequence"))
    }

    fn variant_subject(
        &self,
        expression: &mut Expr,
        tag: &str,
        bound: &Bound,
        vars: bool,
    ) -> Result<(), Error> {
        let variant = self
            .model
            .case(tag)
            .ok_or_else(|| Error::kind(format!("unknown variant tag {tag}")))?
            .0;
        if self.expression(expression, bound, vars)? != Type::Set(variant.name.clone())
            || !self.singular(expression, bound)
        {
            return Err(Error::kind(format!("{tag} requires one {}", variant.name)));
        }
        Ok(())
    }

    fn value_of(
        &self,
        expression: &mut Expr,
        sort: &str,
        bound: &Bound,
        vars: bool,
    ) -> Result<(), Error> {
        let expected = Type::Set(sort.into());
        let ty = self.expecting(expression, &expected, bound, vars)?;
        if !self.fits_storage(&ty, &expected) || !self.singular(expression, bound) {
            return Err(Error::kind(format!("expected one {sort}")));
        }
        Ok(())
    }

    fn expression(&self, expression: &mut Expr, bound: &Bound, vars: bool) -> Result<Type, Error> {
        let int = || Type::Set(INT.to_owned());
        Ok(match expression {
            Expr::None => Type::Any,
            Expr::Literal(value) => {
                if self.model.scope.ints.is_none() {
                    return Err(Error::kind("an integer value needs a scope Int = lo..hi"));
                }
                literal_type(*value)
            }
            Expr::Count(counted) => {
                self.counted(counted, bound, vars)?;
                int()
            }
            Expr::Arith(operator, left, right) => {
                for side in [&mut *left, &mut *right] {
                    if !self.expression(side, bound, vars)?.numeric(self.model) {
                        return Err(Error::kind("arithmetic needs integers"));
                    }
                    self.integer(side, bound, "arithmetic")?;
                }
                self.divisor(*operator, right, bound)?;
                int()
            }
            Expr::Range(low, high) => {
                if self.model.scope.ints.is_none() {
                    return Err(Error::kind("a range needs a scope Int = lo..hi"));
                }
                // From a natural number up, every element is natural.
                let mut sort = NAT;
                for (index, side) in [low, high].into_iter().enumerate() {
                    let ty = self.expression(side, bound, vars)?;
                    if !ty.numeric(self.model) {
                        return Err(Error::kind(format!(
                            "a range needs integers, got {}",
                            ty.describe()
                        )));
                    }
                    self.integer(side, bound, "a range")?;
                    if index == 0 && ty != Type::Set(NAT.to_owned()) {
                        sort = INT;
                    }
                }
                Type::Set(sort.to_owned())
            }
            Expr::Extremum(extremum, set) => {
                let name = match extremum {
                    Extremum::Max => "max",
                    Extremum::Min => "min",
                };
                match self.expression(set, bound, vars)? {
                    ty @ Type::Set(_) if ty.numeric(self.model) => ty,
                    ty => {
                        if let Some(sort) = self.ordered_enum(&ty)? {
                            let set = std::mem::replace(set.as_mut(), Expr::None);
                            *expression = self.extreme_member(&sort, *extremum, set);
                            return Ok(ty);
                        }
                        return Err(Error::kind(format!(
                            "{name} needs a set of integers or of an ordered enum, got {}",
                            ty.describe()
                        )));
                    }
                }
            }
            // The order is the one `sort_atoms` lists, which the reference
            // evaluator and every lowering share, or the integers' (#320).
            Expr::Choose(sort, nonempty, set) => match self.expression(set, bound, vars)? {
                Type::Set(element)
                    if self.model.is_integer_sort(&element)
                        || self.model.sort_atoms(&element).is_some() =>
                {
                    *nonempty = self.known_nonempty(set, bound);
                    sort.clone_from(&element);
                    Type::Set(element)
                }
                ty => {
                    return Err(Error::kind(format!(
                        "choose needs a set of atoms or integers, got {}",
                        ty.describe()
                    )));
                }
            },
            Expr::If(condition, yes, no) => {
                let mut branch = self.clone();
                branch.guard(condition, bound, vars)?;
                let otherwise = self.otherwise(condition, bound);
                let (yes, no) = if self.awaits_type(yes, bound) {
                    let no = otherwise.expression(no, bound, vars)?;
                    (branch.expecting(yes, &no, bound, vars)?, no)
                } else {
                    let yes = branch.expression(yes, bound, vars)?;
                    let no = otherwise.expecting(no, &yes, bound, vars)?;
                    (yes, no)
                };
                self.same(yes, no, "conditional branches")?
            }
            Expr::Select(variable, sort, domain, predicate) => {
                self.binder_sort(variable, sort, domain, bound, vars)?;
                self.bound_formula(variable, sort, domain.as_deref(), predicate, bound, vars)?;
                Type::Set(sort.clone())
            }
            Expr::SetLiteral(_) => return self.set_literal(expression, &Type::Any, bound, vars),
            Expr::Call(..) => return self.call(expression, &Type::Any, bound, vars),
            Expr::Row(..) => return self.row(expression, bound, vars),
            Expr::Match(..) => return self.matched(expression, &Type::Any, bound, vars),
            Expr::Sum(variable, sort, domain, body) => {
                let Type::Set(carrier) = self.expression(domain, bound, vars)? else {
                    return Err(Error::kind("sum ranges over a sort or a set of atoms"));
                };
                self.check_domain_sort(&carrier)?;
                self.binding_scope(
                    variable,
                    &carrier,
                    Some(domain.as_ref()),
                    bound,
                    |checker, inner| {
                        let ty = checker.expression(body, inner, vars)?;
                        if ty.numeric(checker.model) && checker.singular(body, inner) {
                            return Ok(());
                        }
                        let detail = if !ty.numeric(checker.model) {
                            format!("This value is {}", ty.describe())
                        } else if checker.at_most_one(body, inner) {
                            checker.may_be_empty(body, inner)
                        } else {
                            "This value may be empty or contain several integers".into()
                        };
                        Err(Error::kind(format!(
                            "sum needs exactly one integer for each binding. {detail}"
                        )))
                    },
                )?;
                *sort = carrier;
                int()
            }
            Expr::Map(variable, sort, domain, body) => {
                let Type::Set(carrier) = self.expression(domain, bound, vars)? else {
                    return Err(Error::kind("map ranges over a sort or a set of atoms"));
                };
                self.check_domain_sort(&carrier)?;
                let value = self.binding_scope(
                    variable,
                    &carrier,
                    Some(domain.as_ref()),
                    bound,
                    |checker, inner| match checker.expression(body, inner, vars)? {
                        Type::Set(value) => Ok(value),
                        ty => Err(Error::kind(format!(
                            "map needs a set of values for each key. This value is {}",
                            ty.describe()
                        ))),
                    },
                )?;
                *sort = carrier.clone();
                Type::Pair(carrier, value)
            }
            Expr::Fold(fold) => return self.fold(fold, &Type::Any, bound, vars),
            Expr::At(Phase::After, inner)
                if self.primed
                    && matches!(inner.as_ref(), Expr::Name(var) if self.model.relation(var).is_some_and(|relation| relation.var)) =>
            {
                // Replaced by the included update's value when includes
                // are expanded; a behavior without one is an error there.
                self.expression(inner, bound, vars)?
            }
            Expr::At(Phase::After, inner)
                if self.transition && self.reads_transition_binding(inner) =>
            {
                // `after(prev.load)`: a let name keeps its value before
                // the step, so `after` moves onto the rest, as in
                // `prev.after(load)` (plan 0172, the user's decision).
                *expression = self.after_around_bindings(inner).ok_or_else(|| {
                    Error::kind(
                        "a let name inside after(…) can be joined or combined with +, -, & and #; \
                             for other forms write name.after(r)",
                    )
                })?;
                return self.expression(expression, bound, vars);
            }
            Expr::At(Phase::After, inner) if self.primed => {
                // Checking a derive or a binding puts its value there.
                let written = inner.clone();
                self.expression(inner, bound, vars)?;
                return Err(Error::kind(match *written {
                    Expr::Name(name) => format!(
                        "{name}': only a var has a value after the step, and {name} is not one"
                    ),
                    _ => "(…)': only a var has a value after the step; write ' after the name of each var".into(),
                }));
            }
            Expr::At(phase, inner) => {
                if !self.transition {
                    return Err(Error::kind(
                        "expected a state expression; x' is read in the update and the return of a behavior, before(x) and after(x) in a transition property, without nesting",
                    ));
                }
                let state = self.state_checker(*phase);
                let ty = state.expression(inner, bound, vars)?;
                if *phase == Phase::Before {
                    *expression = std::mem::replace(inner.as_mut(), Expr::None);
                }
                ty
            }
            Expr::Sequence(name, items) => {
                let seq = self
                    .model
                    .sequence(name)
                    .ok_or_else(|| Error::kind(format!("unknown sequence {name}")))?;
                if items.len() > seq.max {
                    return Err(Error::kind(format!(
                        "{name}: literal exceeds max {}",
                        seq.max
                    )));
                }
                for item in items {
                    self.value_of(item, &seq.element, bound, vars)?;
                }
                Type::Set(name.clone())
            }
            Expr::Append(seq, item) => {
                let seq = self.sequence_type(seq, bound, vars)?;
                self.value_of(item, &seq.element, bound, vars)?;
                Type::Set(seq.name.clone())
            }
            Expr::Tail(seq) => Type::Set(self.sequence_type(seq, bound, vars)?.name.clone()),
            Expr::Take(seq, count) => {
                let seq = self.sequence_type(seq, bound, vars)?;
                if !self.expression(count, bound, vars)?.numeric(self.model)
                    || !self.singular(count, bound)
                {
                    return Err(Error::kind("take needs one integer count"));
                }
                Type::Set(seq.name.clone())
            }
            Expr::RemoveAt(seq, index) => {
                let seq = self.sequence_type(seq, bound, vars)?;
                if !self.expression(index, bound, vars)?.numeric(self.model)
                    || !self.singular(index, bound)
                {
                    return Err(Error::kind("removeAt needs one integer index"));
                }
                Type::Set(seq.name.clone())
            }
            Expr::RemoveAll(seq, excluded) => {
                let seq = self.sequence_type(seq, bound, vars)?;
                let excluded = self.expression(excluded, bound, vars)?;
                self.same(Type::Set(seq.element.clone()), excluded, "removeAll")?;
                Type::Set(seq.name.clone())
            }
            Expr::Keys(relation) => match self.expression(relation, bound, vars)? {
                Type::Pair(from, _) => Type::Set(from),
                _ => return Err(Error::kind("keys needs one binary relation")),
            },
            Expr::Closure(edges) => match self.expression(edges, bound, vars)? {
                Type::Pair(from, to)
                    if self.sigs.contains(from.as_str())
                        && self.sigs.contains(to.as_str())
                        && !self.model.is_value(&from)
                        && !self.model.is_value(&to)
                        && self.compatible(&from, &to) =>
                {
                    Type::Pair(from, to)
                }
                _ => {
                    return Err(Error::kind(
                        "closure needs a binary relation on comparable atom sorts",
                    ));
                }
            },
            Expr::ReachableFrom(roots, edges) => {
                let roots = self.expression(roots, bound, vars)?;
                let edges = self.expression(edges, bound, vars)?;
                match edges {
                    Type::Pair(from, to)
                        if self.sigs.contains(from.as_str())
                            && self.sigs.contains(to.as_str())
                            && (from == to
                                || (self.compatible(&from, &to)
                                    && !self.model.is_value(&from)
                                    && !self.model.is_value(&to))) =>
                    {
                        let carrier = if self.model.subsort(&from, &to) {
                            &to
                        } else {
                            &from
                        };
                        if !self.fits(&roots, &Type::Set(carrier.clone())) {
                            return Err(Error::kind(
                                "reachableFrom roots must fit the graph's atom sort",
                            ));
                        }
                        self.same(roots, Type::Set(to), "reachableFrom")?
                    }
                    Type::Any
                        if matches!(&roots, Type::Any)
                            || matches!(&roots, Type::Set(sort) if self.sigs.contains(sort.as_str())) =>
                    {
                        roots
                    }
                    _ => {
                        return Err(Error::kind(
                            "reachableFrom needs atom roots and a relation on comparable atom sorts",
                        ));
                    }
                }
            }
            Expr::Elements(seq) => Type::Set(self.sequence_type(seq, bound, vars)?.element.clone()),
            Expr::Length(seq) => {
                self.sequence_type(seq, bound, vars)?;
                int()
            }
            Expr::Index(seq, index) => {
                let seq = self.sequence_type(seq, bound, vars)?;
                if !self.expression(index, bound, vars)?.numeric(self.model)
                    || !self.singular(index, bound)
                {
                    return Err(Error::kind("at needs one integer index"));
                }
                Type::Set(seq.element.clone())
            }
            // Resolve an ordinary call after seeing all variant declarations.
            Expr::Variant(tag, payload)
                if self.source_calls
                    && matches!(tag.as_str(), "tail" | "elements")
                    && self.model.case(tag).is_none() =>
            {
                let seq = payload
                    .as_mut()
                    .ok_or_else(|| Error::kind(format!("{tag} needs one sequence argument")))?;
                let ty = self.sequence_type(seq, bound, vars)?;
                let arg = payload.take().expect("checked argument");
                let (lowered, sort) = if tag == "tail" {
                    (Expr::Tail(arg), &ty.name)
                } else {
                    (Expr::Elements(arg), &ty.element)
                };
                *expression = lowered;
                Type::Set(sort.clone())
            }
            Expr::Variant(tag, payload)
                if self.source_calls
                    && matches!(tag.as_str(), "max" | "min")
                    && self.model.case(tag).is_none() =>
            {
                let set = payload
                    .take()
                    .ok_or_else(|| Error::kind(format!("{tag} needs one set of integers")))?;
                let extremum = if tag == "max" {
                    Extremum::Max
                } else {
                    Extremum::Min
                };
                *expression = Expr::Extremum(extremum, set);
                return self.expression(expression, bound, vars);
            }
            Expr::Variant(tag, payload)
                if self.source_calls && tag == "keys" && self.model.case(tag).is_none() =>
            {
                let relation = payload
                    .take()
                    .ok_or_else(|| Error::kind("keys needs one binary relation"))?;
                *expression = Expr::Keys(relation);
                return self.expression(expression, bound, vars);
            }
            Expr::Variant(tag, payload)
                if self.source_calls && tag == "closure" && self.model.case(tag).is_none() =>
            {
                let edges = payload
                    .take()
                    .ok_or_else(|| Error::kind("closure needs one relation argument"))?;
                *expression = Expr::Closure(edges);
                return self.expression(expression, bound, vars);
            }
            Expr::Variant(tag, payload) => {
                let (variant, case) = self
                    .model
                    .case(tag)
                    .ok_or_else(|| Error::kind(format!("unknown variant tag {tag}")))?;
                match (payload, &case.payload) {
                    (Some(value), Some(sort)) => self.value_of(value, sort, bound, vars)?,
                    (None, None) => {}
                    _ => {
                        return Err(Error::kind(format!(
                            "{tag}: payload does not match its declaration"
                        )));
                    }
                }
                Type::Set(variant.name.clone())
            }
            Expr::Payload(value, tag) => {
                self.variant_subject(value, tag, bound, vars)?;
                let sort = self
                    .model
                    .case(tag)
                    .and_then(|(_, c)| c.payload.as_ref())
                    .ok_or_else(|| Error::kind(format!("{tag} has no payload")))?;
                Type::Set(sort.clone())
            }
            Expr::With(receiver, fields) => {
                let Type::Set(sort) = self.expression(&mut receiver.clone(), bound, vars)? else {
                    return Err(Error::kind("with needs one record on its left"));
                };
                let record = self
                    .model
                    .record(&sort)
                    .filter(|record| record.data != Some(DataKind::Newtype))
                    .ok_or_else(|| {
                        Error::kind(format!("with needs a record; {sort} is not one"))
                    })?;
                let mut given: BTreeMap<String, Expr> = BTreeMap::new();
                for (field, value) in std::mem::take(fields) {
                    if !record.fields.iter().any(|(declared, _)| *declared == field) {
                        return Err(Error::kind(format!("{sort} has no field {field}")));
                    }
                    if given.insert(field.clone(), value).is_some() {
                        return Err(Error::kind(format!("with names {field} twice")));
                    }
                }
                // The fields it does not name read as `e.f`, as written by hand.
                let values = record
                    .fields
                    .iter()
                    .map(|(field, _)| {
                        given.remove(field).unwrap_or_else(|| {
                            Expr::Binary(
                                SetOp::Join,
                                receiver.clone(),
                                Box::new(Expr::Name(field.clone())),
                            )
                        })
                    })
                    .collect();
                *expression = Expr::Record(sort, values);
                return self.expression(expression, bound, vars);
            }
            Expr::Record(name, values) => {
                let record = self
                    .model
                    .record(name)
                    .ok_or_else(|| Error::kind(format!("unknown record {name}")))?;
                if values.len() != record.fields.len() {
                    return Err(Error::kind(format!(
                        "{name}: expected {} fields",
                        record.fields.len()
                    )));
                }
                for (value, (field, sort)) in values.iter_mut().zip(&record.fields) {
                    let found = self.expecting(value, &Type::Set(sort.clone()), bound, vars)?;
                    if !self.fits_storage(&found, &Type::Set(sort.clone()))
                        || !self.singular(value, bound)
                    {
                        return Err(Error::kind(format!(
                            "{name}.{field} needs one value of {sort}"
                        )));
                    }
                }
                Type::Set(name.clone())
            }
            Expr::Field(receiver, field) => {
                let ty = self.expression(receiver, bound, vars)?;
                self.field_projection(&ty, field, bound)
                    .ok_or_else(|| Error::kind(format!("{} has no field {field}", ty.describe())))?
            }
            Expr::Name(name) => {
                if let Some(renamed) = self.expanded_binders.as_ref().and_then(|map| map.get(name))
                {
                    name.clone_from(renamed);
                }
                if let Some((value, remaining, site)) = self.binding(name) {
                    if matches!(site, BindingSite::Transition) && !self.transition {
                        return Err(Error::kind(format!(
                            "transition binding {name} must be used outside before/after: \
                             to read a relation after the step from {name}, write {name}.after(r)"
                        )));
                    }
                    remaining.set(
                        remaining
                            .get()
                            .checked_sub(value.nodes)
                            .ok_or_else(|| site.expansion_limit(&self.model.limits))?,
                    );
                    *expression = value.expression.clone();
                    // Resolve the expanded expression in the same scope as the wire IR.
                    return Checker {
                        local_bindings: None,
                        guard_bindings: None,
                        result_bindings: None,
                        derived_bindings: None,
                        expanded_binders: Some(BTreeMap::new()),
                        ..self.clone()
                    }
                    .expression(expression, bound, vars);
                } else if let Some(sort) = bound.get(name) {
                    Type::Set(sort.clone())
                } else if let Some(shape) = self.relation_params.and_then(|params| params.get(name))
                {
                    Self::shape(shape)
                } else if let Some(owners) = self.shared.get(name.as_str()) {
                    return Err(Self::ambiguous_member(name, owners, &Type::Any));
                } else if self.model.is_finite_record(name) {
                    // Every combination of its fields' atoms (#385).
                    check_enumerable(self.model, name)?;
                    Type::Set(name.clone())
                } else if self.model.is_value(name) {
                    return Err(Error::kind(format!(
                        "{name} is a sort of values, not a set to use in an expression"
                    )));
                } else if self.sigs.contains(name.as_str()) {
                    Type::Set(name.clone())
                } else if let Some(enumeration) = self.model.member(name) {
                    Type::Set(enumeration.to_owned())
                } else if let Some(relation) = self.model.relation(name) {
                    if relation.var && !vars {
                        return Err(Error::kind(format!("fact refers to the var {name}")));
                    }
                    if relation.var
                        && let Some(location) = self.read_location
                    {
                        location.record(name);
                    }
                    Self::shape(&relation.shape)
                } else if let Some(shape) = self.declared_shape(name) {
                    Self::shape(shape)
                } else if self
                    .operators
                    .is_some_and(|(operators, _)| operators.contains_key(name.as_str()))
                {
                    return Err(Error::kind(format!(
                        "{name} is a derive with parameters; call it as {name}(…)"
                    )));
                } else if let Some(included) = (self.readings.into_iter().flat_map(BTreeMap::keys))
                    .find(|included| {
                        self.returned_by(included)
                            .is_some_and(|result| result.name == *name)
                    })
                {
                    return Err(Error::kind(format!(
                        "unknown name {name}: write {included}.{name} to read what {included} returns"
                    )));
                } else if let Some(action) = self.model.actions.iter().find(|action| {
                    action
                        .result
                        .as_ref()
                        .is_some_and(|result| result.name == *name)
                }) {
                    let behavior = &action.name;
                    return Err(Error::kind(format!(
                        "unknown name {name}: it is the result of {behavior}, which a transition on {behavior} reads: transition Name on {behavior} {{ … }}"
                    )));
                } else {
                    return Err(Error::kind(format!("unknown name {name}")));
                }
            }
            Expr::Binary(operator, left_expression, right_expression) => {
                if *operator == SetOp::Join
                    && let Some(read) =
                        self.included_result(left_expression, right_expression, bound)?
                {
                    *expression = Expr::Name(read);
                    return self.expression(expression, bound, vars);
                }
                // A shared enum member takes its enum from the other operand.
                let mut right_first = None;
                let left = if self.awaits_type(left_expression, bound) {
                    let right = self.expression(right_expression, bound, vars)?;
                    let expected = match (*operator, &right) {
                        (SetOp::Join, Type::Pair(from, _)) => Type::Set(from.clone()),
                        (SetOp::Join | SetOp::Product, _) => Type::Any,
                        (_, right) => right.clone(),
                    };
                    let left = self.expecting(left_expression, &expected, bound, vars)?;
                    right_first = Some(right);
                    left
                } else {
                    self.expression(left_expression, bound, vars)?
                };
                if right_first.is_none()
                    && *operator == SetOp::Join
                    && let Expr::Name(field) = right_expression.as_ref()
                    && let Some(projected) = self.field_projection(&left, field, bound)
                {
                    let receiver = std::mem::replace(left_expression.as_mut(), Expr::None);
                    *expression = Expr::Field(Box::new(receiver), field.clone());
                    return Ok(projected);
                }
                let right = match right_first {
                    Some(right) => right,
                    None => {
                        let expected = match (*operator, &left) {
                            (SetOp::Join, Type::Pair(_, to)) => Type::Set(to.clone()),
                            (SetOp::WithoutKeys, Type::Pair(from, _)) => Type::Set(from.clone()),
                            (SetOp::Join | SetOp::Product, _) => Type::Any,
                            (_, left) => left.clone(),
                        };
                        self.expecting(right_expression, &expected, bound, vars)?
                    }
                };
                // `+`, `-`, `*`, `/` and `%` between integers are arithmetic
                // (plan 0103, #384).
                let arith = operator.between_integers();
                // A range on either side is a set: `(0..2) + 5` is a union
                // and `(0..5) - 3` a difference (#267).
                let ranged = [&left_expression, &right_expression]
                    .iter()
                    .any(|side| matches!(side.as_ref(), Expr::Range(..)));
                if let Some(arith) = arith
                    && left.numeric(self.model)
                    && right.numeric(self.model)
                    && !ranged
                {
                    self.integer(left_expression, bound, "arithmetic")?;
                    self.integer(right_expression, bound, "arithmetic")?;
                    self.divisor(arith, right_expression, bound)?;
                    let (l, r) = (
                        std::mem::replace(left_expression.as_mut(), Expr::None),
                        std::mem::replace(right_expression.as_mut(), Expr::None),
                    );
                    *expression = Expr::Arith(arith, Box::new(l), Box::new(r));
                    return Ok(int());
                }
                if let Some(arith @ (Arith::Mul | Arith::Div | Arith::Mod)) = arith {
                    return Err(Error::kind(format!("{} needs integers", arith.symbol())));
                }
                match operator {
                    SetOp::Intersection => self.intersection(left, right)?,
                    SetOp::WithoutKeys => match left {
                        Type::Pair(from, to) => {
                            self.same(Type::Set(from.clone()), right, "withoutKeys")?;
                            self.check_written_keys(
                                right_expression,
                                left_expression,
                                &from,
                                bound,
                            )?;
                            Type::Pair(from, to)
                        }
                        Type::Any if matches!(right, Type::Set(_) | Type::Any) => Type::Any,
                        _ => {
                            return Err(Error::kind(
                                "withoutKeys needs a binary relation and a set of keys",
                            ));
                        }
                    },
                    SetOp::Override => {
                        let relation = self.same(left, right, "override")?;
                        if !matches!(relation, Type::Pair(..)) {
                            return Err(Error::kind("override needs a binary relation"));
                        }
                        self.override_keeps_rows(left_expression, right_expression, bound)?;
                        relation
                    }
                    SetOp::Product => match (left, right) {
                        (Type::Pair(..), _) | (_, Type::Pair(..)) => {
                            return Err(Error::kind("product above arity two"));
                        }
                        (Type::Set(a), Type::Set(b)) => Type::Pair(a, b),
                        _ => Type::Any,
                    },
                    SetOp::Join => {
                        let mismatch = |l: &str, r: &str| {
                            Err(Error::kind(format!("join of different sorts: {l} and {r}")))
                        };
                        match (left, right) {
                            (Type::Set(a), Type::Pair(b, c)) => {
                                if !self.compatible(&a, &b) {
                                    return mismatch(&a, &b);
                                }
                                self.check_written_keys(
                                    left_expression,
                                    right_expression,
                                    &b,
                                    bound,
                                )?;
                                Type::Set(c)
                            }
                            (Type::Pair(a, b), Type::Set(c)) => {
                                if !self.compatible(&b, &c) {
                                    return mismatch(&b, &c);
                                }
                                Type::Set(a)
                            }
                            (Type::Pair(a, b), Type::Pair(c, d)) => {
                                if !self.compatible(&b, &c) {
                                    return mismatch(&b, &c);
                                }
                                Type::Pair(a, d)
                            }
                            (Type::Any, Type::Pair(..)) | (Type::Pair(..), Type::Any) => Type::Any,
                            _ => return Err(Error::kind("join needs a binary relation")),
                        }
                    }
                    _ => self.same(left, right, "set operation")?,
                }
            }
        })
    }
    /// Replaces a match (#396) with conditionals on the member or the case of
    /// its subject, in the order written; the last arm is the last `else`,
    /// since the arms together name every member once.
    fn matched(
        &self,
        expression: &mut Expr,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        let Expr::Match(subject, arms) = expression else {
            unreachable!("only a match is lowered")
        };
        let ty = self.expression(subject, bound, vars)?;
        let Type::Set(sort) = &ty else {
            return Err(Error::kind(format!(
                "match needs one value of an enum or a variant, got {}",
                ty.describe()
            )));
        };
        let variant = self.model.variants.iter().find(|v| v.name == *sort);
        let members: Vec<&str> = if let Some(variant) = variant {
            variant.cases.iter().map(|case| case.tag.as_str()).collect()
        } else if let Some((_, members)) = self.model.enums.iter().find(|(name, _)| name == sort) {
            members.iter().map(String::as_str).collect()
        } else {
            return Err(Error::kind(format!(
                "match needs one value of an enum or a variant, got {}",
                ty.describe()
            )));
        };
        if !self.singular(subject, bound) {
            return Err(Error::kind(format!(
                "match needs one {sort}. {}",
                self.may_be_empty(subject, bound)
            )));
        }
        // The names as written, for the messages: a member that several
        // enums declare has an internal name per enum.
        let internal = |written: &str| {
            self.shared
                .get(written)
                .and_then(|owners| owners.iter().find(|(owner, _)| owner == sort))
                .map_or_else(|| written.to_owned(), |(_, internal)| internal.clone())
        };
        let written = |member: &str| {
            self.shared
                .iter()
                .find(|(_, owners)| owners.iter().any(|(_, internal)| internal == member))
                .map_or(member, |(name, _)| name.as_str())
                .to_owned()
        };
        let mut left = members.clone();
        for arm in arms.iter_mut() {
            if let Some(payload) = &arm.payload
                && (variant.is_none()
                    || self
                        .model
                        .case(&arm.cases[0])
                        .is_some_and(|(_, case)| case.payload.is_none()))
            {
                return Err(Error::kind(format!(
                    "{} has no payload to name {payload}",
                    arm.cases[0]
                )));
            }
            for case in &mut arm.cases {
                let name = internal(case);
                if !members.contains(&name.as_str()) {
                    return Err(Error::kind(format!(
                        "{case} is not a {} of {sort}, which match reads",
                        if variant.is_some() { "case" } else { "member" }
                    )));
                }
                let Some(at) = left.iter().position(|member| *member == name) else {
                    return Err(Error::kind(format!("match has {case} twice")));
                };
                left.remove(at);
                *case = name;
            }
        }
        if !left.is_empty() {
            let left: Vec<String> = left.into_iter().map(written).collect();
            return Err(Error::kind(format!(
                "match does not say what to do for {} of {sort}",
                left.join(", ")
            )));
        }
        // The arms are checked under what the conditionals before them say,
        // as `if` and `else if` are.
        let mut otherwise = self.clone();
        let mut scopes = Vec::with_capacity(arms.len());
        let mut conditions = Vec::with_capacity(arms.len());
        for arm in arms.iter() {
            let test = |case: &String| {
                if variant.is_some() {
                    Formula::HasTag((**subject).clone(), case.clone())
                } else {
                    Formula::Compare(
                        Compare::Equal,
                        (**subject).clone(),
                        Expr::Name(case.clone()),
                    )
                }
            };
            let mut tests = arm.cases.iter().map(test);
            let first = tests.next().expect("an arm names a case");
            let condition = Formula::And(vec![tests.fold(first, |left, right| {
                Formula::Or(Box::new(left), Box::new(right))
            })]);
            let mut scope = otherwise.clone();
            scope.assume(&condition, bound);
            scopes.push(scope);
            otherwise = otherwise.otherwise(&condition, bound);
            conditions.push(condition);
        }
        // A member that several enums declare waits for the type of another
        // arm.
        let mut result = expected.clone();
        let mut order: Vec<usize> = (0..arms.len()).collect();
        if matches!(expected, Type::Any)
            && let Some(first) = arms
                .iter()
                .position(|arm| !self.awaits_type(&arm.value, bound))
        {
            order.remove(first);
            order.insert(0, first);
        }
        let mut found = None;
        for index in order {
            let arm = &mut arms[index];
            let ty = scopes[index].arm(arm, subject, &result, bound, vars)?;
            if matches!(result, Type::Any) {
                result = ty.clone();
            }
            found = Some(match found {
                None => ty,
                Some(earlier) => self.same(earlier, ty, "match arms")?,
            });
        }
        let mut arms = std::mem::take(arms).into_iter().zip(conditions).rev();
        let (last, _) = arms.next().expect("the arms name every member");
        *expression = arms.fold(last.value, |no, (arm, condition)| {
            Expr::If(Box::new(condition), Box::new(arm.value), Box::new(no))
        });
        Ok(found.expect("the arms name every member"))
    }

    /// The value of an arm, where its name for the payload stands for
    /// `payload(e, C)`.
    fn arm(
        &self,
        arm: &mut MatchArm,
        subject: &Expr,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        let Some(name) = &arm.payload else {
            return self.expecting(&mut arm.value, expected, bound, vars);
        };
        let case = &arm.cases[0];
        // An expansion was checked where it was written.
        if self.expanded_binders.is_none() {
            self.fresh(name, bound)?;
        }
        let payload = Expr::Payload(Box::new(subject.clone()), case.clone());
        let nodes = binding_value_nodes(&payload, &self.model.limits, "match")?;
        let own = Nodes::budget(&self.model.limits);
        let (mut values, remaining, site) = match self.local_bindings {
            // Without bindings there is no budget either.
            Some(((values, _), site)) if values.is_empty() => (BTreeMap::new(), &own, site),
            Some(((values, remaining), site)) => (BTreeMap::clone(values), remaining, site),
            None if self.transition => (BTreeMap::new(), &own, BindingSite::Transition),
            None => (BTreeMap::new(), &own, BindingSite::Update),
        };
        values.insert(
            name.clone(),
            BindingValue {
                expression: payload,
                nodes,
            },
        );
        Checker {
            local_bindings: Some(((&values, remaining), site)),
            ..self.clone()
        }
        .expecting(&mut arm.value, expected, bound, vars)
    }

    fn field_projection(&self, receiver: &Type, field: &str, bound: &Bound) -> Option<Type> {
        let field_sort = |sort| {
            let record = self.model.record(sort)?;
            let index = record.field_index(field)?;
            Some(record.fields[index].1.clone())
        };
        match receiver {
            Type::Set(sort) => Some(Type::Set(field_sort(sort)?)),
            Type::Pair(key, sort) => Some(Type::Pair(key.clone(), field_sort(sort)?)),
            Type::Any => (!bound.contains_key(field)
                && self.binding(field).is_none()
                && !self.sigs.contains(field)
                && self.model.member(field).is_none()
                && !self.shared.contains_key(field)
                && self.model.relation(field).is_none()
                && self.model.field(field).is_some())
            .then_some(Type::Any),
        }
    }

    fn formula(&self, formula: &mut Formula, bound: &Bound, vars: bool) -> Result<(), Error> {
        match formula {
            Formula::BesideConnective(..) => {
                let Formula::BesideConnective(comparison, at) =
                    std::mem::replace(formula, Formula::And(Vec::new()))
                else {
                    unreachable!("matched a comparison beside a connective");
                };
                *formula = *comparison;
                self.formula(formula, bound, vars)?;
                if let Formula::Compare(_, left, _) = formula
                    && self.expression(&mut left.clone(), bound, vars)?
                        == Type::Set(BOOL.to_owned())
                {
                    if self.operand_error.get().is_none() {
                        self.operand_error.set(Some(at));
                    }
                    return Err(Error::kind(
                        "an = or != between Bool values beside and, or or implies reads two ways, \
                         (a = b) or c and a = (b or c); add parentheses",
                    ));
                }
            }
            // The parser reads `#e = 2` as an integer comparison from its
            // first token; a binding or derive of a count or a literal on
            // the left of `=` or `!=` reads the same (#282).
            Formula::Compare(
                operator @ (Compare::Equal | Compare::NotEqual),
                Expr::Name(name),
                _,
            ) if self.binding(name).is_some_and(|(value, ..)| {
                matches!(value.expression, Expr::Count(_) | Expr::Literal(_))
            }) =>
            {
                let operator = match operator {
                    Compare::Equal => IntCompare::Equal,
                    _ => IntCompare::NotEqual,
                };
                let Formula::Compare(_, left, right) =
                    std::mem::replace(formula, Formula::And(Vec::new()))
                else {
                    unreachable!("matched a comparison");
                };
                *formula = Formula::Ints(operator, Int::Value(left), Parser::int(right, None));
                return self.formula(formula, bound, vars);
            }
            Formula::Compare(operator, left, right) => {
                let truth = *operator == Compare::Equal
                    && matches!(right, Expr::Name(name) if name == "true");
                // A shared enum member takes its enum from the other side.
                let (left, right) = if self.awaits_type(left, bound) {
                    let right = self.expression(right, bound, vars)?;
                    (self.expecting(left, &right, bound, vars)?, right)
                } else {
                    let left = self.expression(left, bound, vars)?;
                    if truth && left != Type::Set(BOOL.to_owned()) {
                        return Err(Error::kind(format!(
                            "expected a comparison, or an expression of Bool; got {}",
                            left.describe()
                        )));
                    }
                    let right = self.expecting(right, &left, bound, vars)?;
                    (left, right)
                };
                self.same(left, right, "comparison")?;
            }
            Formula::Ints(operator @ (IntCompare::Equal | IntCompare::NotEqual), left, right) => {
                if let Some(sets) = self.integer_equality(*operator, left, right, bound, vars)? {
                    *formula = sets;
                }
            }
            Formula::Ints(operator, left, right) => {
                let shared = |int: &Int| match int {
                    Int::Value(side) | Int::LocatedValue(side, _) => {
                        self.shared_member(side, bound).is_some()
                    }
                    _ => false,
                };
                if shared(left) || shared(right) {
                    *formula = self.shared_comparison(*operator, left, right, bound, vars)?;
                    return Ok(());
                }
                let counts = self.counts(left) || self.counts(right);
                let mut enums = [None, None];
                for (int, member) in [&mut *left, &mut *right].into_iter().zip(&mut enums) {
                    if (self.count_or_literal(int, counts, bound, vars)?).is_some() {
                        continue;
                    }
                    let start = int.start();
                    let mut value = int.take();
                    *member = (self.comparison_operand(&mut value, bound, vars))
                        .map_err(|error| self.at_operand(start, error))?;
                    *int = Int::Value(value);
                }
                match (enums, &mut *left, &mut *right) {
                    ([None, None], ..) => {}
                    ([Some(a), Some(b)], Int::Value(left), Int::Value(right)) if a == b => {
                        let left = std::mem::replace(left, Expr::None);
                        let right = std::mem::replace(right, Expr::None);
                        *formula = self.compare_members(&a, *operator, left, right);
                    }
                    ([a, b], ..) => {
                        let describe =
                            |sort: Option<String>| sort.unwrap_or_else(|| "an integer".to_owned());
                        return Err(Error::kind(format!(
                            "a comparison needs two members of one ordered enum, or two integers; \
                             got {} and {}",
                            describe(a),
                            describe(b)
                        )));
                    }
                }
            }
            Formula::HasTag(value, tag) => self.variant_subject(value, tag, bound, vars)?,
            Formula::Mult(..) | Formula::Empty(_) => self.multiplicity(formula, bound, vars)?,
            Formula::Not(inner) => self.formula(inner, bound, vars)?,
            Formula::And(_) => self.clone().guard(formula, bound, vars)?,
            Formula::Or(left, right) => {
                self.formula(left, bound, vars)?;
                self.formula(right, bound, vars)?;
            }
            Formula::Implies(left, right) => {
                let mut branch = self.clone();
                branch.guard(left, bound, vars)?;
                branch.formula(right, bound, vars)?;
            }
            Formula::Quantified(_, variable, sig, domain, body) => {
                self.binder_sort(variable, sig, domain, bound, vars)?;
                self.bound_formula(variable, sig, domain.as_deref(), body, bound, vars)?;
            }
        }
        Ok(())
    }
    fn check_numeric_sort(&self, sort: &str) -> Result<(), Error> {
        let (_, high) = self
            .model
            .scope
            .ints
            .ok_or_else(|| Error::kind("Int and Nat need a scope Int = lo..hi"))?;
        if sort == NAT && high < 0 {
            return Err(Error::kind(
                "the Int scope needs a nonnegative value for Nat",
            ));
        }
        Ok(())
    }
    /// The sort a set expression bounding a variable ranges over (#242):
    /// atoms, values or integers, but one set of a known sort.
    /// The sorts of the type written for `name` are declared.
    fn declared_sorts(&self, owner: &str, name: &str, shape: &Shape) -> Result<(), Error> {
        match (shape.sorts().into_iter()).find(|sort| !self.sigs.contains(sort)) {
            Some(sort) => Err(Error::kind(format!(
                "{owner}: unknown sort {sort} for {name}"
            ))),
            None => Ok(()),
        }
    }

    /// The type of `fold(x: S, acc = init | e)` (#386).
    fn fold(
        &self,
        fold: &mut Fold,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        let domain = self.expression(&mut fold.domain, bound, vars)?;
        let sequence = match &domain {
            Type::Set(sort) => self.model.sequence(sort),
            _ => None,
        };
        fold.element_sort = match (&domain, sequence) {
            (_, Some(sequence)) if self.singular(&fold.domain, bound) => sequence.element.clone(),
            (_, Some(sequence)) => {
                return Err(Error::kind(format!(
                    "fold visits one sequence, and this value may be empty or hold several of {}",
                    sequence.name
                )));
            }
            (Type::Set(sort), None) if fold.ends(self.model).is_some() => sort.clone(),
            _ => {
                return Err(Error::kind(format!(
                    "fold visits its domain in order, and this one is {}, which has no order. Use a sequence, a range lo..hi or a range sort, or add up a set with sum(x: S | e)",
                    domain.describe()
                )));
            }
        };
        let written = fold.accumulator_type.is_some();
        let carried = match &fold.accumulator_type {
            Some(shape) => {
                self.declared_sorts("fold", &fold.accumulator, shape)?;
                let shape = shape.clone();
                let wanted = Self::shape(&shape);
                let found = self.expecting(&mut fold.init, &wanted, bound, vars)?;
                if let Some((unfit, _)) = self.unfit(&fold.init, &found, &shape, bound) {
                    return Err(Error::kind(format!(
                        "fold starts {}: {} from a value of that type, and this one {unfit}",
                        fold.accumulator,
                        shape.written(),
                    )));
                }
                shape
            }
            None => self.starting_type(fold, expected, bound, vars)?,
        };
        // No checker lists the keys of what a fold carries, so they may be
        // integers, which no declared relation starts at.
        if let Shape::Binary { from, mult, .. } = &carried
            && self.model.is_value(from)
            && !numeric_sort(from)
        {
            let name = format!("fold: {}", fold.accumulator);
            check_record_key(self.model, &name, from, *mult)?;
        }
        let element_sort = fold.element_sort.clone();
        let visited = sequence.is_none().then_some(&fold.domain);
        let (accumulator, body) = (&mut fold.accumulator, &mut fold.body);
        let name = accumulator.clone();
        self.binding_scope(
            &mut fold.element,
            &element_sort,
            visited,
            bound,
            |checker, inner| {
                checker.accumulator_scope(accumulator, &carried, inner, |checker, inner| {
                    let wanted = Self::shape(&carried);
                    let next = checker.expecting(body, &wanted, inner, vars)?;
                    let Some((unfit, wider)) = checker.unfit(body, &next, &carried, inner) else {
                        return Ok(());
                    };
                    let kept = match &carried {
                        Shape::Unary {
                            mult: Mult::One, ..
                        } if !written => format!(
                            "the next accumulator, one value of the type it starts with ({})",
                            wanted.describe()
                        ),
                        shape => format!("the next {name}: {}", shape.written()),
                    };
                    let advice = wider.map_or_else(String::new, |wider| {
                        let kind = match wider {
                            Shape::Unary {
                                mult: Mult::Set, ..
                            } if carried.mult() == Mult::One => "a set",
                            _ => "it",
                        };
                        format!("; write {name}: {} = … to carry {kind}", wider.written())
                    });
                    Err(Error::kind(format!(
                        "each step of fold gives {kept}. This value {unfit}{advice}"
                    )))
                })
            },
        )?;
        let ty = Self::shape(&carried);
        match carried {
            Shape::Unary {
                sig,
                mult: Mult::One,
            } => fold.accumulator_sort = sig,
            shape => fold.accumulator_type = Some(shape),
        }
        Ok(ty)
    }

    /// The type of an accumulator with none written, from its first value:
    /// one value, or a relation with as few values for a key as `init` is
    /// known to hold (#440). Its integers are carried as `Int` (#386).
    fn starting_type(
        &self,
        fold: &mut Fold,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Shape, Error> {
        let name = &fold.accumulator;
        let carried = |start: String, expected: Option<&String>| match expected {
            _ if self.model.is_integer_sort(&start) => INT.to_owned(),
            Some(sort) if self.model.subsort(&start, sort) => sort.clone(),
            _ => start,
        };
        match self.expecting(&mut fold.init, expected, bound, vars)? {
            Type::Set(start) if self.singular(&fold.init, bound) => Ok(Shape::Unary {
                sig: carried(
                    start,
                    match expected {
                        Type::Set(sort) => Some(sort),
                        _ => None,
                    },
                ),
                mult: Mult::One,
            }),
            Type::Set(start) => Err(Error::kind(format!(
                "fold starts from one {start}, and this value may be empty or hold several; write {name}: set {start} = … to carry a set"
            ))),
            Type::Pair(from, to) => {
                let rows = self.rows(&fold.init, bound);
                Ok(Shape::Binary {
                    mult: match (self.covers(&rows, &from), rows.lone) {
                        (true, true) => Mult::One,
                        (true, false) => Mult::Some,
                        (false, true) => Mult::Lone,
                        (false, false) => Mult::Set,
                    },
                    // A range sort says which keys have a value.
                    from: if numeric_sort(&from) {
                        INT.to_owned()
                    } else {
                        from
                    },
                    to: carried(
                        to,
                        match expected {
                            Type::Pair(_, sort) => Some(sort),
                            _ => None,
                        },
                    ),
                })
            }
            Type::Any => Err(Error::kind(format!(
                "fold starts from one value, and this one is none; write its type, as in {name}: set S = none or {name}: K -> lone V = none"
            ))),
        }
    }

    /// Why a value is not one that an accumulator of type `shape` holds, with
    /// the wider type that would hold it (#440). No checker looks at a value
    /// between two steps, so what `shape` says is shown here.
    fn unfit(
        &self,
        value: &Expr,
        found: &Type,
        shape: &Shape,
        bound: &Bound,
    ) -> Option<(String, Option<Shape>)> {
        // `Int` holds every integer.
        let integers = |held: &str, sort: &str| {
            self.model.is_integer_sort(held) && self.model.is_integer_sort(sort)
        };
        let other = |wider: Option<Shape>| (format!("is {}", found.describe()), wider);
        match (shape, found) {
            (Shape::Unary { sig, mult }, _) => {
                let wanted = Self::shape(shape);
                if !self.fits_argument(value, found, &wanted, bound) {
                    if let Some(outside) = self.outside(value, &wanted, false, bound) {
                        return Some((outside, None));
                    }
                    return Some(other(match found {
                        Type::Set(held) if integers(held, sig) => Some(Shape::Unary {
                            sig: INT.to_owned(),
                            mult: *mult,
                        }),
                        _ => None,
                    }));
                }
                (*mult == Mult::One && !self.singular(value, bound)).then(|| {
                    let wider = Shape::Unary {
                        sig: sig.clone(),
                        mult: Mult::Set,
                    };
                    let several = "may be empty or hold several values".to_owned();
                    (several, Some(wider))
                })
            }
            (Shape::Binary { from, to, mult }, Type::Pair(key, held)) => {
                if !self.model.subsort(key, from)
                    && (!self.integers(key, from) || self.model.range(from).is_none())
                {
                    return Some(other(None));
                }
                if !self.model.subsort(held, to) {
                    return Some(other(integers(held, to).then(|| Shape::Binary {
                        from: from.clone(),
                        to: INT.to_owned(),
                        mult: *mult,
                    })));
                }
                if !self.model.subsort(key, from) {
                    let kept = self.every_key(value, bound, &mut |checker, keys| match keys {
                        RowKeys::Of(sort) => checker.within(&sort, from),
                        RowKeys::In(keys) => checker.inside(keys, from, bound),
                    });
                    if !kept {
                        return Some((
                            format!(
                                "has keys that may be outside {from}; check that a key is in {from} before a row is added"
                            ),
                            None,
                        ));
                    }
                }
                self.lacking(value, from, *mult, bound)
                    .map(|(shown, known)| {
                        let wider = Shape::Binary {
                            from: from.clone(),
                            to: to.clone(),
                            mult: known,
                        };
                        (format!("is not known to hold {shown}"), Some(wider))
                    })
            }
            // `none` has no row for any key.
            (Shape::Binary { from, .. }, Type::Any) => self
                .lacking(value, from, shape.mult(), bound)
                .map(|(shown, _)| (format!("is not known to hold {shown}"), None)),
            _ => Some(other(None)),
        }
    }

    fn check_domain_sort(&self, sort: &str) -> Result<(), Error> {
        if numeric_sort(sort) {
            self.check_numeric_sort(sort)
        } else if self.model.is_value(sort) {
            Ok(())
        } else {
            self.check_atom_sort(sort)
        }
    }
    /// Resolves the binder `variable: sort` or `variable: domain` of a
    /// quantifier or `select`. A name that is not a sort but a relation,
    /// a bound variable, a binding or an enum member is a set expression
    /// (#242). A set expression is checked outside the binder, so the
    /// variable is not in scope in its own domain; its sort is recorded.
    fn binder_sort(
        &self,
        variable: &str,
        sort: &mut String,
        domain: &mut Option<Box<Expr>>,
        bound: &Bound,
        vars: bool,
    ) -> Result<(), Error> {
        if domain.is_none()
            && !self.sigs.contains(sort.as_str())
            && !self.model.is_value(sort)
            && (self.model.relation(sort).is_some()
                || bound.contains_key(sort.as_str())
                || (self.relation_params).is_some_and(|params| params.contains_key(sort.as_str()))
                || (self.expanded_binders.as_ref())
                    .is_some_and(|binders| binders.contains_key(sort.as_str()))
                || self.binding(sort).is_some()
                || self.model.member(sort).is_some()
                || self.shared.contains_key(sort.as_str()))
        {
            *domain = Some(Box::new(Expr::Name(std::mem::take(sort))));
        }
        let Some(domain) = domain else {
            // `Int` and `Nat` are the scope's integers, in `select` as in
            // `all` and `some` (#267).
            if numeric_sort(sort) {
                return self.check_numeric_sort(sort);
            }
            if self.model.is_finite_record(sort) {
                return check_enumerable(self.model, sort);
            }
            if self.model.is_value(sort) {
                let example = self
                    .model
                    .relations
                    .iter()
                    .find_map(|relation| match &relation.shape {
                        Shape::Unary { sig, .. } if sig == sort => Some(relation.name.clone()),
                        Shape::Binary { from, .. } if from == sort => {
                            Some(format!("keys({})", relation.name))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "a set of values".into());
                return Err(Error::kind(format!(
                    "quantifying over {sort}: only atoms and records of atoms are quantified, other values have no fixed set. Bound the variable by a set expression instead, such as all {variable}: {example} | …"
                )));
            }
            return self.check_atom_sort(sort);
        };
        let carrier = match self.expression(domain, bound, vars)? {
            Type::Set(carrier) => carrier,
            Type::Any => {
                return Err(Error::kind(format!(
                    "the domain of {variable} has no known sort: none and {{}} are empty sets of any sort"
                )));
            }
            Type::Pair(..) => {
                return Err(Error::kind(format!(
                    "the domain of {variable} is a binary relation; bind a variable to a set"
                )));
            }
        };
        self.check_domain_sort(&carrier)?;
        *sort = carrier;
        Ok(())
    }
    /// The type of a parameter of an `always reachable` property (#443): one
    /// that `all parameter: sort` takes. A set would have to be read in some
    /// state, and `unless` already says in which.
    fn asked_sort(&self, check: &str, parameter: &str, sort: &str) -> Result<(), Error> {
        if numeric_sort(sort) {
            return self.check_numeric_sort(sort);
        }
        if self.model.is_finite_record(sort) {
            return check_enumerable(self.model, sort);
        }
        if self.model.is_value(sort) {
            return Err(Error::kind(format!(
                "{check}: parameter {parameter}: the values of {sort} are not a fixed set; ask about an entity, an enum, Int, Nat or a data type of those entities and enums"
            )));
        }
        if self.model.relation(sort).is_some() || self.binding(sort).is_some() {
            return Err(Error::kind(format!(
                "{check}: parameter {parameter} needs a type, not the set {sort}; leave values out with unless {{ {parameter} not in {sort} }}"
            )));
        }
        if !self.sigs.contains(sort) {
            return Err(Error::kind(format!(
                "{check}: unknown type {sort} for parameter {parameter}"
            )));
        }
        Ok(())
    }
    /// The behaviors whose parameters are bounded by a set expression
    /// (#321), with each such parameter's sort set to the element sort of
    /// its set and the set recorded as its domain, in `target` and in a
    /// copy of the checked model; `None` when no parameter has a domain. A
    /// plain name that is not a sort but a relation, an earlier parameter,
    /// a derivation or an enum member is a set, as in a quantifier's binder
    /// (#242). A
    /// domain reads the state and the parameters before it.
    fn domain_sorts(
        &self,
        target: &mut Model,
        locations: &Locations,
    ) -> Result<Option<Model>, Error> {
        let mut resolved: Option<Model> = None;
        for (index, action) in self.model.actions.iter().enumerate() {
            let mut bound = Bound::new();
            for (position, (param, sort)) in action.params.iter().enumerate() {
                let mut sort = sort.clone();
                let mut domain = action.domains.get(param).cloned().map(Box::new);
                // A later parameter is named here so that its error says
                // so; a derivation is a set as in `all x: pending`.
                let named_set = domain.is_none()
                    && !self.sigs.contains(sort.as_str())
                    && !self.model.is_value(&sort)
                    && (self.model.relation(&sort).is_some()
                        || bound.contains_key(&sort)
                        || action.params[position + 1..]
                            .iter()
                            .any(|(later, _)| *later == sort)
                        || self.binding(&sort).is_some()
                        || self.model.member(&sort).is_some()
                        || self.shared.contains_key(&sort));
                if domain.is_some() || named_set {
                    locations.enter(&action.name);
                    let behavior = &action.name;
                    // The names a domain reads: as checked, where a field
                    // label is no longer a name, else as written, where
                    // the parameter or a later one is what fails to check.
                    let reads = |domain: &Expr| operators::Names::of(domain).free;
                    let dependency = |read: &BTreeSet<String>| {
                        if read.contains(param) {
                            return Some(Error::kind(format!(
                                "{behavior}: the domain of {param} reads {param} itself; a domain reads the state and the parameters before it"
                            )));
                        }
                        action.params[position + 1..]
                            .iter()
                            .find(|(later, _)| read.contains(later))
                            .map(|(later, _)| Error::kind(format!(
                                "{behavior}: the domain of {param} reads {later}, a later parameter of {behavior}; a domain reads the state and the parameters before it"
                            )))
                    };
                    let written = domain.clone();
                    let as_written = written
                        .as_deref()
                        .cloned()
                        .unwrap_or_else(|| Expr::Name(sort.clone()));
                    if let Err(error) =
                        self.binder_sort(param, &mut sort, &mut domain, &bound, true)
                    {
                        return Err(dependency(&reads(&as_written)).unwrap_or_else(|| {
                            Error::kind(format!("{behavior}: {}", error.message))
                        }));
                    }
                    if let Some(error) = domain.as_deref().map(reads).as_ref().and_then(dependency)
                    {
                        return Err(error);
                    }
                    // The set as written: the checked guard rewrites it.
                    let domain = *written
                        .unwrap_or_else(|| Box::new(Expr::Name(action.params[position].1.clone())));
                    for model in [
                        &mut *target,
                        resolved.get_or_insert_with(|| self.model.clone()),
                    ] {
                        let action = &mut model.actions[index];
                        action.params[position].1 = sort.clone();
                        action.domains.insert(param.clone(), domain.clone());
                    }
                }
                bound.insert(param.clone(), sort);
            }
        }
        Ok(resolved)
    }
    /// `{a, b}` (#242): each element is one value or atom (or one pair),
    /// all of one sort; the literal becomes their union, and `{}` is
    /// `none`. Elements that need the expected type are checked last, so
    /// the others can supply it.
    fn set_literal(
        &self,
        expression: &mut Expr,
        expected: &Type,
        bound: &Bound,
        vars: bool,
    ) -> Result<Type, Error> {
        let Expr::SetLiteral(items) = expression else {
            unreachable!("a set literal")
        };
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&index| self.awaits_type(&items[index], bound));
        let mut result = Type::Any;
        for index in order {
            let item = &mut items[index];
            let hint = if matches!(expected, Type::Any) {
                result.clone()
            } else {
                expected.clone()
            };
            let found = self.expecting(item, &hint, bound, vars)?;
            let single = self.singular(item, bound)
                || matches!(item, Expr::Binary(SetOp::Product, left, right)
                    if self.singular(left, bound) && self.singular(right, bound));
            if !single {
                return Err(Error::kind(format!(
                    "a set literal lists single values: element {} is not one value or atom. Join sets with +",
                    index + 1
                )));
            }
            result = self.same(result, found, "set literal")?;
        }
        *expression = std::mem::take(items)
            .into_iter()
            .reduce(|left, right| Expr::Binary(SetOp::SetUnion, Box::new(left), Box::new(right)))
            .unwrap_or(Expr::None);
        Ok(result)
    }
    fn check_atom_sort(&self, sig: &str) -> Result<(), Error> {
        if self.model.is_value(sig) {
            return Err(Error::kind(format!(
                "quantifying over {sig}: only atoms are quantified, values have no fixed set"
            )));
        }
        if !self.sigs.contains(sig) {
            return Err(Error::kind(format!("unknown entity {sig}")));
        }
        Ok(())
    }
    fn bound_formula(
        &self,
        variable: &mut String,
        sort: &str,
        domain: Option<&Expr>,
        body: &mut Formula,
        bound: &Bound,
        vars: bool,
    ) -> Result<(), Error> {
        self.binding_scope(variable, sort, domain, bound, |checker, inner| {
            checker.formula(body, inner, vars)
        })
    }
    /// Check `check` with `variable` bound to one atom of `sort`, renaming
    /// the variable when an expanded definition reuses an outer name.
    fn binding_scope<T>(
        &self,
        variable: &mut String,
        sort: &str,
        domain: Option<&Expr>,
        bound: &Bound,
        check: impl FnOnce(&Self, &Bound) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let checker = self.unshadowed(variable, bound)?;
        let mut inner = bound.clone();
        inner.insert(variable.clone(), sort.to_owned());
        // Only integers and the values of a sum may be fewer than their sort.
        if let Some(domain) = domain
            && (self.model.is_integer_sort(sort)
                || self.model.sums.iter().any(|(sum, _)| sum == sort))
        {
            let mut within = checker.into_owned();
            within.lies_in(&Expr::Name(variable.clone()), domain);
            return check(&within, &inner);
        }
        check(&checker, &inner)
    }

    /// As `binding_scope`, for the accumulator of a fold: one value, or a
    /// relation or a set, whose name reads as one of the model's (#440).
    fn accumulator_scope<T>(
        &self,
        variable: &mut String,
        shape: &Shape,
        bound: &Bound,
        check: impl FnOnce(&Checker, &Bound) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if let Shape::Unary {
            sig,
            mult: Mult::One,
        } = shape
        {
            return self.binding_scope(variable, sig, None, bound, check);
        }
        let checker = self.unshadowed(variable, bound)?;
        let mut carried = self.relation_params.cloned().unwrap_or_default();
        carried.insert(variable.clone(), shape.clone());
        check(
            &Checker {
                relation_params: Some(&carried),
                ..checker.into_owned()
            },
            bound,
        )
    }

    /// The checker of what `variable` binds in: a name of its own, which an
    /// expression expanded where another has it gets here.
    fn unshadowed(&self, variable: &mut String, bound: &Bound) -> Result<Cow<'_, Self>, Error> {
        let derived_name = |name: &str| {
            self.model
                .derivations
                .iter()
                .any(|(declared, _)| declared == name)
        };
        if self.expanded_binders.is_some()
            && (bound.contains_key(variable)
                || derived_name(variable)
                || self
                    .relation_params
                    .is_some_and(|params| params.contains_key(variable)))
        {
            let name = (0..)
                .map(|index| format!("_rmodel_bound_{index}"))
                .find(|name| self.fresh(name, bound).is_ok() && !derived_name(name))
                .expect("infinitely many possible binding names");
            let mut scoped = self.clone();
            scoped
                .expanded_binders
                .as_mut()
                .expect("checking an expansion")
                .insert(std::mem::replace(variable, name.clone()), name);
            return Ok(Cow::Owned(scoped));
        }
        self.fresh(variable, bound)?;
        Ok(Cow::Borrowed(self))
    }
    fn fresh(&self, name: &str, bound: &Bound) -> Result<(), Error> {
        if bound.contains_key(name)
            || self.binding(name).is_some()
            || self
                .operators
                .is_some_and(|(operators, _)| operators.contains_key(name))
            || self.sigs.contains(name)
            || self.model.member(name).is_some()
            || self.shared.contains_key(name)
            || self.model.relation(name).is_some()
            || self
                .relation_params
                .is_some_and(|params| params.contains_key(name))
        {
            return Err(Error::kind(format!("{name} shadows another name")));
        }
        Ok(())
    }
}

/// Declarations that may precede the `model` header (issue #248): types,
/// which a file with several models shares between them.
const SHARED_DECLARATIONS: &[&str] = &[
    "ordered", "enum", "type", "sequence", "variant", "record", "data", "sig", "entity",
];

/// Move a `model NAME` header that follows shared declarations to the front,
/// keeping every token's source offset (issue #248). The parser then reads
/// the shared declarations as part of the model and refuses any that is not
/// a type, at its own position.
fn header_first(tokens: &mut [String], offsets: &mut [usize]) {
    if tokens.first().is_none_or(|token| token == "model") {
        return;
    }
    let mut depth = 0usize;
    let Some(at) = tokens.iter().position(|token| {
        match token.as_str() {
            "{" | "(" | "[" => depth += 1,
            "}" | ")" | "]" => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && token == "model"
    }) else {
        return;
    };
    let mut width = if tokens.get(at + 1).is_some_and(|token| token == "#") {
        3
    } else {
        2
    };
    // The opening brace moves with the header, so the shared declarations
    // sit inside the model's braces as the parser reads them.
    if tokens.get(at + width).is_some_and(|token| token == "{") {
        width += 1;
    }
    let width = width.min(tokens.len() - at);
    tokens[..at + width].rotate_right(width);
    offsets[..at + width].rotate_right(width);
}

/// Remove the braces of `model NAME { … }`, which hold the rest of the
/// source: the parser reads a model's declarations to the end of its tokens.
/// A brace without its match is removed too, and its model name and offset
/// returned: a declaration that took the closing brace as its own then
/// reports where it ends, and the caller reports the model otherwise.
fn unbrace(
    tokens: &mut Vec<String>,
    offsets: &mut Vec<usize>,
) -> Result<Option<(String, usize)>, ParseDiagnostic> {
    if tokens.first().is_none_or(|token| token != "model") {
        return Ok(None);
    }
    let open = if tokens.get(1).is_some_and(|token| token == "#") {
        3
    } else {
        2
    };
    let name = tokens[1..open.min(tokens.len())].concat();
    let at = |index: usize| Some(offsets[index.min(offsets.len() - 1)]);
    if tokens.get(open).is_none_or(|token| token != "{") {
        return Err(ParseDiagnostic {
            error: Error::syntax(format!(
                "model {name}: write the model's declarations inside braces, model {name} {{ … }}"
            )),
            offset: at(0),
        });
    }
    let mut depth = 0usize;
    let close = (open..tokens.len()).find(|&index| {
        match tokens[index].as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    let Some(close) = close else {
        let offset = offsets[open];
        tokens.remove(open);
        offsets.remove(open);
        return Ok(Some((name, offset)));
    };
    if close + 1 < tokens.len() {
        return Err(ParseDiagnostic {
            error: Error::syntax(format!(
                "{:?} after the closing brace of model {name}: the model's declarations go inside its braces",
                tokens[close + 1]
            )),
            offset: at(close + 1),
        });
    }
    tokens.remove(close);
    offsets.remove(close);
    tokens.remove(open);
    offsets.remove(open);
    Ok(None)
}

/// Read the model of `source` without checking it.
fn read_model(
    source: &str,
    track_locations: bool,
    limits: &Limits,
) -> Result<(Parser, Model), ParseDiagnostic> {
    if source.len() > 1 << 20 {
        return Err(ParseDiagnostic {
            error: Error::syntax("source exceeds 1 MiB"),
            offset: None,
        });
    }
    let (mut tokens, mut offsets) = tokens(source)?;
    header_first(&mut tokens, &mut offsets);
    let unclosed = unbrace(&mut tokens, &mut offsets)?;
    let boolean = tokens
        .iter()
        .any(|token| [BOOL, "true", "false"].contains(&token.as_str()));
    let mut parser = Parser {
        in_update: false,
        in_transition: None,
        tokens,
        offsets,
        locations: Locations::default(),
        track_locations,
        uses_bool: boolean,
        position: 0,
        depth: 0,
        nodes: 0,
        peak: 0,
        formulas: BTreeMap::new(),
        expressions: BTreeMap::new(),
        records: BTreeMap::new(),
        newtypes: BTreeSet::new(),
        operators: BTreeSet::new(),
        configs: Vec::new(),
        newlines: source
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '\n')
            .map(|(at, _)| at)
            .collect(),
        limits: limits.clone(),
    };
    // A record literal may name a record declared later in the text, such
    // as one from a file that the composition places after its importer
    // (plan 0166).
    (parser.records, parser.newtypes) = declared_records(&parser.tokens);
    parser.operators = declared_operators(&parser.tokens);
    let model = parser.model().map_err(|error| ParseDiagnostic {
        error,
        offset: Some(
            parser
                .offsets
                .get(parser.position)
                .copied()
                .unwrap_or_else(|| source.chars().count()),
        ),
    })?;
    // A declaration inside that took the brace as its own reports its own
    // error above; only a model that reads to the end is missing it.
    if let Some((name, open)) = unclosed {
        return Err(ParseDiagnostic {
            error: Error::syntax(format!("model {name} {{ has no closing brace")),
            offset: Some(open),
        });
    }
    parser.close_scopes(0);
    Ok((parser, model))
}

/// The internal names `shared_members` gives the members shared by
/// several enums of `source` (#227).
pub(crate) fn internal_names(
    source: &str,
    limits: &Limits,
) -> Result<BTreeSet<String>, ParseDiagnostic> {
    let (_, model) = read_model(source, false, limits)?;
    Ok(shared_member_names(&model))
}

/// The internal names of the members of `model` shared by several enums.
fn shared_member_names(model: &Model) -> BTreeSet<String> {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (enumeration, members) in &model.enums {
        for member in members {
            owners.entry(member).or_default().push(enumeration);
        }
    }
    owners
        .into_iter()
        .filter(|(_, enums)| enums.len() > 1)
        .flat_map(|(member, enums)| {
            enums
                .into_iter()
                .map(move |enumeration| shared_member_name(enumeration, member))
        })
        .collect()
}

/// The internal name of `member` of `enumeration` when several enums
/// declare `member`.
fn shared_member_name(enumeration: &str, member: &str) -> String {
    format!("{enumeration}_{member}")
}

/// The binders of `source` as the parser reads them (#227), before type
/// checking: a binder that shadows a declaration is reported, not refused.
pub(crate) fn binders(source: &str, limits: &Limits) -> Result<Vec<Binder>, ParseDiagnostic> {
    let (parser, model) = read_model(source, false, limits)?;
    let locations = &parser.locations;
    let mut declared: BTreeSet<&str> = [INT, NAT, BOOL].into_iter().collect();
    declared.extend(
        model
            .relations
            .iter()
            .map(|relation| relation.name.as_str()),
    );
    declared.extend(model.derivations.iter().map(|(name, _)| name.as_str()));
    declared.extend(model.sigs.iter().map(String::as_str));
    declared.extend(model.sig_members.values().flatten().map(String::as_str));
    for (name, members) in model.enums.iter().chain(&model.sums) {
        declared.insert(name);
        declared.extend(members.iter().map(String::as_str));
    }
    declared.extend(model.ranges.iter().map(|range| range.name.as_str()));
    declared.extend(model.records.iter().map(|record| record.name.as_str()));
    declared.extend(
        model
            .sequences
            .iter()
            .map(|sequence| sequence.name.as_str()),
    );
    declared.extend(model.variants.iter().map(|variant| variant.name.as_str()));
    declared.extend(locations.operators.keys().map(String::as_str));
    // The internal name of a shared enum member is taken too, though no
    // source writes it as a declaration: the checker refuses it as a name.
    let internal = shared_member_names(&model);
    declared.extend(internal.iter().map(String::as_str));
    let fields: BTreeSet<&str> = model
        .records
        .iter()
        .flat_map(|record| record.fields.iter().map(|(field, _)| field.as_str()))
        .collect();
    // The type checker reads a bare domain name as a sort before it looks
    // for a binder of that name (`binder_sort`), so such a name is no read.
    let mut sorts: BTreeSet<&str> = [INT, NAT, BOOL].into_iter().collect();
    sorts.extend(model.sigs.iter().map(String::as_str));
    sorts.extend(
        model
            .enums
            .iter()
            .chain(&model.sums)
            .map(|(name, _)| name.as_str()),
    );
    sorts.extend(model.ranges.iter().map(|range| range.name.as_str()));
    sorts.extend(model.records.iter().map(|record| record.name.as_str()));
    sorts.extend(
        model
            .sequences
            .iter()
            .map(|sequence| sequence.name.as_str()),
    );
    sorts.extend(model.variants.iter().map(|variant| variant.name.as_str()));
    let domain_names: BTreeSet<usize> = locations.domain_names.iter().copied().collect();
    let reads: BTreeSet<usize> = locations
        .reads
        .iter()
        .copied()
        .filter(|read| {
            !(domain_names.contains(read) && sorts.contains(parser.tokens[*read].as_str()))
        })
        .collect();
    // `transition … on b` scopes by behavior, so a parameter finds those of
    // its behavior without a pass over every transition.
    let mut on_scopes: BTreeMap<&str, Vec<std::ops::Range<usize>>> = BTreeMap::new();
    for (action, scope) in &locations.on_scopes {
        on_scopes.entry(action).or_default().push(scope.clone());
    }
    let joined: BTreeSet<usize> = locations.joined.iter().copied().collect();
    // `a.r` reads the result `r` of the behavior `a` (#404), unless a binder
    // has the name of the behavior.
    let bound: BTreeSet<&str> = (locations.binders.iter())
        .map(|binder| binder.name.as_str())
        .collect();
    let behaviors: BTreeSet<&str> = (model.actions.iter())
        .map(|action| action.name.as_str())
        .filter(|name| !bound.contains(name))
        .collect();
    let behavior_of = |read: usize| {
        let left = joined
            .contains(&read)
            .then(|| read.checked_sub(2))
            .flatten()?;
        let name = parser.tokens[left].as_str();
        let alone = left == 0 || parser.tokens[left - 1] != ".";
        (alone && behaviors.contains(name)).then_some(name)
    };
    let mut results: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for &read in &reads {
        if let Some(behavior) = behavior_of(read) {
            let result = parser.tokens[read].as_str();
            results.entry((behavior, result)).or_default().push(read);
        }
    }
    Ok(locations
        .binders
        .iter()
        .map(|binder| {
            let extra = binder
                .parameter_of
                .as_deref()
                .and_then(|action| on_scopes.get(action))
                .into_iter()
                .flatten()
                .cloned();
            let mut reads: Vec<usize> = std::iter::once(binder.scope.clone())
                .chain(extra)
                .filter(|scope| scope.start <= scope.end)
                .flat_map(|scope| reads.range(scope))
                .filter(|&&read| parser.tokens[read] == binder.name && behavior_of(read).is_none())
                .copied()
                .collect();
            reads.sort_unstable();
            reads.dedup();
            let (ambiguous, mut uses): (Vec<usize>, Vec<usize>) = reads
                .into_iter()
                .partition(|read| joined.contains(read) && fields.contains(binder.name.as_str()));
            if let Some(behavior) = &binder.parameter_of
                && let Some(read) = results.get(&(behavior.as_str(), binder.name.as_str()))
            {
                uses.extend(read);
                uses.sort_unstable();
            }
            let offsets =
                |reads: Vec<usize>| reads.into_iter().map(|read| parser.offsets[read]).collect();
            Binder {
                name: binder.name.clone(),
                offset: parser.offsets[binder.at],
                uses: offsets(uses),
                ambiguous: offsets(ambiguous),
                parameter_of: binder.parameter_of.clone(),
                shadows: declared.contains(binder.name.as_str()),
            }
        })
        .collect())
}

pub(crate) fn parse(
    source: &str,
    track_locations: bool,
    limits: &Limits,
) -> Result<crate::LocatedModel, ParseDiagnostic> {
    let (mut parser, mut model) = read_model(source, track_locations, limits)?;
    if parser.uses_bool {
        model
            .enums
            .push((BOOL.to_owned(), vec!["false".into(), "true".into()]));
    }
    let mut scope = model.scope.clone();
    model.scope_named_members(&mut scope);
    model.scope = scope;
    let configs = std::mem::take(&mut parser.configs);
    let configs = if configs.is_empty() {
        Vec::new()
    } else {
        prepare_configs(&model, configs, parser.locations.scope).map_err(|(error, offset)| {
            ParseDiagnostic {
                error,
                offset: Some(offset),
            }
        })?
    };
    let model_scope = model.scope.clone();
    if !configs.is_empty() && parser.locations.scope.is_none() {
        model.scope = declaration_scope(&model, &configs);
    }
    let state_reads = StateReads::default();
    check(
        &mut model,
        true,
        &mut parser.locations,
        track_locations.then_some(&state_reads),
    )
    .map_err(|error| ParseDiagnostic {
        error,
        offset: parser
            .locations
            .operand_error
            .get()
            .or(parser.locations.current.get()),
    })?;
    model.scope = model_scope;
    if configs.is_empty() {
        check_range_ends(&model).map_err(|(name, error)| ParseDiagnostic {
            offset: parser.locations.named.get(name).copied(),
            error,
        })?;
        if let Err(unpinned) = model.pin_constants() {
            return Err(ParseDiagnostic {
                offset: parser.locations.named.get(unpinned.name()).copied(),
                error: unpinned_without_configs(&unpinned),
            });
        }
        crate::numeric::validate_divisors(&model).map_err(|(name, error)| ParseDiagnostic {
            offset: parser.locations.named.get(&name).copied(),
            error,
        })?;
    } else {
        // Each config checks its pins; the model's own pins are resolved so
        // that a pin reading a const the model pins is a fixed value.
        let _ = model.pin_constants();
    }
    let includes = std::mem::take(&mut parser.locations.includes);
    let alternatives = std::mem::take(&mut parser.locations.alternatives);
    let results = std::mem::take(&mut parser.locations.results);
    let not_steps = std::mem::take(&mut parser.locations.not_steps);
    let expansion = includes::expand(
        &mut model,
        includes::Clauses {
            includes: &includes,
            alternatives: &alternatives,
        },
        &results,
        &not_steps,
        &mut parser.locations,
    )
    .map_err(|(error, offset)| ParseDiagnostic { error, offset })?;
    if configs.is_empty() && !alternatives.is_empty() {
        // Their conditions and returns were no part of the model before.
        // Each config checks the model with them, in its own scope.
        crate::numeric::validate_named(&model, i64::MIN..=i64::MAX).map_err(|(name, error)| {
            let named = name.and_then(|name| parser.locations.named.get(name));
            ParseDiagnostic {
                error,
                offset: named.copied(),
            }
        })?;
        crate::numeric::validate_divisors(&model).map_err(|(name, error)| ParseDiagnostic {
            offset: parser.locations.named.get(&name).copied(),
            error,
        })?;
    }
    includes::reject_primes(&model).map_err(|(error, behavior)| ParseDiagnostic {
        error,
        offset: parser.locations.named.get(&behavior).copied(),
    })?;
    for config in configs {
        let checked = check_config(&model, &config)?;
        model.configs.push(checked);
    }
    Ok(crate::LocatedModel {
        model,
        declarations: parser.locations.named,
        model_offset: parser.locations.model_offset,
        descriptions: parser.locations.descriptions,
        state_reads: state_reads.into_inner(),
        update_branches: parser.locations.update_branches,
        included: expansion.included,
        include_writers: expansion.writers,
        alternatives: expansion.alternatives,
        guards: parser.locations.guards,
    })
}

/// A `config` block whose names, pins and expectations have been resolved
/// against the model's declarations, before type checking.
struct PreparedConfig {
    name: String,
    offset: usize,
    /// One `rel = value` per pinned relation, at the offset of its first pin.
    pins: Vec<(Formula, usize)>,
    scope: Scope,
    scope_offset: usize,
    checks: Option<BTreeSet<String>>,
    expectations: BTreeMap<String, Expectation>,
}

const PIN_FORM: &str = "a pin is `rel = value` or `Member.rel = value`";

/// Resolve each config against the declarations (plan 0166). A pin names a
/// `rel`, whole (`cap = 1`) or per member of the enum it starts at
/// (`R1.seq = 1`); per-member pins must cover every member and are gathered
/// into one value, so every pin is a fixed value. Expectations name a
/// property with a verdict of its kind.
fn prepare_configs(
    model: &Model,
    raw: Vec<RawConfig>,
    model_scope: Option<usize>,
) -> Result<Vec<PreparedConfig>, (Error, usize)> {
    let mut names = BTreeSet::new();
    let mut prepared = Vec::new();
    // The model is not checked yet, so members shared by several enums still
    // have their source names; checking gives them these internal names.
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (enumeration, members) in &model.enums {
        for member in members {
            owners.entry(member).or_default().push(enumeration);
        }
    }
    let internal_names: BTreeSet<String> = owners
        .iter()
        .filter(|(_, enums)| enums.len() > 1)
        .flat_map(|(member, enums)| enums.iter().map(move |e| format!("{e}_{member}")))
        .collect();
    let shared = |member: &str| owners.get(member).is_some_and(|enums| enums.len() > 1);
    for config in raw {
        let name = config.name;
        let fail =
            |at: usize, message: String| (Error::kind(format!("config {name}: {message}")), at);
        if !names.insert(name.clone()) {
            return Err((
                Error::kind(format!("duplicate config {name}")),
                config.offset,
            ));
        }
        let rel = |relation: &str, at: usize| match model.relation(relation) {
            Some(found) if !found.var => Ok(found),
            Some(_) => Err(fail(
                at,
                format!("{relation} is a var; a config pins rel values"),
            )),
            None => Err(fail(at, format!("{relation} is not a rel"))),
        };
        let twice = |relation: &str, at: usize| {
            (
                Error::kind(format!("config {name} pins {relation} twice")),
                at,
            )
        };
        let mut whole: Vec<(String, Expr, usize)> = Vec::new();
        let mut members: BTreeMap<String, (usize, BTreeMap<String, Expr>)> = BTreeMap::new();
        for (formula, at) in config.pins {
            let mut written = BTreeSet::new();
            inspect_formula(&formula, &mut Nodes::of(&model.limits), 0, &mut written)
                .map_err(|error| (error, at))?;
            if let Some(internal) = internal_names.iter().find(|name| written.contains(*name)) {
                return Err(fail(at, format!("unknown name {internal}")));
            }
            let (target, value) = match formula {
                // `value = c` pins `c`, as it does in a fact.
                Formula::Compare(Compare::Equal, value, target)
                    if !names_relation(model, &value) && names_relation(model, &target) =>
                {
                    (target, value)
                }
                Formula::Compare(Compare::Equal, target, value) => (target, value),
                Formula::Empty(target) => (target, Expr::None),
                // `1 = k`, `-1 = k` and `#s = k` parse as integer comparisons
                // because they start like an integer.
                Formula::Ints(
                    IntCompare::Equal,
                    value,
                    Int::Value(target) | Int::LocatedValue(target, _),
                ) if names_relation(model, &target) => (target, value.expression()),
                _ => {
                    return Err(fail(at, PIN_FORM.into()));
                }
            };
            match target {
                Expr::Name(relation) => {
                    rel(&relation, at)?;
                    if members.contains_key(&relation)
                        || whole.iter().any(|(pinned, ..)| *pinned == relation)
                    {
                        return Err(twice(&relation, at));
                    }
                    whole.push((relation, value, at));
                }
                Expr::Binary(SetOp::Join, member, relation) => {
                    let (Expr::Name(member), Expr::Name(relation)) = (*member, *relation) else {
                        return Err(fail(at, PIN_FORM.into()));
                    };
                    let found = rel(&relation, at)?;
                    // A member shared by several enums is the one of `from`.
                    let of_from = |from: &str| {
                        model
                            .enums
                            .iter()
                            .any(|(enumeration, all)| enumeration == from && all.contains(&member))
                    };
                    match &found.shape {
                        Shape::Binary { from, .. } if of_from(from) => {}
                        Shape::Binary { from, .. } => {
                            return Err(fail(
                                at,
                                format!(
                                    "{member}.{relation}: a per-member pin needs a member of {from}"
                                ),
                            ));
                        }
                        Shape::Unary { .. } => {
                            return Err(fail(
                                at,
                                format!("{member}.{relation}: {relation} is not a binary rel"),
                            ));
                        }
                    };
                    if whole.iter().any(|(pinned, ..)| *pinned == relation) {
                        return Err(twice(&relation, at));
                    }
                    let entry = members
                        .entry(relation.clone())
                        .or_insert((at, BTreeMap::new()));
                    if entry.1.insert(member, value).is_some() {
                        return Err(twice(&relation, at));
                    }
                }
                _ => {
                    return Err(fail(at, PIN_FORM.into()));
                }
            }
        }
        let mut pins: Vec<(Formula, usize)> = whole
            .into_iter()
            .map(|(relation, value, at)| {
                (
                    Formula::Compare(Compare::Equal, Expr::Name(relation), value),
                    at,
                )
            })
            .collect();
        for (relation, (at, mut values)) in members {
            let Some(Shape::Binary { from, .. }) = model.relation(&relation).map(|r| &r.shape)
            else {
                unreachable!("checked binary rel");
            };
            let all = model
                .enums
                .iter()
                .find(|(enumeration, _)| enumeration == from)
                .map(|(_, all)| all.as_slice())
                .unwrap_or_default();
            let missing: Vec<&str> = all
                .iter()
                .filter(|member| !values.contains_key(*member))
                .map(String::as_str)
                .collect();
            if !missing.is_empty() {
                let pinned: Vec<&str> = all
                    .iter()
                    .filter(|member| values.contains_key(*member))
                    .map(String::as_str)
                    .collect();
                return Err(fail(
                    at,
                    format!(
                        "{relation} pins {} but not {}; pin every member of {from}",
                        pinned.join(", "),
                        missing.join(", ")
                    ),
                ));
            }
            let value = all
                .iter()
                .map(|member| {
                    let value = values.remove(member).expect("pinned member");
                    let name = if shared(member) {
                        format!("{from}_{member}")
                    } else {
                        member.clone()
                    };
                    Expr::Binary(SetOp::Product, Box::new(Expr::Name(name)), Box::new(value))
                })
                .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)))
                .expect("an enum has members");
            pins.push((
                Formula::Compare(Compare::Equal, Expr::Name(relation), value),
                at,
            ));
        }
        pins.sort_by_key(|(_, at)| *at);
        let checks = match config.checks {
            None => None,
            Some((names, at)) => {
                Some(selected_checks(model, names, at).map_err(|(message, at)| fail(at, message))?)
            }
        };
        let mut expectations = BTreeMap::new();
        for (property, verdict, at) in config.expectations {
            let reachable = match model.checks.iter().find(|check| check.name == property) {
                Some(check) => check.kind == CheckKind::Reachable,
                None if property == crate::DECLARATIONS
                    || model.temporal.iter().any(|check| check.name == property)
                    || model.transitions.iter().any(|check| check.name == property) =>
                {
                    false
                }
                None => return Err(fail(at, format!("unknown property {property}"))),
            };
            let allowed = if reachable {
                [Expectation::Reachable, Expectation::Unreachable]
            } else {
                [Expectation::Holds, Expectation::Violated]
            };
            if !allowed.contains(&verdict) {
                return Err(fail(
                    at,
                    format!(
                        "{property} expects {} or {}, got {}",
                        allowed[0].as_str(),
                        allowed[1].as_str(),
                        verdict.as_str()
                    ),
                ));
            }
            if checks
                .as_ref()
                .is_some_and(|checks: &BTreeSet<String>| !checks.contains(&property))
                && property != crate::DECLARATIONS
            {
                return Err(fail(
                    at,
                    format!("expect names {property}, which checks does not select"),
                ));
            }
            // #304: a config without checks does not select an unchecked property.
            if checks.is_none() && model.unchecked.contains(&property) {
                return Err(fail(
                    at,
                    format!(
                        "expect names {property}, which is unchecked; only a config whose checks names it checks it"
                    ),
                ));
            }
            if expectations.insert(property.clone(), verdict).is_some() {
                return Err(fail(at, format!("{property} is expected twice")));
            }
        }
        let (scope, scope_offset) = match config.scope {
            Some((mut scope, at)) => {
                model.scope_named_members(&mut scope);
                (scope, at)
            }
            None => (model.scope.clone(), model_scope.unwrap_or(config.offset)),
        };
        prepared.push(PreparedConfig {
            name,
            offset: config.offset,
            pins,
            scope,
            scope_offset,
            checks,
            expectations,
        });
    }
    Ok(prepared)
}

/// The properties a config's `checks { … }` selects (#283): each names a
/// property once, and `Declarations`, which every config checks, is not
/// one. An error carries its message and offset.
fn selected_checks(
    model: &Model,
    names: Vec<(String, usize)>,
    at: usize,
) -> Result<BTreeSet<String>, (String, usize)> {
    if names.is_empty() {
        return Err(("checks names no property".into(), at));
    }
    let mut selected = BTreeSet::new();
    for (name, at) in names {
        if name == crate::DECLARATIONS {
            return Err((
                format!("{name} is always checked; checks names properties"),
                at,
            ));
        }
        if !model.is_property(&name) {
            return Err((format!("checks names unknown property {name}"), at));
        }
        if !selected.insert(name.clone()) {
            return Err((format!("checks names {name} twice"), at));
        }
    }
    Ok(selected)
}

/// The scope the declarations are checked in when only the configs give
/// one: every signature at the largest size a config gives it (1 when none
/// does) and the first config's integers. Each config is checked again in
/// its own scope, where a missing entry is reported at the config.
fn declaration_scope(model: &Model, configs: &[PreparedConfig]) -> Scope {
    let sizes = model
        .sigs
        .iter()
        .map(|sig| {
            let size = configs
                .iter()
                .filter_map(|config| config.scope.sizes.get(sig).copied())
                .max()
                .unwrap_or(1);
            (sig.clone(), size)
        })
        .collect();
    let ints = configs
        .iter()
        .find_map(|config| config.scope.ints)
        .or_else(|| model.declared_sorts().any(numeric_sort).then_some((0, 0)));
    Scope {
        sizes,
        ints,
        steps: None,
    }
}

/// Whether a pin target names a rel: `r` or `M.r`.
fn names_relation(model: &Model, expression: &Expr) -> bool {
    match expression {
        Expr::Name(name) => model.relation(name).is_some(),
        Expr::Binary(SetOp::Join, member, relation) => {
            matches!((&**member, &**relation), (Expr::Name(_), Expr::Name(name)) if model.relation(name).is_some())
        }
        _ => false,
    }
}

/// A const that a model without configs leaves unpinned (#319).
fn unpinned_without_configs(unpinned: &constants::Unpinned) -> Error {
    Error::kind(unpinned.message(|name| {
        format!(
            "const {name} is not pinned; a model without configs pins it with fact {{ {name} = value }}"
        )
    }))
}

/// Type-check one config: the checked model with the config's scope and its
/// pins among the facts. Errors point at the pin, the scope or the config.
fn check_config(model: &Model, config: &PreparedConfig) -> Result<Config, ParseDiagnostic> {
    let mut lowered = model.clone();
    lowered.scope = config.scope.clone();
    let base = lowered.facts.len();
    lowered
        .facts
        .extend(config.pins.iter().map(|(pin, _)| pin.clone()));
    let mut locations = Locations {
        facts: std::iter::repeat_n(config.offset, base)
            .chain(config.pins.iter().map(|(_, at)| *at))
            .collect(),
        scope: Some(config.scope_offset),
        ..Locations::default()
    };
    check(&mut lowered, true, &mut locations, None).map_err(|error| ParseDiagnostic {
        error: Error {
            kind: error.kind,
            message: format!("config {}: {}", config.name, error.message),
        },
        offset: Some(
            locations
                .operand_error
                .get()
                .or(locations.current.get())
                .unwrap_or(config.offset),
        ),
    })?;
    check_range_ends(&lowered).map_err(|(_, error)| ParseDiagnostic {
        error: Error {
            kind: error.kind,
            message: format!("config {}: {}", config.name, error.message),
        },
        offset: Some(config.offset),
    })?;
    // A missing pin is reported after the pins themselves, so a pin that is
    // not a fixed value is named as such rather than as a missing pin.
    let unpinned = lowered.pin_constants().err();
    let in_config = |unpinned: &constants::Unpinned| ParseDiagnostic {
        error: Error::kind(format!(
            "config {}: {}",
            config.name,
            unpinned.message(|name| format!(
                "const {name} is not pinned; every config pins a const with {name} = value"
            ))
        )),
        offset: Some(config.offset),
    };
    // Both leave the pins partly substituted.
    if let Some(unpinned @ (constants::Unpinned::Cycle(_) | constants::Unpinned::TooLarge(_))) =
        &unpinned
    {
        return Err(in_config(unpinned));
    }
    let pins = lowered.facts.split_off(base);
    for (pin, (_, at)) in pins.iter().zip(&config.pins) {
        let value = match pin {
            Formula::Compare(Compare::Equal, _, value) => value,
            _ => continue,
        };
        if !lowered.closed_value(value, None) {
            return Err(ParseDiagnostic {
                error: Error::kind(format!(
                    "config {}: a pin needs a fixed value: literals, members, sorts and operators on them, without if, select, sum or rel names",
                    config.name
                )),
                offset: Some(*at),
            });
        }
    }
    if let Some(unpinned) = &unpinned {
        return Err(in_config(unpinned));
    }
    lowered.facts.extend(pins.iter().cloned());
    crate::numeric::validate_divisors(&lowered).map_err(|(_, error)| ParseDiagnostic {
        error: Error {
            kind: error.kind,
            message: format!("config {}: {}", config.name, error.message),
        },
        offset: Some(config.offset),
    })?;
    Ok(Config {
        name: config.name.clone(),
        pins,
        scope: config.scope.clone(),
        checks: config.checks.clone(),
        expectations: config.expectations.clone(),
    })
}

/// Parse an observation predicate in the same environment as an action-scoped transition.
/// The records a source declares, by name with their field names, and its
/// newtypes. The parser reads a record literal only for a known record name;
/// collecting them before parsing lets a literal come before its declaration.
/// Malformed declarations are skipped here and reported by the parser.
/// The names of the `derive`s with parameters (#266), wherever they are
/// declared, so that a call before the declaration still reads as one.
fn declared_operators(tokens: &[String]) -> BTreeSet<String> {
    let token = |index: usize| tokens.get(index).map_or("", String::as_str);
    let mut operators = BTreeSet::new();
    for (index, keyword) in tokens.iter().enumerate() {
        if keyword != "derive" {
            continue;
        }
        let name = index + 1 + usize::from(token(index + 1) == "#");
        if token(name + 1) == "(" && !KEYWORDS.contains(&token(name)) {
            operators.insert(token(name).to_owned());
        }
    }
    operators
}

fn declared_records(tokens: &[String]) -> (BTreeMap<String, Vec<String>>, BTreeSet<String>) {
    let mut records = BTreeMap::new();
    let mut newtypes = BTreeSet::new();
    let token = |index: usize| tokens.get(index).map_or("", String::as_str);
    for (index, keyword) in tokens.iter().enumerate() {
        let data = match keyword.as_str() {
            "record" => false,
            "data" => true,
            _ => continue,
        };
        let mut cursor = index + 1;
        if token(cursor) == "#" {
            cursor += 1;
        }
        let name = token(cursor);
        if name.is_empty() || KEYWORDS.contains(&name) {
            continue;
        }
        cursor += 1;
        if data {
            if token(cursor) != "=" {
                continue;
            }
            cursor += 1;
            if token(cursor) != "{" {
                newtypes.insert(name.to_owned());
                records.insert(name.to_owned(), vec!["value".to_owned()]);
                continue;
            }
        }
        if token(cursor) != "{" {
            continue;
        }
        let mut fields = Vec::new();
        cursor += 1;
        // Fields are flat, so a `{` starts the next declaration: stopping
        // there keeps unclosed declarations from rescanning the rest.
        while !matches!(token(cursor), "}" | "{" | "") {
            if token(cursor + 1) == ":" {
                fields.push(token(cursor).to_owned());
                cursor += 2;
            } else {
                cursor += 1;
            }
        }
        records.entry(name.to_owned()).or_insert(fields);
    }
    (records, newtypes)
}

pub fn transition_predicate(
    model: &Model,
    action: &Action,
    source: &str,
) -> Result<Formula, Error> {
    if source.len() > 1 << 20 {
        return Err(Error::syntax("observation predicate exceeds 1 MiB"));
    }
    let (tokens, offsets) = tokens(source).map_err(|diagnostic| diagnostic.error)?;
    let mut parser = Parser {
        in_update: false,
        in_transition: None,
        tokens,
        offsets,
        locations: Locations::default(),
        track_locations: false,
        uses_bool: false,
        position: 0,
        depth: 0,
        nodes: 0,
        peak: 0,
        formulas: BTreeMap::new(),
        expressions: BTreeMap::new(),
        limits: model.limits.clone(),
        records: model
            .records
            .iter()
            .map(|record| {
                (
                    record.name.clone(),
                    record.fields.iter().map(|(name, _)| name.clone()).collect(),
                )
            })
            .collect(),
        newtypes: model
            .records
            .iter()
            .filter(|record| record.data == Some(DataKind::Newtype))
            .map(|record| record.name.clone())
            .collect(),
        operators: BTreeSet::new(),
        configs: Vec::new(),
        newlines: Vec::new(),
    };
    if let Some(internal) = model
        .shared_members
        .values()
        .flatten()
        .map(|(_, internal)| internal)
        .find(|internal| parser.tokens.contains(internal))
    {
        return Err(Error::kind(format!("unknown name {internal}")));
    }
    let mut formula = parser.formula()?;
    if parser.position != parser.tokens.len() {
        return Err(Error::syntax(format!(
            "unexpected token {:?} after observation predicate",
            parser.peek()
        )));
    }
    let sigs = model
        .sigs
        .iter()
        .map(String::as_str)
        .chain(model.enums.iter().map(|(name, _)| name.as_str()))
        .chain(model.sums.iter().map(|(name, _)| name.as_str()))
        .chain(
            model
                .value_domains()?
                .into_iter()
                .map(|value| value.kind.name()),
        )
        .chain([INT, NAT])
        .collect();
    let remaining = Nodes::budget(&model.limits);
    let derived = model
        .derivations
        .iter()
        .map(|(name, expression)| {
            Ok((
                name.clone(),
                BindingValue {
                    nodes: binding_value_nodes(expression, &model.limits, "derivation")?,
                    expression: expression.clone(),
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, Error>>()?;
    let bound: Bound = action.params.iter().cloned().collect();
    let expansions = Nodes::budget(&model.limits);
    let results = action
        .result
        .iter()
        .map(|result| {
            Ok((
                result.name.clone(),
                result_binding(&result.value, &model.limits)?,
            ))
        })
        .collect::<Result<BTreeMap<_, _>, Error>>()?;
    let mut checker = Checker {
        model,
        sigs: &sigs,
        transition: true,
        primed: false,
        source_calls: true,
        written: false,
        singletons: Vec::new(),
        ruled_out: Vec::new(),
        local_bindings: None,
        guard_bindings: None,
        result_bindings: None,
        readings: None,
        derived_bindings: Some((&derived, &remaining)),
        relation_params: None,
        set_params: None,
        operators: None,
        expanded_binders: None,
        read_location: None,
        operand_error: &parser.locations.operand_error,
        shared: &model.shared_members,
    };
    // The step's guards hold, as for a transition on it (#400).
    let mut guards = Checker {
        transition: false,
        source_calls: false,
        ..checker.clone()
    };
    for guard in &action.guards {
        guards.guard(&mut guard.clone(), &bound, true)?;
    }
    checker.singletons = guards.singletons;
    checker.result_bindings = Some((&results, &expansions));
    checker.formula(&mut formula, &bound, true)?;
    fits_formula(&formula, &model.limits, "observation predicate")?;
    crate::numeric::validate_predicate(model, &formula)?;
    Ok(formula)
}

fn inspect_expression(
    e: &Expr,
    nodes: &mut Nodes,
    depth: usize,
    names: &mut BTreeSet<String>,
) -> Result<(), Error> {
    nodes.spend(depth)?;
    match e {
        Expr::Name(name) => {
            names.insert(name.clone());
        }
        Expr::Field(receiver, field) => {
            names.insert(field.clone());
            inspect_expression(receiver, nodes, depth + 1, names)?;
        }
        Expr::None | Expr::Literal(_) => {}
        Expr::Tail(inner)
        | Expr::Extremum(_, inner)
        | Expr::Choose(_, _, inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Payload(inner, _)
        | Expr::At(_, inner) => inspect_expression(inner, nodes, depth + 1, names)?,
        Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => {
            inspect_expression(left, nodes, depth + 1, names)?;
            inspect_expression(right, nodes, depth + 1, names)?;
        }
        Expr::Sequence(_, items) | Expr::SetLiteral(items) | Expr::Call(_, items) => {
            for item in items {
                inspect_expression(item, nodes, depth + 1, names)?;
            }
        }
        Expr::Row(relation, rows) => {
            names.insert(relation.clone());
            for (key, value) in rows {
                inspect_expression(key, nodes, depth + 1, names)?;
                inspect_expression(value, nodes, depth + 1, names)?;
            }
        }
        Expr::Variant(_, payload) => {
            if let Some(value) = payload {
                inspect_expression(value, nodes, depth + 1, names)?;
            }
        }
        Expr::If(condition, yes, no) => {
            inspect_formula(condition, nodes, depth + 1, names)?;
            inspect_expression(yes, nodes, depth + 1, names)?;
            inspect_expression(no, nodes, depth + 1, names)?;
        }
        Expr::Select(_, sort, domain, predicate) => {
            if !sort.is_empty() {
                names.insert(sort.clone());
            }
            if let Some(domain) = domain {
                inspect_expression(domain, nodes, depth + 1, names)?;
            }
            inspect_formula(predicate, nodes, depth + 1, names)?;
        }
        Expr::Sum(_, sort, domain, body) | Expr::Map(_, sort, domain, body) => {
            if !sort.is_empty() {
                names.insert(sort.clone());
            }
            inspect_expression(domain, nodes, depth + 1, names)?;
            inspect_expression(body, nodes, depth + 1, names)?;
        }
        Expr::Fold(fold) => {
            for sort in [&fold.element_sort, &fold.accumulator_sort] {
                if !sort.is_empty() {
                    names.insert(sort.clone());
                }
            }
            if let Some(shape) = &fold.accumulator_type {
                names.extend(shape.sorts().into_iter().map(str::to_owned));
            }
            for part in [&fold.domain, &fold.init, &fold.body] {
                inspect_expression(part, nodes, depth + 1, names)?;
            }
        }
        Expr::Count(inner) => inspect_expression(inner, nodes, depth + 1, names)?,
        Expr::Binary(_, l, r) | Expr::Arith(_, l, r) => {
            inspect_expression(l, nodes, depth + 1, names)?;
            inspect_expression(r, nodes, depth + 1, names)?;
        }
        Expr::Record(name, values) => {
            names.insert(name.clone());
            for v in values {
                inspect_expression(v, nodes, depth + 1, names)?;
            }
        }
        Expr::Match(subject, arms) => {
            inspect_expression(subject, nodes, depth + 1, names)?;
            for arm in arms {
                names.extend(arm.cases.iter().cloned());
                inspect_expression(&arm.value, nodes, depth + 1, names)?;
            }
        }
        Expr::With(receiver, fields) => {
            inspect_expression(receiver, nodes, depth + 1, names)?;
            for (_, v) in fields {
                inspect_expression(v, nodes, depth + 1, names)?;
            }
        }
    }
    Ok(())
}
fn inspect_formula(
    f: &Formula,
    nodes: &mut Nodes,
    depth: usize,
    names: &mut BTreeSet<String>,
) -> Result<(), Error> {
    nodes.spend(depth)?;
    let int = |i: &Int, nodes: &mut Nodes, names: &mut BTreeSet<String>| match i {
        Int::Count(e) | Int::Value(e) | Int::LocatedValue(e, _) => {
            inspect_expression(e, nodes, depth + 1, names)
        }
        Int::Literal(_) => Ok(()),
    };
    match f {
        Formula::BesideConnective(comparison, _) => {
            inspect_formula(comparison, nodes, depth, names)?;
        }
        Formula::Compare(_, l, r) => {
            inspect_expression(l, nodes, depth + 1, names)?;
            inspect_expression(r, nodes, depth + 1, names)?;
        }
        Formula::Ints(_, l, r) => {
            int(l, nodes, names)?;
            int(r, nodes, names)?;
        }
        Formula::Mult(_, e) | Formula::Empty(e) | Formula::HasTag(e, _) => {
            inspect_expression(e, nodes, depth + 1, names)?
        }
        Formula::Not(inner) => inspect_formula(inner, nodes, depth + 1, names)?,
        Formula::And(parts) => {
            for p in parts {
                inspect_formula(p, nodes, depth + 1, names)?;
            }
        }
        Formula::Or(l, r) | Formula::Implies(l, r) => {
            inspect_formula(l, nodes, depth + 1, names)?;
            inspect_formula(r, nodes, depth + 1, names)?;
        }
        Formula::Quantified(_, _, sort, domain, body) => {
            if !sort.is_empty() {
                names.insert(sort.clone());
            }
            if let Some(domain) = domain {
                inspect_expression(domain, nodes, depth + 1, names)?;
            }
            inspect_formula(body, nodes, depth + 1, names)?;
        }
    }
    Ok(())
}

fn inspect_tree(model: &Model) -> Result<BTreeSet<String>, Error> {
    let mut names = BTreeSet::new();
    let mut nodes = Nodes::of(&model.limits);
    for relation in &model.relations {
        match &relation.shape {
            Shape::Unary { sig, .. } => names.insert(sig.clone()),
            Shape::Binary { from, to, .. } => names.insert(from.clone()) | names.insert(to.clone()),
        };
    }
    for record in &model.records {
        names.extend(record.fields.iter().map(|(_, sort)| sort.clone()));
    }
    names.extend(model.sequences.iter().map(|seq| seq.element.clone()));
    names.extend(
        model
            .variants
            .iter()
            .flat_map(|variant| variant.cases.iter().filter_map(|case| case.payload.clone())),
    );
    for (_, expression) in &model.derivations {
        inspect_expression(expression, &mut nodes, 0, &mut names)?;
    }
    for f in model
        .facts
        .iter()
        .chain(&model.init)
        .chain(model.checks.iter().flat_map(Check::formulas))
        .chain(model.temporal.iter().flat_map(|c| {
            std::iter::once(&c.formula)
                .chain(&c.trigger)
                .chain(c.until.as_ref().map(|until| &until.hold))
        }))
        .chain(model.transitions.iter().flat_map(|check| &check.formulas))
    {
        inspect_formula(f, &mut nodes, 0, &mut names)?;
    }
    // The same formulas once more, with a result by name (#402).
    let mut named = Nodes::of(&model.limits);
    for f in model.transitions.iter().filter_map(|c| c.named.as_ref()) {
        inspect_formula(f, &mut named, 0, &mut BTreeSet::new())?;
    }
    // And the assigned values with `x'` by name (#410).
    for value in model.actions.iter().flat_map(|a| a.named.values()) {
        inspect_expression(value, &mut named, 0, &mut BTreeSet::new())?;
    }
    let asked = model.checks.iter().flat_map(|check| &check.params);
    names.extend(asked.map(|(_, sort)| sort.clone()));
    for action in &model.actions {
        names.extend(action.params.iter().map(|(_, sort)| sort.clone()));
        for domain in action.domains.values() {
            inspect_expression(domain, &mut nodes, 0, &mut names)?;
        }
        for g in &action.guards {
            inspect_formula(g, &mut nodes, 0, &mut names)?;
        }
        for (_, value) in &action.assignments {
            inspect_expression(value, &mut nodes, 0, &mut names)?;
        }
        if let Some(ActionResult {
            shape: Shape::Unary { sig, .. },
            value,
            ..
        }) = &action.result
        {
            names.insert(sig.clone());
            inspect_expression(value, &mut nodes, 0, &mut names)?;
        }
    }
    Ok(names)
}

/// The state variables `init` never mentions: they start at any value of
/// their type. That is a feature, but readers forgot an `init` and got a
/// different verdict without notice (plan 0172, the user's decision), so the
/// CLI warns. A model too large to inspect lists none.
pub fn uninitialized_vars(model: &Model) -> Vec<String> {
    let mut names = BTreeSet::new();
    let mut nodes = Nodes::of(&model.limits);
    for formula in &model.init {
        if inspect_formula(formula, &mut nodes, 0, &mut names).is_err() {
            return Vec::new();
        }
    }
    model
        .relations
        .iter()
        .filter(|relation| relation.var && !names.contains(&relation.name))
        .map(|relation| relation.name.clone())
        .collect()
}

pub(crate) fn may_read_names(formula: &Formula, candidates: &BTreeSet<&str>) -> bool {
    let mut names = BTreeSet::new();
    inspect_formula(formula, &mut Nodes::unlimited(), 0, &mut names).is_err()
        || names.iter().any(|name| candidates.contains(name.as_str()))
}

/// Every name written in a fold, its own variables included; `None` when it
/// nests too deeply to list them.
pub(crate) fn names_of(fold: &Fold) -> Option<BTreeSet<String>> {
    let (mut names, mut nodes) = (BTreeSet::new(), Nodes::unlimited());
    for expression in [&fold.domain, &fold.init, &fold.body] {
        inspect_expression(expression, &mut nodes, 0, &mut names).ok()?;
    }
    Some(names)
}

/// Type-checks a syntax tree built without the parser, such as one read
/// from the JSON IR (plan 0108), with the parser's limits on its size.
/// Bool is added when the tree mentions it, as the parser does.
pub(crate) fn validate(mut model: Model) -> Result<Model, Error> {
    if !model.configs.is_empty() {
        return Err(Error::kind(
            "a model built outside the parser has no configs; lower one with Model::configured",
        ));
    }
    if let Some(selection) = &model.selection {
        model.check_selection(selection).map_err(Error::kind)?;
    }
    if let Some(name) = model.unchecked.iter().find(|name| !model.is_property(name)) {
        return Err(Error::kind(format!("unchecked: unknown property {name}")));
    }
    let names = inspect_tree(&model)?;
    let mut scope = model.scope.clone();
    model.scope_named_members(&mut scope);
    model.scope = scope;
    let boolean = [BOOL, "true", "false"].iter().any(|n| names.contains(*n));
    if boolean && !model.enums.iter().any(|(name, _)| name == BOOL) {
        model
            .enums
            .push((BOOL.to_owned(), vec!["false".into(), "true".into()]));
    }
    if model.scope.steps == Some(0) {
        return Err(Error::syntax("steps must be positive"));
    }
    for (name, &size) in &model.scope.sizes {
        within(&model.limits, size as i64, Limit::Entity)
            .map_err(|reason| Error::syntax(format!("{name}: {reason}")))?;
    }
    if let Some((low, high)) = model.scope.ints {
        if let Some(most) = wide(&model.limits, width(low, high)) {
            return Err(Error::syntax(format!(
                "Int = {low}..{high}: at most {most}"
            )));
        }
        if low > high {
            return Err(Error::syntax(format!("Int = {low}..{high}: no integers")));
        }
    }
    check(&mut model, false, &mut Locations::default(), None)?;
    check_range_ends(&model).map_err(|(_, error)| error)?;
    model
        .pin_constants()
        .map_err(|unpinned| unpinned_without_configs(&unpinned))?;
    crate::numeric::validate_divisors(&model).map_err(|(_, error)| error)?;
    Ok(model)
}

/// A size that keeps to its limit.
fn within(limits: &Limits, value: i64, limit: Limit) -> Result<usize, String> {
    let most = limits.get(limit);
    match usize::try_from(value) {
        Ok(size) if (1..=most).contains(&size) => Ok(size),
        Ok(size) if size > most => Err(format!(
            "size {value} outside 1..={most}{}",
            Limits::allowing(limit, size as u128)
        )),
        _ => Err(format!("size {value} outside 1..={most}")),
    }
}

/// Every range sort of a model that is checked as it is, without configs,
/// has fixed ends and at most as many integers as `scope Int` (#271).
fn check_range_ends(model: &Model) -> Result<(), (&str, Error)> {
    for range in &model.ranges {
        let fail = |message| Err((range.name.as_str(), Error::kind(message)));
        let Some((low, high)) = model.range_bounds(&range.name) else {
            return fail(format!(
                "entity {} = lo..hi: each end is fixed before any state: an integer literal, a rel that a fact or every config pins with rel = value, or +, -, *, / and % of these, directly or through a derive",
                range.name
            ));
        };
        if let Some(most) = wide(&model.limits, width(low, high)) {
            return fail(format!(
                "entity {} = {low}..{high}: at most {most}",
                range.name
            ));
        }
    }
    Ok(())
}

fn undeclared_result(behavior: &str) -> Error {
    Error::syntax(format!(
        "{behavior} returns a value; declare it after the parameters: behavior {behavior}(…) -> name: Type"
    ))
}

/// Checks a guard or `when` condition after its guard bindings were
/// substituted (#282) against the parser's size limits.
fn guard_nodes(formula: &Formula, limits: &Limits) -> Result<(), Error> {
    fits_formula(formula, limits, "guard expression")
}

/// Checks the size of a formula whose names are expanded.
fn fits_formula(formula: &Formula, limits: &Limits, context: &str) -> Result<(), Error> {
    let mut nodes = Nodes::of(limits);
    inspect_formula(formula, &mut nodes, 0, &mut BTreeSet::new())
        .map_err(|_| too_large(&nodes, context))
}

fn binding_value_nodes(expression: &Expr, limits: &Limits, context: &str) -> Result<usize, Error> {
    let mut nodes = Nodes::of(limits);
    inspect_expression(expression, &mut nodes, 0, &mut BTreeSet::new())
        .map_err(|_| too_large(&nodes, context))?;
    Ok(nodes.used)
}

fn too_large(nodes: &Nodes, context: &str) -> Error {
    Error::syntax(format!(
        "expanded {context} exceeds the parser's size limits{}",
        nodes.more()
    ))
}

fn check(
    model: &mut Model,
    source_calls: bool,
    locations: &mut Locations,
    state_reads: Option<&StateReads>,
) -> Result<(), Error> {
    let mut shared = shared_members(model, source_calls)?;
    if shared.is_empty() {
        // A checked model already uses the internal names; checking it again
        // (a config's pins) resolves source names through the kept map.
        shared.clone_from(&model.shared_members);
    } else {
        model.shared_members = shared.clone();
    }
    // The checker reads a snapshot and rewrites arithmetic in the model.
    let snapshot = model.clone();
    let has_derivations = !model.derivations.is_empty();
    check_in(
        &snapshot,
        model,
        source_calls,
        locations,
        state_reads,
        &shared,
    )?;
    locations.current.set(None);
    if has_derivations {
        inspect_tree(model)
            .map_err(|_| Error::syntax("expanded derivations exceed the parser's size limits"))?;
    }
    crate::numeric::validate_named(model, i64::MIN..=i64::MAX).map_err(|(name, error)| {
        let named = name.and_then(|name| locations.named.get(name));
        locations.current.set(named.copied());
        error
    })
}

/// Gives each member that several enums declare an internal name per enum,
/// `Enum_Member`, so every atom keeps one name in the checked model and in
/// every lowering. A use of the shared name is resolved by its expected
/// type. A source may not write an internal name itself.
fn shared_members(model: &mut Model, source_calls: bool) -> Result<SharedMembers, Error> {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (enumeration, members) in &model.enums {
        for member in members {
            let enums = owners.entry(member).or_default();
            if enums.contains(&enumeration.as_str()) {
                return Err(Error::kind(format!("duplicate name {member}")));
            }
            enums.push(enumeration);
        }
    }
    let shared: SharedMembers = owners
        .into_iter()
        .filter(|(_, enums)| enums.len() > 1)
        .map(|(member, enums)| {
            let internal = enums
                .into_iter()
                .map(|enumeration| {
                    (
                        enumeration.to_owned(),
                        shared_member_name(enumeration, member),
                    )
                })
                .collect();
            (member.to_owned(), internal)
        })
        .collect();
    if shared.is_empty() {
        return Ok(shared);
    }
    if source_calls {
        let written = inspect_tree(model)?;
        if let Some(name) = shared
            .values()
            .flatten()
            .map(|(_, internal)| internal)
            .find(|internal| written.contains(*internal))
        {
            return Err(Error::kind(format!("unknown name {name}")));
        }
    }
    for (enumeration, members) in &mut model.enums {
        for member in members {
            if let Some(internal) = shared.get(member.as_str()) {
                *member = internal
                    .iter()
                    .find(|(owner, _)| owner == enumeration)
                    .expect("the enum declares the member")
                    .1
                    .clone();
            }
        }
    }
    Ok(shared)
}

fn check_in(
    model: &Model,
    target: &mut Model,
    source_calls: bool,
    locations: &mut Locations,
    state_reads: Option<&StateReads>,
    shared: &SharedMembers,
) -> Result<(), Error> {
    let source = source_calls && !locations.named.is_empty();
    let definitions = std::mem::take(&mut target.derivations);
    let mut names = BTreeSet::new();
    for name in model
        .sigs
        .iter()
        .chain(model.ranges.iter().map(|range| &range.name))
        .chain(
            model
                .enums
                .iter()
                .flat_map(|(name, members)| std::iter::once(name).chain(members)),
        )
        .chain(model.sig_members.values().flatten())
        .chain(model.sums.iter().map(|(name, _)| name))
        .chain(model.records.iter().map(|record| &record.name))
        .chain(model.sequences.iter().map(|seq| &seq.name))
        .chain(
            model
                .variants
                .iter()
                .flat_map(|v| std::iter::once(&v.name).chain(v.cases.iter().map(|c| &c.tag))),
        )
        .chain(model.relations.iter().map(|relation| &relation.name))
        .chain(model.actions.iter().map(|action| &action.name))
        .chain(model.checks.iter().map(|check| &check.name))
        .chain(model.temporal.iter().map(|check| &check.name))
        .chain(model.transitions.iter().map(|check| &check.name))
        .chain(definitions.iter().map(|(name, _)| name))
        .chain(shared.keys())
    {
        locations.enter(name);
        if !names.insert(name.as_str()) {
            if let Some((member, owners)) = shared
                .iter()
                .find(|(_, owners)| owners.iter().any(|(_, internal)| internal == name))
            {
                let owners: Vec<&str> = owners.iter().map(|(owner, _)| owner.as_str()).collect();
                return Err(Error::kind(format!(
                    "duplicate name {name}: {} share the member {member}, which uses {name} as an internal name; rename the declaration {name}",
                    owners.join(" and ")
                )));
            }
            return Err(Error::kind(format!("duplicate name {name}")));
        }
        if numeric_sort(name) || name == crate::SCOPE {
            return Err(Error::kind(format!("{name} is a built-in name")));
        }
        // #372: the source cannot write it, and the initial state uses it
        // (`compare:init#…` mutants), so a model from JSON IR may not either.
        if name == "init" {
            return Err(Error::kind(
                "init names the initial state; a declaration cannot use it",
            ));
        }
        if name == crate::DECLARATIONS {
            return Err(Error::kind(format!(
                "{name} is the built-in multiplicity check"
            )));
        }
    }
    for record in &model.records {
        locations.enter(&record.name);
        crate::refinement::validate(model, record)?;
        match record.data {
            Some(DataKind::Newtype) if !matches!(record.fields.as_slice(), [(field, _)] if field == "value") =>
            {
                return Err(Error::kind(format!(
                    "{}: a newtype needs exactly one value field",
                    record.name
                )));
            }
            Some(DataKind::Record) if record.fields.is_empty() => {
                return Err(Error::kind(format!(
                    "{}: data record needs at least one field",
                    record.name
                )));
            }
            _ => {}
        }
        let mut fields = BTreeSet::new();
        for (field, _) in &record.fields {
            if !fields.insert(field) {
                return Err(Error::kind(format!(
                    "{}: duplicate field {field}",
                    record.name
                )));
            }
            if numeric_sort(field)
                || matches!(field.as_str(), BOOL | crate::SCOPE | crate::DECLARATIONS)
            {
                return Err(Error::kind(format!(
                    "{}: {field} is a built-in name",
                    record.name
                )));
            }
        }
    }
    let sigs: BTreeSet<&str> = model.sigs.iter().map(String::as_str).collect();
    for (name, definition) in &model.entity_definitions {
        locations.enter(name);
        if !sigs.contains(name.as_str()) {
            return Err(Error::kind(format!("definition for unknown entity {name}")));
        }
        if !valid_definition(definition) {
            return Err(Error::kind(format!(
                "{name}: expected a nonempty description with printable text"
            )));
        }
    }
    for (name, translations) in &model.entity_translations {
        locations.enter(name);
        if !sigs.contains(name.as_str()) {
            return Err(Error::kind(format!(
                "description for unknown entity {name}"
            )));
        }
        if translations.is_empty() {
            return Err(Error::kind(format!(
                "{name}: expected at least one translation"
            )));
        }
        for (tag, text) in translations {
            if tag == "default" || !valid_language_tag(tag) {
                return Err(Error::kind(format!("{name}: invalid language tag {tag:?}")));
            }
            if !valid_definition(text) {
                return Err(Error::kind(format!(
                    "{name}: expected a nonempty description with printable text for {tag}"
                )));
            }
        }
    }
    for sig in &model.sigs {
        locations.enter(sig);
        let Some(&size) = model.scope.sizes.get(sig) else {
            return Err(Error::kind(format!("no scope for {sig}")));
        };
        if let Some(members) = model.sig_members.get(sig)
            && size < members.len()
        {
            locations.current.set(locations.scope);
            return Err(Error::kind(format!(
                "scope {sig} = {size} is below its {} named members {}",
                members.len(),
                members.join(", ")
            )));
        }
    }
    if let Some(sig) = model
        .sig_members
        .keys()
        .find(|sig| !sigs.contains(sig.as_str()))
    {
        return Err(Error::kind(format!(
            "named members of unknown entity {sig}"
        )));
    }
    for sig in model.scope.sizes.keys() {
        locations.current.set(locations.scope);
        if !sigs.contains(sig.as_str()) {
            return Err(Error::kind(format!("scope for unknown entity {sig}")));
        }
    }
    // Enums and sums are sorts for typing, without a scope.
    let sigs: BTreeSet<&str> = sigs
        .into_iter()
        .chain(model.enums.iter().map(|(name, _)| name.as_str()))
        .collect();
    // A sum's children are signatures or enums, each in one sum at most
    // (plan 0100).
    let mut owned = BTreeSet::new();
    for (sum, children) in &model.sums {
        locations.enter(sum);
        for child in children {
            if !sigs.contains(child.as_str()) {
                return Err(Error::kind(format!(
                    "sum sort {sum}: {child} is not a signature or enum"
                )));
            }
            if !owned.insert(child.as_str()) {
                return Err(Error::kind(format!("{child} belongs to two sum sorts")));
            }
        }
    }
    // Values (plan 0103): Int with its scope, and records whose fields are
    // declared sorts or earlier records.
    let mut sigs: BTreeSet<&str> = sigs
        .into_iter()
        .chain(model.sums.iter().map(|(name, _)| name.as_str()))
        .collect();
    // A range sort types like a signature whose atoms are integers (#271).
    // A record may hold one as a field (#385); an element or a payload would
    // have to carry its range into the value domains of sequences.
    for range in &model.ranges {
        locations.enter(&range.name);
        if model.scope.ints.is_none() {
            return Err(Error::kind(format!(
                "entity {} = lo..hi needs a scope Int = lo..hi",
                range.name
            )));
        }
        let inside = model
            .sequences
            .iter()
            .map(|seq| (&seq.name, &seq.element))
            .chain(model.variants.iter().flat_map(|variant| {
                variant
                    .cases
                    .iter()
                    .filter_map(|case| case.payload.as_ref())
                    .map(|payload| (&variant.name, payload))
            }))
            .find(|(_, sort)| **sort == range.name);
        if let Some((value, _)) = inside {
            return Err(Error::kind(format!(
                "{value}: the range sort {} is not an element or payload type; use Int or Nat, or a data type with a field of that sort",
                range.name
            )));
        }
        sigs.insert(range.name.as_str());
    }
    locations.current.set(locations.scope);
    if model.declared_sorts().any(numeric_sort) && model.scope.ints.is_none() {
        return Err(Error::kind("Int and Nat need a scope Int = lo..hi"));
    }
    if model.uses_nat() && model.scope.ints.is_some_and(|(_, high)| high < 0) {
        return Err(Error::kind(
            "the Int scope needs a nonnegative value for Nat",
        ));
    }
    sigs.extend([INT, NAT]);
    locations.current.set(None);
    for value in model.value_domains()? {
        sigs.insert(value.kind.name());
    }
    for relation in &model.relations {
        locations.enter(&relation.name);
        let used = match &relation.shape {
            Shape::Unary { sig, .. } => vec![sig],
            Shape::Binary { from, to, .. } => vec![from, to],
        };
        if let Some(sig) = used.iter().find(|sig| !sigs.contains(sig.as_str())) {
            return Err(Error::kind(format!(
                "{}: unknown entity {sig}",
                relation.name
            )));
        }
        // Unary integer sets use the finite Int scope. Value-bearing rows
        // and structured values retain their one/lone multiplicity.
        let (target, mult) = match &relation.shape {
            Shape::Unary { sig, mult } => (sig, *mult),
            Shape::Binary { from, to, mult } => {
                if model.is_value(from) {
                    check_record_key(model, &relation.name, from, *mult)?;
                }
                (to, *mult)
            }
        };
        // A unary relation may hold a set of values: integers, records,
        // sequences or variants (plan 0166). A binary relation maps each
        // atom to one or lone value.
        let unary = matches!(&relation.shape, Shape::Unary { .. });
        if model.is_value(target) && !unary && !matches!(mult, Mult::One | Mult::Lone) {
            return Err(Error::kind(format!(
                "{}: a relation to {target} holds one or lone value, not a set",
                relation.name
            )));
        }
    }
    // The model with the sorts of the parameter domains resolved (#321),
    // declared before the checker that reads it.
    let resolved: Model;
    let remaining = Nodes::budget(&model.limits);
    let mut derived = BTreeMap::new();
    let mut checker = Checker {
        model,
        sigs: &sigs,
        transition: false,
        primed: false,
        source_calls,
        written: source,
        singletons: Vec::new(),
        ruled_out: Vec::new(),
        local_bindings: None,
        guard_bindings: None,
        result_bindings: None,
        readings: None,
        derived_bindings: None,
        relation_params: None,
        set_params: None,
        operators: None,
        expanded_binders: None,
        read_location: state_reads.map(|reads| ReadLocation {
            offset: &locations.current,
            reads,
        }),
        operand_error: &locations.operand_error,
        shared,
    };
    let none = Bound::new();
    let mut callable = BTreeMap::new();
    for (name, mut expression) in definitions {
        locations.enter(&name);
        // Calls reach only derives declared earlier, so none is recursive.
        let bindings = locations.bindings.remove(&name);
        let written: Vec<(String, Expr)> = bindings
            .as_ref()
            .map(|bindings| bindings.definitions.clone())
            .unwrap_or_default();
        let calls = written
            .iter()
            .map(|(_, value)| value)
            .chain([&expression])
            .flat_map(|value| operators::Names::of(value).calls);
        for callee in calls {
            if callee == name {
                return Err(Error::kind(format!(
                    "derive {name} calls itself; a derive cannot be recursive"
                )));
            }
            if !callable.contains_key(&callee) {
                return Err(Error::kind(format!(
                    "derive {name} calls {callee}, which is declared after it; declare {callee} first"
                )));
            }
        }
        let scoped = Checker {
            derived_bindings: Some((&derived, &remaining)),
            operators: Some((&callable, &remaining)),
            ..checker.clone()
        };
        if let Some(params) = locations.operators.remove(&name) {
            let mut bound = Bound::new();
            let mut relation_params = BTreeMap::new();
            let mut set_params = BTreeSet::new();
            for param in &params {
                scoped.declared_sorts(&name, &param.name, &param.shape)?;
                for sort in param.shape.sorts() {
                    if numeric_sort(sort) && model.scope.ints.is_none() {
                        return Err(Error::kind(format!(
                            "{name}: {}: {sort} needs a scope Int = lo..hi",
                            param.name
                        )));
                    }
                }
                scoped.fresh(&param.name, &bound)?;
                if relation_params.contains_key(&param.name) {
                    return Err(Error::kind(format!("{} shadows another name", param.name)));
                }
                match &param.shape {
                    Shape::Unary { sig, mult } => {
                        bound.insert(param.name.clone(), sig.clone());
                        if *mult != Mult::One {
                            set_params.insert(param.name.clone());
                        }
                    }
                    shape @ Shape::Binary { from, mult, .. } => {
                        if model.is_value(from) {
                            check_record_key(
                                model,
                                &format!("{name}: {}", param.name),
                                from,
                                *mult,
                            )?;
                        }
                        relation_params.insert(param.name.clone(), shape.clone());
                    }
                }
            }
            // Checked once here so that a body reads no name of a caller;
            // each call checks it again with the arguments.
            let declared = Checker {
                relation_params: Some(&relation_params),
                set_params: Some(&set_params),
                ..scoped.clone()
            };
            let budget = Cell::new(0);
            let locals = declared.local_values(
                bindings,
                &bound,
                &budget,
                BindingSite::Derivation,
                &locations.current,
            )?;
            Checker {
                local_bindings: Some(((&locals, &budget), BindingSite::Derivation)),
                ..declared.clone()
            }
            .expression(&mut expression.clone(), &bound, true)?;
            let mut nodes = binding_value_nodes(&expression, &model.limits, "derivation")?;
            for (_, value) in &written {
                nodes += binding_value_nodes(value, &model.limits, "derivation")?;
            }
            callable.insert(
                name,
                operators::Operator {
                    params,
                    bindings: written,
                    body: expression,
                    nodes,
                },
            );
            continue;
        }
        let budget = Cell::new(0);
        let locals = scoped.local_values(
            bindings,
            &none,
            &budget,
            BindingSite::Derivation,
            &locations.current,
        )?;
        Checker {
            local_bindings: Some(((&locals, &budget), BindingSite::Derivation)),
            ..scoped.clone()
        }
        .expression(&mut expression, &none, true)?;
        let nodes = binding_value_nodes(&expression, &model.limits, "derivation")?;
        crate::numeric::validate_binding(model, &expression)?;
        target.derivations.push((name.clone(), expression.clone()));
        derived.insert(name, BindingValue { expression, nodes });
    }
    if !derived.is_empty() {
        checker.derived_bindings = Some((&derived, &remaining));
    }
    if !callable.is_empty() {
        checker.operators = Some((&callable, &remaining));
    }
    // A parameter bounded by a set expression takes the set's element sort
    // (#321). The sorts are resolved after the derives a domain may call and
    // before the includes, transitions and behaviors that read them.
    let model: &Model = match checker.domain_sorts(target, locations)? {
        Some(model) => {
            resolved = model;
            &resolved
        }
        None => model,
    };
    checker.model = model;
    // The ends of a range sort are single integers read before any state.
    for range in &mut target.ranges {
        locations.enter(&range.name);
        for end in [&mut range.low, &mut range.high] {
            let ty = checker.expression(end, &none, false).map_err(|error| {
                match error.message.strip_prefix("fact refers to the var ") {
                    Some(var) => Error::kind(format!(
                        "entity {} = lo..hi: the ends are fixed before any state, so they cannot read the var {var}",
                        range.name
                    )),
                    None => error,
                }
            })?;
            if !ty.numeric(model) {
                return Err(Error::kind(format!(
                    "entity {} = lo..hi needs integer ends, got {}",
                    range.name,
                    ty.describe()
                )));
            }
            checker.integer(end, &none, "a range sort")?;
        }
    }
    for (index, fact) in target.facts.iter_mut().enumerate() {
        locations.current.set(locations.facts.get(index).copied());
        checker.formula(fact, &none, false)?;
    }
    for (index, formula) in target.init.iter_mut().enumerate() {
        locations.current.set(locations.init.get(index).copied());
        checker.formula(formula, &none, true)?;
    }
    for check in &mut target.checks {
        locations.enter(&check.name);
        if check.unless.is_some() && check.kind != CheckKind::AlwaysReachable {
            return Err(Error::kind(format!(
                "{}: only an always reachable property has unless; a deadlock's is its formula",
                check.name
            )));
        }
        if !check.params.is_empty() && check.kind != CheckKind::AlwaysReachable {
            return Err(Error::kind(format!(
                "{}: only an always reachable property takes parameters",
                check.name
            )));
        }
        let mut bound = Bound::new();
        for (name, sort) in &check.params {
            checker.asked_sort(&check.name, name, sort)?;
            checker.fresh(name, &bound)?;
            bound.insert(name.clone(), sort.clone());
        }
        for formula in check.formulas_mut() {
            checker.formula(formula, &bound, true)?;
        }
    }
    for variant in &model.variants {
        locations.enter(&variant.name);
        for case in &variant.cases {
            if matches!(
                case.tag.as_str(),
                "is" | "at" | "len" | "append" | "payload"
            ) {
                return Err(Error::kind(format!(
                    "{} is reserved for a value operation",
                    case.tag
                )));
            }
        }
    }
    for check in &mut target.temporal {
        locations.enter(&check.name);
        let mut bound = Bound::new();
        for (name, sort) in &check.params {
            if !checker.sigs.contains(sort.as_str()) || model.is_value(sort) {
                return Err(Error::kind(format!(
                    "{}: temporal parameter {name} needs an atom sort",
                    check.name
                )));
            }
            checker.fresh(name, &bound)?;
            bound.insert(name.clone(), sort.clone());
        }
        checker.formula(&mut check.formula, &bound, true)?;
        if let Some(trigger) = &mut check.trigger {
            checker.formula(trigger, &bound, true)?;
        }
        if let Some(until) = &mut check.until {
            // The source always writes the trigger; an IR may leave it out.
            if check.trigger.is_none() || check.always {
                return Err(Error::kind(format!(
                    "{}: until and unless need a trigger and are not eventually always",
                    check.name
                )));
            }
            checker.formula(&mut until.hold, &bound, true)?;
        }
    }
    locations.current.set(None);
    if let Some(check) = model
        .temporal
        .iter()
        .find(|check| check.always && check.trigger.is_some())
    {
        return Err(Error::kind(format!(
            "{}: eventually always takes no trigger",
            check.name
        )));
    }
    for rules in std::iter::once(&model.fairness).chain(
        model
            .temporal
            .iter()
            .filter_map(|check| check.fairness.as_ref()),
    ) {
        // A rule is keyed by its set of operations: `weak (a | b)` repeats
        // `strong (b | a)`, and `weak (a)` repeats `weak a`, while `weak a`
        // and `weak (a | b)` are different assumptions (plan 0166).
        let mut fair_groups = BTreeSet::new();
        for fair in rules {
            if fair.actions.is_empty() || fair.each && fair.actions.len() > 1 {
                return Err(Error::kind(format!(
                    "fairness {fair} needs one operation, or a group without (*)"
                )));
            }
            let mut members = BTreeSet::new();
            for name in &fair.actions {
                if !model.actions.iter().any(|action| &action.name == name) {
                    return Err(Error::kind(format!(
                        "fairness refers to unknown action {name}"
                    )));
                }
                if !members.insert(name) {
                    return Err(Error::kind(format!("duplicate fairness for {name}")));
                }
            }
            if !fair_groups.insert(members) {
                let mut subject = fair.clone();
                subject.each = false;
                return Err(Error::kind(format!(
                    "duplicate fairness for {}",
                    subject.subject()
                )));
            }
        }
    }
    // What the guards of each behavior show to be one value. Its values and
    // a transition on it (#400) are read only where they hold, and so are
    // those of a behavior that includes it (#412).
    let mut known: BTreeMap<String, Vec<Expr>> = BTreeMap::new();
    let mut conditions: BTreeMap<String, Vec<Formula>> = BTreeMap::new();
    let clauses = includes::Clauses {
        includes: &locations.includes,
        alternatives: &locations.alternatives,
    };
    for place in includes::included_first(&model.actions, clauses) {
        let (action, written) = (&model.actions[place], &mut target.actions[place]);
        locations.enter(&action.name);
        let mut checker = checker.clone();
        let mut bound = Bound::new();
        for (param, sig) in &action.params {
            if !checker.sigs.contains(sig.as_str()) {
                return Err(Error::kind(format!(
                    "{}: unknown entity {sig}",
                    action.name
                )));
            }
            checker.fresh(param, &bound)?;
            bound.insert(param.clone(), sig.clone());
        }
        // The included guards come before the behavior's own (#247), so the
        // own guard cannot show that a header argument is one value, nor
        // bind a name it reads (#282); an alternative's arguments follow the
        // shared guard and its condition (#275).
        let guard_definitions = locations.guard_bindings.remove(&action.name);
        let guard_sources: Vec<(String, Expr)> = guard_definitions
            .iter()
            .flat_map(|definitions| definitions.definitions.iter().cloned())
            .collect();
        let guard_names: BTreeSet<String> =
            guard_sources.iter().map(|(name, _)| name.clone()).collect();
        let guard_branches = locations.guard_binding_branches.remove(&action.name);
        let mut shown = Vec::new();
        for include in locations
            .includes
            .get_mut(&action.name)
            .into_iter()
            .flatten()
        {
            locations.current.set(Some(include.offset));
            for (index, argument) in include.arguments.iter().enumerate() {
                let free = operators::Names::of(argument).free;
                if let Some(name) = free.intersection(&guard_names).next() {
                    let (behavior, target) = (&action.name, &include.behavior);
                    return Err(Error::kind(format!(
                        "{behavior}: argument {} of {target} reads {name}, a binding of {behavior}'s guard; includes after the parameters are checked before the guard, so include {target} in `when {{ … }} includes {target}(…)`",
                        index + 1
                    )));
                }
            }
            checker.include_arguments(&action.name, include, &bound, true)?;
            shown.extend(checker.include_guards(include, &conditions, &bound));
        }
        // The domain `d: S` is the guard `d in S` after the behavior's own
        // conditions (#321), unless the guard already has it (a model read
        // back from the IR, or one that writes it by hand).
        let mut domain_guards = Vec::new();
        for (param, _) in &action.params {
            if let Some(domain) = action.domains.get(param) {
                let guard =
                    Formula::Compare(Compare::In, Expr::Name(param.clone()), domain.clone());
                let index = match written.guards.iter().position(|written| *written == guard) {
                    Some(index) => index,
                    None => {
                        written.guards.push(guard);
                        written.guards.len() - 1
                    }
                };
                domain_guards.push((param, index));
            }
        }
        locations.enter(&action.name);
        let guard_remaining = Cell::new(0);
        let guard_locals = checker.local_values(
            guard_definitions,
            &bound,
            &guard_remaining,
            BindingSite::Guard,
            &locations.current,
        )?;
        if !guard_locals.is_empty() {
            checker.guard_bindings = Some((&guard_locals, &guard_remaining));
        }
        // With bindings, an error from an expansion points at the condition
        // that reads it, not at the behavior.
        let guard_offsets = locations
            .guard_offsets
            .remove(&action.name)
            .unwrap_or_default();
        for (index, guard) in written.guards.iter_mut().enumerate() {
            if !guard_locals.is_empty()
                && let Some(&offset) = guard_offsets.get(index)
            {
                locations.current.set(Some(offset));
            }
            checker.guard(guard, &bound, true)?;
            if !guard_locals.is_empty() {
                guard_nodes(guard, &model.limits)?;
            }
            showing(guard, &mut shown);
        }
        // The checked domain is the checked guard's set.
        written.domains.clear();
        for (param, index) in domain_guards {
            let Formula::Compare(Compare::In, _, domain) = &written.guards[index] else {
                unreachable!("a membership stays a membership")
            };
            written.domains.insert(param.clone(), domain.clone());
        }
        let clauses = includes::Clauses {
            includes: &locations.includes,
            alternatives: &locations.alternatives,
        };
        let readings = clauses.readings(&action.name);
        let own_readings = clauses.own_readings(&action.name);
        let definitions = locations.bindings.remove(&action.name);
        let guard = Guarded {
            bound: &bound,
            locals: &guard_locals,
            sources: &guard_sources,
        };
        for (alternative, readings) in (locations.alternatives.get_mut(&action.name))
            .into_iter()
            .flatten()
            .zip(&own_readings)
        {
            locations.current.set(Some(alternative.offset));
            let mut checker = checker.clone();
            for condition in &mut alternative.condition {
                checker.guard(condition, &bound, true)?;
                if !guard_locals.is_empty() {
                    guard_nodes(condition, &model.limits)?;
                }
                showing(condition, &mut shown);
            }
            for include in &mut alternative.includes {
                locations.current.set(Some(include.offset));
                checker.include_arguments(&action.name, include, &bound, false)?;
                shown.extend(checker.include_guards(include, &conditions, &bound));
            }
            alternative.known.clone_from(&checker.singletons);
            checker.readings = Some(readings);
            let mut own_definitions = None;
            if let Some(update) = &mut alternative.update {
                own_definitions =
                    local_definitions(std::mem::take(&mut update.definitions), update.remaining);
                guard.shadows(&action.name, own_definitions.as_ref(), &locations.current)?;
                let mut own = Action {
                    assignments: std::mem::take(&mut update.assignments),
                    ..empty(&action.name)
                };
                let mut bindings = guard_branches.clone().unwrap_or_default();
                bindings.append(&mut update.binding_branches);
                locations.current.set(Some(update.offset));
                (update.primed, update.rows) = guard.update(
                    &checker,
                    &mut own,
                    own_definitions.clone(),
                    bindings,
                    &mut update.branches,
                    &locations.current,
                )?;
                update.assignments = own.assignments;
            }
            if let (Some(value), Some(result)) = (&mut alternative.returned, &written.result) {
                locations.current.set(Some(alternative.return_offset));
                let mut own = result.clone();
                own.value.clone_from(value);
                let updates = [&own_definitions, &definitions];
                checker.returned(&action.name, &mut own, &bound, &updates)?;
                *value = own.value;
            }
        }
        // The shared update and return, and a transition, are read in a step
        // of any alternative.
        if let Some([first, others @ ..]) =
            (locations.alternatives.get(&action.name)).map(Vec::as_slice)
        {
            checker.singletons = (first.known.iter())
                .filter(|value| {
                    others
                        .iter()
                        .all(|other| includes::holds(&other.known, value))
                })
                .cloned()
                .collect();
        }
        known.insert(action.name.clone(), checker.singletons.clone());
        // A behavior with several alternatives, which would mix theirs here,
        // cannot be included.
        conditions.insert(action.name.clone(), shown);
        locations.enter(&action.name);
        checker.readings = Some(&readings);
        guard.shadows(&action.name, definitions.as_ref(), &locations.current)?;
        if let Some(result) = &mut written.result {
            if let Some(first) = own_returns(&locations.alternatives, &action.name).first() {
                result.value.clone_from(first.value);
            } else {
                let offset = locations.returns.get(&written.behavior).copied();
                locations.current.set(offset.or(locations.current.get()));
                checker.returned(&action.name, result, &bound, &[&definitions])?;
                locations.enter(&action.name);
            }
        }
        let mut bindings = guard_branches.unwrap_or_default();
        bindings.extend(
            locations
                .binding_branches
                .remove(&action.name)
                .unwrap_or_default(),
        );
        let mut branches = (locations.update_branches.remove(&action.name)).unwrap_or_default();
        let (primed, rows) = guard.update(
            &checker,
            written,
            definitions,
            bindings,
            &mut branches,
            &locations.current,
        )?;
        if !primed.is_empty() {
            locations.primed.insert(action.name.clone(), primed);
        }
        if !rows.is_empty() {
            locations.rows.insert(action.name.clone(), rows);
        }
        if !branches.is_empty() {
            (locations.update_branches).insert(action.name.clone(), branches);
        }
    }
    alternatives_agree(&target.actions)?;
    // The results `a.r` that each `return` reads, before their values are there.
    let read = |value: &Expr| -> Vec<String> {
        let free = operators::Names::of(value).free;
        free.into_iter().filter(|name| name.contains('.')).collect()
    };
    let returned: BTreeMap<String, Vec<Vec<String>>> = (target.actions.iter())
        .map(|action| {
            let own = own_returns(&locations.alternatives, &action.name);
            let reads = if own.is_empty() {
                action.result.iter().map(|one| read(&one.value)).collect()
            } else {
                own.iter().map(|one| read(one.value)).collect()
            };
            (action.name.clone(), reads)
        })
        .collect();
    locations.results = includes::results(
        &mut target.actions,
        &locations.includes,
        &mut locations.alternatives,
        &target.limits,
    )
    .map_err(|(error, offset)| {
        locations.current.set(offset.or(locations.current.get()));
        error
    })?;
    results_in_place(&checker, &target.actions, &returned, &known, locations)?;
    // After the behaviors, whose checked results the transitions read. A
    // model that is checked again, for a config or from the IR, has them by
    // name in `named` alone; only the source has declarations to point at.
    let transition_checker = Checker {
        transition: true,
        ..checker.clone()
    };
    for check in &mut target.transitions {
        locations.enter(&check.name);
        // The alternatives of one behavior (#275) share its parameters. Each
        // may have a value and guards of its own (#409).
        let mut bound = Bound::new();
        let mut steps: Vec<Judged> = Vec::new();
        for name in &check.actions {
            let action = target
                .actions
                .iter()
                .find(|action| &action.name == name)
                .ok_or_else(|| Error::kind(format!("{}: unknown action {name}", check.name)))?;
            bound = action.params.iter().cloned().collect();
            let own = own_returns(&locations.alternatives, name);
            if own.is_empty() {
                let result = action.result.as_ref();
                steps.push((&known[name], result.map(|one| (&one.name, &one.value))));
            }
            let result = action.result.as_ref();
            steps.extend(own.iter().map(|one| {
                let name = result.map(|result| &result.name);
                (one.known, name.map(|name| (name, one.value)))
            }));
        }
        let definitions = locations.bindings.remove(&check.name);
        if let Some(named) = &check.named {
            check.formulas = vec![named.clone()];
        }
        let read = source || check.named.is_some();
        // A property that does not read the result is one formula, judged
        // where every one of them applies.
        let several = read
            && steps
                .iter()
                .any(|(_, result)| !same_result(steps[0].1, *result))
            && names_result(&check.formulas[0], definitions.as_ref(), steps[0].1);
        if !several && check.formulas.len() == 1 {
            let (mut singletons, result) = match steps.first() {
                Some((known, result)) => ((*known).clone(), *result),
                None => (Vec::new(), None),
            };
            for (known, _) in &steps {
                singletons.retain(|value| includes::holds(known, value));
            }
            let checker = Checker {
                singletons,
                ..transition_checker.clone()
            };
            let mut results = BTreeMap::new();
            if let Some((name, value)) = result.filter(|_| read) {
                results.insert(name.clone(), result_binding(value, &model.limits)?);
            }
            let formula = &mut check.formulas[0];
            let written =
                (source && !results.is_empty()).then(|| (formula.clone(), definitions.clone()));
            checker.transition_formula(
                formula,
                definitions,
                &bound,
                &results,
                &locations.current,
            )?;
            if let Some((source, definitions)) = written {
                check.named = checker.named_results(formula, source, definitions, &bound, &results);
            }
            continue;
        }
        if check.formulas.len() == 1 {
            check.formulas = vec![check.formulas[0].clone(); steps.len()];
        }
        if check.formulas.len() != steps.len() {
            return Err(Error::kind(format!(
                "{}: {} formulas for {} actions",
                check.name,
                check.formulas.len(),
                steps.len()
            )));
        }
        let mut names = Vec::new();
        for (formula, (known, result)) in check.formulas.iter_mut().zip(&steps) {
            let checker = Checker {
                singletons: (*known).clone(),
                ..transition_checker.clone()
            };
            let mut results = BTreeMap::new();
            if let Some((name, value)) = result.filter(|_| several) {
                results.insert(name.clone(), result_binding(value, &model.limits)?);
            }
            let written = source.then(|| formula.clone());
            checker.transition_formula(
                formula,
                definitions.clone(),
                &bound,
                &results,
                &locations.current,
            )?;
            if let Some(source) = written {
                let definitions = definitions.clone();
                names.push(checker.named_results(formula, source, definitions, &bound, &results));
            }
        }
        // The name stands for each value in the same places, or in none.
        if source {
            let one = names.windows(2).all(|pair| pair[0] == pair[1]);
            check.named = names.swap_remove(0).filter(|_| one);
        }
    }
    locations.current.set(None);
    Ok(())
}

/// Checks each value that reads `a.r` again with the result in its place
/// (#404), as a config and a model read back from the IR are checked. The
/// declared type may tell more: `none` in every step has no type.
fn results_in_place(
    checker: &Checker,
    actions: &[Action],
    returned: &BTreeMap<String, Vec<Vec<String>>>,
    known: &BTreeMap<String, Vec<Expr>>,
    locations: &Locations,
) -> Result<(), Error> {
    for action in actions {
        let Some(results) = locations.results.get(&action.name) else {
            continue;
        };
        locations.enter(&action.name);
        let in_place = |read: &[String], error: Error| Error {
            message: format!(
                "{}: with the value returned in the place of {}: {}",
                action.name,
                read.join(" and "),
                error.message
            ),
            ..error
        };
        let bound: Bound = action.params.iter().cloned().collect();
        let mut checker = Checker {
            singletons: known[&action.name].clone(),
            ..checker.clone()
        };
        if let Some(result) = &action.result {
            let own = own_returns(&locations.alternatives, &action.name);
            let shared = (&result.value, &checker.singletons.clone(), None);
            let returns = (own.iter())
                .map(|one| (one.value, one.known, Some(one.offset)))
                .chain(own.is_empty().then_some(shared));
            for ((value, known, offset), read) in returns.zip(&returned[&action.name]) {
                if read.is_empty() {
                    continue;
                }
                let mut result = result.clone();
                result.value.clone_from(value);
                locations.current.set(offset.or(locations.current.get()));
                Checker {
                    singletons: known.clone(),
                    ..checker.clone()
                }
                .result(&action.name, &mut result, &bound)
                .map_err(|error| in_place(read, error))?;
            }
            locations.enter(&action.name);
        }
        checker.primed = true;
        let update = |checker: &Checker, assignments: &[(String, Expr)], results| {
            for (var, value) in assignments {
                let (mut value, read) = includes::with_results(value, results);
                if read.is_empty() {
                    continue;
                }
                binding_value_nodes(&value, &checker.model.limits, "update expression")
                    .and_then(|_| {
                        let relation = checker.model.relation(var).expect("a checked assignment");
                        let expected = Checker::shape(&relation.shape);
                        checker.expecting(&mut value, &expected, &bound, true)
                    })
                    .map_err(|error| in_place(&read, error))?;
            }
            Ok(())
        };
        for alternative in locations
            .alternatives
            .get(&action.name)
            .into_iter()
            .flatten()
        {
            if let Some(own) = &alternative.update {
                locations.current.set(Some(own.offset));
                let checker = Checker {
                    singletons: alternative.known.clone(),
                    ..checker.clone()
                };
                update(&checker, &own.assignments, &alternative.results)?;
            }
        }
        locations.enter(&action.name);
        update(&checker, &action.assignments, results)?;
    }
    Ok(())
}

/// The alternatives of a behavior (#275) have the result that it declares,
/// each with a value of its own (#409), or none where it returns nothing, and
/// no other behavior has its name. The source always agrees; the IR may not.
fn alternatives_agree(actions: &[Action]) -> Result<(), Error> {
    let names: BTreeSet<&String> = actions.iter().map(|action| &action.name).collect();
    let mut results: BTreeMap<&String, Option<&ActionResult>> = BTreeMap::new();
    for action in actions {
        let Action { name, behavior, .. } = action;
        if behavior != name && names.contains(behavior) {
            return Err(Error::kind(format!(
                "{name}: an alternative of {behavior}, which is another behavior"
            )));
        }
        let result = action.result.as_ref();
        let first = *results.entry(behavior).or_insert(result);
        let same = match (first, result) {
            (Some(first), Some(result)) => {
                (&first.name, &first.shape) == (&result.name, &result.shape)
            }
            (first, result) => first.is_none() && result.is_none(),
        };
        if !same {
            return Err(Error::kind(format!(
                "{name}: {behavior} declares another result in another alternative"
            )));
        }
    }
    Ok(())
}

/// A behavior without anything in it.
fn empty(name: &str) -> Action {
    Action {
        name: name.to_owned(),
        behavior: name.to_owned(),
        params: Vec::new(),
        domains: BTreeMap::new(),
        guards: Vec::new(),
        assignments: Vec::new(),
        named: BTreeMap::new(),
        result: None,
    }
}

/// What the guard of a behavior gives to the updates of its steps.
struct Guarded<'a> {
    bound: &'a Bound,
    /// Its bindings, checked and as written.
    locals: &'a BTreeMap<String, BindingValue>,
    sources: &'a [(String, Expr)],
}

impl Guarded<'_> {
    /// An update may not bind a name that the guard binds.
    fn shadows(
        &self,
        behavior: &str,
        definitions: Option<&LocalDefinitions>,
        current: &Cell<Option<usize>>,
    ) -> Result<(), Error> {
        let own = definitions.into_iter().flat_map(|own| {
            let names = own.definitions.iter().map(|(name, _)| name);
            names.zip(&own.offsets)
        });
        for (name, offset) in own {
            if self.locals.contains_key(name) {
                current.set(Some(*offset));
                return Err(Error::kind(format!(
                    "{behavior}: update binding {name} shadows a binding of {behavior}'s guard; rename one"
                )));
            }
        }
        Ok(())
    }

    /// Checks the update of `written`, the one that every step of a behavior
    /// does or that of one alternative (#413). `bindings` holds the
    /// conditionals in its bindings and in those of the guard: each is a
    /// branch of the update that reads it, and aliases may cross from the
    /// update's bindings to the guard's. Those join `branches`, the ones in
    /// the assignments. Gives what the update's bindings read as `x'`, and
    /// the relations of which it changes rows.
    fn update(
        &self,
        checker: &Checker,
        written: &mut Action,
        definitions: Option<LocalDefinitions>,
        mut bindings: BTreeMap<String, Vec<BindingBranch>>,
        branches: &mut Vec<crate::UpdateBranch>,
        current: &Cell<Option<usize>>,
    ) -> Result<(PrimedBindings, BTreeSet<String>), Error> {
        let (model, bound) = (checker.model, self.bound);
        let source = if bindings.is_empty() {
            Vec::new()
        } else {
            written.assignments.clone()
        };
        let source_definitions: Vec<(String, Expr)> = if bindings.is_empty() {
            Vec::new()
        } else {
            let own = definitions.iter().flat_map(|own| &own.definitions);
            self.sources.iter().chain(own).cloned().collect()
        };
        let places: Vec<(String, usize)> = (definitions.iter())
            .flat_map(|own| own.definitions.iter().zip(&own.offsets))
            .map(|((name, _), offset)| (name.clone(), *offset))
            .collect();
        let remaining = Cell::new(0);
        // Only the source has bindings, whose `x'` the parser replaces.
        let mut checker = checker.clone();
        checker.primed = true;
        let locals =
            checker.local_values(definitions, bound, &remaining, BindingSite::Update, current)?;
        let primed = (places.into_iter())
            .flat_map(|(name, offset)| {
                let read = includes::primes(&locals[&name].expression).into_iter();
                read.map(move |var| (var, offset))
            })
            .collect();
        if !locals.is_empty() {
            checker.local_bindings = Some(((&locals, &remaining), BindingSite::Update));
        }
        // How often each is assigned, and whether only its rows are.
        let mut assigned: BTreeMap<String, (usize, bool)> = BTreeMap::new();
        for (var, value) in written.assignments.iter_mut() {
            let var = &*var;
            let named = written.named.get_mut(var);
            let by_name = named.is_some();
            let value = named.unwrap_or(value);
            let relation = model
                .relation(var)
                .filter(|relation| relation.var)
                .ok_or_else(|| Error::kind(format!("{}: {var} is not a var", written.name)))?;
            let entry = assigned.entry(var.clone()).or_insert((0, true));
            entry.0 += 1;
            entry.1 &= rows::only(value);
            let (times, only_rows) = *entry;
            // Keys that meet with different values leave two rows, which only
            // a `one` or `lone` right side reports; a `set` would merge them
            // without notice (plan 0172, the user's decision).
            let combined = only_rows && one_per_key(&relation.shape);
            if times > 1 && !combined || rows::several(value) && !one_per_key(&relation.shape) {
                // Readers wrote `r[k1] = …` and `r[k2] = …` for two rows
                // (plan 0172, round 3); one assignment can change both.
                let hint = match relation.shape {
                    Shape::Binary { .. } if one_per_key(&relation.shape) => format!(
                        ": assign it once, or assign only rows of it, {var}[k1] = new1  {var}[k2] = new2"
                    ),
                    Shape::Binary { .. } => format!(
                        ": assign it once; to change two rows, write {var} = {var} - (k1 -> old1 + k2 -> old2) + (k1 -> new1 + k2 -> new2)"
                    ),
                    Shape::Unary { .. } => ": assign it once".into(),
                };
                return Err(Error::kind(format!(
                    "{}: {var} assigned twice{hint}",
                    written.name
                )));
            }
            let expected = Checker::shape(&relation.shape);
            // The parser expands includes, which replaces `x'`, and so does
            // `put_assigned` below. Elsewhere a model built outside the
            // parser (the JSON IR) has nothing to replace it with.
            checker.primed = checker.source_calls || by_name;
            let value = checker.expecting(value, &expected, bound, true);
            checker.primed = false;
            let value = value?;
            if !checker.fits_storage(&value, &expected) {
                let what = if value.arity() == expected.arity() {
                    format!(
                        "another sort ({} for {})",
                        value.describe(),
                        expected.describe()
                    )
                } else {
                    "another arity".to_owned()
                };
                return Err(Error::kind(format!(
                    "{}: {var} assigned a value of {what}",
                    written.name
                )));
            }
        }
        includes::put_assigned(written, Nodes::of(&model.limits))?;
        if !locals.is_empty() || !self.locals.is_empty() {
            for (_, value) in &written.assignments {
                binding_value_nodes(value, &model.limits, "update expression")?;
            }
        }
        // The relations assigned in several parts, all of them rows.
        let combined: BTreeMap<String, rows::Combined> = (assigned.iter())
            .filter(|(_, (times, _))| *times > 1)
            .map(|(var, _)| {
                let parts = written.assignments.iter().filter(|(other, _)| other == var);
                let parts = parts.map(|(_, value)| value.clone());
                let key_union = rows::key_union(model, var);
                (var.clone(), rows::Combined::new(var, parts, key_union))
            })
            .collect();
        for branch in &mut *branches {
            if let Some(combined) = combined.get(&branch.assignee) {
                combined.move_branch(branch.part, branch);
            }
        }
        if !bindings.is_empty() {
            let definitions = source_definitions
                .iter()
                .map(|(name, expression)| (name.as_str(), expression))
                .collect();
            let mut parts: BTreeMap<&String, usize> = BTreeMap::new();
            for ((name, source), (_, checked)) in source.iter().zip(&written.assignments) {
                let part = parts.entry(name).or_default();
                let place = combined.get(name).map(|combined| (combined, *part));
                *part += 1;
                record_binding_sites(
                    source,
                    checked,
                    &definitions,
                    &mut bindings,
                    (name, place),
                    &mut Vec::new(),
                );
            }
        }
        for (var, combined) in combined {
            binding_value_nodes(&combined.value, &model.limits, "update expression")?;
            let mut values = Some(combined.value);
            written.assignments.retain_mut(|(other, value)| {
                if *other != var {
                    return true;
                }
                // The first of them is there for all.
                values.take().map(|combined| *value = combined).is_some()
            });
        }
        branches.extend(
            (bindings.into_values().flatten())
                .map(|entry| entry.branch)
                .filter(|branch| !branch.sites.is_empty()),
        );
        branches.sort_by_key(|branch| branch.offset);
        let rows = (assigned.into_iter())
            .filter(|(_, (_, only_rows))| *only_rows)
            .map(|(var, _)| var)
            .collect();
        Ok((primed, rows))
    }
}

/// Whether two values for one key of the relation break its declaration.
fn one_per_key(shape: &Shape) -> bool {
    matches!(
        shape,
        Shape::Binary {
            mult: Mult::One | Mult::Lone,
            ..
        }
    )
}

/// Adds the parts of a guard that `Checker::assume` learns from.
fn showing(guard: &Formula, shown: &mut Vec<Formula>) {
    match guard {
        Formula::And(parts) => {
            for part in parts {
                showing(part, shown);
            }
        }
        Formula::Mult(Mult::Some | Mult::One, _)
        | Formula::Compare(Compare::In, ..)
        | Formula::HasTag(..) => shown.push(guard.clone()),
        _ => {}
    }
}

/// Whether two values are written alike. What the guards around each show
/// about a set that `choose` reads is no part of the value.
fn same_value(left: &Expr, right: &Expr) -> bool {
    let written = |value: &Expr| {
        let mut value = value.clone();
        walk::expressions(&mut value, &mut |expression| {
            if let Expr::Choose(_, nonempty, _) = expression {
                *nonempty = false;
            }
            true
        });
        value
    };
    left == right || written(left) == written(right)
}

/// What the steps of an action show to be one value, and its result.
type Judged<'a> = (&'a Vec<Expr>, Option<(&'a String, &'a Expr)>);

fn same_result(left: Option<(&String, &Expr)>, right: Option<(&String, &Expr)>) -> bool {
    match (left, right) {
        (Some((left, a)), Some((right, b))) => left == right && same_value(a, b),
        (left, right) => left.is_none() && right.is_none(),
    }
}

/// Whether a transition names the result, in its formula or a binding.
fn names_result(
    formula: &Formula,
    definitions: Option<&LocalDefinitions>,
    result: Option<(&String, &Expr)>,
) -> bool {
    let Some((name, _)) = result else {
        return false;
    };
    let mut names = operators::Names::of_formula(formula);
    for (_, value) in definitions.iter().flat_map(|one| &one.definitions) {
        names.read(value);
    }
    names.free.contains(name) || names.binders.contains(name)
}

/// The `return` that an alternative has of its own (#409), with what its
/// steps show to be one value.
struct OwnReturn<'a> {
    value: &'a Expr,
    known: &'a Vec<Expr>,
    offset: usize,
}

/// The returns of a behavior's alternatives, in their order; none where all
/// steps of the behavior share one.
fn own_returns<'a>(
    alternatives: &'a BTreeMap<String, Vec<Alternative>>,
    behavior: &str,
) -> Vec<OwnReturn<'a>> {
    (alternatives.get(behavior).into_iter().flatten())
        .filter_map(|one| {
            Some(OwnReturn {
                value: one.returned.as_ref()?,
                known: &one.known,
                offset: one.return_offset,
            })
        })
        .collect()
}

/// A result as a transition reads it (#400): its value reads the state before
/// the step, and `x'` in it is the transition's `after(x)`.
fn result_binding(value: &Expr, limits: &Limits) -> Result<BindingValue, Error> {
    Ok(BindingValue {
        nodes: binding_value_nodes(value, limits, "return value")?,
        expression: value.clone(),
    })
}

/// A relation that starts at the values of `from` (#385). Its keys are
/// records of atoms and integers; only a finite record has a value for
/// every key, so `one` and `some` need one.
fn check_record_key(model: &Model, name: &str, from: &str, mult: Mult) -> Result<(), Error> {
    if !model.is_record_key(from) {
        return Err(Error::kind(format!(
            "{name}: a relation starts at atoms or at a record of atoms and integers, not at the values of {from}"
        )));
    }
    if matches!(mult, Mult::One | Mult::Some)
        && let Some(field) = model.unbounded_field(from)
    {
        let mult = if mult == Mult::One { "one" } else { "some" };
        return Err(Error::kind(format!(
            "{name}: {mult} needs a value for every {from}, and {field} is any integer; give the field a range sort (entity X = lo..hi), or use lone or set and state which keys have a value in an invariant"
        )));
    }
    check_enumerable(model, from)
}

/// The checkers list every key and every value a variable ranges over.
fn check_enumerable(model: &Model, sort: &str) -> Result<(), Error> {
    let listed = model
        .value_domains()?
        .iter()
        .any(|domain| domain.kind.name() == sort && domain.enumerable());
    if listed {
        return Ok(());
    }
    Err(Error::kind(format!(
        "{sort}: too many values to list as keys or for a variable; use fewer fields or a smaller scope"
    )))
}

/// Every atom in scope: signature sizes and enum members.
pub fn atoms(model: &Model) -> usize {
    model.scope.sizes.values().sum::<usize>()
        + model
            .enums
            .iter()
            .map(|(_, members)| members.len())
            .sum::<usize>()
}

#[cfg(test)]
mod grammar_document {
    /// The normative grammar names every word the parser reserves or reads
    /// as the start of a declaration, so a new keyword cannot go
    /// undocumented (#326).
    #[test]
    fn the_grammar_names_every_keyword_and_declaration() {
        let grammar = include_str!("../../../docs/grammar.md");
        let missing: Vec<_> = super::KEYWORDS
            .iter()
            .chain(super::DECLARATION_STARTS)
            .chain(super::SHARED_DECLARATIONS)
            .filter(|word| !grammar.contains(&format!("\"{word}\"")))
            .collect();
        assert!(missing.is_empty(), "docs/grammar.md lacks {missing:?}");
    }
}
