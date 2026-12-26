//! The reference evaluator: the semantics of a model, by exhaustive
//! enumeration within its scope (plan 0097). Every checker and lowering is
//! measured against it.
//!
//! - A signature has exactly its scope's atoms; enum members are one atom
//!   each; all atoms are distinct.
//! - A configuration assigns every `rel` a subset of its domain that meets
//!   its multiplicity, and satisfies every `fact`.
//! - A state assigns every `var` likewise; initial states also satisfy
//!   `init`. An action instance whose guards hold moves to the state its
//!   assignments give, evaluated in the current state; unassigned vars keep
//!   their value; a next state that breaks a type or multiplicity is not
//!   reached.
//! - `#` is a mathematical integer.
//! - With no initial state in any configuration every check is `empty`,
//!   never a vacuous pass.
//! - Depths are shortest transition counts from an initial state. A found
//!   violation or reached state is definite; `holds` and `unreachable`
//!   need the whole space within the budget, otherwise `unknown`.
use idealis_syntax::{
    Check, CheckKind, Compare, Expr, Formula, Int, IntCompare, Model, Mult, Quantifier, SetOp,
    Shape,
};
use idealis_syntax::{Limit, Limits, ValueDomain, ValueType};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;
mod examples;
pub(crate) use examples::{reads, value_reads};
mod guards;
mod history;
use guards::GuardPlan;
mod input;
mod lasso;
pub use examples::{
    ExampleError, ExampleInput, ExampleStep, ExampleTruth, ExampleValues, evaluate_example,
    property_reads,
};
pub use history::{ObservationEvent, observation_history_pair};
pub use input::BoundCommand;
pub use lasso::LassoError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No configuration has an initial state: nothing was checked, which is
    /// not a pass (the glossary's `empty`).
    Empty,
    Holds,
    Violated {
        depth: usize,
    },
    Reachable {
        depth: usize,
    },
    Unreachable,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub check: String,
    pub outcome: Outcome,
}

/// An element of a tuple: an atom of a signature or enum, or a value
/// (plan 0103). Values compare by their content.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Atom {
    Id(u16),
    Int(i64),
    /// The record's position among the model's records, and its fields.
    Record(u16, Box<[Atom]>),
    Sequence(Vec<Atom>),
    Variant(String, Option<Box<Atom>>),
}
type Tuple = Vec<Atom>;
type Value = BTreeSet<Tuple>;

fn reached_from(roots: impl Iterator<Item = Atom>, edges: &Value) -> BTreeSet<Atom> {
    let mut reached: BTreeSet<_> = roots.collect();
    let mut frontier: Vec<_> = reached.iter().cloned().collect();
    while let Some(node) = frontier.pop() {
        for edge in edges {
            if edge[0] == node && reached.insert(edge[1].clone()) {
                frontier.push(edge[1].clone());
            }
        }
    }
    reached
}

struct StructuredSort<'a> {
    domain: ValueDomain<'a>,
    atoms: OnceLock<Vec<Atom>>,
}

enum Candidates<'a> {
    Ready(Vec<Value>),
    /// Every subset of the tuples: too many to keep at once.
    Subsets(Vec<Tuple>),
    Singleton {
        sort: &'a str,
        size: usize,
        optional: bool,
    },
}

impl Candidates<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Ready(values) => values.len(),
            Self::Subsets(tuples) => 1 << tuples.len(),
            Self::Singleton { size, optional, .. } => size.saturating_add(usize::from(*optional)),
        }
    }

    fn at(&self, index: usize, universe: &Universe<'_>) -> Value {
        match self {
            Self::Ready(values) => values[index].clone(),
            Self::Subsets(tuples) => subset(tuples, index),
            Self::Singleton { optional: true, .. } if index == 0 => Value::new(),
            Self::Singleton { sort, optional, .. } => {
                singleton(universe.atom_at(sort, index - usize::from(*optional)))
            }
        }
    }
}

/// The tuples whose bits are set in `mask`.
fn subset(tuples: &[Tuple], mask: usize) -> Value {
    (tuples.iter().enumerate())
        .filter(|(index, _)| mask & (1 << index) != 0)
        .map(|(_, tuple)| tuple.clone())
        .collect()
}

struct Universe<'a> {
    /// Atoms of each signature and enum.
    sorts: BTreeMap<&'a str, Vec<Atom>>,
    structured: BTreeMap<&'a str, StructuredSort<'a>>,
    /// The atom of each enum member.
    members: BTreeMap<&'a str, Atom>,
    model: &'a Model,
    /// The first evaluation error not yet taken: a `choose` from an empty
    /// set (#320). Evaluation goes on with an empty value, which the
    /// caller must not read as a result once it takes the error.
    fault: RefCell<Option<String>>,
}

impl<'a> Universe<'a> {
    fn argument_count(&self, params: &[(String, String)]) -> Option<usize> {
        let sizes = params.iter().map(|(_, sort)| self.size(sort));
        if sizes.clone().any(|size| size == 0) {
            return Some(0);
        }
        sizes.into_iter().try_fold(1usize, usize::checked_mul)
    }

    fn new(model: &'a Model) -> Self {
        let mut next: u16 = 0;
        let mut sorts = BTreeMap::new();
        let mut members = BTreeMap::new();
        for sig in &model.sigs {
            let size = model.scope.sizes[sig] as u16;
            // Named members are the sig's first atoms (#276).
            for (index, member) in model.sig_members.get(sig).into_iter().flatten().enumerate() {
                members.insert(member.as_str(), Atom::Id(next + index as u16));
            }
            sorts.insert(sig.as_str(), (next..next + size).map(Atom::Id).collect());
            next += size;
        }
        for (name, enum_members) in &model.enums {
            let mut atoms = Vec::new();
            for member in enum_members {
                members.insert(member.as_str(), Atom::Id(next));
                atoms.push(Atom::Id(next));
                next += 1;
            }
            sorts.insert(name.as_str(), atoms);
        }
        // A sum sort's atoms are its children's (plan 0100).
        for (name, children) in &model.sums {
            let atoms: Vec<Atom> = children
                .iter()
                .flat_map(|child| sorts[child.as_str()].clone())
                .collect();
            sorts.insert(name.as_str(), atoms);
        }
        // Values enumerate the scope: its integers, and records of every
        // combination of their fields (plan 0103).
        if let Some((low, high)) = model.scope.ints {
            sorts.insert(idealis_syntax::INT, (low..=high).map(Atom::Int).collect());
            sorts.insert(
                idealis_syntax::NAT,
                (low.max(0)..=high).map(Atom::Int).collect(),
            );
        }
        // A range sort's atoms are its integers, which need not lie in the
        // scope (#271). The parser fixed both ends of every checked model.
        for range in &model.ranges {
            let (low, high) = model
                .range_bounds(&range.name)
                .expect("a checked model fixes its range ends");
            sorts.insert(range.name.as_str(), (low..=high).map(Atom::Int).collect());
        }
        let mut universe = Self {
            sorts,
            structured: BTreeMap::new(),
            members,
            model,
            fault: RefCell::new(None),
        };
        for mut domain in model.value_domains().expect("checked value types") {
            let kind = domain.kind;
            domain.size = kind.size(|sort| universe.size(sort));
            let size = domain.size;
            universe.structured.insert(
                kind.name(),
                StructuredSort {
                    domain,
                    atoms: OnceLock::new(),
                },
            );
            if let ValueType::Record(record) = kind
                && !record.refinements.is_empty()
            {
                let atoms: Vec<_> = (0..size)
                    .map(|index| universe.atom_at(&record.name, index))
                    .filter(|atom| universe.satisfies_refinements(atom))
                    .collect();
                let filtered = universe.structured.get_mut(record.name.as_str()).unwrap();
                filtered.domain.size = atoms.len();
                filtered.atoms = OnceLock::from(atoms);
            }
        }
        universe
    }

    /// The position of a binding in `binding_indices`' order, the last
    /// parameter varying fastest.
    fn instance_index(&self, params: &[(String, String)], bound: &BTreeMap<String, Atom>) -> usize {
        params.iter().fold(0, |index, (param, sort)| {
            let atom = &bound[param];
            let position = match self.sorts.get(sort.as_str()) {
                Some(atoms) => atoms.iter().position(|candidate| candidate == atom),
                None => (0..self.size(sort)).position(|at| self.atom_at(sort, at) == *atom),
            };
            index * self.size(sort) + position.expect("a binding within its sort")
        })
    }

    fn size(&self, sort: &str) -> usize {
        self.structured
            .get(sort)
            .map_or_else(|| self.sorts[sort].len(), |s| s.domain.size)
    }

    fn can_enumerate(&self, sort: &str) -> bool {
        self.structured
            .get(sort)
            .is_none_or(|s| s.domain.enumerable())
    }

    /// Why the values of one of `sorts` are not listed.
    fn excess(&self, sorts: &[&str]) -> String {
        let refused = (sorts.iter())
            .filter_map(|&sort| self.structured.get(sort))
            .find(|sort| !sort.domain.enumerable());
        let allowing = refused.map(|sort| sort.domain.allowing());
        format!(
            " exceeds the value materialization limit{}",
            allowing.unwrap_or_default()
        )
    }

    fn can_index(&self, sort: &str) -> bool {
        self.structured
            .get(sort)
            .is_none_or(|s| s.domain.indexable())
    }

    // Decode a rank in the same order as the materialized domain: the last
    // field varies fastest, sequences grow by length, variants follow cases.
    fn atom_at(&self, sort: &str, mut index: usize) -> Atom {
        let Some(s) = self.structured.get(sort) else {
            return self.sorts[sort][index].clone();
        };
        debug_assert!(s.domain.indexable() && index < s.domain.size);
        match s.domain.kind {
            ValueType::Record(record)
                if !record.refinements.is_empty() && s.atoms.get().is_some() =>
            {
                s.atoms.get().unwrap()[index].clone()
            }
            ValueType::Record(record) => Atom::Record(
                self.record_index(&record.name),
                self.ranked_fields(index, record.fields.iter().map(|(_, sort)| sort.as_str()))
                    .into(),
            ),
            ValueType::Sequence(seq) => {
                let size = self.size(&seq.element);
                for length in 0..=seq.max {
                    let block = size.saturating_pow(length as u32);
                    if index < block {
                        return Atom::Sequence(self.ranked_fields(
                            index,
                            std::iter::repeat_n(seq.element.as_str(), length),
                        ));
                    }
                    index -= block;
                }
                unreachable!("sequence rank is in its domain")
            }
            ValueType::Variant(variant) => {
                for case in &variant.cases {
                    let block = case.payload.as_deref().map_or(1, |sort| self.size(sort));
                    if index < block {
                        let payload = case
                            .payload
                            .as_deref()
                            .map(|sort| Box::new(self.atom_at(sort, index)));
                        return Atom::Variant(case.tag.clone(), payload);
                    }
                    index -= block;
                }
                unreachable!("variant rank is in its domain")
            }
        }
    }

    fn ranked_fields<'s>(
        &self,
        mut index: usize,
        sorts: impl DoubleEndedIterator<Item = &'s str>,
    ) -> Vec<Atom> {
        let mut fields = Vec::new();
        for sort in sorts.rev() {
            let radix = self.size(sort);
            fields.push(self.atom_at(sort, index % radix));
            index /= radix;
        }
        fields.reverse();
        fields
    }

    fn atoms(&self, sort: &str) -> &[Atom] {
        let Some(s) = self.structured.get(sort) else {
            return &self.sorts[sort];
        };
        debug_assert!(s.domain.enumerable());
        s.atoms
            .get_or_init(|| (0..s.domain.size).map(|i| self.atom_at(sort, i)).collect())
    }

    /// Records an evaluation error, keeping the first.
    fn fail(&self, message: String) {
        self.fault.borrow_mut().get_or_insert(message);
    }

    /// Records the read of a value the checker proved present and that is
    /// not (#390): a record computed outside its fields' ranges, carried by a
    /// fold, may still be a key without a row. After another error the value
    /// may be empty too, and that error stays.
    fn missing(&self) {
        self.fail("a value read as exactly one is empty".to_owned());
    }

    /// The evaluation error since the last call, if any.
    fn take_fault(&self) -> Option<String> {
        self.fault.borrow_mut().take()
    }

    fn record_index(&self, name: &str) -> u16 {
        self.model
            .records
            .iter()
            .position(|r| r.name == name)
            .expect("checked record") as u16
    }

    fn satisfies_refinements(&self, atom: &Atom) -> bool {
        let Atom::Record(index, _) = atom else {
            return true;
        };
        self.model.records[usize::from(*index)]
            .refinements
            .iter()
            .all(|clause| clause.holds(|path| self.refinement_field(atom, path)))
    }

    fn refinement_field(&self, atom: &Atom, path: &[String]) -> i64 {
        let mut value = atom;
        for field in path {
            let Atom::Record(record, fields) = value else {
                unreachable!("checked field path")
            };
            let index = self.model.records[usize::from(*record)]
                .field_index(field)
                .unwrap();
            value = &fields[index];
        }
        let Atom::Int(n) = value else {
            unreachable!("checked numeric field")
        };
        *n
    }

    fn valid_data(&self, atom: &Atom) -> bool {
        match atom {
            Atom::Record(index, fields) => {
                let record = &self.model.records[usize::from(*index)];
                self.satisfies_refinements(atom)
                    && record.fields.iter().zip(fields).all(|((_, sort), atom)| {
                        (self.model.range(sort).is_none() || self.contains(sort, atom))
                            && (!matches!((sort.as_str(), atom), (idealis_syntax::NAT, Atom::Int(n)) if *n < 0))
                            && self.valid_data(atom)
                    })
            }
            Atom::Sequence(items) => items.iter().all(|item| self.valid_data(item)),
            Atom::Variant(_, Some(payload)) => self.valid_data(payload),
            _ => true,
        }
    }

    /// Whether `atom`, a value of `sort` but for the scope, holds an integer
    /// outside `scope Int`. A negative `Nat` or a broken refinement is not
    /// of the sort at all.
    fn leaves_int_scope(&self, sort: &str, atom: &Atom) -> bool {
        fn outside(atom: &Atom, low: i64, high: i64) -> bool {
            match atom {
                Atom::Int(n) => *n < low || *n > high,
                Atom::Record(_, fields) => fields.iter().any(|f| outside(f, low, high)),
                Atom::Sequence(items) => items.iter().any(|i| outside(i, low, high)),
                Atom::Variant(_, Some(payload)) => outside(payload, low, high),
                Atom::Id(_) | Atom::Variant(_, None) => false,
            }
        }
        let Some((low, high)) = self.model.scope.ints else {
            return false;
        };
        !matches!((sort, atom), (idealis_syntax::NAT, Atom::Int(n)) if *n < 0)
            && self.valid_data(atom)
            && outside(atom, low, high)
    }

    fn contains(&self, sort: &str, atom: &Atom) -> bool {
        self.contains_value(sort, atom, true)
    }

    /// Without `refined`, only the scope counts: an integer outside a range
    /// sort breaks the declaration, as a broken `where` does (#385).
    fn contains_value(&self, sort: &str, atom: &Atom, refined: bool) -> bool {
        if !refined && self.model.range(sort).is_some() {
            return matches!(atom, Atom::Int(_));
        }
        if let Some(values) = self.sorts.get(sort) {
            return values.contains(atom);
        }
        match (self.structured[sort].domain.kind, atom) {
            (ValueType::Record(record), Atom::Record(position, fields)) => {
                *position == self.record_index(&record.name)
                    && record.fields.len() == fields.len()
                    && record
                        .fields
                        .iter()
                        .zip(fields)
                        .all(|((_, sort), atom)| self.contains_value(sort, atom, refined))
                    && (!refined || self.satisfies_refinements(atom))
            }
            (ValueType::Sequence(seq), Atom::Sequence(items)) => {
                items.len() <= seq.max
                    && items
                        .iter()
                        .all(|atom| self.contains_value(&seq.element, atom, refined))
            }
            (ValueType::Variant(variant), Atom::Variant(tag, payload)) => variant
                .cases
                .iter()
                .find(|case| &case.tag == tag)
                .is_some_and(|case| match (&case.payload, payload) {
                    (None, None) => true,
                    (Some(sort), Some(atom)) => self.contains_value(sort, atom, refined),
                    _ => false,
                }),
            _ => false,
        }
    }

    fn shape_enumerable(&self, shape: &Shape) -> bool {
        match shape {
            Shape::Unary { sig, .. } => self.can_enumerate(sig),
            Shape::Binary { from, to, .. } => self.can_enumerate(from) && self.can_enumerate(to),
        }
    }

    fn large_parameter(&self, materialize: bool) -> Option<(&str, &str)> {
        self.model
            .actions
            .iter()
            .filter(|action| action.params.iter().all(|(_, sort)| self.size(sort) != 0))
            .find_map(|action| {
                action
                    .params
                    .iter()
                    .find(|(_, sort)| {
                        !self.can_index(sort) || materialize && !self.can_enumerate(sort)
                    })
                    .map(|(_, sort)| (action.name.as_str(), sort.as_str()))
            })
    }

    fn domain(&self, shape: &Shape) -> Vec<Tuple> {
        match shape {
            Shape::Unary { sig, .. } => self.atoms(sig).iter().map(|a| vec![a.clone()]).collect(),
            Shape::Binary { from, to, .. } => self
                .atoms(from)
                .iter()
                .flat_map(|a| {
                    self.atoms(to)
                        .iter()
                        .map(move |b| vec![a.clone(), b.clone()])
                })
                .collect(),
        }
    }
    fn admits(&self, shape: &Shape, value: &Value) -> bool {
        let fits = |mult: Mult, count: usize| match mult {
            Mult::Set => true,
            Mult::Lone => count <= 1,
            Mult::One => count == 1,
            Mult::Some => count >= 1,
        };
        match shape {
            Shape::Unary { mult, .. } => fits(*mult, value.len()),
            Shape::Binary {
                mult: Mult::Set, ..
            } => true,
            Shape::Binary { from, mult, .. } => self
                .atoms(from)
                .iter()
                .all(|a| fits(*mult, value.iter().filter(|t| &t[0] == a).count())),
        }
    }
    fn admits_update(&self, shape: &Shape, value: &Value) -> bool {
        self.admits(shape, value)
            && (!(self.model.has_refinements() || self.model.reaches_range(shape))
                || self.in_domain(shape, value))
    }

    /// Whether every stored value lies in its scope, including nested fields.
    fn in_scope(&self, shape: &Shape, value: &Value) -> bool {
        let inside = |sort: &str, column: usize| {
            !self.model.is_value(sort)
                || value
                    .iter()
                    .all(|tuple| self.contains_value(sort, &tuple[column], false))
        };
        match shape {
            Shape::Unary { sig, .. } => inside(sig, 0),
            // A record key holds integers like any value (#385).
            Shape::Binary { from, to, .. } => inside(from, 0) && inside(to, 1),
        }
    }
    /// The only integer of a set the checker proved singular.
    fn int(&self, value: &Value) -> i64 {
        match value.iter().next().map(|tuple| &tuple[0]) {
            Some(Atom::Int(value)) => *value,
            // See `one`.
            None => {
                self.missing();
                0
            }
            other => unreachable!("one integer by the checker, got {other:?}"),
        }
    }
    fn domain_size(&self, shape: &Shape) -> usize {
        match shape {
            Shape::Unary { sig, .. } => self.size(sig),
            Shape::Binary { from, to, .. } => self.size(from).saturating_mul(self.size(to)),
        }
    }

    fn in_domain(&self, shape: &Shape, value: &Value) -> bool {
        value.iter().all(|tuple| match (shape, tuple.as_slice()) {
            (Shape::Unary { sig, .. }, [atom]) => self.contains(sig, atom),
            (Shape::Binary { from, to, .. }, [key, atom]) => {
                self.contains(from, key) && self.contains(to, atom)
            }
            _ => false,
        })
    }

    /// Whether the values of a relation are too many to enumerate. A domain
    /// of more tuples than the limit is not: its subsets alone would exhaust
    /// any budget.
    fn too_many(&self, shape: &Shape) -> bool {
        self.domain_size(shape) > self.model.limits.get(Limit::Pairs)
            || !self.shape_enumerable(shape)
    }

    fn candidates<'s>(
        &self,
        shape: &'s Shape,
        fixed: Option<&Expr>,
        prefer_fixed: bool,
    ) -> Option<Candidates<'s>> {
        if let Some(expression) = fixed
            && (prefer_fixed || self.too_many(shape))
        {
            let value = self.expression(
                expression,
                &Scene {
                    relations: &BTreeMap::new(),
                    after: None,
                    bound: &BTreeMap::new(),
                    carried: None,
                },
            );
            let values = (self.in_domain(shape, &value) && self.admits(shape, &value))
                .then_some(value)
                .into_iter()
                .collect();
            return Some(Candidates::Ready(values));
        }
        if let Shape::Unary {
            sig,
            mult: mult @ (Mult::One | Mult::Lone),
        } = shape
        {
            return self.can_index(sig).then(|| Candidates::Singleton {
                sort: sig,
                size: self.size(sig),
                optional: *mult == Mult::Lone,
            });
        }
        if self.too_many(shape) {
            return None;
        }
        let domain = self.domain(shape);
        let (Shape::Unary { mult, .. } | Shape::Binary { mult, .. }) = shape;
        if *mult == Mult::Set {
            return Some(Candidates::Subsets(domain));
        }
        Some(Candidates::Ready(
            (0..1 << domain.len())
                .map(|mask| subset(&domain, mask))
                .filter(|value| self.admits(shape, value))
                .collect(),
        ))
    }
}

/// The relations' values and the atoms bound by quantifiers and parameters.
struct Scene<'s> {
    relations: &'s BTreeMap<&'s str, Value>,
    after: Option<&'s BTreeMap<&'s str, Value>>,
    bound: &'s BTreeMap<String, Atom>,
    carried: Option<&'s Carried<'s>>,
}

/// A relation or a set that a fold carries (#440), innermost first.
struct Carried<'s> {
    name: &'s str,
    value: Value,
    outer: Option<&'s Carried<'s>>,
}

impl Scene<'_> {
    fn carried(&self, name: &str) -> Option<&Value> {
        let mut carried = self.carried;
        while let Some(fold) = carried {
            if fold.name == name {
                return Some(&fold.value);
            }
            carried = fold.outer;
        }
        None
    }
}

fn singleton(atom: Atom) -> Value {
    [vec![atom]].into()
}

impl Universe<'_> {
    fn scalar(&self, expr: &Expr, scene: &Scene<'_>) -> Atom {
        let value = self.expression(expr, scene);
        self.one(value)
    }

    /// The single element of a value the checker typed as one. After an
    /// evaluation error the value may be empty; the placeholder it gives
    /// then is never read as a result.
    fn one(&self, value: Value) -> Atom {
        match value.into_iter().next() {
            Some(tuple) => tuple.into_iter().next().expect("a unary value"),
            None => {
                self.missing();
                Atom::Int(0)
            }
        }
    }

    fn expression(&self, expression: &Expr, scene: &Scene<'_>) -> Value {
        match expression {
            Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::At(phase, expr) => {
                let relations = match phase {
                    idealis_syntax::Phase::Before => scene.relations,
                    idealis_syntax::Phase::After => {
                        scene.after.expect("a checked transition property")
                    }
                };
                self.expression(
                    expr,
                    &Scene {
                        relations,
                        after: None,
                        bound: scene.bound,
                        carried: scene.carried,
                    },
                )
            }
            Expr::None => Value::new(),
            Expr::Keys(relation) => self
                .expression(relation, scene)
                .into_iter()
                .map(|mut tuple| {
                    tuple.truncate(1);
                    tuple
                })
                .collect(),
            Expr::ReachableFrom(roots, edges) => {
                let roots = self.expression(roots, scene);
                let edges = self.expression(edges, scene);
                reached_from(roots.into_iter().map(|root| root[0].clone()), &edges)
                    .into_iter()
                    .map(|node| vec![node])
                    .collect()
            }
            Expr::Closure(edges) => {
                let edges = self.expression(edges, scene);
                let sources: BTreeSet<_> = edges.iter().map(|edge| &edge[0]).collect();
                sources
                    .into_iter()
                    .flat_map(|source| {
                        let successors = edges
                            .iter()
                            .filter(|edge| &edge[0] == source)
                            .map(|edge| edge[1].clone());
                        reached_from(successors, &edges)
                            .into_iter()
                            .map(move |target| vec![source.clone(), target])
                    })
                    .collect()
            }
            Expr::Name(name) => {
                if let Some(atom) = scene.bound.get(name) {
                    return singleton(atom.clone());
                }
                if let Some(value) = scene.carried(name) {
                    return value.clone();
                }
                if let Some(value) = scene.relations.get(name.as_str()) {
                    return value.clone();
                }
                if let Some(atom) = self.members.get(name.as_str()) {
                    return singleton(atom.clone());
                }
                self.atoms(name).iter().map(|a| vec![a.clone()]).collect()
            }
            Expr::Select(name, sort, domain, predicate) => self
                .binder_domain(sort, domain.as_deref(), scene)
                .into_iter()
                .filter(|atom| self.test_atom(predicate, scene, name, atom))
                .map(|atom| vec![atom])
                .collect(),
            Expr::Sum(name, _, domain, body) => {
                let mut bound = scene.bound.clone();
                let mut total = 0;
                for tuple in self.expression(domain, scene) {
                    bound.insert(name.clone(), tuple[0].clone());
                    let inner = Scene {
                        relations: scene.relations,
                        after: scene.after,
                        bound: &bound,
                        carried: scene.carried,
                    };
                    // The checked model bounds the sum (plan 0166).
                    total += self.int(&self.expression(body, &inner));
                }
                singleton(Atom::Int(total))
            }
            // A row `k -> v` for every key in the domain and every value of
            // the body under that key (#318).
            Expr::Map(name, _, domain, body) => {
                let mut bound = scene.bound.clone();
                let mut rows = Value::new();
                for tuple in self.expression(domain, scene) {
                    let key = tuple[0].clone();
                    bound.insert(name.clone(), key.clone());
                    let inner = Scene {
                        relations: scene.relations,
                        after: scene.after,
                        bound: &bound,
                        carried: scene.carried,
                    };
                    for value in self.expression(body, &inner) {
                        rows.insert(vec![key.clone(), value[0].clone()]);
                    }
                }
                rows
            }
            // Each element in order gives the next accumulator (#386). Only
            // the last one is stored, so none before it is held to the scope.
            Expr::Fold(fold) => {
                let elements: Vec<Atom> = match fold.ends(self.model) {
                    Some((low, high)) => {
                        let low = self.int(&self.expression(low, scene));
                        let high = self.int(&self.expression(high, scene));
                        (low..=high).map(Atom::Int).collect()
                    }
                    None => match self.scalar(&fold.domain, scene) {
                        Atom::Sequence(items) => items,
                        // A failed evaluation has a placeholder value.
                        _ => Vec::new(),
                    },
                };
                let mut bound = scene.bound.clone();
                if fold.carries_rows().is_some() {
                    let mut value = self.expression(&fold.init, scene);
                    for element in elements {
                        bound.insert(fold.element.clone(), element);
                        let carried = Carried {
                            name: &fold.accumulator,
                            value,
                            outer: scene.carried,
                        };
                        let inner = Scene {
                            relations: scene.relations,
                            after: scene.after,
                            bound: &bound,
                            carried: Some(&carried),
                        };
                        value = self.expression(&fold.body, &inner);
                    }
                    return value;
                }
                let mut accumulator = self.scalar(&fold.init, scene);
                for element in elements {
                    bound.insert(fold.element.clone(), element);
                    bound.insert(fold.accumulator.clone(), accumulator);
                    let inner = Scene {
                        relations: scene.relations,
                        after: scene.after,
                        bound: &bound,
                        carried: scene.carried,
                    };
                    accumulator = self.scalar(&fold.body, &inner);
                }
                singleton(accumulator)
            }
            Expr::If(condition, yes, no) => {
                let branch = if self.formula(condition, scene) {
                    yes
                } else {
                    no
                };
                self.expression(branch, scene)
            }
            Expr::Literal(value) => singleton(Atom::Int(*value)),
            Expr::Count(counted) => {
                singleton(Atom::Int(self.expression(counted, scene).len() as i64))
            }
            Expr::Arith(operator, left, right) => {
                let (left, right) = (
                    self.int(&self.expression(left, scene)),
                    self.int(&self.expression(right, scene)),
                );
                // The checked model bounds every intermediate operation.
                singleton(Atom::Int(
                    operator
                        .apply(left, right)
                        .expect("bounded by the checked model"),
                ))
            }
            // The checked model bounds the range's size (#267).
            Expr::Range(low, high) => {
                let (low, high) = (
                    self.int(&self.expression(low, scene)),
                    self.int(&self.expression(high, scene)),
                );
                (low..=high).map(|value| vec![Atom::Int(value)]).collect()
            }
            Expr::Extremum(extremum, set) => {
                let values = self.expression(set, scene).into_iter().map(|tuple| {
                    let [Atom::Int(value)] = tuple.as_slice() else {
                        unreachable!("a set of integers by the checker")
                    };
                    *value
                });
                let value = match extremum {
                    idealis_syntax::Extremum::Max => values.max(),
                    idealis_syntax::Extremum::Min => values.min(),
                };
                value.map_or_else(Value::new, |value| singleton(Atom::Int(value)))
            }
            // The least integer, or the first atom in the order the sort
            // lists them (#320). TLC fails on an empty set; so does this.
            Expr::Choose(sort, _, set) => {
                let values = self.expression(set, scene);
                let chosen = if self.model.is_integer_sort(sort) {
                    values.into_iter().next()
                } else {
                    self.atoms(sort)
                        .iter()
                        .find(|atom| values.contains(std::slice::from_ref(*atom)))
                        .map(|atom| vec![atom.clone()])
                };
                match chosen {
                    Some(tuple) => [tuple].into(),
                    None => {
                        self.fail(format!("choose from an empty set of {sort}"));
                        Value::new()
                    }
                }
            }
            Expr::Sequence(_, items) => singleton(Atom::Sequence(
                items.iter().map(|item| self.scalar(item, scene)).collect(),
            )),
            Expr::Append(seq, item) => {
                let Atom::Sequence(mut elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                elements.push(self.scalar(item, scene));
                singleton(Atom::Sequence(elements))
            }
            Expr::Tail(seq) => {
                let Atom::Sequence(elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                singleton(Atom::Sequence(elements.into_iter().skip(1).collect()))
            }
            Expr::Take(seq, count) => {
                let Atom::Sequence(mut elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                let count = self
                    .int(&self.expression(count, scene))
                    .clamp(0, elements.len() as i64);
                elements.truncate(count as usize);
                singleton(Atom::Sequence(elements))
            }
            Expr::RemoveAt(seq, index) => {
                let Atom::Sequence(mut elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                if let Ok(index) = usize::try_from(self.int(&self.expression(index, scene)))
                    && index < elements.len()
                {
                    elements.remove(index);
                }
                singleton(Atom::Sequence(elements))
            }
            Expr::RemoveAll(seq, excluded) => {
                let Atom::Sequence(mut elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                let excluded = self.expression(excluded, scene);
                elements.retain(|item| !excluded.contains(std::slice::from_ref(item)));
                singleton(Atom::Sequence(elements))
            }
            Expr::Elements(seq) => {
                let Atom::Sequence(elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                elements.into_iter().map(|element| vec![element]).collect()
            }
            Expr::Length(seq) => {
                let Atom::Sequence(elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                singleton(Atom::Int(elements.len() as i64))
            }
            Expr::Index(seq, index) => {
                let Atom::Sequence(elements) = self.scalar(seq, scene) else {
                    unreachable!("typed sequence")
                };
                let index = self.int(&self.expression(index, scene));
                usize::try_from(index)
                    .ok()
                    .and_then(|i| elements.get(i))
                    .cloned()
                    .map_or_else(Value::new, singleton)
            }
            Expr::Variant(tag, value) => singleton(Atom::Variant(
                tag.clone(),
                value.as_ref().map(|v| Box::new(self.scalar(v, scene))),
            )),
            Expr::Payload(expr, tag) => {
                let Atom::Variant(actual, value) = self.scalar(expr, scene) else {
                    unreachable!("typed variant")
                };
                if &actual == tag
                    && let Some(value) = value
                {
                    singleton(*value)
                } else {
                    Value::new()
                }
            }
            Expr::Record(name, values) => {
                let fields: Vec<Atom> = values
                    .iter()
                    .map(|value| self.scalar(value, scene))
                    .collect();
                singleton(Atom::Record(self.record_index(name), fields.into()))
            }
            Expr::Field(receiver, field) => self
                .expression(receiver, scene)
                .into_iter()
                .map(|mut tuple| {
                    let value = tuple.last_mut().expect("a nonempty tuple");
                    let Atom::Record(record, fields) = value else {
                        unreachable!("a record by the checker, got {value:?}");
                    };
                    let index = self.model.records[usize::from(*record)]
                        .field_index(field)
                        .expect("a field of the record");
                    *value = fields[index].clone();
                    tuple
                })
                .collect(),
            Expr::Binary(operator, left, right) => {
                let (left, right) = (self.expression(left, scene), self.expression(right, scene));
                match operator {
                    SetOp::Union | SetOp::SetUnion => left.union(&right).cloned().collect(),
                    SetOp::Override => {
                        let keys: BTreeSet<_> = right.iter().map(|tuple| &tuple[0]).collect();
                        left.iter()
                            .filter(|tuple| !keys.contains(&tuple[0]))
                            .chain(&right)
                            .cloned()
                            .collect()
                    }
                    SetOp::Difference | SetOp::SetDifference => {
                        left.difference(&right).cloned().collect()
                    }
                    SetOp::WithoutKeys => left
                        .into_iter()
                        .filter(|row| !right.contains(&row[..1]))
                        .collect(),
                    SetOp::Intersection => left.intersection(&right).cloned().collect(),
                    SetOp::Product => left
                        .iter()
                        .flat_map(|l| right.iter().map(move |r| [l.as_slice(), r].concat()))
                        .collect(),
                    SetOp::Join => left
                        .iter()
                        .flat_map(|l| {
                            right
                                .iter()
                                .filter(move |r| l.last() == r.first())
                                .map(move |r| [&l[..l.len() - 1], &r[1..]].concat())
                        })
                        .collect(),
                    SetOp::Multiply | SetOp::Divide | SetOp::Remainder => {
                        unreachable!("the checker rewrites *")
                    }
                }
            }
        }
    }
    fn formula(&self, formula: &Formula, scene: &Scene<'_>) -> bool {
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(operator, left, right) => {
                let (left, right) = (self.expression(left, scene), self.expression(right, scene));
                match operator {
                    Compare::In => left.is_subset(&right),
                    Compare::NotIn => !left.is_subset(&right),
                    Compare::Equal => left == right,
                    Compare::NotEqual => left != right,
                }
            }
            Formula::Ints(operator, left, right) => {
                let int = |int: &Int| -> i64 {
                    match int {
                        Int::Count(counted) => self.expression(counted, scene).len() as i64,
                        Int::Literal(value) => *value,
                        Int::Value(value) | Int::LocatedValue(value, _) => {
                            self.int(&self.expression(value, scene))
                        }
                    }
                };
                let (left, right) = (int(left), int(right));
                match operator {
                    IntCompare::Less => left < right,
                    IntCompare::LessEqual => left <= right,
                    IntCompare::Greater => left > right,
                    IntCompare::GreaterEqual => left >= right,
                    IntCompare::Equal => left == right,
                    IntCompare::NotEqual => left != right,
                }
            }
            Formula::Mult(mult, counted) => {
                let count = self.expression(counted, scene).len();
                match mult {
                    Mult::Some => count > 0,
                    Mult::One => count == 1,
                    Mult::Lone => count <= 1,
                    Mult::Set => true,
                }
            }
            Formula::HasTag(expr, tag) => {
                matches!(self.scalar(expr, scene), Atom::Variant(actual, _) if &actual == tag)
            }
            Formula::Empty(counted) => self.expression(counted, scene).is_empty(),
            Formula::Not(inner) => !self.formula(inner, scene),
            Formula::And(parts) => parts.iter().all(|part| self.formula(part, scene)),
            Formula::Or(left, right) => self.formula(left, scene) || self.formula(right, scene),
            Formula::Implies(left, right) => {
                !self.formula(left, scene) || self.formula(right, scene)
            }
            Formula::Quantified(quantifier, variable, sig, domain, body) => {
                let test = |atom: &Atom| self.test_atom(body, scene, variable, atom);
                let atoms = self.binder_domain(sig, domain.as_deref(), scene);
                match quantifier {
                    Quantifier::All => atoms.iter().all(test),
                    Quantifier::Some => atoms.iter().any(test),
                }
            }
        }
    }
    /// What a quantifier or `select` binds: every atom of the sort, or
    /// the elements of its bounding set expression (#242).
    fn binder_domain(&self, sort: &str, domain: Option<&Expr>, scene: &Scene<'_>) -> Vec<Atom> {
        match domain {
            None => self.atoms(sort).to_vec(),
            Some(domain) => self
                .expression(domain, scene)
                .into_iter()
                .map(|mut tuple| tuple.swap_remove(0))
                .collect(),
        }
    }
    fn test_atom(&self, predicate: &Formula, scene: &Scene<'_>, name: &str, atom: &Atom) -> bool {
        let mut bound = scene.bound.clone();
        bound.insert(name.to_owned(), atom.clone());
        self.formula(
            predicate,
            &Scene {
                relations: scene.relations,
                after: scene.after,
                bound: &bound,
                carried: scene.carried,
            },
        )
    }
}

// Enumerate ranks separately so callers can charge the search budget
// before constructing the corresponding candidate values.
fn advance_indices(indices: &mut [usize], lengths: &[usize]) -> bool {
    for (index, length) in indices.iter_mut().zip(lengths).rev() {
        *index += 1;
        if *index < *length {
            return true;
        }
        *index = 0;
    }
    false
}

fn index_product(lengths: Vec<usize>) -> impl Iterator<Item = Vec<usize>> {
    let mut indices = vec![0usize; lengths.len()];
    let mut pending = !lengths.contains(&0);
    std::iter::from_fn(move || {
        if !pending {
            return None;
        }
        let item = indices.clone();
        pending = advance_indices(&mut indices, &lengths);
        Some(item)
    })
}

fn candidate_indices(choices: &[Candidates<'_>]) -> impl Iterator<Item = Vec<usize>> {
    index_product(choices.iter().map(Candidates::len).collect())
}

/// The relations of one kind, `rel` or `var`, that get their first value
/// from a definition (#389). Each has one candidate, which `compute`
/// replaces once the relations before it are known.
struct Definitions<'a>(Vec<(usize, &'a Shape, crate::Definition<'a>)>);

impl<'a> Definitions<'a> {
    fn new(
        universe: &Universe<'_>,
        model: &'a Model,
        relations: &[&'a idealis_syntax::Relation],
        variables: bool,
        prefer_fixed: bool,
    ) -> Self {
        Self(
            crate::initial_definitions(model, variables)
                .into_iter()
                .filter_map(|definition| {
                    let at = relations.iter().position(|r| r.name == definition.name)?;
                    let shape = &relations[at].shape;
                    (prefer_fixed || universe.too_many(shape)).then_some((at, shape, definition))
                })
                .collect(),
        )
    }

    fn defines(&self, name: &str) -> bool {
        (self.0.iter()).any(|(_, _, definition)| definition.name == name)
    }

    fn candidate(&self, name: &str) -> Option<Candidates<'a>> {
        self.defines(name)
            .then(|| Candidates::Ready(vec![Value::new()]))
    }

    /// Computes the defined values of one candidate, or `false` when it has
    /// none. `relations` holds the relations known before, and `values` the
    /// candidate, in the order of its relations.
    fn compute<'s>(
        &'s self,
        universe: &Universe<'_>,
        relations: &mut BTreeMap<&'s str, Value>,
        values: &mut [Value],
    ) -> bool {
        let bound = BTreeMap::new();
        for (at, shape, definition) in &self.0 {
            let scene = Scene {
                relations,
                after: None,
                bound: &bound,
                carried: None,
            };
            if !(definition.guards.iter()).all(|guard| universe.formula(guard, &scene)) {
                return false;
            }
            let value = universe.expression(&definition.value, &scene);
            if !universe.in_domain(shape, &value) || !universe.admits(shape, &value) {
                return false;
            }
            values[*at] = value.clone();
            relations.insert(definition.name, value);
        }
        true
    }
}

fn candidate_values(
    universe: &Universe<'_>,
    choices: &[Candidates<'_>],
    indices: Vec<usize>,
) -> Vec<Value> {
    choices
        .iter()
        .zip(indices)
        .map(|(choice, index)| choice.at(index, universe))
        .collect()
}

fn binding_indices(
    universe: &Universe<'_>,
    params: &[(String, String)],
) -> impl Iterator<Item = Vec<usize>> {
    index_product(params.iter().map(|(_, sort)| universe.size(sort)).collect())
}

fn bind_values(
    universe: &Universe<'_>,
    params: &[(String, String)],
    indices: Vec<usize>,
) -> BTreeMap<String, Atom> {
    params
        .iter()
        .zip(indices)
        .map(|((name, sort), index)| (name.clone(), universe.atom_at(sort, index)))
        .collect()
}

/// The binding at `number` in the order of `bindings`.
fn nth_binding(
    universe: &Universe<'_>,
    params: &[(String, String)],
    mut number: usize,
) -> BTreeMap<String, Atom> {
    let mut indices: Vec<_> = (params.iter().rev())
        .map(|(_, sort)| {
            let size = universe.size(sort);
            let index = number % size;
            number /= size;
            index
        })
        .collect();
    indices.reverse();
    bind_values(universe, params, indices)
}

/// The argument bindings of `action` in a state (#321): a parameter with a
/// domain ranges over the members of its set, read with the parameters
/// before it and kept within its sort as its guard keeps them, and any
/// other over its sort. `None` for a behavior without domains, whose
/// bindings are the same in every state.
fn domain_bindings<'u>(
    universe: &'u Universe<'u>,
    action: &'u idealis_syntax::Action,
    relations: &'u BTreeMap<&str, Value>,
) -> Option<DomainBindings<'u>> {
    if action.domains.is_empty() {
        return None;
    }
    let mut bindings = DomainBindings {
        universe,
        action,
        relations,
        levels: Vec::new(),
        bound: BTreeMap::new(),
    };
    let first = bindings.members(0);
    bindings.levels.push(first.into_iter());
    Some(bindings)
}

/// The bindings of `domain_bindings`, depth first. The search spends its
/// argument budget on each binding it takes, so the product of the domains
/// is never built: three domains of 256 members would be 2^24 bindings.
struct DomainBindings<'u> {
    universe: &'u Universe<'u>,
    action: &'u idealis_syntax::Action,
    relations: &'u BTreeMap<&'u str, Value>,
    /// The members left at each parameter bound so far.
    levels: Vec<std::vec::IntoIter<Atom>>,
    bound: BTreeMap<String, Atom>,
}

impl DomainBindings<'_> {
    /// The values of the parameter at `depth` with the ones before it bound.
    fn members(&self, depth: usize) -> Vec<Atom> {
        let universe = self.universe;
        let (param, sort) = &self.action.params[depth];
        match self.action.domains.get(param) {
            Some(domain) => {
                let scene = Scene {
                    relations: self.relations,
                    after: None,
                    bound: &self.bound,
                    carried: None,
                };
                let mut members: Vec<Atom> = universe
                    .expression(domain, &scene)
                    .into_iter()
                    .filter_map(|tuple| tuple.into_iter().next())
                    .filter(|atom| {
                        let kept = universe.contains(sort, atom);
                        // Dropping the member would answer for less than
                        // the model says, wherever the search starts.
                        if !kept && universe.leaves_int_scope(sort, atom) {
                            universe.fail(format!(
                                "{}: the domain of {param} holds an integer outside the scope Int",
                                self.action.name
                            ));
                        }
                        kept
                    })
                    .collect();
                // A set holds atoms by their index, but the whole sort goes
                // in its carrier's order, which a sum takes from its
                // declaration (#320). An error stops the search, so the
                // order decides which steps come before it.
                if let Some(carrier) = universe.sorts.get(sort.as_str()) {
                    members.sort_by_key(|atom| carrier.iter().position(|known| known == atom));
                }
                members
            }
            None => (0..universe.size(sort))
                .map(|index| universe.atom_at(sort, index))
                .collect(),
        }
    }
}

impl Iterator for DomainBindings<'_> {
    type Item = BTreeMap<String, Atom>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let depth = self.levels.len().checked_sub(1)?;
            let param = &self.action.params[depth].0;
            match self.levels[depth].next() {
                Some(atom) => {
                    self.bound.insert(param.clone(), atom);
                    if depth + 1 == self.action.params.len() {
                        return Some(self.bound.clone());
                    }
                    let members = self.members(depth + 1);
                    self.levels.push(members.into_iter());
                }
                None => {
                    self.levels.pop();
                    self.bound.remove(param);
                }
            }
        }
    }
}

/// Every concrete binding, in declaration and domain order.
fn bindings<'a>(
    universe: &'a Universe<'_>,
    params: &'a [(String, String)],
) -> impl Iterator<Item = BTreeMap<String, Atom>> + 'a {
    binding_indices(universe, params).map(move |indices| bind_values(universe, params, indices))
}

/// Every binding by the names of the parameters and values, in the order of
/// `bindings`; `None` when there are more than `limit`.
fn named_bindings(
    universe: &Universe<'_>,
    names: &BTreeMap<u16, String>,
    params: &[(String, String)],
    limit: usize,
) -> Option<Vec<Vec<(String, Data)>>> {
    let count = universe.argument_count(params)?;
    if count > limit {
        return None;
    }
    // Without values there is nothing to index.
    let bound = (count > 0).then(|| bindings(universe, params));
    let named = |bound: BTreeMap<String, Atom>| {
        params
            .iter()
            .map(|(name, _)| {
                let value = atom_data(universe.model, names, &bound[name]);
                (name.clone(), value)
            })
            .collect()
    };
    Some(bound.into_iter().flatten().map(named).collect())
}

/// How many values the parameters of a property of the model have; `None`
/// when there are more than can be counted.
pub fn argument_count(model: &Model, params: &[(String, String)]) -> Option<usize> {
    Universe::new(model).argument_count(params)
}

/// Whether a type of the model has this value in the scope.
pub fn has_value(model: &Model, sort: &str, value: &Data) -> bool {
    Runtime::new(model).read_atom(sort, value).is_some()
}

/// These values, in the order of the parameters' types; `None` when there are
/// more than `limit`.
pub fn arguments(
    model: &Model,
    params: &[(String, String)],
    limit: usize,
) -> Option<Vec<Vec<(String, Data)>>> {
    named_bindings(&Universe::new(model), &atom_names(model), params, limit)
}

/// The verdict of every check, examining at most `max_states` configurations,
/// initial candidates and states in all.
pub fn evaluate(model: &Model, max_states: usize) -> Vec<Verdict> {
    analyze(model, max_states).verdicts
}

/// Verdicts, and whether each action has a transition from some reachable
/// state (plan 0098); `enabled` is `None` for an action never seen enabled
/// in an incomplete or empty search.
pub struct Report {
    pub verdicts: Vec<Verdict>,
    /// Whether a transition breaks a declared multiplicity or data refinement:
    /// `Violated` with the shortest depth of the breaking state, `Holds`,
    /// `Empty` or `Unknown`.
    pub declarations: Outcome,
    /// Whether a state leaves the scope's integers (plan 0103): `Violated`
    /// with the shortest depth of such a state. Leaving makes the search
    /// incomplete, so checks without a witness are then `Unknown`.
    pub scope: Outcome,
    /// Why the search stopped, independently of any scope exit it observed.
    pub stop: Option<StopReason>,
    pub enabled: Vec<(String, Option<bool>)>,
    /// The checks whose own formula failed to evaluate (#320), with the
    /// error. Their outcome is `Unknown`: an error is never a verdict.
    pub errors: BTreeMap<String, String>,
    /// What each violated `always reachable` check (#441) was found to lack.
    pub trapped: BTreeMap<String, Trapped>,
    /// The `always reachable` checks that ask about more pairs of a state and
    /// a value of their parameters (#443) than `SearchBudget::arguments`.
    /// Their outcome is `Unknown`, or `Violated` by what was judged before
    /// that, which `trapped` then has only a part of (#451).
    pub unjudged: BTreeSet<String>,
}

/// The states without a path to the condition of a violated `always
/// reachable` check, without those its `unless` leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trapped {
    /// The values of its parameters (#443) with such a state, by the depth of
    /// the nearest one and then in the order of the types: at most
    /// `Trapped::LISTED` of them (#448), and never none. A check without
    /// parameters has one, without arguments.
    pub lacking: Vec<Lacking>,
    /// How many values have such a state, and how many there are.
    pub values: usize,
    pub asked: usize,
}

/// One value of the parameters of an `always reachable` check, and its states
/// without a path to the condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lacking {
    pub args: Vec<(String, Data)>,
    /// The fewest steps to one of these states.
    pub depth: usize,
    pub states: usize,
}

impl Trapped {
    /// How many values are listed; the rest are only counted.
    pub const LISTED: usize = 1000;

    /// From the depth of the nearest state without a path and the number of
    /// these states for each value, in the order of the types. `args` names
    /// the value of that number.
    pub fn new(
        found: &[Option<(usize, usize)>],
        args: impl Fn(usize) -> Vec<(String, Data)>,
    ) -> Option<Self> {
        let mut lacking: Vec<_> = (found.iter().enumerate())
            .filter_map(|(number, found)| found.map(|(depth, states)| (depth, number, states)))
            .collect();
        lacking.sort_unstable();
        let values = lacking.len();
        lacking.truncate(Self::LISTED);
        (values > 0).then(|| Self {
            lacking: (lacking.into_iter())
                .map(|(depth, number, states)| Lacking {
                    args: args(number),
                    depth,
                    states,
                })
                .collect(),
            values,
            asked: found.len(),
        })
    }

    /// The value the counterexample is about.
    pub fn nearest(&self) -> &Lacking {
        &self.lacking[0]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    Budget,
    ArgumentBudget,
    EnumerationLimit {
        relation: String,
    },
    ArgumentEnumerationLimit {
        action: String,
        sort: String,
    },
    /// A formula tests more conditions per evaluation than the evaluator
    /// expands (plan 0165).
    ConditionLimit {
        formula: String,
        conditions: u64,
    },
    /// A fact, `init`, guard or update failed to evaluate (#320), as TLC
    /// stops on an evaluation error. Witnesses found before stay definite.
    Evaluation {
        message: String,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct SearchBudget {
    pub states: usize,
    /// Counts every operation binding tried, including disabled commands.
    pub arguments: u64,
}

impl SearchBudget {
    pub fn for_states(states: usize) -> Self {
        Self {
            states,
            arguments: 2_000_000,
        }
    }
}

/// Whether every relation has enumerable initial choices or a fixed value.
pub fn enumerable(model: &Model) -> Result<(), String> {
    check_enumerable(model, &Universe::new(model), false)
}

/// The most conditions one evaluation of a formula may test (plan 0165).
/// How many atomic conditions one evaluation of `formula` tests: one per
/// comparison, multiplied by the size of every enclosing quantifier, sum or
/// selection, and summed over the parts of a connective.
fn formula_bindings(universe: &Universe<'_>, formula: &Formula) -> u128 {
    let expr = |e: &Expr| expression_bindings(universe, e);
    let int = |i: &Int| match i {
        Int::Count(e) | Int::Value(e) | Int::LocatedValue(e, _) => expr(e),
        Int::Literal(_) => 0,
    };
    let leaf = |inner: u128| inner.max(1);
    match formula {
        Formula::BesideConnective(..) => {
            unreachable!("comparisons beside a connective are removed by type checking")
        }
        Formula::Compare(_, left, right) => leaf(expr(left).saturating_add(expr(right))),
        Formula::Ints(_, left, right) => leaf(int(left).saturating_add(int(right))),
        Formula::Mult(_, e) | Formula::Empty(e) | Formula::HasTag(e, _) => leaf(expr(e)),
        Formula::Not(inner) => formula_bindings(universe, inner),
        Formula::And(parts) => parts.iter().fold(0, |sum, part| {
            sum.saturating_add(formula_bindings(universe, part))
        }),
        Formula::Or(left, right) | Formula::Implies(left, right) => {
            formula_bindings(universe, left).saturating_add(formula_bindings(universe, right))
        }
        // Every binding is enumerated even when the body tests nothing.
        Formula::Quantified(_, _, sort, domain, body) => domain
            .as_deref()
            .map_or(0, |domain| expression_bindings(universe, domain))
            .saturating_add(
                binder_size(universe, sort, domain.as_deref())
                    .saturating_mul(formula_bindings(universe, body).max(1)),
            ),
    }
}

/// The conditions an expression tests: those of its selections and
/// conditionals, none for a plain value.
fn expression_bindings(universe: &Universe<'_>, expression: &Expr) -> u128 {
    let expr = |e: &Expr| expression_bindings(universe, e);
    match expression {
        Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
        Expr::Call(..) => unreachable!("calls are removed by type checking"),
        Expr::With(..) => unreachable!("with is removed by type checking"),
        Expr::Match(..) => unreachable!("match is removed by type checking"),
        Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
        Expr::Name(_) | Expr::None | Expr::Literal(_) => 0,
        Expr::Select(_, sort, domain, predicate) => {
            domain.as_deref().map_or(0, expr).saturating_add(
                binder_size(universe, sort, domain.as_deref())
                    .saturating_mul(formula_bindings(universe, predicate).max(1)),
            )
        }
        // The domain is evaluated once; the body once per atom of its sort.
        Expr::Sum(_, sort, domain, body) | Expr::Map(_, sort, domain, body) => expr(domain)
            .saturating_add(
                binder_size(universe, sort, Some(domain)).saturating_mul(expr(body).max(1)),
            ),
        // The body once per element.
        Expr::Fold(fold) => {
            let steps = idealis_syntax::fold_steps(universe.model, fold).unwrap_or(0);
            expr(&fold.domain)
                .saturating_add(expr(&fold.init))
                .saturating_add((steps as u128).saturating_mul(expr(&fold.body).max(1)))
        }
        Expr::If(condition, then, otherwise) => formula_bindings(universe, condition)
            .saturating_add(expr(then))
            .saturating_add(expr(otherwise)),
        Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => expr(left).saturating_add(expr(right)),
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
        | Expr::At(_, inner) => expr(inner),
        Expr::Record(_, fields) | Expr::Sequence(_, fields) => fields
            .iter()
            .fold(0, |sum, field| sum.saturating_add(expr(field))),
        Expr::Variant(_, payload) => payload.as_deref().map_or(0, expr),
    }
}

/// How many values a binder takes: the atoms of its sort, or the integers
/// of a range with literal ends, which may reach past the scope (#267).
fn binder_size(universe: &Universe<'_>, sort: &str, domain: Option<&Expr>) -> u128 {
    match domain {
        Some(Expr::Range(low, high)) => match (low.as_ref(), high.as_ref()) {
            (Expr::Literal(low), Expr::Literal(high)) => {
                u128::try_from(i128::from(*high) - i128::from(*low) + 1).unwrap_or(0)
            }
            _ => universe.size(sort) as u128,
        },
        _ => universe.size(sort) as u128,
    }
}

/// The first formula whose quantifiers expand more than the limit.
///
/// Quantifiers range over their whole sort in every state, so nested
/// quantifiers over a wide integer scope would run for hours; the evaluator
/// declines such a model and leaves it to a checker with a search budget.
fn large_quantifier(model: &Model, universe: &Universe<'_>) -> Option<(String, u128)> {
    let most = model.limits.get(Limit::Tests) as u128;
    let mut formulas: Vec<(String, &Formula)> = Vec::new();
    formulas.extend(model.facts.iter().map(|f| ("fact".to_owned(), f)));
    formulas.extend(model.init.iter().map(|f| ("init".to_owned(), f)));
    formulas.extend((model.checks.iter()).flat_map(|check| {
        check
            .formulas()
            .map(|formula| (check.name.clone(), formula))
    }));
    formulas.extend(
        (model.transitions.iter())
            .flat_map(|t| t.formulas.iter().map(|formula| (t.name.clone(), formula))),
    );
    for temporal in &model.temporal {
        formulas.push((temporal.name.clone(), &temporal.formula));
        formulas.extend(temporal.trigger.iter().map(|f| (temporal.name.clone(), f)));
        formulas.extend(
            temporal
                .until
                .iter()
                .map(|until| (temporal.name.clone(), &until.hold)),
        );
    }
    for action in &model.actions {
        let name = format!("action {}", action.name);
        formulas.extend(action.guards.iter().map(|f| (name.clone(), f)));
    }
    let from_formulas = formulas.into_iter().find_map(|(name, formula)| {
        let bindings = formula_bindings(universe, formula);
        (bindings > most).then_some((name, bindings))
    });
    from_formulas.or_else(|| {
        model.actions.iter().find_map(|action| {
            let assigned = action.assignments.iter().map(|(_, value)| value);
            let returned = action.result.iter().map(|result| &result.value);
            assigned.chain(returned).find_map(|value| {
                let bindings = expression_bindings(universe, value);
                (bindings > most).then(|| (format!("action {}", action.name), bindings))
            })
        })
    })
}

fn check_enumerable(
    model: &Model,
    universe: &Universe<'_>,
    collect_initial: bool,
) -> Result<(), String> {
    if let Some((action, sort)) = universe.large_parameter(collect_initial) {
        return Err(format!(
            "action {action}: {sort}{}",
            universe.excess(&[sort])
        ));
    }
    if let Some((name, bindings)) = large_quantifier(model, universe) {
        return Err(format!(
            "{name}: quantifiers test {bindings} conditions per evaluation, more than {}{}",
            model.limits.get(Limit::Tests),
            Limits::allowing(Limit::Tests, bindings)
        ));
    }
    let fixed = crate::initial::fixed_initial_values(model);
    let defined: BTreeSet<&str> = [false, true]
        .into_iter()
        .flat_map(|variables| crate::initial::initial_definitions(model, variables))
        .map(|definition| definition.name)
        .collect();
    for relation in &model.relations {
        if fixed.contains_key(relation.name.as_str()) || defined.contains(relation.name.as_str()) {
            continue;
        }
        if let Shape::Unary {
            sig,
            mult: Mult::One | Mult::Lone,
        } = &relation.shape
            && model.is_value(sig)
        {
            if !universe.can_index(sig) || collect_initial && !universe.can_enumerate(sig) {
                return Err(format!("{}{}", relation.name, universe.excess(&[sig])));
            }
            continue;
        }
        if !universe.shape_enumerable(&relation.shape) {
            let sorts: Vec<&str> = match &relation.shape {
                Shape::Unary { sig, .. } => vec![sig],
                Shape::Binary { from, to, .. } => vec![from, to],
            };
            return Err(format!("{}{}", relation.name, universe.excess(&sorts)));
        }
        let size = universe.domain_size(&relation.shape);
        if size > model.limits.get(Limit::Pairs) {
            return Err(crate::lacks_first_value(model, relation, size));
        }
    }
    // A parameter whose domain may leave the integer scope is refused
    // (#321), as by every checker.
    match crate::parameter_domain_outside_scope(model) {
        Some(reason) => Err(reason),
        None => Ok(()),
    }
}

pub fn analyze(model: &Model, max_states: usize) -> Report {
    analyze_with_budget(model, SearchBudget::for_states(max_states))
}

pub fn analyze_with_budget(model: &Model, budget: SearchBudget) -> Report {
    explore(
        &Universe::new(model),
        budget,
        InitialCandidates::Enumerate,
        None,
        None,
    )
}

/// Action reachability using any fixed values in the initial constraints.
pub fn analyze_actions(model: &Model, max_states: usize) -> Report {
    analyze_actions_with_budget(model, SearchBudget::for_states(max_states))
}

pub fn analyze_actions_with_budget(model: &Model, budget: SearchBudget) -> Report {
    explore(
        &Universe::new(model),
        budget,
        InitialCandidates::UseFixed,
        None,
        None,
    )
}

/// `analyze_actions_with_budget` over the traces of at most `steps`
/// transitions from the initial state (issues #246, #284). Its verdicts claim nothing
/// beyond the bound: a `Holds` or `Unreachable` here is a bounded answer.
pub fn analyze_actions_within(model: &Model, budget: SearchBudget, steps: usize) -> Report {
    explore_within(
        &Universe::new(model),
        budget,
        InitialCandidates::UseFixed,
        None,
        None,
        Some(steps),
    )
}

/// Guard reachability for each concrete call to the requested action.
/// Counts configurations and states as in `analyze_actions`; `max_instances`
/// bounds the size of the returned call catalogue.
pub fn analyze_instances(
    model: &Model,
    action: &str,
    max_states: usize,
    max_instances: usize,
) -> Result<(Report, Vec<InstanceReachability>), String> {
    analyze_instances_with_budget(
        model,
        action,
        SearchBudget::for_states(max_states),
        max_instances,
    )
}

pub fn analyze_instances_with_budget(
    model: &Model,
    action: &str,
    budget: SearchBudget,
    max_instances: usize,
) -> Result<(Report, Vec<InstanceReachability>), String> {
    let index = model
        .actions
        .iter()
        .position(|candidate| candidate.name == action)
        .ok_or_else(|| format!("no action {action}"))?;
    let universe = Universe::new(model);
    let count = instance_count(&universe, &model.actions[index], max_instances)?;
    let mut reached = BTreeMap::from([(index, catalogue(&model.actions[index], count))]);
    let report = explore(
        &universe,
        budget,
        InitialCandidates::UseFixed,
        None,
        Some(&mut reached),
    );
    let instances = describe_instances(
        &universe,
        &model.actions[index],
        &reached[&index],
        &atom_names(model),
        report.scope,
    );
    Ok((report, instances))
}

fn instance_count(
    universe: &Universe<'_>,
    action: &idealis_syntax::Action,
    limit: usize,
) -> Result<usize, String> {
    let params = &action.params;
    let count = universe
        .argument_count(params)
        .filter(|&count| count <= limit)
        .ok_or_else(|| {
            format!(
                "action {} exceeds the {limit} instance limit{}",
                action.name,
                Limits::more_than(Limit::Instances, limit)
            )
        })?;
    if count != 0 && params.iter().any(|(_, sort)| !universe.can_index(sort)) {
        let sorts: Vec<&str> = params.iter().map(|(_, sort)| sort.as_str()).collect();
        return Err(format!("action {}{}", action.name, universe.excess(&sorts)));
    }
    Ok(count)
}

/// Whether each argument tuple of `action` was reached, in binding order:
/// `None` while it was never in the parameters' domains (#321). Without
/// domains every tuple of the sorts is an instance.
fn catalogue(action: &idealis_syntax::Action, count: usize) -> Vec<Option<bool>> {
    let instance = action.domains.is_empty().then_some(false);
    vec![instance; count]
}

/// The instances of `action`. A behavior with parameter domains (#321)
/// lists the tuples that were in its domains in some state searched.
fn describe_instances(
    universe: &Universe<'_>,
    action: &idealis_syntax::Action,
    reached: &[Option<bool>],
    names: &BTreeMap<u16, String>,
    scope: Outcome,
) -> Vec<InstanceReachability> {
    if reached.is_empty() {
        return Vec::new();
    }
    bindings(universe, &action.params)
        .zip(reached.iter().copied())
        .filter_map(|(bound, reached)| Some((bound, reached?)))
        .map(|(bound, reached)| InstanceReachability {
            call: TraceCommand {
                action: action.name.clone(),
                args: action
                    .params
                    .iter()
                    .map(|(name, _)| (name.clone(), atom_data(universe.model, names, &bound[name])))
                    .collect(),
            },
            enabled: (reached || scope == Outcome::Holds).then_some(reached),
        })
        .collect()
}

pub struct InstanceReachability {
    pub call: TraceCommand,
    pub enabled: Option<bool>,
}

type Call = (usize, BTreeMap<String, Atom>);

struct PathLink {
    before: Vec<Value>,
    call: Call,
}

struct RawWitness {
    config: Snapshot,
    initial: Snapshot,
    commands: Vec<Call>,
    final_state: Snapshot,
    events: Option<Vec<RawEvent>>,
}

struct RawEvent {
    step: usize,
    event: String,
    observation: Vec<(String, Value)>,
}

struct WitnessSearch<'a> {
    target: WitnessTarget<'a>,
    parents: BTreeMap<Vec<Value>, PathLink>,
    found: Option<RawWitness>,
    pair: Option<PairSearch<'a>>,
    /// The values of the parameters of the `always reachable` question
    /// targeted that alone are asked about (#448).
    only: Option<BTreeMap<String, Atom>>,
}

enum WitnessTarget<'a> {
    Question(&'a str),
    /// A deadlock question whose in-scope, well-formed self-loops are not
    /// exits (`deadlock --ignore-stutter`).
    IgnoringStutter(&'a str),
    UpdateBranches(Vec<Vec<BranchSearch<'a>>>),
}

struct BranchSearch<'a> {
    sites: Vec<BranchSite<'a>>,
    found: [Option<RawWitness>; 2],
}

struct BranchSite<'a> {
    ancestors: Vec<(&'a Formula, bool)>,
    condition: &'a Formula,
}

impl<'a> BranchSearch<'a> {
    fn new(
        branch: &idealis_syntax::UpdateBranch,
        action: &'a idealis_syntax::Action,
    ) -> Option<Self> {
        let sites = if branch.value_sites().is_empty() {
            let (assignee, ancestors) = branch.selector();
            let path: Vec<_> = ancestors.iter().map(|&yes| usize::from(!yes)).collect();
            vec![BranchSite::resolve(action, assignee, &path, false)?]
        } else {
            branch
                .value_sites()
                .iter()
                .map(|(assignment, path)| BranchSite::resolve(action, assignment, path, true))
                .collect::<Option<_>>()?
        };
        Some(Self {
            sites,
            found: [None, None],
        })
    }
}

impl<'a> BranchSite<'a> {
    fn resolve(
        action: &'a idealis_syntax::Action,
        assignment: &str,
        path: &[usize],
        expanded: bool,
    ) -> Option<Self> {
        let (_, value) = action
            .assignments
            .iter()
            .find(|(name, _)| name == assignment)?;
        let mut current = value;
        let mut ancestors = Vec::new();
        for &index in path {
            if let Expr::If(condition, ..) = current {
                ancestors.push((condition.as_ref(), index == 0));
            } else if !expanded {
                return None;
            }
            current = current.coverage_child(index)?;
        }
        let Expr::If(condition, ..) = current else {
            return None;
        };
        Some(Self {
            ancestors,
            condition,
        })
    }
}

fn record_path(
    parents: &BTreeMap<Vec<Value>, PathLink>,
    config: &[Value],
    state: &[Value],
    final_step: Option<(&[Value], Call)>,
) -> RawWitness {
    let mut commands = Vec::new();
    let mut cursor = state;
    if let Some((before, call)) = final_step {
        commands.push(call);
        cursor = before;
    }
    while let Some(previous) = parents.get(cursor) {
        commands.push(previous.call.clone());
        cursor = &previous.before;
    }
    commands.reverse();
    RawWitness {
        config: Snapshot(config.to_vec()),
        initial: Snapshot(cursor.to_vec()),
        commands,
        final_state: Snapshot(state.to_vec()),
        events: None,
    }
}

impl WitnessSearch<'_> {
    fn targets_question(&self, name: &str) -> bool {
        matches!(
            self.target,
            WitnessTarget::Question(question) | WitnessTarget::IgnoringStutter(question)
                if question == name
        )
    }

    fn record(&mut self, config: &[Value], state: &[Value], final_step: Option<(&[Value], Call)>) {
        self.found = Some(record_path(&self.parents, config, state, final_step));
    }
}

struct PairSearch<'a> {
    observe: Vec<ObservationField<'a>>,
    distinguish: Vec<ObservationField<'a>>,
    groups: BTreeMap<Vec<Value>, ObservationState>,
    best: Option<[RawWitness; 2]>,
}

struct ObservationState {
    internal: Vec<Value>,
    state: Vec<Value>,
    depth: usize,
}

impl PairSearch<'_> {
    fn visit(
        &mut self,
        parents: &BTreeMap<Vec<Value>, PathLink>,
        config: &[Value],
        state: &[Value],
        depth: usize,
        universe: &Universe<'_>,
        scene: &Scene<'_>,
    ) {
        let project = |fields: &[ObservationField<'_>]| {
            fields
                .iter()
                .map(|field| field.project(state, universe, scene))
                .collect::<Vec<_>>()
        };
        let observation = project(&self.observe);
        let internal = project(&self.distinguish);
        match self.groups.entry(observation) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(ObservationState {
                    internal,
                    state: state.to_vec(),
                    depth,
                });
            }
            std::collections::btree_map::Entry::Occupied(entry) => {
                let first = entry.get();
                // Within one configuration the states arrive in breadth-first order.
                if internal != first.internal
                    && self.best.as_ref().is_none_or(|pair| {
                        first.depth + depth < pair.iter().map(|trace| trace.commands.len()).sum()
                    })
                {
                    self.best = Some([
                        record_path(parents, config, &first.state, None),
                        record_path(parents, config, state, None),
                    ]);
                }
            }
        }
    }
}

/// One reachable path from an initial state, including the final operation on violations.
pub struct Witness {
    pub config: RelationData,
    pub initial: RelationData,
    pub commands: Vec<TraceCommand>,
    pub final_state: RelationData,
    pub events: Option<Vec<WitnessEvent>>,
}

/// A named observation emitted after a command in a history witness.
pub struct WitnessEvent {
    pub step: usize,
    pub event: String,
    pub observation: RelationData,
}

type RelationData = Vec<(String, Vec<Vec<Data>>)>;

pub struct TraceCommand {
    pub action: String,
    pub args: Vec<(String, Data)>,
}

pub struct WitnessResult {
    pub outcome: Outcome,
    /// The search exhausted the model scope and did not encounter an escaped state.
    pub complete: bool,
    pub scope: Outcome,
    pub declarations: Outcome,
    pub stop: Option<StopReason>,
    /// The values of an `always reachable` question's parameters (#443) for
    /// which the witness's last state has no path to the condition.
    pub args: Vec<(String, Data)>,
    pub witness: Option<Witness>,
}

pub struct BranchWitnesses {
    pub complete: bool,
    pub scope: Outcome,
    pub declarations: Outcome,
    pub stop: Option<StopReason>,
    /// The witness for each source group's then and else arm, in that order.
    pub branches: Vec<[Option<Witness>; 2]>,
}

/// Find witnesses for every source-level conditional update arm in a single search.
pub fn update_branch_witnesses(
    model: &Model,
    action: &str,
    branches: &[idealis_syntax::UpdateBranch],
    budget: SearchBudget,
) -> Result<BranchWitnesses, String> {
    let index = model
        .actions
        .iter()
        .position(|candidate| candidate.name == action)
        .ok_or_else(|| format!("no action named {action}"))?;
    let (report, mut paths) =
        explore_update_branches(&Universe::new(model), [(index, branches)], budget, None)?;
    Ok(BranchWitnesses {
        complete: matches!(report.scope, Outcome::Holds | Outcome::Empty)
            && !matches!(report.declarations, Outcome::Violated { .. }),
        scope: report.scope,
        declarations: report.declarations,
        stop: report.stop,
        branches: std::mem::take(&mut paths[index]),
    })
}

/// Per-action witnesses for each source update group's then and else arm.
pub type UpdatePaths = Vec<Vec<[Option<Witness>; 2]>>;

/// Explore once for both operation reachability and all source update groups.
pub fn update_coverage(
    model: &Model,
    branches: &BTreeMap<String, Vec<idealis_syntax::UpdateBranch>>,
    budget: SearchBudget,
) -> Result<(Report, UpdatePaths), String> {
    all_update_coverage(&Universe::new(model), branches, budget, None)
}

pub struct CoverageWithInstances {
    pub report: Report,
    pub paths: UpdatePaths,
    /// A catalogue or an enumeration diagnostic per action, in model order.
    pub instances: Vec<Result<Vec<InstanceReachability>, String>>,
}

/// Explore the model once for actions, argument bindings and update groups.
pub fn update_coverage_with_instances(
    model: &Model,
    branches: &BTreeMap<String, Vec<idealis_syntax::UpdateBranch>>,
    budget: SearchBudget,
    max_instances: usize,
) -> Result<CoverageWithInstances, String> {
    let universe = Universe::new(model);
    let mut remaining = max_instances;
    let mut reached = BTreeMap::new();
    let catalogues = model
        .actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let count = instance_count(&universe, action, max_instances)?;
            remaining = remaining.checked_sub(count).ok_or_else(|| {
                format!("the model exceeds the {max_instances} total instance limit")
            })?;
            reached.insert(index, catalogue(action, count));
            Ok(index)
        })
        .collect::<Vec<_>>();
    let (report, paths) = all_update_coverage(&universe, branches, budget, Some(&mut reached))?;
    let names = atom_names(model);
    let instances = catalogues
        .into_iter()
        .map(|catalogue| {
            catalogue.map(|index| {
                describe_instances(
                    &universe,
                    &model.actions[index],
                    &reached[&index],
                    &names,
                    report.scope,
                )
            })
        })
        .collect();
    Ok(CoverageWithInstances {
        report,
        paths,
        instances,
    })
}

fn all_update_coverage<'a>(
    universe: &Universe<'a>,
    branches: &'a BTreeMap<String, Vec<idealis_syntax::UpdateBranch>>,
    budget: SearchBudget,
    instances: Option<&mut BTreeMap<usize, Vec<Option<bool>>>>,
) -> Result<(Report, UpdatePaths), String> {
    let model = universe.model;
    let selected = model
        .actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| {
            branches
                .get(&action.name)
                .map(|groups| (index, groups.as_slice()))
        });
    explore_update_branches(universe, selected, budget, instances)
}

fn explore_update_branches<'a>(
    universe: &Universe<'a>,
    selected: impl IntoIterator<Item = (usize, &'a [idealis_syntax::UpdateBranch])>,
    budget: SearchBudget,
    instances: Option<&mut BTreeMap<usize, Vec<Option<bool>>>>,
) -> Result<(Report, UpdatePaths), String> {
    let model = universe.model;
    let mut by_action = (0..model.actions.len())
        .map(|_| Vec::new())
        .collect::<Vec<_>>();
    for (index, branches) in selected {
        let action = &model.actions[index];
        by_action[index] = branches
            .iter()
            .map(|branch| {
                BranchSearch::new(branch, action)
                    .ok_or_else(|| format!("branch metadata does not match {}", action.name))
            })
            .collect::<Result<Vec<_>, _>>()?;
    }
    if by_action.iter().all(Vec::is_empty) {
        return Ok((
            explore(
                universe,
                budget,
                InitialCandidates::UseFixed,
                None,
                instances,
            ),
            by_action.into_iter().map(|_| Vec::new()).collect(),
        ));
    }
    let mut search = WitnessSearch {
        target: WitnessTarget::UpdateBranches(by_action),
        parents: BTreeMap::new(),
        found: None,
        pair: None,
        only: None,
    };
    let report = explore(
        universe,
        budget,
        InitialCandidates::UseFixed,
        Some(&mut search),
        instances,
    );
    let WitnessTarget::UpdateBranches(branches) = search.target else {
        unreachable!("update branch query");
    };
    let machine = branches
        .iter()
        .flatten()
        .any(|branch| branch.found.iter().any(Option::is_some))
        .then(|| Machine::for_search(model))
        .transpose()?;
    let paths = branches
        .into_iter()
        .map(|groups| {
            groups
                .into_iter()
                .map(|branch| {
                    branch.found.map(|raw| {
                        raw.map(|raw| {
                            encode_witness(machine.as_ref().expect("witness encoder"), raw)
                        })
                    })
                })
                .collect()
        })
        .collect();
    Ok((report, paths))
}

pub struct ObservationPairResult {
    pub outcome: Outcome,
    pub complete: bool,
    pub pair: Option<[Witness; 2]>,
    /// A formula or observed derive failed to evaluate (#320): the outcome
    /// is `Unknown`, and the comparison has no pair.
    pub error: Option<String>,
}

fn observation_point<'a>(model: &'a Model, at: &str) -> Result<&'a Check, String> {
    model
        .checks
        .iter()
        .find(|check| check.name == at && check.kind == CheckKind::Reachable)
        .ok_or_else(|| format!("no reachable observation point named {at}"))
}

#[derive(Clone, Copy)]
enum ObservationField<'a> {
    State(usize),
    Derived(&'a str, &'a Expr),
}

impl ObservationField<'_> {
    fn project(self, state: &[Value], universe: &Universe<'_>, scene: &Scene<'_>) -> Value {
        match self {
            Self::State(index) => state[index].clone(),
            Self::Derived(_, expression) => universe.expression(expression, scene),
        }
    }
}

fn observation_fields<'a>(
    model: &'a Model,
    names: &[String],
) -> Result<Vec<ObservationField<'a>>, String> {
    if names.is_empty() || names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err("field lists must be nonempty and contain distinct names".into());
    }
    names
        .iter()
        .map(|name| {
            model
                .vars()
                .position(|relation| relation.name == *name)
                .map(ObservationField::State)
                .or_else(|| {
                    model
                        .derivations
                        .iter()
                        .find(|(derived, _)| derived == name)
                        .map(|(name, expression)| ObservationField::Derived(name, expression))
                })
                .ok_or_else(|| format!("unknown state field {name}"))
        })
        .collect()
}

/// Compare reachable states at one named observation point within each configuration.
pub fn observation_pair(
    model: &Model,
    at: &str,
    observe: &[String],
    distinguish: &[String],
    max_states: usize,
) -> Result<ObservationPairResult, String> {
    observation_point(model, at)?;
    let mut search = WitnessSearch {
        target: WitnessTarget::Question(at),
        parents: BTreeMap::new(),
        found: None,
        pair: Some(PairSearch {
            observe: observation_fields(model, observe)?,
            distinguish: observation_fields(model, distinguish)?,
            groups: BTreeMap::new(),
            best: None,
        }),
        only: None,
    };
    let universe = Universe::new(model);
    let report = explore(
        &universe,
        SearchBudget::for_states(max_states),
        InitialCandidates::UseFixed,
        Some(&mut search),
        None,
    );
    // An observed derive fails inside the pair search, after the search's
    // own checks; the point's formula fails in its own check.
    let error = universe
        .take_fault()
        .or_else(|| match report.stop {
            Some(StopReason::Evaluation { ref message }) => Some(message.clone()),
            _ => None,
        })
        .or_else(|| report.errors.get(at).cloned());
    if let Some(error) = error {
        return Ok(ObservationPairResult {
            outcome: Outcome::Unknown,
            complete: false,
            pair: None,
            error: Some(error),
        });
    }
    let complete = matches!(report.scope, Outcome::Holds | Outcome::Empty);
    let pair = search.pair.expect("pair search").best;
    let outcome = if let Some(pair) = &pair {
        Outcome::Reachable {
            depth: pair.iter().map(|trace| trace.commands.len()).sum(),
        }
    } else if !complete {
        Outcome::Unknown
    } else if report.scope == Outcome::Empty {
        Outcome::Empty
    } else {
        Outcome::Unreachable
    };
    let pair = match pair {
        Some(pair) => {
            let machine = Machine::for_search(model)?;
            Some(pair.map(|trace| encode_witness(&machine, trace)))
        }
        None => None,
    };
    Ok(ObservationPairResult {
        outcome,
        complete,
        pair,
        error: None,
    })
}

/// Save a path for one finite question, counting initial candidates after fixed constraints.
pub fn witness(model: &Model, question: &str, max_states: usize) -> Result<WitnessResult, String> {
    witness_with_budget(model, question, SearchBudget::for_states(max_states))
}

pub fn witness_with_budget(
    model: &Model,
    question: &str,
    budget: SearchBudget,
) -> Result<WitnessResult, String> {
    let target = WitnessTarget::Question(question);
    question_witness(model, question, budget, target, None)
}

/// A witness of an `always reachable` question for one value of its
/// parameters (#448), given in their order: a shortest path to a state from
/// which no path leads to the condition for that value.
pub fn witness_for_arguments(
    model: &Model,
    question: &str,
    args: &[Data],
    budget: SearchBudget,
) -> Result<WitnessResult, String> {
    let check = (model.checks.iter())
        .find(|check| check.name == question && check.kind == CheckKind::AlwaysReachable)
        .filter(|check| !check.params.is_empty() && check.params.len() == args.len())
        .ok_or_else(|| format!("{question} does not take these arguments"))?;
    let runtime = Runtime::new(model);
    let only = (check.params.iter().zip(args))
        .map(|((name, sort), value)| Some((name.clone(), runtime.read_atom(sort, value)?)))
        .collect::<Option<_>>()
        .ok_or_else(|| format!("no such value of the parameters of {question}"))?;
    let target = WitnessTarget::Question(question);
    question_witness(model, question, budget, target, Some(only))
}

fn question_witness(
    model: &Model,
    question: &str,
    budget: SearchBudget,
    target: WitnessTarget<'_>,
    only: Option<BTreeMap<String, Atom>>,
) -> Result<WitnessResult, String> {
    if !matches!(
        question,
        idealis_syntax::DECLARATIONS | idealis_syntax::SCOPE
    ) && !model.checks.iter().any(|check| check.name == question)
        && !model.transitions.iter().any(|check| check.name == question)
    {
        return Err(format!(
            "no finite state or transition question named {question}"
        ));
    }
    let mut search = WitnessSearch {
        target,
        parents: BTreeMap::new(),
        found: None,
        pair: None,
        only,
    };
    let mut report = explore(
        &Universe::new(model),
        budget,
        InitialCandidates::UseFixed,
        Some(&mut search),
        None,
    );
    // The question's own formula failed to evaluate (#320).
    if let Some(message) = report.errors.remove(question) {
        report
            .stop
            .get_or_insert(StopReason::Evaluation { message });
    }
    let unjudged = report.unjudged.contains(question);
    if unjudged {
        report.stop.get_or_insert(StopReason::ArgumentBudget);
    }
    let trapped = report.trapped.remove(question);
    let outcome = match question {
        idealis_syntax::DECLARATIONS => report.declarations,
        idealis_syntax::SCOPE => report.scope,
        _ => {
            report
                .verdicts
                .iter()
                .find(|answer| answer.check == question)
                .expect("known question")
                .outcome
        }
    };
    let mut result = encode_witness_result(model, outcome, report, search.found)?;
    result.args = trapped.map_or(Vec::new(), |trapped| trapped.nearest().args.clone());
    result.complete &= !unjudged;
    Ok(result)
}

/// Find a reachable state with no enabled operation outside an optional completion predicate.
pub fn deadlock_witness(
    model: &Model,
    unless: Option<&str>,
    budget: SearchBudget,
) -> Result<WitnessResult, String> {
    deadlock_witness_with_mode(model, unless, budget, DeadlockMode::Guards)
}

#[derive(Clone, Copy)]
pub enum DeadlockMode {
    /// All enabled guards count as exits.
    Guards,
    /// In-scope, well-formed self-loops do not count as exits.
    IgnoreStutter,
}

/// Find a reachable state without an exit under the selected definition:
/// the question of a `deadlock` property whose `unless` condition is the
/// formula of the reachable property `unless` names (issue #272), answered
/// with `reachable` for a stuck state and `unreachable` for none.
pub fn deadlock_witness_with_mode(
    model: &Model,
    unless: Option<&str>,
    budget: SearchBudget,
    mode: DeadlockMode,
) -> Result<WitnessResult, String> {
    let unless = unless
        .map(|name| {
            observation_point(model, name)
                .map(|check| check.formula.clone())
                .map_err(|_| format!("no reachable completion condition named {name}"))
        })
        .transpose()?;
    let used: BTreeSet<_> = model
        .checks
        .iter()
        .map(|check| check.name.as_str())
        .chain(model.transitions.iter().map(|check| check.name.as_str()))
        .collect();
    let name = (0..)
        .map(|index| format!("Deadlock{index}"))
        .find(|candidate| !used.contains(candidate.as_str()))
        .expect("a fresh name for the query");
    let mut queried = model.clone();
    queried.checks.push(Check {
        name: name.clone(),
        kind: CheckKind::Deadlock,
        params: Vec::new(),
        formula: unless.unwrap_or_else(Formula::falsum),
        unless: None,
    });
    let target = match mode {
        DeadlockMode::Guards => WitnessTarget::Question(&name),
        DeadlockMode::IgnoreStutter => WitnessTarget::IgnoringStutter(&name),
    };
    let mut result = question_witness(&queried, &name, budget, target, None)?;
    result.outcome = match result.outcome {
        Outcome::Violated { depth } => Outcome::Reachable { depth },
        // States after an update that breaks a declaration are not explored.
        Outcome::Holds if result.declarations == Outcome::Holds => Outcome::Unreachable,
        Outcome::Holds => Outcome::Unknown,
        other => other,
    };
    result.complete &= !matches!(result.declarations, Outcome::Violated { .. });
    Ok(result)
}

fn encode_witness_result(
    model: &Model,
    outcome: Outcome,
    report: Report,
    found: Option<RawWitness>,
) -> Result<WitnessResult, String> {
    let witness = if let Some(raw) = found {
        let machine = Machine::for_search(model)?;
        Some(encode_witness(&machine, raw))
    } else {
        None
    };
    Ok(WitnessResult {
        outcome,
        complete: matches!(report.scope, Outcome::Holds | Outcome::Empty),
        scope: report.scope,
        declarations: report.declarations,
        stop: report.stop,
        args: Vec::new(),
        witness,
    })
}

/// Find a legal invocation of an action whose prestate and poststate match a predicate.
pub fn transition_witness(
    model: &Model,
    action: &str,
    predicate: &str,
    max_states: usize,
) -> Result<WitnessResult, String> {
    transition_witness_with_budget(
        model,
        action,
        predicate,
        SearchBudget::for_states(max_states),
    )
}

pub fn transition_witness_with_budget(
    model: &Model,
    action: &str,
    predicate: &str,
    budget: SearchBudget,
) -> Result<WitnessResult, String> {
    let selected = model
        .actions
        .iter()
        .find(|candidate| candidate.name == action)
        .ok_or_else(|| format!("no action named {action}"))?;
    let formula = idealis_syntax::transition_predicate(model, selected, predicate)
        .map_err(|error| error.to_string())?;
    let used: BTreeSet<_> = model
        .checks
        .iter()
        .map(|check| check.name.as_str())
        .chain(model.transitions.iter().map(|check| check.name.as_str()))
        .collect();
    let name = (0..)
        .map(|index| format!("WitnessStep{index}"))
        .find(|candidate| !used.contains(candidate.as_str()))
        .expect("a fresh name for the query");

    // A counterexample to the negated predicate ends with a matching step.
    let mut queried = model.clone();
    queried.transitions.push(idealis_syntax::TransitionCheck {
        name: name.clone(),
        actions: vec![action.to_owned()],
        formulas: vec![Formula::Not(Box::new(formula))],
        named: None,
    });
    let mut result = witness_with_budget(&queried, &name, budget)?;
    result.outcome = match result.outcome {
        Outcome::Violated { depth } => Outcome::Reachable { depth },
        Outcome::Holds => Outcome::Unreachable,
        other => other,
    };
    Ok(result)
}

fn encode_witness(machine: &Machine<'_>, raw: RawWitness) -> Witness {
    let commands = raw
        .commands
        .into_iter()
        .map(|(action, args)| {
            let action = &machine.model.actions[action];
            let params = action
                .params
                .iter()
                .map(|(name, _)| (name.clone(), machine.data(&args[name])))
                .collect();
            TraceCommand {
                action: action.name.clone(),
                args: params,
            }
        })
        .collect();
    Witness {
        config: machine.configuration_data(&raw.config),
        initial: machine.state_data(&raw.initial),
        commands,
        final_state: machine.state_data(&raw.final_state),
        events: raw.events.map(|events| {
            events
                .into_iter()
                .map(|event| WitnessEvent {
                    step: event.step,
                    event: event.event,
                    observation: event
                        .observation
                        .into_iter()
                        .map(|(name, value)| (name, machine.describe_value(&value)))
                        .collect(),
                })
                .collect()
        }),
    }
}

/// The states of one configuration and the steps between them, kept only
/// for `always reachable` checks (#441): such a check judges a state by the
/// states it leads to, so it is answered once every one is known.
#[derive(Default)]
struct Graph {
    ids: BTreeMap<Vec<Value>, usize>,
    /// By state, in breadth-first order: its depth.
    depths: Vec<usize>,
    /// By state: the states with a step to it.
    before: Vec<Vec<usize>>,
    /// The states with a step that was not followed. Any condition may hold
    /// past it.
    exits: Vec<usize>,
}

impl Graph {
    fn clear(&mut self) {
        self.ids.clear();
        self.depths.clear();
        self.before.clear();
        self.exits.clear();
    }

    /// The number of a state, which is new at this depth or known.
    fn state(&mut self, state: &[Value], depth: usize) -> usize {
        if let Some(&id) = self.ids.get(state) {
            return id;
        }
        let id = self.depths.len();
        self.ids.insert(state.to_vec(), id);
        self.depths.push(depth);
        self.before.push(Vec::new());
        id
    }

    /// The states without a path to any of `goals`, nearest first.
    fn trapped(&self, goals: &[usize]) -> Vec<usize> {
        let mut reaches = vec![false; self.depths.len()];
        let mut pending = [goals, &self.exits].concat();
        while let Some(id) = pending.pop() {
            if !std::mem::replace(&mut reaches[id], true) {
                pending.extend(&self.before[id]);
            }
        }
        (0..reaches.len()).filter(|&id| !reaches[id]).collect()
    }

    /// Every state by its number.
    fn states(&self) -> Vec<&[Value]> {
        let mut states: Vec<&[Value]> = vec![&[]; self.ids.len()];
        for (state, &id) in &self.ids {
            states[id] = state;
        }
        states
    }
}

/// An `always reachable` check during a search. It asks one question for each
/// binding of its parameters (#443), and one in all without parameters.
struct Asked<'a> {
    check: &'a Check,
    /// The place of the check in the model.
    index: usize,
    /// By binding, in the order of `bindings`: the states of the current
    /// configuration where the condition holds, or its value failed.
    goals: Vec<Vec<usize>>,
    /// By binding: the depth of the nearest state of the configurations
    /// before without a path, and how many there are.
    trapped: Vec<Option<(usize, usize)>>,
    /// The depth of the nearest of these states, and the first binding it has
    /// no path for.
    nearest: Option<(usize, usize)>,
    /// How many more pairs of a state and a binding are judged. `None` when
    /// there are too many: the check has no answer then, and the search goes
    /// on for the others.
    pairs_left: Option<u64>,
    /// The one binding a witness is asked for (#448), instead of all.
    only: Option<BTreeMap<String, Atom>>,
}

impl<'a> Asked<'a> {
    fn all(universe: &Universe<'a>, pairs: u64, search: Option<&WitnessSearch<'_>>) -> Vec<Self> {
        (universe.model.checks.iter().enumerate())
            .filter(|(_, check)| check.kind == CheckKind::AlwaysReachable)
            .map(|(index, check)| {
                let only = search
                    .filter(|search| search.targets_question(&check.name))
                    .and_then(|search| search.only.clone());
                let count = match only {
                    Some(_) => Some(1),
                    None => universe.argument_count(&check.params),
                }
                .filter(|&count| count as u64 <= pairs);
                Self {
                    check,
                    index,
                    goals: vec![Vec::new(); count.unwrap_or_default()],
                    trapped: vec![None; count.unwrap_or_default()],
                    nearest: None,
                    pairs_left: count.map(|_| pairs),
                    only,
                }
            })
            .collect()
    }

    /// The binding at `number` of `goals`.
    fn binding(&self, universe: &Universe<'_>, number: usize) -> BTreeMap<String, Atom> {
        match &self.only {
            Some(only) => only.clone(),
            None => nth_binding(universe, &self.check.params, number),
        }
    }

    /// Whether another state can be judged for every binding. A check without
    /// parameters costs no more than an invariant, which is not counted.
    fn takes_state(&mut self) -> bool {
        if !self.check.params.is_empty() {
            self.pairs_left =
                (self.pairs_left).and_then(|left| left.checked_sub(self.goals.len() as u64));
        }
        self.pairs_left.is_some()
    }
}

enum InitialCandidates {
    // Keep checker comparison budgets comparable to rprob.
    Enumerate,
    UseFixed,
}

fn explore<'model>(
    universe: &Universe<'model>,
    budget: SearchBudget,
    initial_candidates: InitialCandidates,
    search: Option<&mut WitnessSearch<'_>>,
    instances: Option<&mut BTreeMap<usize, Vec<Option<bool>>>>,
) -> Report {
    explore_within(
        universe,
        budget,
        initial_candidates,
        search,
        instances,
        None,
    )
}

/// `explore`, without the successors of states at depth `steps` when
/// `steps` is given (issues #246, #284).
fn explore_within<'model>(
    universe: &Universe<'model>,
    budget: SearchBudget,
    initial_candidates: InitialCandidates,
    mut search: Option<&mut WitnessSearch<'_>>,
    mut instances: Option<&mut BTreeMap<usize, Vec<Option<bool>>>>,
    steps: Option<usize>,
) -> Report {
    let model = universe.model;
    let ignore_stutter = search
        .as_ref()
        .is_some_and(|search| matches!(search.target, WitnessTarget::IgnoringStutter(_)));
    let statics: Vec<_> = model.relations.iter().filter(|r| !r.var).collect();
    let vars: Vec<_> = model.relations.iter().filter(|r| r.var).collect();
    let mut found: Vec<Option<usize>> = vec![None; model.checks.len()];
    let mut transition_found = vec![None; model.transitions.len()];
    // The depth and message of the first evaluation error of each check's
    // own formula (#320): checks, then transition checks.
    let mut failed: Vec<Option<(usize, String)>> =
        vec![None; model.checks.len() + model.transitions.len()];
    let mut enabled = vec![false; model.actions.len()];
    let mut broken: Option<usize> = None;
    let mut escaped: Option<usize> = None;
    // A path past the bound may lead to the condition, so a search within
    // `steps` says nothing of an `always reachable` check.
    let mut asked = match steps {
        None => Asked::all(universe, budget.arguments, search.as_deref()),
        Some(_) => Vec::new(),
    };
    let mut graph = (!asked.is_empty()).then(Graph::default);
    let unknown = |model: &Model| {
        model
            .checks
            .iter()
            .map(|check| &check.name)
            .chain(model.transitions.iter().map(|check| &check.name))
            .map(|name| Verdict {
                check: name.clone(),
                outcome: Outcome::Unknown,
            })
            .collect::<Vec<_>>()
    };
    let stopped = |stop| Report {
        verdicts: unknown(model),
        declarations: Outcome::Unknown,
        scope: Outcome::Unknown,
        stop: Some(stop),
        enabled: model
            .actions
            .iter()
            .map(|a| (a.name.clone(), None))
            .collect(),
        errors: BTreeMap::new(),
        trapped: BTreeMap::new(),
        unjudged: BTreeSet::new(),
    };
    if let Some((action, sort)) = universe.large_parameter(false) {
        return stopped(StopReason::ArgumentEnumerationLimit {
            action: action.to_owned(),
            sort: sort.to_owned(),
        });
    }
    // Callers such as dead-code explore without `enumerable` first.
    if let Some((formula, conditions)) = large_quantifier(model, universe) {
        return stopped(StopReason::ConditionLimit {
            formula,
            conditions: u64::try_from(conditions).unwrap_or(u64::MAX),
        });
    }
    let fixed = crate::initial::fixed_initial_values(model);
    let prefer_fixed = matches!(initial_candidates, InitialCandidates::UseFixed);
    let static_definitions = Definitions::new(universe, model, &statics, false, prefer_fixed);
    let var_definitions = Definitions::new(universe, model, &vars, true, prefer_fixed);
    let candidates = |&relation: &&'model idealis_syntax::Relation| {
        let definitions = if relation.var {
            &var_definitions
        } else {
            &static_definitions
        };
        if let Some(defined) = definitions.candidate(&relation.name) {
            return Ok(defined);
        }
        universe
            .candidates(
                &relation.shape,
                fixed
                    .get(relation.name.as_str())
                    .map(|value| value.as_ref()),
                prefer_fixed,
            )
            .ok_or_else(|| relation.name.clone())
    };
    let (static_choices, var_choices) = match statics
        .iter()
        .map(candidates)
        .collect::<Result<Vec<_>, _>>()
        .and_then(|static_choices| {
            vars.iter()
                .map(candidates)
                .collect::<Result<Vec<_>, _>>()
                .map(|var_choices| (static_choices, var_choices))
        }) {
        Ok(choices) => choices,
        Err(relation) => return stopped(StopReason::EnumerationLimit { relation }),
    };
    let guard_plans: Vec<_> = model.actions.iter().map(GuardPlan::new).collect();
    let mut explored = 0usize;
    let mut stop = None;
    let mut arguments_left = budget.arguments;
    let mut initial = false;
    let none = BTreeMap::new();
    // The budget counts every configuration and initial candidate examined,
    // not only reached states: their product can be far larger than the
    // state space (seed 6130, plan 0101).
    'configurations: for indices in candidate_indices(&static_choices) {
        if explored == budget.states {
            stop = Some(StopReason::Budget);
            break 'configurations;
        }
        explored += 1;
        let mut configuration = candidate_values(universe, &static_choices, indices);
        let mut relations: BTreeMap<&str, Value> = statics
            .iter()
            .zip(&configuration)
            .map(|(r, value)| (r.name.as_str(), value.clone()))
            .collect();
        if !static_definitions.compute(universe, &mut relations, &mut configuration) {
            continue;
        }
        let holds = model.facts.iter().all(|fact| {
            universe.formula(
                fact,
                &Scene {
                    relations: &relations,
                    after: None,
                    bound: &none,
                    carried: None,
                },
            )
        });
        if let Some(message) = universe.take_fault() {
            stop = Some(StopReason::Evaluation { message });
            break 'configurations;
        }
        if !holds {
            continue;
        }
        let mut seen: BTreeSet<Vec<Value>> = BTreeSet::new();
        let mut queue: VecDeque<(Vec<Value>, usize)> = VecDeque::new();
        // After an evaluation error, the states generated before it are
        // still checked, and none is expanded (#320). TLC checks a state
        // when it generates it, so it has checked exactly these when the
        // error stops it.
        let mut draining = false;
        if let Some(graph) = &mut graph {
            graph.clear();
            for asked in &mut asked {
                asked.goals.iter_mut().for_each(Vec::clear);
            }
        }
        if let Some(search) = search.as_deref_mut() {
            search.parents.clear();
            if let Some(pair) = &mut search.pair {
                pair.groups.clear();
            }
        }
        for indices in candidate_indices(&var_choices) {
            if explored == budget.states {
                stop = Some(StopReason::Budget);
                break 'configurations;
            }
            explored += 1;
            let mut state = candidate_values(universe, &var_choices, indices);
            for (r, value) in vars.iter().zip(&state) {
                relations.insert(r.name.as_str(), value.clone());
            }
            if !var_definitions.compute(universe, &mut relations, &mut state) {
                continue;
            }
            let scene = Scene {
                relations: &relations,
                after: None,
                bound: &none,
                carried: None,
            };
            let holds = model.init.iter().all(|f| universe.formula(f, &scene));
            if let Some(message) = universe.take_fault() {
                stop = Some(StopReason::Evaluation { message });
                draining = true;
                break;
            }
            if holds && seen.insert(state.clone()) {
                initial = true;
                if let Some(graph) = &mut graph {
                    graph.state(&state, 0);
                }
                queue.push_back((state, 0));
            }
        }
        while let Some((state, depth)) = queue.pop_front() {
            if !draining {
                if explored == budget.states {
                    stop = Some(StopReason::Budget);
                    break 'configurations;
                }
                explored += 1;
            }
            for (r, value) in vars.iter().zip(&state) {
                relations.insert(r.name.as_str(), value.clone());
            }
            let scene = Scene {
                relations: &relations,
                after: None,
                bound: &none,
                carried: None,
            };
            let here = graph.as_mut().map(|graph| graph.state(&state, depth));
            for asked in &mut asked {
                let Some(here) = here.filter(|_| asked.takes_state()) else {
                    continue;
                };
                for number in 0..asked.goals.len() {
                    let bound = asked.binding(universe, number);
                    let scene = Scene {
                        bound: &bound,
                        ..scene
                    };
                    let holds = universe.formula(&asked.check.formula, &scene);
                    let fault = universe.take_fault();
                    // A state that cannot reach the condition whatever its
                    // value here is a counterexample all the same.
                    if holds || fault.is_some() {
                        asked.goals[number].push(here);
                    }
                    if let Some(message) = fault {
                        failed[asked.index].get_or_insert((depth, message));
                    }
                }
            }
            for (index, check) in model.checks.iter().enumerate() {
                if check.kind == CheckKind::AlwaysReachable || failed[index].is_some() {
                    continue;
                }
                let witness = match check.kind {
                    CheckKind::Invariant => !universe.formula(&check.formula, &scene),
                    CheckKind::Reachable => universe.formula(&check.formula, &scene),
                    // Judged after the state's steps, below.
                    CheckKind::Deadlock => false,
                    CheckKind::AlwaysReachable => unreachable!("read above"),
                };
                if let Some(message) = universe.take_fault() {
                    failed[index] = Some((depth, message));
                    continue;
                }
                if witness {
                    let shorter = found[index].is_none_or(|known| depth < known);
                    if shorter {
                        found[index] = Some(depth);
                    }
                    if let Some(search) = search.as_deref_mut()
                        && search.targets_question(&check.name)
                    {
                        if let Some(pair) = &mut search.pair {
                            pair.visit(
                                &search.parents,
                                &configuration,
                                &state,
                                depth,
                                universe,
                                &scene,
                            );
                        } else if shorter {
                            search.record(&configuration, &state, None);
                        }
                    }
                }
            }
            // A trace of `steps` transitions ends here: its successors lie
            // beyond the bound.
            if draining || steps.is_some_and(|steps| depth >= steps) {
                continue;
            }
            let mut has_exit = false;
            'actions: for (action_index, (action, guards)) in
                model.actions.iter().zip(&guard_plans).enumerate()
            {
                let enabled_before = guards.before_binding(universe, &scene);
                if let Some(message) = universe.take_fault() {
                    stop = Some(StopReason::Evaluation { message });
                    draining = true;
                    break 'actions;
                }
                let mut reached = instances
                    .as_deref_mut()
                    .and_then(|calls| calls.get_mut(&action_index));
                if !enabled_before {
                    // The tuples of the domains are instances whatever the
                    // guard says (#321).
                    if let Some(reached) = &mut reached
                        && let Some(bound) = domain_bindings(universe, action, &relations)
                    {
                        for bound in bound {
                            reached[universe.instance_index(&action.params, &bound)]
                                .get_or_insert(false);
                        }
                    }
                    // Left for later, the failure would go to the next
                    // check or action that reads a fault.
                    if let Some(message) = universe.take_fault() {
                        stop = Some(StopReason::Evaluation { message });
                        draining = true;
                        break 'actions;
                    }
                    continue;
                }
                let track = reached.is_some();
                let domains = domain_bindings(universe, action, &relations);
                // A domain may fail to evaluate, as a guard may (#320).
                if let Some(message) = universe.take_fault() {
                    stop = Some(StopReason::Evaluation { message });
                    draining = true;
                    break 'actions;
                }
                let calls: Box<dyn Iterator<Item = (usize, BTreeMap<String, Atom>)>> = match domains
                {
                    Some(bound) => Box::new(bound.into_iter().map(|bound| {
                        let instance = if track {
                            universe.instance_index(&action.params, &bound)
                        } else {
                            0
                        };
                        (instance, bound)
                    })),
                    None => Box::new(binding_indices(universe, &action.params).enumerate().map(
                        |(instance, indices)| {
                            (instance, bind_values(universe, &action.params, indices))
                        },
                    )),
                };
                for (instance, bound) in calls {
                    if arguments_left == 0 {
                        stop = Some(StopReason::ArgumentBudget);
                        break 'configurations;
                    }
                    arguments_left -= 1;
                    // An argument tuple of the domain is an instance even
                    // when the rest of the guard rejects it (#321).
                    if let Some(reached) = &mut reached {
                        reached[instance].get_or_insert(false);
                    }
                    let scene = Scene {
                        relations: &relations,
                        after: None,
                        bound: &bound,
                        carried: None,
                    };
                    let enabled_after = guards.after_binding(universe, &scene);
                    if let Some(message) = universe.take_fault() {
                        stop = Some(StopReason::Evaluation { message });
                        draining = true;
                        break 'actions;
                    }
                    if !enabled_after {
                        continue;
                    }
                    // Sorted expressions stay in their domains; a broken
                    // multiplicity is a reported violation, not a disabled
                    // transition, and the broken state has no successors
                    // (plan 0099).
                    let mut next = state.clone();
                    let mut valid = true;
                    let mut inside = true;
                    for (var, value) in &action.assignments {
                        let position = vars
                            .iter()
                            .position(|r| &r.name == var)
                            .expect("checked var");
                        let value = universe.expression(value, &scene);
                        if !universe.in_scope(&vars[position].shape, &value) {
                            inside = false;
                        }
                        if !universe.admits_update(&vars[position].shape, &value) {
                            valid = false;
                        }
                        next[position] = value;
                    }
                    if let Some(message) = universe.take_fault() {
                        stop = Some(StopReason::Evaluation { message });
                        draining = true;
                        break 'actions;
                    }
                    // A malformed successor is diagnostic evidence, not a proven stall.
                    has_exit = has_exit || !ignore_stutter || !inside || !valid || next != state;
                    enabled[action_index] = true;
                    if let Some(reached) = &mut reached {
                        // The catalogue uses the same binding order.
                        reached[instance] = Some(true);
                    }
                    // The condition may hold past a step that is not
                    // followed.
                    if let (Some(graph), Some(here)) = (&mut graph, here)
                        && !(inside && valid)
                    {
                        graph.exits.push(here);
                    }
                    // A state with an integer outside the scope is not
                    // explored: the search is no longer complete (plan 0103).
                    if !inside {
                        if escaped.is_none_or(|known| depth + 1 < known) {
                            escaped = Some(depth + 1);
                            if let Some(search) = search.as_deref_mut()
                                && search.targets_question(idealis_syntax::SCOPE)
                            {
                                search.record(
                                    &configuration,
                                    &next,
                                    Some((&state, (action_index, bound.clone()))),
                                );
                            }
                        }
                        continue;
                    }
                    if !valid {
                        if broken.is_none_or(|known| depth + 1 < known) {
                            broken = Some(depth + 1);
                            if let Some(search) = search.as_deref_mut()
                                && search.targets_question(idealis_syntax::DECLARATIONS)
                            {
                                search.record(
                                    &configuration,
                                    &next,
                                    Some((&state, (action_index, bound.clone()))),
                                );
                            }
                        }
                        continue;
                    }
                    if let Some(search) = search.as_deref_mut()
                        && let WitnessTarget::UpdateBranches(branches) = &mut search.target
                    {
                        for branch in &mut branches[action_index] {
                            for site in &branch.sites {
                                if !site.ancestors.iter().all(|(condition, selected)| {
                                    universe.formula(condition, &scene) == *selected
                                }) {
                                    continue;
                                }
                                let arm = usize::from(!universe.formula(site.condition, &scene));
                                let found = &mut branch.found[arm];
                                if found
                                    .as_ref()
                                    .is_none_or(|known| depth + 1 < known.commands.len())
                                {
                                    *found = Some(record_path(
                                        &search.parents,
                                        &configuration,
                                        &next,
                                        Some((&state, (action_index, bound.clone()))),
                                    ));
                                }
                            }
                        }
                        // The branch conditions are the update's own.
                        if let Some(message) = universe.take_fault() {
                            stop = Some(StopReason::Evaluation { message });
                            draining = true;
                            break 'actions;
                        }
                    }
                    if !model.transitions.is_empty() {
                        let mut after = relations.clone();
                        for (var, val) in vars.iter().zip(&next) {
                            after.insert(var.name.as_str(), val.clone());
                        }
                        let step = Scene {
                            relations: &relations,
                            after: Some(&after),
                            bound: &bound,
                            carried: None,
                        };
                        for ((check, found), failed) in model
                            .transitions
                            .iter()
                            .zip(&mut transition_found)
                            .zip(&mut failed[model.checks.len()..])
                        {
                            let Some(formula) = check.formula_on(&action.name) else {
                                continue;
                            };
                            if failed.is_some() || !found.is_none_or(|known| depth + 1 < known) {
                                continue;
                            }
                            let holds = universe.formula(formula, &step);
                            if let Some(message) = universe.take_fault() {
                                *failed = Some((depth + 1, message));
                                continue;
                            }
                            if !holds {
                                *found = Some(depth + 1);
                                if let Some(search) = search.as_deref_mut()
                                    && search.targets_question(&check.name)
                                {
                                    search.record(
                                        &configuration,
                                        &next,
                                        Some((&state, (action_index, bound.clone()))),
                                    );
                                }
                            }
                        }
                    }
                    if let (Some(graph), Some(here)) = (&mut graph, here) {
                        let next = graph.state(&next, depth + 1);
                        if graph.before[next].last() != Some(&here) {
                            graph.before[next].push(here);
                        }
                    }
                    if seen.insert(next.clone()) {
                        if let Some(search) = search.as_deref_mut() {
                            search.parents.insert(
                                next.clone(),
                                PathLink {
                                    before: state.clone(),
                                    call: (action_index, bound.clone()),
                                },
                            );
                        }
                        queue.push_back((next, depth + 1));
                    }
                }
                // A domain read after the last binding it gave failed.
                if let Some(message) = universe.take_fault() {
                    stop = Some(StopReason::Evaluation { message });
                    draining = true;
                    break 'actions;
                }
            }
            // The state's steps were not all taken.
            if draining {
                continue;
            }
            if !has_exit {
                // No behavior's guards hold for any arguments: a deadlock
                // unless the check's `unless` condition holds.
                for (index, check) in model.checks.iter().enumerate() {
                    if check.kind != CheckKind::Deadlock
                        || failed[index].is_some()
                        || !found[index].is_none_or(|known| depth < known)
                    {
                        continue;
                    }
                    let unless = universe.formula(&check.formula, &scene);
                    if let Some(message) = universe.take_fault() {
                        failed[index] = Some((depth, message));
                        continue;
                    }
                    if !unless {
                        found[index] = Some(depth);
                        if let Some(search) = search.as_deref_mut()
                            && search.targets_question(&check.name)
                        {
                            search.record(&configuration, &state, None);
                        }
                    }
                }
            }
        }
        if draining {
            break 'configurations;
        }
        // Every state of the configuration is known now.
        let Some(graph) = &graph else {
            continue;
        };
        let known = graph.states();
        for asked in (asked.iter_mut()).filter(|asked| asked.pairs_left.is_some()) {
            for number in 0..asked.goals.len() {
                let bound = asked.binding(universe, number);
                let mut states = graph.trapped(&asked.goals[number]);
                // Read only here, as a deadlock's is only in a stuck state
                // (#442). Where it fails, the state may be left out.
                if let Some(unless) = &asked.check.unless {
                    states.retain(|&id| {
                        for (r, value) in vars.iter().zip(known[id]) {
                            relations.insert(r.name.as_str(), value.clone());
                        }
                        let scene = Scene {
                            relations: &relations,
                            after: None,
                            bound: &bound,
                            carried: None,
                        };
                        let left_out = universe.formula(unless, &scene);
                        let fault = universe.take_fault();
                        let lacks = !left_out && fault.is_none();
                        if let Some(message) = fault {
                            failed[asked.index].get_or_insert((graph.depths[id], message));
                        }
                        lacks
                    });
                }
                let Some(&first) = states.first() else {
                    continue;
                };
                let nearest = (graph.depths[first], number);
                let (depth, count) = asked.trapped[number].get_or_insert((nearest.0, 0));
                *depth = nearest.0.min(*depth);
                *count += states.len();
                if asked.nearest.is_some_and(|known| known <= nearest) {
                    continue;
                }
                asked.nearest = Some(nearest);
                found[asked.index] = Some(nearest.0);
                if let Some(search) = search.as_deref_mut()
                    && search.targets_question(&asked.check.name)
                {
                    search.record(&configuration, known[first], None);
                }
            }
        }
    }
    // A failure the checks above did not take, such as one in a witness
    // search's own evaluation, still stops the answer (#320).
    if let Some(message) = universe.take_fault() {
        stop.get_or_insert(StopReason::Evaluation { message });
    }
    let complete = stop.is_none();
    let scope = match (escaped, complete) {
        (Some(depth), _) => Outcome::Violated { depth },
        (None, true) if !initial => Outcome::Empty,
        (None, true) => Outcome::Holds,
        (None, false) => Outcome::Unknown,
    };
    let complete = complete && escaped.is_none();
    // A check whose formula failed before it found a witness has no
    // verdict (#320): it reports the error instead.
    let errors: BTreeMap<String, String> = model
        .checks
        .iter()
        .map(|check| &check.name)
        .chain(model.transitions.iter().map(|check| &check.name))
        .zip(found.iter().chain(&transition_found))
        .zip(&failed)
        .filter_map(|((name, found), failed)| match (found, failed) {
            (None, Some((_, message))) => Some((name.clone(), message.clone())),
            _ => None,
        })
        .collect();
    let unjudged: BTreeSet<String> = (asked.iter())
        .filter(|asked| asked.pairs_left.is_none())
        .map(|asked| asked.check.name.clone())
        .collect();
    let names = atom_names(model);
    let trapped = (asked.iter())
        .filter_map(|asked| {
            let trapped = Trapped::new(&asked.trapped, |number| {
                let bound = asked.binding(universe, number);
                (asked.check.params.iter())
                    .map(|(name, _)| (name.clone(), atom_data(model, &names, &bound[name])))
                    .collect()
            })?;
            Some((asked.check.name.clone(), trapped))
        })
        .collect();
    let verdicts = model
        .checks
        .iter()
        .zip(found)
        .map(|(check, found): (&Check, Option<usize>)| Verdict {
            check: check.name.clone(),
            outcome: match (check.kind, found, complete) {
                (_, None, _) if errors.contains_key(&check.name) => Outcome::Unknown,
                (_, None, true) if !initial => Outcome::Empty,
                (_, None, _) if unjudged.contains(&check.name) => Outcome::Unknown,
                (
                    CheckKind::Invariant | CheckKind::Deadlock | CheckKind::AlwaysReachable,
                    Some(depth),
                    _,
                ) => Outcome::Violated { depth },
                (CheckKind::Reachable, Some(depth), _) => Outcome::Reachable { depth },
                (_, None, false) => Outcome::Unknown,
                // The states of the last level within `steps` are not
                // examined for enabled steps.
                (CheckKind::Deadlock | CheckKind::AlwaysReachable, None, true)
                    if steps.is_some() =>
                {
                    Outcome::Unknown
                }
                (
                    CheckKind::Invariant | CheckKind::Deadlock | CheckKind::AlwaysReachable,
                    None,
                    true,
                ) => Outcome::Holds,
                (CheckKind::Reachable, None, true) => Outcome::Unreachable,
            },
        })
        .chain(
            model
                .transitions
                .iter()
                .zip(transition_found)
                .map(|(check, found)| Verdict {
                    check: check.name.clone(),
                    outcome: match (found, complete) {
                        (Some(depth), _) => Outcome::Violated { depth },
                        (None, _) if errors.contains_key(&check.name) => Outcome::Unknown,
                        (None, false) => Outcome::Unknown,
                        (None, true) if !initial => Outcome::Empty,
                        (None, true) => Outcome::Holds,
                    },
                }),
        )
        .collect();
    Report {
        verdicts,
        declarations: match (broken, complete) {
            (Some(depth), _) => Outcome::Violated { depth },
            (None, true) if !initial => Outcome::Empty,
            (None, true) => Outcome::Holds,
            (None, false) => Outcome::Unknown,
        },
        scope,
        stop,
        enabled: model
            .actions
            .iter()
            .zip(enabled)
            .map(|(action, enabled)| {
                (
                    action.name.clone(),
                    (enabled || (complete && initial)).then_some(enabled),
                )
            })
            .collect(),
        errors,
        trapped,
        unjudged,
    }
}

/// A value in portable form, for drivers of implementations (plan 0102):
/// an atom by name (`User0`, an enum member such as `JPY`, `true`), an
/// integer, or a record with its fields in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Data {
    Atom(String),
    Int(i64),
    Record(String, Vec<(String, Data)>),
    Sequence(Vec<Data>),
    Variant(String, Option<Box<Data>>),
}

/// The relations' values of a configuration or a state, opaque outside.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Snapshot(Vec<Value>);

/// Where an action instance leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// A state within the multiplicities and the integer scope.
    State(Snapshot),
    /// A state that breaks a var's multiplicity (the Declarations check).
    Broken(Snapshot),
    /// A state with an integer outside the scope (the Scope check).
    Outside(Snapshot),
}

/// Why a var of a stepped-to state is not a valid state of the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaultKind {
    /// An integer, possibly inside a stored value, leaves the integer scope.
    OutsideScope,
    /// The var holds a number of values its multiplicity forbids.
    Multiplicity(Mult),
    /// A value of the named type breaks the type's `where` constraint.
    Domain(String),
}

/// A var of a state that breaks the scope or its declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub var: String,
    pub kind: FaultKind,
}

/// One action instance from a state: its arguments in parameter order, and
/// the next state when the guards hold.
#[derive(Clone, Debug)]
pub struct Step {
    pub action: String,
    pub args: Vec<(String, Data)>,
    pub next: Option<Next>,
    /// The values of the action's result (#395), when it has one and the
    /// guards hold.
    pub result: Option<Vec<Data>>,
}

/// The reference semantics as a machine to drive step by step: the
/// conformance check replays an implementation along it (plan 0102).
pub struct Machine<'a> {
    runtime: Runtime<'a>,
    static_choices: Vec<Candidates<'a>>,
    var_choices: Vec<Candidates<'a>>,
    static_definitions: Definitions<'a>,
    var_definitions: Definitions<'a>,
}

/// Reference evaluation for supplied snapshots and commands.
pub struct Runtime<'a> {
    model: &'a Model,
    universe: Universe<'a>,
    statics: Vec<&'a idealis_syntax::Relation>,
    vars: Vec<&'a idealis_syntax::Relation>,
    names: BTreeMap<u16, String>,
}

impl<'a> std::ops::Deref for Machine<'a> {
    type Target = Runtime<'a>;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl<'a> Machine<'a> {
    pub fn new(model: &'a Model) -> Result<Self, String> {
        Self::build(model, true)
    }

    pub fn configuration_data(&self, configuration: &Snapshot) -> RelationData {
        self.runtime.configuration_data(configuration)
    }

    pub fn state_data(&self, state: &Snapshot) -> RelationData {
        self.runtime.state_data(state)
    }

    /// The evaluation error of the configurations, initial states, steps or
    /// checks computed since the last call (#320), such as a `choose` from
    /// an empty set. Their results are not the model's once it is `Some`.
    pub fn evaluation_error(&self) -> Option<String> {
        self.runtime.evaluation_error()
    }

    pub fn violated_invariant(&self, configuration: &Snapshot, state: &Snapshot) -> Option<&str> {
        self.runtime.violated_invariant(configuration, state)
    }

    pub fn violated_transition(
        &self,
        configuration: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
    ) -> Option<&str> {
        self.runtime
            .violated_transition(configuration, before, after)
    }

    fn for_search(model: &'a Model) -> Result<Self, String> {
        Self::build(model, false)
    }

    fn build(model: &'a Model, collect_initial: bool) -> Result<Self, String> {
        let runtime = Runtime::new(model);
        check_enumerable(model, &runtime.universe, collect_initial)?;
        let fixed = crate::initial::fixed_initial_values(model);
        let define = |relations: &[&'a idealis_syntax::Relation], variables| {
            Definitions::new(&runtime.universe, model, relations, variables, true)
        };
        let static_definitions = define(&runtime.statics, false);
        let var_definitions = define(&runtime.vars, true);
        let choices = |relations: &[&'a idealis_syntax::Relation],
                       definitions: &Definitions<'a>| {
            relations
                .iter()
                .map(|r| {
                    if let Some(defined) = definitions.candidate(&r.name) {
                        return defined;
                    }
                    runtime
                        .universe
                        .candidates(
                            &r.shape,
                            fixed.get(r.name.as_str()).map(|value| value.as_ref()),
                            true,
                        )
                        .expect("enumerable")
                })
                .collect::<Vec<_>>()
        };
        let static_choices = choices(&runtime.statics, &static_definitions);
        let var_choices = choices(&runtime.vars, &var_definitions);
        Ok(Self {
            runtime,
            static_choices,
            var_choices,
            static_definitions,
            var_definitions,
        })
    }
    /// Every configuration that satisfies the facts, one at a time.
    pub fn configurations(&self) -> impl Iterator<Item = Snapshot> + '_ {
        candidate_indices(&self.static_choices).filter_map(move |indices| {
            let values = candidate_values(&self.universe, &self.static_choices, indices);
            self.accept_configuration(self.define_configuration(values)?)
        })
    }

    /// A candidate with the values its definitions give (#389), unless they
    /// give none.
    fn define_configuration(&self, mut values: Vec<Value>) -> Option<Snapshot> {
        let mut relations = self.relations(&values, &[]);
        self.static_definitions
            .compute(&self.universe, &mut relations, &mut values)
            .then_some(Snapshot(values))
    }

    fn define_initial(&self, configuration: &Snapshot, mut values: Vec<Value>) -> Option<Snapshot> {
        let mut relations = self.relations(&configuration.0, &values);
        self.var_definitions
            .compute(&self.universe, &mut relations, &mut values)
            .then_some(Snapshot(values))
    }

    /// The initial states of a configuration.
    pub fn initial(&self, configuration: &Snapshot) -> Vec<Snapshot> {
        candidate_indices(&self.var_choices)
            .filter_map(|indices| {
                let values = candidate_values(&self.universe, &self.var_choices, indices);
                self.accept_initial(configuration, self.define_initial(configuration, values)?)
            })
            .collect()
    }
    /// Select one configuration by its relation values and verify its facts.
    /// This does not traverse the product of all possible configurations.
    pub fn match_configuration(
        &self,
        matches: impl FnMut(&str, Vec<Vec<Data>>) -> bool,
    ) -> Option<Snapshot> {
        let configuration = self.match_snapshot(
            &self.statics,
            &self.static_choices,
            &self.static_definitions,
            |values| self.define_configuration(values),
            matches,
        )?;
        self.accept_configuration(configuration)
    }

    /// Select one supplied initial state and check its initial predicates.
    pub fn match_initial(
        &self,
        configuration: &Snapshot,
        matches: impl FnMut(&str, Vec<Vec<Data>>) -> bool,
    ) -> Option<Snapshot> {
        let state = self.match_snapshot(
            &self.vars,
            &self.var_choices,
            &self.var_definitions,
            |values| self.define_initial(configuration, values),
            matches,
        )?;
        self.accept_initial(configuration, state)
    }

    fn match_snapshot(
        &self,
        relations: &[&idealis_syntax::Relation],
        choices: &[Candidates<'_>],
        definitions: &Definitions<'_>,
        define: impl FnOnce(Vec<Value>) -> Option<Snapshot>,
        mut matches: impl FnMut(&str, Vec<Vec<Data>>) -> bool,
    ) -> Option<Snapshot> {
        let mut supplied = |relation: &idealis_syntax::Relation, value: &Value| {
            let tuples = value
                .iter()
                .map(|tuple| tuple.iter().map(|atom| self.data(atom)).collect())
                .collect();
            matches(&relation.name, tuples)
        };
        // A defined relation is compared once the others give its value.
        let defined: Vec<bool> = relations
            .iter()
            .map(|relation| definitions.defines(&relation.name))
            .collect();
        let values = relations
            .iter()
            .zip(choices)
            .zip(&defined)
            .map(|((relation, candidates), defined)| {
                (0..candidates.len())
                    .map(|index| candidates.at(index, &self.universe))
                    .find(|value| *defined || supplied(relation, value))
            })
            .collect::<Option<Vec<_>>>()?;
        let snapshot = define(values)?;
        (relations.iter().zip(&snapshot.0).zip(defined))
            .all(|((relation, value), defined)| !defined || supplied(relation, value))
            .then_some(snapshot)
    }

    /// Check transition properties with the identity and arguments of an accepted step.
    pub fn violated_action_transition(
        &self,
        configuration: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
        action: &str,
        matches: impl FnMut(&str, Data) -> bool,
    ) -> Option<&str> {
        if self
            .model
            .transitions
            .iter()
            .all(|check| check.actions.is_empty())
        {
            return self.violated_transition(configuration, before, after);
        }
        let (_, bound) = self.bind_action(action, matches)?;
        self.violated_transition_for(configuration, before, after, Some(action), &bound, |_| true)
    }

    /// Every action instance from a state, in declaration and argument
    /// order. A parameter with a domain ranges over its members in this
    /// state (#321).
    pub fn steps(&self, configuration: &Snapshot, state: &Snapshot) -> Vec<Step> {
        let relations = self.relations(&configuration.0, &state.0);
        let mut steps = Vec::new();
        for action in &self.model.actions {
            let calls: Vec<_> = match domain_bindings(&self.universe, action, &relations) {
                Some(bound) => bound.collect(),
                None => bindings(&self.universe, &action.params).collect(),
            };
            for bound in calls {
                let scene = Scene {
                    relations: &relations,
                    after: None,
                    bound: &bound,
                    carried: None,
                };
                let args = action
                    .params
                    .iter()
                    .map(|(param, _)| (param.clone(), self.data(&bound[param])))
                    .collect();
                let next = self.next(action, &scene, state);
                let result = match (&next, &action.result) {
                    (Some(next), Some(result)) => {
                        let (Next::State(after) | Next::Broken(after) | Next::Outside(after)) =
                            next;
                        let after = self.relations(&configuration.0, &after.0);
                        let scene = Scene {
                            after: Some(&after),
                            ..scene
                        };
                        Some(
                            self.universe
                                .expression(&result.value, &scene)
                                .iter()
                                .map(|tuple| self.data(&tuple[0]))
                                .collect(),
                        )
                    }
                    _ => None,
                };
                steps.push(Step {
                    action: action.name.clone(),
                    args,
                    next,
                    result,
                });
            }
        }
        steps
    }
    /// Enumerate named argument bindings within the remaining grounding budget.
    pub fn action_arguments(
        &self,
        action: &idealis_syntax::Action,
        limit: usize,
    ) -> Option<Vec<Vec<(String, Data)>>> {
        named_bindings(&self.universe, &self.names, &action.params, limit)
    }
    /// Resolve just the supplied action and arguments. Unlike `steps`,
    /// this does not enumerate the product of action bindings. The outer
    /// option matches the request; the inner option indicates guard acceptance.
    pub fn match_step(
        &self,
        configuration: &Snapshot,
        state: &Snapshot,
        name: &str,
        matches: impl FnMut(&str, Data) -> bool,
    ) -> Option<Option<Next>> {
        let (action, bound) = self.bind_action(name, matches)?;
        let relations = self.relations(&configuration.0, &state.0);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &bound,
            carried: None,
        };
        Some(self.next(action, &scene, state))
    }

    fn bind_action(
        &self,
        name: &str,
        mut matches: impl FnMut(&str, Data) -> bool,
    ) -> Option<(&idealis_syntax::Action, BTreeMap<String, Atom>)> {
        let action = self
            .model
            .actions
            .iter()
            .find(|action| action.name == name)?;
        if self.universe.argument_count(&action.params) == Some(0) {
            return None;
        }
        let mut bound = BTreeMap::new();
        for (param, sort) in &action.params {
            let atom = self
                .universe
                .atoms(sort)
                .iter()
                .find(|atom| matches(param, self.data(atom)))?;
            bound.insert(param.clone(), atom.clone());
        }
        Some((action, bound))
    }
}

impl<'a> Runtime<'a> {
    pub fn new(model: &'a Model) -> Self {
        Self {
            model,
            universe: Universe::new(model),
            statics: model.relations.iter().filter(|r| !r.var).collect(),
            vars: model.vars().collect(),
            names: atom_names(model),
        }
    }

    fn accept_configuration(&self, configuration: Snapshot) -> Option<Snapshot> {
        let relations = self.relations(&configuration.0, &[]);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &BTreeMap::new(),
            carried: None,
        };
        self.model
            .facts
            .iter()
            .all(|fact| self.universe.formula(fact, &scene))
            .then_some(configuration)
    }

    fn accept_initial(&self, configuration: &Snapshot, state: Snapshot) -> Option<Snapshot> {
        let relations = self.relations(&configuration.0, &state.0);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &BTreeMap::new(),
            carried: None,
        };
        self.model
            .init
            .iter()
            .all(|formula| self.universe.formula(formula, &scene))
            .then_some(state)
    }

    /// The first false invariant of a given valid state.
    pub fn violated_invariant(&self, configuration: &Snapshot, state: &Snapshot) -> Option<&str> {
        self.violated_invariant_among(configuration, state, |_| true)
    }

    /// The first false invariant among those `among` keeps by name.
    pub fn violated_invariant_among(
        &self,
        configuration: &Snapshot,
        state: &Snapshot,
        among: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        let relations = self.relations(&configuration.0, &state.0);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &BTreeMap::new(),
            carried: None,
        };
        self.model
            .checks
            .iter()
            .find(|check| {
                check.kind == CheckKind::Invariant
                    && among(&check.name)
                    && !self.universe.formula(&check.formula, &scene)
            })
            .map(|check| check.name.as_str())
    }

    /// The first deadlock property a state violates: none when some
    /// action's guards hold for some arguments, else the first whose
    /// `unless` condition is false (issue #272). Each argument binding
    /// tried costs one unit of `work`; running out is an error, because
    /// the untried bindings may enable an action.
    pub fn violated_deadlock(
        &self,
        configuration: &Snapshot,
        state: &Snapshot,
        mut work: u64,
    ) -> Result<Option<&str>, String> {
        let relations = self.relations(&configuration.0, &state.0);
        let none = BTreeMap::new();
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &none,
            carried: None,
        };
        for action in &self.model.actions {
            let plan = GuardPlan::new(action);
            if !plan.before_binding(&self.universe, &scene) {
                continue;
            }
            for bound in bindings(&self.universe, &action.params) {
                work = work
                    .checked_sub(1)
                    .ok_or("deadlock verification work budget exhausted")?;
                let scene = Scene {
                    bound: &bound,
                    ..scene
                };
                if plan.after_binding(&self.universe, &scene) {
                    return Ok(None);
                }
            }
        }
        Ok(self
            .model
            .checks
            .iter()
            .find(|check| {
                check.kind == CheckKind::Deadlock && !self.universe.formula(&check.formula, &scene)
            })
            .map(|check| check.name.as_str()))
    }

    /// Whether a valid state is a counterexample of an `always reachable`
    /// check (#441): for some values of its parameters (#443), its `unless`
    /// does not hold there, and no path of zero or more steps leads to a state
    /// where its condition does. Each binding tried, of the check or of a
    /// behavior, costs one unit of `work`. Running out is an error, and so is
    /// finding no such path past a step out of the scope or an update that
    /// breaks a declaration: what follows it is not known. A formula that
    /// fails and leaves no other answer is an `evaluation_error`.
    pub fn is_trapped(
        &self,
        configuration: &Snapshot,
        state: &Snapshot,
        check: &str,
        mut work: u64,
    ) -> Result<bool, String> {
        let check = self
            .model
            .checks
            .iter()
            .find(|known| known.name == check && known.kind == CheckKind::AlwaysReachable)
            .ok_or_else(|| format!("no always reachable property named {check}"))?;
        let mut spend = |units: usize| {
            work = work
                .checked_sub(units as u64)
                .ok_or("always reachable verification work budget exhausted")?;
            Ok::<_, String>(())
        };
        let universe = &self.universe;
        // Whether a condition holds for the values of the parameters, or
        // fails there, which leaves it open.
        let mut fault = None;
        let mut may_hold = |condition: &Formula, indices: &[usize], relations: &_| {
            let bound = bind_values(universe, &check.params, indices.to_vec());
            let scene = Scene {
                relations,
                after: None,
                bound: &bound,
                carried: None,
            };
            let holds = universe.formula(condition, &scene);
            let failed = universe.take_fault();
            let may = holds || failed.is_some();
            if let Some(message) = failed {
                fault.get_or_insert(message);
            }
            may
        };
        spend(universe.argument_count(&check.params).unwrap_or(usize::MAX))?;
        // The values without a path so far.
        let relations = self.relations(&configuration.0, &state.0);
        let mut lacking: Vec<Vec<usize>> = binding_indices(universe, &check.params)
            .filter(|values| {
                !(check.unless.as_ref()).is_some_and(|unless| may_hold(unless, values, &relations))
            })
            .collect();
        let mut seen = BTreeSet::from([state.clone()]);
        let mut pending = vec![state.clone()];
        let mut left = false;
        while let Some(state) = pending.pop() {
            let relations = self.relations(&configuration.0, &state.0);
            spend(lacking.len())?;
            lacking.retain(|values| !may_hold(&check.formula, values, &relations));
            if lacking.is_empty() {
                break;
            }
            let scene = Scene {
                relations: &relations,
                after: None,
                bound: &BTreeMap::new(),
                carried: None,
            };
            for action in &self.model.actions {
                let plan = GuardPlan::new(action);
                if !plan.before_binding(universe, &scene) {
                    continue;
                }
                let calls: Box<dyn Iterator<Item = _>> =
                    match domain_bindings(universe, action, &relations) {
                        Some(bound) => Box::new(bound),
                        None => Box::new(bindings(universe, &action.params)),
                    };
                for bound in calls {
                    spend(1)?;
                    let scene = Scene {
                        bound: &bound,
                        ..scene
                    };
                    if !plan.after_binding(universe, &scene) {
                        continue;
                    }
                    match self.advance(action, &scene, &state) {
                        Next::State(next) => {
                            if seen.insert(next.clone()) {
                                pending.push(next);
                            }
                        }
                        Next::Outside(_) | Next::Broken(_) => left = true,
                    }
                }
            }
            // A step that fails to evaluate leaves the rest unknown.
            if universe.fault.borrow().is_some() {
                return Ok(false);
            }
        }
        if lacking.is_empty() {
            if let Some(message) = fault {
                universe.fail(message);
            }
            return Ok(false);
        }
        if left {
            return Err(format!(
                "a path from the state leaves the scope or breaks a declaration, so {} may hold beyond it",
                check.name
            ));
        }
        Ok(true)
    }

    /// The first false unscoped property of an accepted, well-formed step.
    pub fn violated_transition(
        &self,
        configuration: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
    ) -> Option<&str> {
        self.violated_transition_for(configuration, before, after, None, &BTreeMap::new(), |_| {
            true
        })
    }

    fn violated_transition_for(
        &self,
        configuration: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
        action: Option<&str>,
        bound: &BTreeMap<String, Atom>,
        among: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        if self.model.transitions.is_empty() {
            return None;
        }
        let old = self.relations(&configuration.0, &before.0);
        let new = self.relations(&configuration.0, &after.0);
        let scene = Scene {
            relations: &old,
            after: Some(&new),
            bound,
            carried: None,
        };
        self.model
            .transitions
            .iter()
            .find(|check| {
                let formula = match action {
                    Some(action) => check.formula_on(action),
                    None => (check.actions.is_empty()).then(|| &check.formulas[0]),
                };
                formula.is_some_and(|formula| {
                    among(&check.name) && !self.universe.formula(formula, &scene)
                })
            })
            .map(|check| check.name.as_str())
    }

    fn next(
        &self,
        action: &idealis_syntax::Action,
        scene: &Scene<'_>,
        state: &Snapshot,
    ) -> Option<Next> {
        if !action
            .guards
            .iter()
            .all(|guard| self.universe.formula(guard, scene))
        {
            return None;
        }
        Some(self.advance(action, scene, state))
    }

    fn advance(
        &self,
        action: &idealis_syntax::Action,
        scene: &Scene<'_>,
        state: &Snapshot,
    ) -> Next {
        let mut next = state.0.clone();
        let (mut valid, mut inside) = (true, true);
        for (var, value) in &action.assignments {
            let position = self
                .vars
                .iter()
                .position(|r| &r.name == var)
                .expect("checked var");
            let value = self.universe.expression(value, scene);
            inside &= self.universe.in_scope(&self.vars[position].shape, &value);
            valid &= self
                .universe
                .admits_update(&self.vars[position].shape, &value);
            next[position] = value;
        }
        match (inside, valid) {
            (false, _) => Next::Outside(Snapshot(next)),
            (true, false) => Next::Broken(Snapshot(next)),
            (true, true) => Next::State(Snapshot(next)),
        }
    }

    /// The vars of a state that leave the integer scope or break their
    /// declaration, in declaration order: how a `Next::Outside` or
    /// `Next::Broken` successor differs from a valid state.
    /// See [`Machine::evaluation_error`].
    pub fn evaluation_error(&self) -> Option<String> {
        self.universe.take_fault()
    }

    pub fn faults(&self, state: &Snapshot) -> Vec<Fault> {
        self.vars
            .iter()
            .zip(&state.0)
            .filter_map(|(relation, value)| {
                let shape = &relation.shape;
                let kind = if !self.universe.in_scope(shape, value) {
                    FaultKind::OutsideScope
                } else if !self.universe.admits(shape, value) {
                    FaultKind::Multiplicity(match shape {
                        Shape::Unary { mult, .. } | Shape::Binary { mult, .. } => *mult,
                    })
                } else if (self.model.has_refinements() || self.model.reaches_range(shape))
                    && !self.universe.in_domain(shape, value)
                {
                    FaultKind::Domain(match shape {
                        Shape::Unary { sig, .. } => sig.clone(),
                        Shape::Binary { from, .. }
                            if value
                                .iter()
                                .any(|tuple| !self.universe.contains(from, &tuple[0])) =>
                        {
                            from.clone()
                        }
                        Shape::Binary { to, .. } => to.clone(),
                    })
                } else {
                    return None;
                };
                Some(Fault {
                    var: relation.name.clone(),
                    kind,
                })
            })
            .collect()
    }

    /// The static relations' values, by name, as sets of tuples.
    pub fn configuration_data(&self, configuration: &Snapshot) -> RelationData {
        self.describe(&self.statics, &configuration.0)
    }
    /// The vars' values, by name, as sets of tuples.
    pub fn state_data(&self, state: &Snapshot) -> RelationData {
        self.describe(&self.vars, &state.0)
    }
    /// Evaluate named derivations at an accepted snapshot.
    pub fn derived_data(
        &self,
        configuration: &Snapshot,
        state: &Snapshot,
        names: &[String],
    ) -> Result<RelationData, String> {
        if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
            return Err("derive names must be distinct".into());
        }
        let relations = self.relations(&configuration.0, &state.0);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound: &BTreeMap::new(),
            carried: None,
        };
        names
            .iter()
            .map(|name| {
                let (_, expression) = self
                    .model
                    .derivations
                    .iter()
                    .find(|(derived, _)| derived == name)
                    .ok_or_else(|| format!("unknown derivation {name}"))?;
                Ok((
                    name.clone(),
                    self.describe_value(&self.universe.expression(expression, &scene)),
                ))
            })
            .collect()
    }
    fn describe(&self, relations: &[&idealis_syntax::Relation], values: &[Value]) -> RelationData {
        relations
            .iter()
            .zip(values)
            .map(|(relation, value)| self.describe_relation(relation, value))
            .collect()
    }
    fn describe_relation(
        &self,
        relation: &idealis_syntax::Relation,
        value: &Value,
    ) -> (String, Vec<Vec<Data>>) {
        (relation.name.clone(), self.describe_value(value))
    }
    fn describe_value(&self, value: &Value) -> Vec<Vec<Data>> {
        value
            .iter()
            .map(|tuple| tuple.iter().map(|atom| self.data(atom)).collect())
            .collect()
    }
    fn data(&self, atom: &Atom) -> Data {
        atom_data(self.model, &self.names, atom)
    }
    fn relations(&self, configuration: &[Value], state: &[Value]) -> BTreeMap<&'a str, Value> {
        self.statics
            .iter()
            .zip(configuration)
            .chain(self.vars.iter().zip(state))
            .map(|(r, value)| (r.name.as_str(), value.clone()))
            .collect()
    }
}

/// One candidate for a generated input decoder, independent of the search scope.
pub struct DataBoundary {
    pub sort: String,
    pub input: Data,
    pub valid: bool,
}

/// Probe just below, at and just above each written comparison's boundary.
/// A valid value from the finite domain provides the other fields.
pub fn data_boundaries(model: &Model) -> Vec<DataBoundary> {
    let universe = Universe::new(model);
    let names = atom_names(model);
    let mut cases = Vec::new();
    for record in model.records.iter().filter(|r| !r.refinements.is_empty()) {
        let seeds = universe.atoms(&record.name);
        for clause in &record.refinements {
            for (vary, bound) in [(&clause.left, &clause.right), (&clause.right, &clause.left)] {
                let idealis_syntax::RefinementOperand::Field(path) = vary else {
                    continue;
                };
                let candidates = |seed: &Atom| {
                    let pivot = match bound {
                        idealis_syntax::RefinementOperand::Literal(n) => *n,
                        idealis_syntax::RefinementOperand::Field(path) => {
                            universe.refinement_field(seed, path)
                        }
                    };
                    let mut probes = Vec::new();
                    for delta in [-1i64, 0, 1] {
                        let Some(n) = pivot.checked_add(delta) else {
                            continue;
                        };
                        if n.unsigned_abs() > 9_007_199_254_740_991 {
                            continue;
                        }
                        let mut candidate = seed.clone();
                        let mut value = &mut candidate;
                        for field in path {
                            let Atom::Record(record, fields) = value else {
                                unreachable!("checked field path")
                            };
                            let index = model.records[usize::from(*record)]
                                .field_index(field)
                                .unwrap();
                            value = &mut fields[index];
                        }
                        *value = Atom::Int(n);
                        let valid = universe.valid_data(&candidate);
                        probes.push((candidate, valid));
                    }
                    probes
                };
                // Fixed boundary predicates need just one seed. For dependent
                // bounds try the first few values to avoid a non-discriminating
                // example (for example, a condition already implied by Nat).
                for seed in seeds.iter().take(20).skip(1).chain(seeds.first()) {
                    let probes = candidates(seed);
                    if probes.iter().any(|(_, valid)| *valid)
                        && probes.iter().any(|(_, valid)| !*valid)
                    {
                        cases.extend(probes.into_iter().map(|(atom, valid)| DataBoundary {
                            sort: record.name.clone(),
                            input: atom_data(model, &names, &atom),
                            valid,
                        }));
                        break;
                    }
                }
            }
        }
    }
    cases
}

fn atom_names(model: &Model) -> BTreeMap<u16, String> {
    // Atom ids follow Universe::new: signatures, then enum members.
    let mut names = BTreeMap::new();
    let mut next = 0u16;
    for sig in &model.sigs {
        for name in model.sig_atom_names(sig) {
            names.insert(next, name);
            next += 1;
        }
    }
    for (_, members) in &model.enums {
        for member in members {
            names.insert(next, member.clone());
            next += 1;
        }
    }
    names
}

fn atom_data(model: &Model, names: &BTreeMap<u16, String>, atom: &Atom) -> Data {
    match atom {
        Atom::Id(id) => Data::Atom(names[id].clone()),
        Atom::Int(value) => Data::Int(*value),
        Atom::Sequence(items) => Data::Sequence(
            items
                .iter()
                .map(|item| atom_data(model, names, item))
                .collect(),
        ),
        Atom::Variant(tag, value) => Data::Variant(
            tag.clone(),
            value.as_ref().map(|v| Box::new(atom_data(model, names, v))),
        ),
        Atom::Record(position, fields) => {
            let record = &model.records[*position as usize];
            Data::Record(
                record.name.clone(),
                record
                    .fields
                    .iter()
                    .zip(fields.iter())
                    .map(|((field, _), value)| (field.clone(), atom_data(model, names, value)))
                    .collect(),
            )
        }
    }
}
