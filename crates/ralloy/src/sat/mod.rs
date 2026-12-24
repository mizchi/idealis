//! SAT backend for the relational core (plan 0085): bounded relational
//! logic translated to an and-inverter graph, Tseitin-encoded and solved by
//! the in-crate CDCL solver. Hierarchies and integer expressions are left to
//! the enumerator.
pub(crate) mod cdcl;
pub(crate) mod circuit;

use crate::eval::Budget;
use crate::syntax::{
    Binary, Declaration, Expr, Module, Mult, Parent, Quantifier, Signature, Unary,
};
use crate::{Analysis, Command, Instance, Kind, Stats, Status};
use circuit::{Circuit, FALSE, Gate, TRUE};
use std::collections::{BTreeMap, BTreeSet};

/// A relation: tuples of atom indices with the gate that holds them; absent
/// tuples are false.
#[derive(Clone)]
struct Relation {
    arity: usize,
    tuples: BTreeMap<Vec<u8>, Gate>,
}
impl Relation {
    fn new(arity: usize) -> Self {
        Self {
            arity,
            tuples: BTreeMap::new(),
        }
    }
    fn get(&self, tuple: &[u8]) -> Gate {
        self.tuples.get(tuple).copied().unwrap_or(FALSE)
    }
}
enum Value {
    Formula(Gate),
    Relation(Relation),
    /// Two's complement at the command's bitwidth (plan 0086).
    Integer(Vec<Gate>),
}
impl Value {
    fn formula(self) -> Gate {
        match self {
            Self::Formula(gate) => gate,
            _ => unreachable!("validated formula"),
        }
    }
    fn relation(self) -> Relation {
        match self {
            Self::Relation(relation) => relation,
            _ => unreachable!("validated relation"),
        }
    }
}

/// Whether the SAT backend covers one command: its body, the facts and the
/// predicates it may call; other commands do not matter (review of #102).
pub(crate) fn supported_for(module: &Module, body: &Expr) -> bool {
    fn plain(expression: &Expr, module: &Module) -> bool {
        match expression {
            Expr::Number(_) | Expr::Name(_) => true,
            Expr::Apply(name, arguments) => {
                (module.predicates.contains_key(name) || !matches!(name.as_str(), "div" | "rem"))
                    && arguments.iter().all(|argument| plain(argument, module))
            }
            Expr::Block(expressions) => expressions.iter().all(|e| plain(e, module)),
            Expr::Unary(_, child) => plain(child, module),
            Expr::Binary(_, left, right) => plain(left, module) && plain(right, module),
            Expr::Conditional(test, yes, no) => {
                [test, yes, no].into_iter().all(|part| plain(part, module))
            }
            Expr::Quantified(_, declarations, body) => {
                declarations.iter().all(|d| plain(&d.domain, module)) && plain(body, module)
            }
        }
    }
    plain(body, module)
        && module.facts.iter().all(|fact| plain(fact, module))
        && module.predicates.values().all(|predicate| {
            plain(&predicate.body, module)
                && predicate
                    .params
                    .iter()
                    .all(|param| plain(&param.domain, module))
        })
}

/// The enumerator's search width: the bits its field slots choose.
pub(crate) fn width(module: &Module, command: &Command) -> usize {
    module
        .fields
        .iter()
        .map(|field| field_width(module, command, field))
        .sum()
}

/// The tuples one field can hold in one state: its owner's bound times the
/// bounds of its columns.
fn field_width(module: &Module, command: &Command, field: &crate::syntax::Field) -> usize {
    let integers = if command.scope.integer_bitwidth == 0 {
        0
    } else {
        1usize << command.scope.integer_bitwidth
    };
    let maximum = |name: &str| match name {
        "Int" => integers,
        "String" => 0,
        // Every atom: the integers and the top-level signatures' bounds.
        "univ" => {
            integers
                + module
                    .signatures
                    .iter()
                    .zip(&command.scope.signatures)
                    .filter(|(signature, _)| signature.parent.is_none())
                    .map(|(_, scope)| scope.maximum)
                    .sum::<usize>()
        }
        name => command
            .scope
            .signatures
            .iter()
            .find(|scope| scope.name == name)
            .map_or(0, |scope| scope.maximum),
    };
    maximum(&field.owner)
        * field
            .columns
            .iter()
            .map(|column| maximum(column))
            .product::<usize>()
}

struct Translator<'a> {
    module: &'a Module,
    circuit: Circuit,
    budget: Budget,
    names: Vec<String>,
    signatures: BTreeMap<String, Relation>,
    /// Every field in each state of the trace; static fields share their
    /// gates, `var` fields have their own (plan 0090). One state for a
    /// static model.
    states: Vec<BTreeMap<String, Relation>>,
    /// The state being translated.
    time: usize,
    /// The lap of the loop the current state is in: 0 for the first visit,
    /// up to `laps`, which stands for every later lap (past operators).
    lap: usize,
    laps: usize,
    /// `loops[l]`: the last state is followed by state `l`.
    loops: Vec<Gate>,
    temporal: bool,
    universe: Relation,
    /// Each signature's bound and exactness in this command.
    scopes: BTreeMap<String, (usize, bool)>,
    /// Integer bitwidth; Int atoms are the first 2^bitwidth.
    bitwidth: usize,
    /// Whether the declarations break the symmetry of atoms (plan 0144a).
    symmetry: bool,
    /// Signatures whose total order is fixed to the chain of their atoms
    /// (plan 0183); breaking their symmetry again would contradict it.
    chained: BTreeSet<String>,
    /// The atoms of each top-level or placed signature that no signature
    /// placed inside it holds: any permutation of them maps solutions to
    /// solutions.
    unplaced: BTreeMap<String, Vec<u8>>,
}

/// How many atoms a signature holds in every instance: its exact scope, or
/// for an abstract signature the counts of its `extends` children. `None`
/// where that can differ, and for var and subset signatures.
///
/// Permuting the atoms of a top-level signature maps solutions to
/// solutions, so its children of a known count can hold its first atoms in
/// declaration order, and theirs the first of those, as the enumerator
/// places them. An enum's members are then constants.
fn exact_counts(module: &Module, command: &Command) -> Vec<Option<usize>> {
    let mut counts = vec![None; module.signatures.len()];
    // Children first.
    for &index in module.hierarchy.iter().rev() {
        let signature = &module.signatures[index];
        let scope = &command.scope.signatures[index];
        if signature.var || matches!(signature.parent, Some((Parent::In, _))) {
            continue;
        }
        let children: Vec<Option<usize>> = module
            .signatures
            .iter()
            .zip(&counts)
            .filter(|(child, _)| {
                child.parent.as_ref().is_some_and(|(kind, parent)| {
                    *kind == Parent::Extends && *parent == signature.name
                })
            })
            .map(|(_, count)| *count)
            .collect();
        counts[index] = if scope.exact {
            Some(scope.maximum)
        } else if signature.abstract_ && !children.is_empty() {
            children.into_iter().sum()
        } else {
            None
        };
    }
    counts
}

pub(crate) fn analyze(module: &Module, command: &Command, body: &Expr, max_work: u64) -> Analysis {
    // The field tuples of every state are charged before they are built,
    // so a large candidate space is unknown without being allocated
    // (review of #102).
    let steps = command.scope.steps.unwrap_or(1) as u64;
    let candidates: u64 = module
        .fields
        .iter()
        .map(|field| {
            let copies = if field.var { steps } else { 1 };
            (field_width(module, command, field) as u64).saturating_mul(copies)
        })
        .fold(0u64, u64::saturating_add);
    if candidates > max_work {
        return Analysis {
            command: command.clone(),
            status: Status::Unknown,
            instance: None,
            stats: Stats {
                work: max_work,
                ..Stats::default()
            },
        };
    }
    // A small problem is solved without breaking symmetry: building the
    // constraint costs more than it saves there (plan 0144). Only what this
    // slice does not decide is solved again with it, charged on top.
    let slice = PLAIN_SLICE.min(max_work);
    let mut result = Err(());
    let mut stats = Stats::default();
    if candidates < slice {
        let mut translator = Translator::new(module, command, slice);
        translator.budget.stats.work = candidates;
        result = translator.solve(command, body);
        stats = translator.budget.stats;
    }
    if result.is_err() && stats.work < max_work {
        // A command whose tuples alone use up the slice skips it.
        let start = stats.work.saturating_add(candidates);
        if start < max_work {
            let mut translator = Translator::new(module, command, max_work);
            translator.symmetry = true;
            translator.budget.stats.work = start;
            result = translator.solve(command, body);
            stats = translator.budget.stats;
        } else {
            stats.work = max_work;
        }
    }
    let status = match &result {
        Err(()) => Status::Unknown,
        Ok((status, _)) => *status,
    };
    let instance = result.ok().and_then(|(_, instance)| instance);
    stats.candidates = u64::from(instance.is_some());
    Analysis {
        command: command.clone(),
        status,
        instance,
        stats,
    }
}

/// Positions each lex-leader comparison looks at (plan 0144; Kodkod's
/// default length).
const SYMMETRY_LENGTH: usize = 20;

/// Work a command gets without symmetry breaking before it is solved again
/// with it (plan 0144a): about 30 times the most any command of the oracle
/// corpus takes.
const PLAIN_SLICE: u64 = 100_000;

fn constant(value: bool) -> Gate {
    if value { TRUE } else { FALSE }
}

impl<'a> Translator<'a> {
    /// The fields of total orders fixed to a chain, with the chain and
    /// whether the field is `next` (`first` otherwise). An order is fixed
    /// as Kodkod's SymmetryBreaker.breakTotalOrder bounds it: `first` to
    /// the least atom and `next` to the atoms in index order. Any instance
    /// becomes one with that chain by permuting the ordered signature's
    /// atoms, so only a static top-level signature with an exact scope and
    /// no signature inside it is fixed, owned by a `one sig` whose atom is
    /// known, and a second order over the same signature stays free
    /// (plan 0183).
    fn chains(&mut self) -> BTreeMap<String, (Vec<u8>, bool)> {
        let mut chains = BTreeMap::new();
        for (elem, first, next) in &self.module.total_orders {
            let module = self.module;
            let Some(signature) = module.signatures.iter().find(|s| s.name == *elem) else {
                continue;
            };
            let inside = module.signatures.iter().any(|other| {
                other
                    .parent
                    .as_ref()
                    .is_some_and(|(_, parent)| parent == elem)
            });
            let Some(owner) = module
                .fields
                .iter()
                .find(|field| field.name == *first)
                .map(|field| field.owner.as_str())
            else {
                continue;
            };
            let owned = |name: &str| {
                module
                    .fields
                    .iter()
                    .any(|field| field.name == name && field.owner == owner && !field.var)
            };
            let atoms = &self.signatures[elem.as_str()];
            let exact = self.scopes.get(elem.as_str()).is_some_and(|scope| scope.1)
                && atoms.tuples.values().all(|gate| *gate == TRUE);
            let known = {
                let owners = &self.signatures[owner];
                owners.tuples.len() == 1 && owners.tuples.values().all(|gate| *gate == TRUE)
            };
            if signature.parent.is_some()
                || signature.var
                || inside
                || !exact
                || !known
                || !owned(first)
                || !owned(next)
                || self.chained.contains(elem)
            {
                continue;
            }
            let chain: Vec<u8> = atoms.tuples.keys().map(|tuple| tuple[0]).collect();
            self.chained.insert(elem.clone());
            chains.insert(first.clone(), (chain.clone(), false));
            chains.insert(next.clone(), (chain, true));
        }
        chains
    }
    /// The atoms a field column (or owner) may hold: its signature, or every
    /// atom for a range of unrelated signatures (`A + B`) and a skolem
    /// relation over `univ`.
    fn column(&self, column: &str) -> Relation {
        match column {
            "univ" => {
                // Every atom some state may hold.
                let mut universe = self.universe.clone();
                for signature in &self.module.signatures {
                    if signature.var && signature.parent.is_none() {
                        for atom in self.signatures[&signature.name].tuples.keys() {
                            universe.tuples.insert(atom.clone(), TRUE);
                        }
                    }
                }
                universe
            }
            _ => self.signatures[column].clone(),
        }
    }
    /// The atoms a field column (or owner) holds in a state.
    fn column_at(&self, column: &str, state: usize) -> Relation {
        match column {
            "univ" => self.universe_at(state),
            _ => self.members(column, state),
        }
    }
    /// Whether a column's members can differ between states: a var
    /// signature, or `univ` beside a top-level var signature.
    fn varies(&self, column: &str) -> bool {
        self.module.signatures.iter().any(|signature| {
            signature.var
                && (signature.name == column || column == "univ" && signature.parent.is_none())
        })
    }
    /// Whether an atom is a member of a signature in some state.
    fn ever(&mut self, signature: &Signature, atom: &[u8]) -> Gate {
        if !signature.var {
            return self.signatures[&signature.name].get(atom);
        }
        let gates: Vec<Gate> = (0..self.states.len())
            .map(|state| self.states[state][&signature.name].get(atom))
            .collect();
        self.circuit.any(gates)
    }
    /// The members of a signature in a state: a var signature's of that
    /// state, any other's of every state.
    fn members(&self, signature: &str, state: usize) -> Relation {
        match self.states[state].get(signature) {
            Some(relation) => relation.clone(),
            None => self.signatures[signature].clone(),
        }
    }
    /// The atoms present in the current state: the static universe and the
    /// members of the top-level var signatures in this state.
    fn universe_now(&self) -> Relation {
        self.universe_at(self.time)
    }
    fn universe_at(&self, state: usize) -> Relation {
        let mut universe = self.universe.clone();
        for signature in &self.module.signatures {
            if signature.var && signature.parent.is_none() {
                for (atom, &gate) in &self.states[state][&signature.name].tuples {
                    universe.tuples.insert(atom.clone(), gate);
                }
            }
        }
        universe
    }
    fn new(module: &'a Module, command: &Command, max_work: u64) -> Self {
        let integers = if command.scope.integer_bitwidth == 0 {
            0
        } else {
            1i32 << command.scope.integer_bitwidth
        };
        let mut names: Vec<String> = (0..integers)
            .map(|integer| (integer - integers / 2).to_string())
            .collect();
        let mut circuit = Circuit::new();
        let mut universe = Relation::new(1);
        for atom in 0..names.len() {
            universe.tuples.insert(vec![atom as u8], TRUE);
        }
        let mut signatures = BTreeMap::new();
        let mut ints = Relation::new(1);
        ints.tuples = universe.tuples.clone();
        signatures.insert("Int".to_owned(), ints);
        signatures.insert("String".to_owned(), Relation::new(1));
        // Top-level signatures own blocks of atoms; the others are placed on
        // their parent's atoms, or choose among them (plan 0086).
        let counts = exact_counts(module, command);
        let mut unplaced: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for &index in &module.hierarchy {
            let signature = &module.signatures[index];
            let scope = &command.scope.signatures[index];
            let mut relation = Relation::new(1);
            match &signature.parent {
                None => {
                    let first = names.len() as u8;
                    for position in 0..counts[index].unwrap_or(scope.maximum) {
                        let atom = names.len() as u8;
                        names.push(format!("{}${position}", signature.name));
                        // A var signature's atoms are members state by
                        // state (`states`); here they are only candidates.
                        if signature.var {
                            relation.tuples.insert(vec![atom], TRUE);
                            continue;
                        }
                        let gate = match counts[index] {
                            Some(_) => TRUE,
                            None => circuit.input(),
                        };
                        relation.tuples.insert(vec![atom], gate);
                        universe.tuples.insert(vec![atom], gate);
                    }
                    let atoms = (first..names.len() as u8).collect();
                    unplaced.insert(signature.name.clone(), atoms);
                }
                Some((_, parent)) => match (counts[index], unplaced.get_mut(parent)) {
                    (Some(count), Some(rest)) if count <= rest.len() => {
                        let block: Vec<u8> = rest.drain(..count).collect();
                        for atom in &block {
                            relation.tuples.insert(vec![*atom], TRUE);
                        }
                        unplaced.insert(signature.name.clone(), block);
                    }
                    _ => {
                        let atoms: Vec<Vec<u8>> =
                            signatures[parent].tuples.keys().cloned().collect();
                        for atom in atoms {
                            let gate = if signature.var { TRUE } else { circuit.input() };
                            relation.tuples.insert(atom, gate);
                        }
                    }
                },
            }
            signatures.insert(signature.name.clone(), relation);
        }
        let mut translator = Self {
            module,
            circuit,
            budget: Budget {
                stats: Stats::default(),
                limit: max_work,
            },
            names,
            signatures,
            states: vec![BTreeMap::new(); command.scope.steps.unwrap_or(1)],
            time: 0,
            lap: 0,
            laps: 0,
            loops: Vec::new(),
            temporal: command.scope.steps.is_some(),
            universe,
            scopes: command
                .scope
                .signatures
                .iter()
                .map(|scope| (scope.name.clone(), (scope.maximum, scope.exact)))
                .collect(),
            bitwidth: command.scope.integer_bitwidth,
            symmetry: false,
            chained: BTreeSet::new(),
            unplaced,
        };
        // The members of each var signature in each state.
        for &index in &module.hierarchy {
            let signature = &module.signatures[index];
            if !signature.var {
                continue;
            }
            let atoms: Vec<Vec<u8>> = translator.signatures[&signature.name]
                .tuples
                .keys()
                .cloned()
                .collect();
            for state in 0..translator.states.len() {
                let mut relation = Relation::new(1);
                for atom in &atoms {
                    relation
                        .tuples
                        .insert(atom.clone(), translator.circuit.input());
                }
                translator.states[state].insert(signature.name.clone(), relation);
            }
        }
        let chains = translator.chains();
        for field in &module.fields {
            let owner = translator.column(&field.owner);
            let columns: Vec<Relation> = field
                .columns
                .iter()
                .map(|column| translator.column(column))
                .collect();
            let copies = if field.var {
                translator.states.len()
            } else {
                1
            };
            for copy in 0..copies {
                let mut relation = Relation::new(1 + columns.len());
                for owner_atom in owner.tuples.keys() {
                    let mut space: Vec<Vec<u8>> = vec![vec![]];
                    for column in &columns {
                        space = space
                            .into_iter()
                            .flat_map(|prefix| {
                                column.tuples.keys().map(move |atom| {
                                    let mut tuple = prefix.clone();
                                    tuple.push(atom[0]);
                                    tuple
                                })
                            })
                            .collect();
                    }
                    for tuple in space {
                        let gate = match chains.get(&field.name) {
                            // `first`: the chain's first atom.
                            Some((chain, false)) => constant(chain.first() == Some(&tuple[0])),
                            // `next`: each atom's successor in the chain.
                            Some((chain, true)) => constant(
                                chain
                                    .windows(2)
                                    .any(|pair| pair[0] == tuple[0] && pair[1] == tuple[1]),
                            ),
                            None => translator.circuit.input(),
                        };
                        let mut key = owner_atom.clone();
                        key.extend(&tuple);
                        relation.tuples.insert(key, gate);
                    }
                }
                if field.var {
                    translator.states[copy].insert(field.name.clone(), relation);
                } else {
                    for state in &mut translator.states {
                        state.insert(field.name.clone(), relation.clone());
                    }
                }
            }
        }
        translator.loops = if translator.temporal {
            (0..translator.states.len())
                .map(|_| translator.circuit.input())
                .collect()
        } else {
            vec![TRUE]
        };
        translator
    }

    /// Declarations: signature multiplicities, field typing and field
    /// multiplicities.
    fn declarations(&mut self) -> Result<Gate, ()> {
        let mut constraints = Vec::new();
        if self.symmetry {
            constraints.push(self.symmetry_breaking()?);
        }
        let states = self.states.len();
        for signature in &self.module.signatures {
            let parent = signature.parent.as_ref().map(|(_, parent)| parent.as_str());
            // A var signature's declaration holds in each state, and so does
            // being inside a var parent (Alloy 6.2.0's BoundsComputer).
            let copies = if signature.var || parent.is_some_and(|parent| self.varies(parent)) {
                states
            } else {
                1
            };
            for state in 0..copies {
                let relation = self.members(&signature.name, state);
                let members: Vec<Gate> = relation.tuples.values().copied().collect();
                let declared = state == 0 || signature.var;
                if declared {
                    constraints.push(match signature.mult {
                        Mult::One => self.circuit.exactly_one(&members),
                        Mult::Lone => self.circuit.at_most_one(&members),
                        Mult::Some => self.circuit.any(members.iter().copied()),
                        Mult::Set => TRUE,
                    });
                }
                let Some(parent) = parent else {
                    continue;
                };
                // Within the parent, at most the scope's bound, exactly it
                // when exact (plan 0086).
                let (maximum, exact) = self.scopes[&signature.name];
                if declared {
                    constraints.push(if exact && !signature.var {
                        self.circuit.exactly(&members, maximum)
                    } else {
                        self.circuit.at_most(&members, maximum)
                    });
                }
                let inside = self.members(parent, state);
                for (atom, &gate) in &relation.tuples {
                    let within = inside.get(atom);
                    constraints.push(self.circuit.implies(gate, within));
                }
            }
            // A var signature's scope bounds the atoms it ever holds, not
            // only those of each state. A top-level one has only that many.
            if signature.var && matches!(signature.parent, Some((Parent::Extends, _))) {
                let (maximum, _) = self.scopes[&signature.name];
                let atoms: Vec<Vec<u8>> = self.signatures[&signature.name]
                    .tuples
                    .keys()
                    .cloned()
                    .collect();
                if atoms.len() > maximum {
                    let ever: Vec<Gate> = atoms
                        .iter()
                        .map(|atom| self.ever(signature, atom))
                        .collect();
                    constraints.push(self.circuit.at_most(&ever, maximum));
                }
            }
        }
        // `extends` children of one parent are disjoint, and an abstract
        // parent with children has no atoms of its own. When one of them is
        // var, an atom is in at most one child over the whole trace, an
        // abstract parent is its children in each state, and an atom ever in
        // a var child is never in the rest of the parent (BoundsComputer).
        for parent in &self.module.signatures {
            let children: Vec<&Signature> = self
                .module
                .signatures
                .iter()
                .filter(|child| {
                    child.parent.as_ref().is_some_and(|(kind, name)| {
                        *kind == Parent::Extends && *name == parent.name
                    })
                })
                .collect();
            if children.is_empty() {
                continue;
            }
            let varying = children.iter().any(|child| child.var);
            let copies = if parent.var || varying { states } else { 1 };
            let atoms: Vec<Vec<u8>> = self.signatures[&parent.name]
                .tuples
                .keys()
                .cloned()
                .collect();
            for atom in &atoms {
                let ever: Vec<Gate> = children
                    .iter()
                    .map(|child| self.ever(child, atom))
                    .collect();
                constraints.push(self.circuit.at_most_one(&ever));
                let in_child = self.circuit.any(ever);
                for state in 0..copies {
                    let member = self.members(&parent.name, state).get(atom);
                    let now: Vec<Gate> = children
                        .iter()
                        .map(|child| self.members(&child.name, state).get(atom))
                        .collect();
                    let now = self.circuit.any(now);
                    if parent.abstract_ {
                        constraints.push(self.circuit.implies(member, now));
                    } else if varying {
                        let kept = self.circuit.and(member, in_child);
                        constraints.push(self.circuit.implies(kept, now));
                    }
                }
            }
        }
        // The lasso closes on exactly one state.
        let loops = self.loops.clone();
        constraints.push(self.circuit.exactly_one(&loops));
        // Field declarations hold in every state (plan 0090), with the
        // members of that state. A skolem relation stands for a quantifier
        // of the first state.
        let states = self.states.len();
        let fields: Vec<(usize, &crate::syntax::Field)> = (0..states)
            .flat_map(|state| self.module.fields.iter().map(move |field| (state, field)))
            .filter(|(state, field)| {
                *state == 0
                    || field.var
                    || field.skolem.is_none()
                        && (self.varies(&field.owner)
                            || field.columns.iter().any(|column| self.varies(column)))
            })
            .collect();
        for (state, field) in fields {
            let relation = self.states[state][&field.name].clone();
            let owner = self.column_at(&field.owner, state);
            let columns: Vec<Relation> = field
                .columns
                .iter()
                .map(|column| self.column_at(column, state))
                .collect();
            for (tuple, &gate) in &relation.tuples {
                self.budget.tick()?;
                let mut typed = owner.get(&tuple[..1]);
                for (column, atom) in columns.iter().zip(&tuple[1..]) {
                    typed = self.circuit.and(typed, column.get(&[*atom]));
                }
                constraints.push(self.circuit.implies(gate, typed));
            }
            for (owner_atom, &present) in &owner.tuples {
                let row: Vec<(&[u8], Gate)> = relation
                    .tuples
                    .iter()
                    .filter(|(tuple, _)| tuple[0] == owner_atom[0])
                    .map(|(tuple, gate)| (&tuple[1..], *gate))
                    .collect();
                let admitted = match field.arrow {
                    None => {
                        let gates: Vec<Gate> = row.iter().map(|(_, gate)| *gate).collect();
                        self.count(field.mult, &gates)
                    }
                    Some((left, right)) => {
                        let mut all = TRUE;
                        for (side, mult, column) in
                            [(0, right, &columns[0]), (1, left, &columns[1])]
                        {
                            for (atom, &member) in &column.tuples {
                                let gates: Vec<Gate> = row
                                    .iter()
                                    .filter(|(tuple, _)| tuple[side] == atom[0])
                                    .map(|(_, gate)| *gate)
                                    .collect();
                                let counted = self.count(mult, &gates);
                                let guarded = self.circuit.implies(member, counted);
                                all = self.circuit.and(all, guarded);
                            }
                        }
                        all
                    }
                };
                constraints.push(self.circuit.implies(present, admitted));
            }
        }
        Ok(self.circuit.all(constraints))
    }
    fn count(&mut self, mult: Mult, gates: &[Gate]) -> Gate {
        match mult {
            Mult::One => self.circuit.exactly_one(gates),
            Mult::Lone => self.circuit.at_most_one(gates),
            Mult::Some => self.circuit.any(gates.iter().copied()),
            Mult::Set => TRUE,
        }
    }

    fn solve(&mut self, command: &Command, body: &Expr) -> Result<(Status, Option<Instance>), ()> {
        self.laps = crate::syntax::laps(self.module, body);
        let declarations = self.declarations()?;
        let mut facts = declarations;
        for fact in &self.module.facts {
            let gate = self.expression(fact, &BTreeMap::new())?.formula();
            facts = self.circuit.and(facts, gate);
        }
        let property = self.expression(body, &BTreeMap::new())?.formula();
        let root = match command.kind {
            Kind::Run => self.circuit.and(facts, property),
            Kind::Check => self.circuit.and(facts, property ^ 1),
        };
        if let Some(model) = self.satisfy(root)? {
            let status = match command.kind {
                Kind::Run => Status::Instance,
                Kind::Check => Status::Counterexample,
            };
            return Ok((status, Some(self.instance(&model))));
        }
        if command.kind == Kind::Run {
            return Ok((Status::NoInstance, None));
        }
        let status = if self.satisfy(facts)?.is_some() {
            Status::NoCounterexample
        } else {
            Status::NoInstance
        };
        Ok((status, None))
    }
    /// Lex-leader symmetry breaking (plan 0144). Formulas see atoms only
    /// through signatures and fields, so swapping two atoms of one top-level
    /// signature that the same placed signatures hold maps solutions to
    /// solutions (`unplaced`). For each adjacent pair the
    /// variables, in one fixed order, are at most their image under the
    /// swap; the lex-least solution of every orbit stays. Each comparison
    /// stops after `SYMMETRY_LENGTH` positions, which only weakens it.
    fn symmetry_breaking(&mut self) -> Result<Gate, ()> {
        let mut relations: Vec<Relation> = self
            .module
            .signatures
            .iter()
            .map(|signature| self.signatures[&signature.name].clone())
            .collect();
        for (index, state) in self.states.iter().enumerate() {
            for field in &self.module.fields {
                if index == 0 || field.var {
                    relations.push(state[&field.name].clone());
                }
            }
            for signature in self.module.signatures.iter().filter(|s| s.var) {
                relations.push(state[&signature.name].clone());
            }
        }
        let blocks: Vec<Vec<u8>> = self
            .unplaced
            .iter()
            .filter(|(signature, _)| !self.chained.contains(*signature))
            .map(|(_, atoms)| atoms.clone())
            .collect();
        let mut constraints = Vec::new();
        for block in blocks {
            for pair in block.windows(2) {
                let (first, second) = (pair[0], pair[1]);
                let swap = |atom: u8| match atom {
                    atom if atom == first => second,
                    atom if atom == second => first,
                    atom => atom,
                };
                let mut positions = Vec::new();
                'relations: for relation in &relations {
                    for (tuple, &gate) in &relation.tuples {
                        self.budget.tick()?;
                        let image: Vec<u8> = tuple.iter().map(|atom| swap(*atom)).collect();
                        let other = relation.get(&image);
                        if image != *tuple && other != gate {
                            positions.push((gate, other));
                            if positions.len() == SYMMETRY_LENGTH {
                                break 'relations;
                            }
                        }
                    }
                }
                // Lex order: equal so far implies the next is not greater.
                let mut equal = TRUE;
                for (left, right) in positions {
                    let ordered = self.circuit.implies(left, right);
                    constraints.push(self.circuit.implies(equal, ordered));
                    let same = self.circuit.iff(left, right);
                    equal = self.circuit.and(equal, same);
                }
            }
        }
        Ok(self.circuit.all(constraints))
    }
    /// A model as the value of every circuit input, or `None`.
    fn satisfy(&mut self, root: Gate) -> Result<Option<Vec<bool>>, ()> {
        let (mut solver, inputs) = self.circuit.encode(root);
        // The stage that breaks symmetry also eliminates the variables of
        // gates; the values of the inputs are the model (plans 0184, 0184b).
        if self.symmetry {
            let mut frozen = vec![false; solver.variables()];
            for &variable in inputs.iter().flatten() {
                frozen[variable] = true;
            }
            solver.eliminate(&frozen, &mut self.budget)?;
        }
        Ok(solver.solve(&mut self.budget)?.map(|model| {
            inputs
                .iter()
                .map(|variable| variable.is_some_and(|variable| model[variable]))
                .collect()
        }))
    }
    fn holds(&self, gate: Gate, model: &[bool]) -> bool {
        let value = match gate >> 1 {
            0 => false,
            _ => model[self.circuit.input_index(gate).expect("input gate")],
        };
        value != (gate & 1 == 1)
    }
    fn instance(&self, model: &[bool]) -> Instance {
        // Parents first, so an atom keeps the name of its most specific
        // `extends` signature; subset signatures do not rename.
        let mut renamed = BTreeMap::new();
        for &position in &self.module.hierarchy {
            let signature = &self.module.signatures[position];
            if matches!(signature.parent, Some((Parent::In, _))) {
                continue;
            }
            let mut index = 0;
            for (tuple, &gate) in &self.signatures[&signature.name].tuples {
                // A var signature names the atoms it holds in some state.
                let member = if signature.var {
                    self.states
                        .iter()
                        .any(|state| self.holds(state[&signature.name].get(tuple), model))
                } else {
                    self.holds(gate, model)
                };
                if member {
                    renamed.insert(tuple[0], format!("{}${index}", signature.name));
                    index += 1;
                }
            }
        }
        let name = |atom: u8| {
            renamed
                .get(&atom)
                .cloned()
                .unwrap_or_else(|| self.names[atom as usize].clone())
        };
        let signatures = self
            .module
            .signatures
            .iter()
            .map(|signature| {
                // A var signature lists the atoms that are members in some
                // state; the trace says in which.
                let atoms = self.signatures[&signature.name]
                    .tuples
                    .iter()
                    .filter(|(tuple, gate)| {
                        if signature.var {
                            self.states
                                .iter()
                                .any(|state| self.holds(state[&signature.name].get(tuple), model))
                        } else {
                            self.holds(**gate, model)
                        }
                    })
                    .map(|(tuple, _)| name(tuple[0]))
                    .collect();
                (signature.name.clone(), atoms)
            })
            .collect();
        let tuples = |state: usize, field: &str| -> Vec<Vec<String>> {
            self.states[state][field]
                .tuples
                .iter()
                .filter(|(_, gate)| self.holds(**gate, model))
                .map(|(tuple, _)| tuple.iter().map(|atom| name(*atom)).collect())
                .collect()
        };
        let fields = self
            .module
            .fields
            .iter()
            .filter(|field| !self.temporal || !field.var)
            .map(|field| (field.name.clone(), tuples(0, &field.name)))
            .collect();
        if !self.temporal {
            return Instance {
                signatures,
                fields,
                ..Instance::default()
            };
        }
        let trace = (0..self.states.len())
            .map(|state| {
                self.module
                    .fields
                    .iter()
                    .filter(|field| field.var)
                    .map(|field| &field.name)
                    .chain(
                        self.module
                            .signatures
                            .iter()
                            .filter(|signature| signature.var)
                            .map(|signature| &signature.name),
                    )
                    .map(|name| (name.clone(), tuples(state, name)))
                    .collect()
            })
            .collect();
        let back = self.loops.iter().position(|gate| self.holds(*gate, model));
        Instance {
            signatures,
            fields,
            trace,
            back,
        }
    }

    fn expression(
        &mut self,
        expression: &Expr,
        locals: &BTreeMap<String, Relation>,
    ) -> Result<Value, ()> {
        self.budget.tick()?;
        Ok(match expression {
            Expr::Name(name) => {
                if let Some(relation) = locals.get(name) {
                    Value::Relation(relation.clone())
                } else if name == "none" {
                    Value::Relation(Relation::new(1))
                } else if name == "univ" {
                    Value::Relation(self.universe_now())
                } else if name == "iden" {
                    let mut iden = Relation::new(2);
                    for (tuple, gate) in &self.universe_now().tuples {
                        iden.tuples.insert(vec![tuple[0], tuple[0]], *gate);
                    }
                    Value::Relation(iden)
                } else if let Some(relation) = self.states[self.time].get(name) {
                    // Var fields and var signatures, before the candidates
                    // of a var signature in `signatures`.
                    Value::Relation(relation.clone())
                } else if let Some(relation) = self.signatures.get(name) {
                    Value::Relation(relation.clone())
                } else {
                    let body = &self.module.predicates[name].body;
                    self.expression(body, &BTreeMap::new())?
                }
            }
            Expr::Apply(name, arguments) if !self.module.predicates.contains_key(name) => {
                let mut values = Vec::new();
                for argument in arguments {
                    let value = self.expression(argument, locals)?;
                    values.push(self.integer(value));
                }
                Value::Integer(match name.as_str() {
                    "plus" => self.circuit.add(&values[0], &values[1]),
                    "minus" => self.circuit.subtract(&values[0], &values[1]),
                    "mul" => self.circuit.multiply(&values[0], &values[1]),
                    "negate" => self.circuit.negative(&values[0]),
                    _ => unreachable!("unsupported division"),
                })
            }
            Expr::Apply(name, arguments) => {
                let predicate = &self.module.predicates[name];
                let mut parameters = BTreeMap::new();
                let names = predicate.params.iter().flat_map(|param| &param.names);
                for (parameter, argument) in names.zip(arguments) {
                    let value = self.expression(argument, locals)?.relation();
                    parameters.insert(parameter.clone(), value);
                }
                self.expression(&predicate.body, &parameters)?
            }
            Expr::Number(value) => Value::Integer(Circuit::constant(*value, self.bitwidth)),
            Expr::Block(expressions) => {
                let mut all = TRUE;
                for expression in expressions {
                    let gate = self.expression(expression, locals)?.formula();
                    all = self.circuit.and(all, gate);
                }
                Value::Formula(all)
            }
            Expr::Binary(operator, left, right) if operator.temporal() => {
                self.binary_temporal(*operator, left, right, locals)?
            }
            Expr::Unary(operator, child) if operator.temporal() => {
                self.temporal(*operator, child, locals)?
            }
            Expr::Unary(operator, child) => {
                let value = self.expression(child, locals)?;
                match operator {
                    Unary::Not => Value::Formula(value.formula() ^ 1),
                    Unary::No | Unary::Some | Unary::One | Unary::Lone => {
                        let gates: Vec<Gate> = value.relation().tuples.into_values().collect();
                        Value::Formula(match operator {
                            Unary::No => self.circuit.any(gates) ^ 1,
                            Unary::Some => self.circuit.any(gates),
                            Unary::One => self.circuit.exactly_one(&gates),
                            _ => self.circuit.at_most_one(&gates),
                        })
                    }
                    Unary::Transpose => {
                        let relation = value.relation();
                        let mut transposed = Relation::new(2);
                        for (tuple, gate) in relation.tuples {
                            transposed.tuples.insert(vec![tuple[1], tuple[0]], gate);
                        }
                        Value::Relation(transposed)
                    }
                    Unary::Closure | Unary::Reflexive => {
                        let mut closure = value.relation();
                        // Squaring doubles the path length each round. A path
                        // visits only atoms of the relation's tuples, so it
                        // has fewer steps than there are such atoms.
                        let atoms: BTreeSet<_> = closure.tuples.keys().flatten().copied().collect();
                        let mut length = 1;
                        while length < atoms.len().max(1) {
                            let squared = self.join(&closure, &closure)?;
                            closure = self.union(&closure, &squared)?;
                            length *= 2;
                        }
                        if matches!(operator, Unary::Reflexive) {
                            let mut iden = Relation::new(2);
                            for (tuple, gate) in &self.universe_now().tuples {
                                iden.tuples.insert(vec![tuple[0], tuple[0]], *gate);
                            }
                            closure = self.union(&closure, &iden)?;
                        }
                        Value::Relation(closure)
                    }
                    Unary::Cardinality => {
                        let gates: Vec<Gate> = value.relation().tuples.into_values().collect();
                        Value::Integer(self.circuit.count(&gates, self.bitwidth))
                    }
                    _ => unreachable!("temporal operators are translated by position"),
                }
            }
            Expr::Conditional(test, yes, no) => {
                let test = self.expression(test, locals)?.formula();
                if test == TRUE || test == FALSE {
                    let branch = if test == TRUE { yes } else { no };
                    return self.expression(branch, locals);
                }
                let yes = self.expression(yes, locals)?;
                let no = self.expression(no, locals)?;
                match (yes, no) {
                    (Value::Formula(yes), Value::Formula(no)) => {
                        Value::Formula(self.circuit.select(test, yes, no))
                    }
                    (Value::Integer(yes), Value::Integer(no)) => Value::Integer(
                        yes.into_iter()
                            .zip(no)
                            .map(|(yes, no)| self.circuit.select(test, yes, no))
                            .collect(),
                    ),
                    (Value::Relation(yes), Value::Relation(no)) => {
                        let mut output = Relation::new(yes.arity);
                        for tuple in yes.tuples.keys().chain(
                            no.tuples
                                .keys()
                                .filter(|tuple| !yes.tuples.contains_key(*tuple)),
                        ) {
                            self.budget.tick()?;
                            let gate = self.circuit.select(test, yes.get(tuple), no.get(tuple));
                            if gate != FALSE {
                                output.tuples.insert(tuple.clone(), gate);
                            }
                        }
                        Value::Relation(output)
                    }
                    _ => unreachable!("validated conditional branches"),
                }
            }
            Expr::Binary(operator, left, right) => {
                let left = self.expression(left, locals)?;
                let right = self.expression(right, locals)?;
                if matches!(
                    operator,
                    Binary::And | Binary::Or | Binary::Implies | Binary::Iff
                ) {
                    let (left, right) = (left.formula(), right.formula());
                    return Ok(Value::Formula(match operator {
                        Binary::And => self.circuit.and(left, right),
                        Binary::Or => self.circuit.or(left, right),
                        Binary::Implies => self.circuit.implies(left, right),
                        _ => self.circuit.iff(left, right),
                    }));
                }
                let integers =
                    matches!(left, Value::Integer(_)) || matches!(right, Value::Integer(_));
                if matches!(
                    operator,
                    Binary::Less | Binary::LessEqual | Binary::Greater | Binary::GreaterEqual
                ) || integers && matches!(operator, Binary::Equal | Binary::NotEqual)
                {
                    let (left, right) = (self.integer(left), self.integer(right));
                    return Ok(Value::Formula(match operator {
                        Binary::Less => self.circuit.less(&left, &right),
                        Binary::Greater => self.circuit.less(&right, &left),
                        Binary::LessEqual => self.circuit.less(&right, &left) ^ 1,
                        Binary::GreaterEqual => self.circuit.less(&left, &right) ^ 1,
                        Binary::Equal => self.circuit.equal(&left, &right),
                        _ => self.circuit.equal(&left, &right) ^ 1,
                    }));
                }
                let (left, right) = (left.relation(), right.relation());
                match operator {
                    Binary::Equal | Binary::NotEqual | Binary::In | Binary::NotIn => {
                        let keys: BTreeSet<&Vec<u8>> =
                            left.tuples.keys().chain(right.tuples.keys()).collect();
                        let mut all = TRUE;
                        for key in keys {
                            self.budget.tick()?;
                            let (l, r) = (left.get(key), right.get(key));
                            let gate = if matches!(operator, Binary::Equal | Binary::NotEqual) {
                                self.circuit.iff(l, r)
                            } else {
                                self.circuit.implies(l, r)
                            };
                            all = self.circuit.and(all, gate);
                        }
                        Value::Formula(if matches!(operator, Binary::NotEqual | Binary::NotIn) {
                            all ^ 1
                        } else {
                            all
                        })
                    }
                    Binary::Union => Value::Relation(self.union(&left, &right)?),
                    Binary::Override => {
                        // A row of the left stays unless the right relates
                        // its first atom.
                        let mut covered: BTreeMap<u8, Gate> = BTreeMap::new();
                        for (tuple, &gate) in &right.tuples {
                            self.budget.tick()?;
                            let before = covered.get(&tuple[0]).copied().unwrap_or(FALSE);
                            covered.insert(tuple[0], self.circuit.or(before, gate));
                        }
                        let mut kept = Relation::new(left.arity);
                        for (tuple, &gate) in &left.tuples {
                            self.budget.tick()?;
                            let free = covered.get(&tuple[0]).copied().unwrap_or(FALSE) ^ 1;
                            let row = self.circuit.and(gate, free);
                            if row != FALSE {
                                kept.tuples.insert(tuple.clone(), row);
                            }
                        }
                        Value::Relation(self.union(&kept, &right)?)
                    }
                    Binary::Intersection | Binary::Difference => {
                        let mut output = Relation::new(left.arity);
                        for (tuple, &gate) in &left.tuples {
                            self.budget.tick()?;
                            let other = right.get(tuple);
                            let other = if matches!(operator, Binary::Difference) {
                                other ^ 1
                            } else {
                                other
                            };
                            let both = self.circuit.and(gate, other);
                            if both != FALSE {
                                output.tuples.insert(tuple.clone(), both);
                            }
                        }
                        Value::Relation(output)
                    }
                    Binary::Product => {
                        let mut output = Relation::new(left.arity + right.arity);
                        for (prefix, &first) in &left.tuples {
                            for (suffix, &second) in &right.tuples {
                                self.budget.tick()?;
                                let both = self.circuit.and(first, second);
                                if both != FALSE {
                                    let tuple = prefix.iter().chain(suffix).copied().collect();
                                    output.tuples.insert(tuple, both);
                                }
                            }
                        }
                        Value::Relation(output)
                    }
                    Binary::Join => Value::Relation(self.join(&left, &right)?),
                    Binary::Domain | Binary::Range => {
                        let (set, relation, position) = if matches!(operator, Binary::Domain) {
                            (&left, &right, 0)
                        } else {
                            (&right, &left, usize::MAX)
                        };
                        let mut output = Relation::new(relation.arity);
                        for (tuple, &gate) in &relation.tuples {
                            self.budget.tick()?;
                            let atom = if position == 0 {
                                tuple[0]
                            } else {
                                *tuple.last().unwrap()
                            };
                            let kept = self.circuit.and(gate, set.get(&[atom]));
                            if kept != FALSE {
                                output.tuples.insert(tuple.clone(), kept);
                            }
                        }
                        Value::Relation(output)
                    }
                    _ => unreachable!("unsupported integer comparison"),
                }
            }
            Expr::Quantified(Quantifier::Comprehension, declarations, body) => {
                let mut cases = Vec::new();
                self.expand(
                    declarations,
                    0,
                    0,
                    TRUE,
                    &mut Vec::new(),
                    locals,
                    body,
                    &mut cases,
                )?;
                let arity = declarations.iter().map(|d| d.names.len()).sum();
                let mut output = Relation::new(arity);
                for (guard, value, tuple) in cases {
                    let member = self.circuit.and(guard, value);
                    if member != FALSE {
                        let merged = self.circuit.or(output.get(&tuple), member);
                        output.tuples.insert(tuple, merged);
                    }
                }
                Value::Relation(output)
            }
            Expr::Quantified(quantifier, declarations, body) => {
                let mut cases = Vec::new();
                self.expand(
                    declarations,
                    0,
                    0,
                    TRUE,
                    &mut Vec::new(),
                    locals,
                    body,
                    &mut cases,
                )?;
                Value::Formula(match quantifier {
                    Quantifier::All => {
                        let mut all = TRUE;
                        for (guard, value, _) in cases {
                            let gate = self.circuit.implies(guard, value);
                            all = self.circuit.and(all, gate);
                        }
                        all
                    }
                    _ => {
                        let matched: Vec<Gate> = cases
                            .into_iter()
                            .map(|(guard, value, _)| self.circuit.and(guard, value))
                            .collect();
                        match quantifier {
                            Quantifier::Some => self.circuit.any(matched),
                            Quantifier::No => self.circuit.any(matched) ^ 1,
                            Quantifier::One => self.circuit.exactly_one(&matched),
                            _ => self.circuit.at_most_one(&matched),
                        }
                    }
                })
            }
        })
    }
    /// `child` in state `position` of lap `lap`.
    fn at(
        &mut self,
        position: usize,
        lap: usize,
        child: &Expr,
        locals: &BTreeMap<String, Relation>,
    ) -> Result<Value, ()> {
        let (now, then) = (self.time, self.lap);
        self.time = position;
        self.lap = lap;
        let value = self.expression(child, locals);
        self.time = now;
        self.lap = then;
        value
    }
    /// Whether state `position` is in the loop: the loop goes back to it or
    /// to an earlier state.
    fn looped(&mut self, position: usize) -> Gate {
        let earlier = self.loops[..=position].to_vec();
        self.circuit.any(earlier)
    }
    /// A temporal operator in the current state of the lasso (plan 0090).
    /// The last state is followed by the state its loop variable selects;
    /// from state i the trace reaches i.. and, through the loop, the states
    /// from the loop target on.
    ///
    /// A state is a position and a lap: the first visit is lap 0, the next
    /// visit of a state of the loop lap 1, and so on up to `laps`, which
    /// stands for every later lap. Past operators look back across laps;
    /// with no past operator there is only lap 0 and nothing changes.
    fn temporal(
        &mut self,
        operator: Unary,
        child: &Expr,
        locals: &BTreeMap<String, Relation>,
    ) -> Result<Value, ()> {
        let (now, lap, laps) = (self.time, self.lap, self.laps);
        let last = self.states.len() - 1;
        let following = (lap + 1).min(laps);
        match operator {
            Unary::After | Unary::Prime if now < last => self.at(now + 1, lap, child, locals),
            Unary::After => {
                let mut cases = Vec::new();
                for (position, &chosen) in self.loops.clone().iter().enumerate() {
                    let value = self.at(position, following, child, locals)?.formula();
                    cases.push(self.circuit.and(chosen, value));
                }
                Ok(Value::Formula(self.circuit.any(cases)))
            }
            Unary::Prime => {
                let mut output: Option<Relation> = None;
                for (position, &chosen) in self.loops.clone().iter().enumerate() {
                    let value = self.at(position, following, child, locals)?.relation();
                    let output = output.get_or_insert_with(|| Relation::new(value.arity));
                    for (tuple, gate) in value.tuples {
                        self.budget.tick()?;
                        let selected = self.circuit.and(chosen, gate);
                        let merged = self.circuit.or(output.get(&tuple), selected);
                        output.tuples.insert(tuple, merged);
                    }
                }
                Ok(Value::Relation(output.expect("a trace has a state")))
            }
            Unary::Before if lap == 0 => {
                if now == 0 {
                    Ok(Value::Formula(FALSE))
                } else {
                    self.at(now - 1, 0, child, locals)
                }
            }
            Unary::Before => {
                // A state of a later lap is in the loop; the loop target
                // follows the last state of the lap before.
                let mut cases = Vec::new();
                if now > 0 {
                    let inside = self.looped(now - 1);
                    let value = self.at(now - 1, lap, child, locals)?.formula();
                    cases.push(self.circuit.and(inside, value));
                }
                let target = self.loops[now];
                let value = self.at(last, lap - 1, child, locals)?.formula();
                cases.push(self.circuit.and(target, value));
                Ok(Value::Formula(self.circuit.any(cases)))
            }
            _ => {
                let past = matches!(operator, Unary::Once | Unary::Historically);
                let every = matches!(operator, Unary::Always | Unary::Historically);
                let range = if past { 0..=lap } else { lap..=laps };
                let mut cases = Vec::new();
                for visit in range {
                    for position in 0..=last {
                        // Whether (position, visit) is reached from the
                        // current state: ahead of it for the future, behind
                        // it for the past. A lap after the first holds only
                        // the states of the loop.
                        let reached = if visit == lap && past {
                            if position > now {
                                FALSE
                            } else if visit == 0 {
                                TRUE
                            } else {
                                self.looped(position)
                            }
                        } else if visit == lap {
                            if position >= now {
                                TRUE
                            } else if lap == laps {
                                self.looped(position)
                            } else {
                                FALSE
                            }
                        } else if visit == 0 {
                            TRUE
                        } else {
                            self.looped(position)
                        };
                        if reached == FALSE {
                            continue;
                        }
                        let value = self.at(position, visit, child, locals)?.formula();
                        cases.push(if every {
                            self.circuit.implies(reached, value)
                        } else {
                            self.circuit.and(reached, value)
                        });
                    }
                }
                Ok(Value::Formula(if every {
                    self.circuit.all(cases)
                } else {
                    self.circuit.any(cases)
                }))
            }
        }
    }
    /// `a until b`, `a releases b`, `a since b` or `a triggered b` in the
    /// current state. Both sides are evaluated in every state of every lap;
    /// `releases` and `triggered` are `not (not a until not b)` and
    /// `not (not a since not b)`.
    fn binary_temporal(
        &mut self,
        operator: Binary,
        left: &Expr,
        right: &Expr,
        locals: &BTreeMap<String, Relation>,
    ) -> Result<Value, ()> {
        let (now, lap, laps) = (self.time, self.lap, self.laps);
        let last = self.states.len() - 1;
        let weak = matches!(operator, Binary::Releases | Binary::Triggered);
        let flip = |gate: Gate| if weak { gate ^ 1 } else { gate };
        let (mut holds, mut goals) = (Vec::new(), Vec::new());
        for visit in 0..=laps {
            let (mut hold, mut goal) = (Vec::new(), Vec::new());
            for position in 0..=last {
                hold.push(flip(self.at(position, visit, left, locals)?.formula()));
                goal.push(flip(self.at(position, visit, right, locals)?.formula()));
            }
            holds.push(hold);
            goals.push(goal);
        }
        let table = if operator.past() {
            self.since(&holds, &goals)
        } else {
            self.until(&holds, &goals)
        };
        Ok(Value::Formula(flip(table[lap][now])))
    }
    /// `hold until goal` in every state, indexed by lap and position:
    /// `goal or (hold and next)`. From lap `laps` the trace never leaves its
    /// loop, so the value there is the least fixed point: the goal is reached
    /// within one turn of the loop or never.
    fn until(&mut self, holds: &[Vec<Gate>], goals: &[Vec<Gate>]) -> Vec<Vec<Gate>> {
        let laps = holds.len() - 1;
        let mut table = vec![Vec::new(); laps + 1];
        let unfold = |circuit: &mut Circuit, visit: usize, tail: Gate| {
            let mut row = vec![FALSE; holds[visit].len()];
            let mut value = tail;
            for position in (0..row.len()).rev() {
                let kept = circuit.and(holds[visit][position], value);
                value = circuit.or(goals[visit][position], kept);
                row[position] = value;
            }
            row
        };
        for visit in (0..=laps).rev() {
            // Within one turn: the goal is reached before the last state.
            let ahead = if visit == laps {
                unfold(&mut self.circuit, visit, FALSE)
            } else {
                table[visit + 1].clone()
            };
            let cases: Vec<Gate> = self
                .loops
                .clone()
                .iter()
                .enumerate()
                .map(|(position, &chosen)| self.circuit.and(chosen, ahead[position]))
                .collect();
            let tail = self.circuit.any(cases);
            table[visit] = unfold(&mut self.circuit, visit, tail);
        }
        table
    }
    /// `hold since goal` in every state, indexed by lap and position:
    /// `goal or (hold and before)`, with `before` as for the `before`
    /// operator.
    fn since(&mut self, holds: &[Vec<Gate>], goals: &[Vec<Gate>]) -> Vec<Vec<Gate>> {
        let mut table: Vec<Vec<Gate>> = Vec::new();
        for visit in 0..holds.len() {
            let mut row: Vec<Gate> = Vec::new();
            for position in 0..holds[visit].len() {
                let before = if visit == 0 {
                    if position == 0 {
                        FALSE
                    } else {
                        row[position - 1]
                    }
                } else {
                    let mut cases = Vec::new();
                    if position > 0 {
                        let inside = self.looped(position - 1);
                        cases.push(self.circuit.and(inside, row[position - 1]));
                    }
                    let previous = *table[visit - 1].last().expect("a trace has a state");
                    cases.push(self.circuit.and(self.loops[position], previous));
                    self.circuit.any(cases)
                };
                let kept = self.circuit.and(holds[visit][position], before);
                row.push(self.circuit.or(goals[visit][position], kept));
            }
            table.push(row);
        }
        table
    }
    /// Every binding of the declared names to one atom of its domain's upper
    /// bound, with the membership guard and the body's value.
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        declarations: &[Declaration],
        declaration: usize,
        name: usize,
        guard: Gate,
        used: &mut Vec<u8>,
        locals: &BTreeMap<String, Relation>,
        body: &Expr,
        cases: &mut Vec<(Gate, Gate, Vec<u8>)>,
    ) -> Result<(), ()> {
        let Some(current) = declarations.get(declaration) else {
            let value = self.expression(body, locals)?.formula();
            // The bound atoms, in declaration order (a comprehension's tuple).
            let tuple = declarations
                .iter()
                .flat_map(|declaration| &declaration.names)
                .map(|name| locals[name].tuples.keys().next().expect("a bound atom")[0])
                .collect();
            cases.push((guard, value, tuple));
            return Ok(());
        };
        if name == current.names.len() {
            let mut fresh = Vec::new();
            return self.expand(
                declarations,
                declaration + 1,
                0,
                guard,
                &mut fresh,
                locals,
                body,
                cases,
            );
        }
        let domain = self.expression(&current.domain, locals)?.relation();
        for (tuple, &member) in &domain.tuples {
            self.budget.tick()?;
            if current.disjoint && used.contains(&tuple[0]) {
                continue;
            }
            let mut inner = locals.clone();
            let mut bound = Relation::new(1);
            bound.tuples.insert(tuple.clone(), TRUE);
            inner.insert(current.names[name].clone(), bound);
            let guarded = self.circuit.and(guard, member);
            used.push(tuple[0]);
            self.expand(
                declarations,
                declaration,
                name + 1,
                guarded,
                used,
                &inner,
                body,
                cases,
            )?;
            used.pop();
        }
        Ok(())
    }
    /// An integer, or the sum of the Int atoms of a unary relation.
    fn integer(&mut self, value: Value) -> Vec<Gate> {
        match value {
            Value::Integer(bits) => bits,
            Value::Relation(relation) => {
                let integers = if self.bitwidth == 0 {
                    0
                } else {
                    1i64 << self.bitwidth
                };
                let mut sum = Circuit::constant(0, self.bitwidth);
                for (tuple, &gate) in &relation.tuples {
                    let atom = i64::from(tuple[0]);
                    if atom >= integers {
                        continue;
                    }
                    let term: Vec<Gate> = Circuit::constant(atom - integers / 2, self.bitwidth)
                        .into_iter()
                        .map(|bit| self.circuit.and(bit, gate))
                        .collect();
                    sum = self.circuit.add(&sum, &term);
                }
                sum
            }
            Value::Formula(_) => unreachable!("validated integer"),
        }
    }
    fn union(&mut self, left: &Relation, right: &Relation) -> Result<Relation, ()> {
        let mut output = left.clone();
        for (tuple, &gate) in &right.tuples {
            self.budget.tick()?;
            let merged = self.circuit.or(output.get(tuple), gate);
            output.tuples.insert(tuple.clone(), merged);
        }
        Ok(output)
    }
    fn join(&mut self, left: &Relation, right: &Relation) -> Result<Relation, ()> {
        let mut heads: BTreeMap<u8, Vec<(&Vec<u8>, Gate)>> = BTreeMap::new();
        for (tuple, &gate) in &right.tuples {
            heads.entry(tuple[0]).or_default().push((tuple, gate));
        }
        let mut output = Relation::new(left.arity + right.arity - 2);
        for (prefix, &first) in &left.tuples {
            for (suffix, second) in heads.get(prefix.last().unwrap()).into_iter().flatten() {
                self.budget.tick()?;
                let both = self.circuit.and(first, *second);
                if both == FALSE {
                    continue;
                }
                let tuple: Vec<u8> = prefix[..prefix.len() - 1]
                    .iter()
                    .chain(&suffix[1..])
                    .copied()
                    .collect();
                let merged = self.circuit.or(output.get(&tuple), both);
                output.tuples.insert(tuple, merged);
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::{Translator, analyze, supported_for};
    use crate::{CheckReason, CheckStatus, Kind, Model, Status, search::enumerate};

    /// SAT's answer to a command, whose instance passes the instance check;
    /// `symmetric` breaks symmetry from the start instead of after the plain
    /// slice. Returns whether there was an instance.
    fn solve(model: &Model, index: usize, label: &str, symmetric: bool) -> (Status, bool) {
        let (command, body, _) = model.get_command(index).unwrap();
        let (status, instance) = if symmetric {
            let mut translator = Translator::new(&model.syntax, command, 50_000_000);
            translator.symmetry = true;
            translator.solve(command, body).expect(label)
        } else {
            let solved = analyze(&model.syntax, command, body, 50_000_000);
            (solved.status, solved.instance)
        };
        assert_ne!(status, Status::Unknown, "{label}");
        if let Some(instance) = &instance {
            let check = model.check_instance(index, instance, 50_000_000).unwrap();
            let expected = match command.kind {
                Kind::Run => (CheckStatus::Matched, None),
                Kind::Check => (CheckStatus::Mismatch, Some(CheckReason::Property)),
            };
            assert_eq!((check.status, check.reason), expected, "{label}");
        }
        (status, instance.is_some())
    }

    /// Compares SAT with the enumerator on every corpus command the backend
    /// covers. Returns the commands compared, the instances checked and
    /// those beyond the enumerator.
    fn differential(symmetric: bool) -> (usize, usize, usize) {
        let (mut compared, mut instances, mut beyond) = (0, 0, 0);
        for path in corpus() {
            let model = crate::corpus::model(&path);
            for index in 0..model.commands().len() {
                let (command, body, _) = model.get_command(index).unwrap();
                // Temporal commands have no enumerator to compare against.
                if !supported_for(&model.syntax, body) || model.syntax.temporal_for(body) {
                    continue;
                }
                let label = format!("{} {}", path.display(), command.label);
                let (status, instance) = solve(&model, index, &label, symmetric);
                instances += usize::from(instance);
                let enumerated = enumerate(&model.syntax, command, body, 5_000_000);
                if enumerated.status == Status::Unknown {
                    beyond += 1;
                    continue;
                }
                assert_eq!(status, enumerated.status, "{label}");
                compared += 1;
            }
        }
        (compared, instances, beyond)
    }

    /// The corpus models outside the vendored upstream ones, which have
    /// their own replay test.
    fn corpus() -> Vec<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/alloy");
        let mut paths: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_dir() && !path.ends_with("upstream"))
            .flat_map(|group| {
                std::fs::read_dir(group)
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
            })
            .collect();
        paths.sort();
        paths
    }

    /// On every corpus command the backend covers, SAT answers like the
    /// enumerator, and its instances pass the instance check.
    #[test]
    fn sat_agrees_with_the_enumerator_on_the_corpus() {
        let (compared, instances, beyond) = differential(false);
        eprintln!("sat differential: {compared} compared, {instances} instances, {beyond} beyond");
        assert!(
            compared > 150 && instances > 90,
            "{compared} {instances} {beyond}"
        );
    }

    /// Plan 0184: on every temporal corpus command the backend covers, SAT
    /// with symmetry broken from the start, where variables are eliminated,
    /// answers as the first stage does (no symmetry breaking, nothing
    /// eliminated), and its instances pass the instance check.
    #[test]
    fn the_second_stage_answers_temporal_commands_as_the_first_does() {
        let (mut compared, mut instances) = (0, 0);
        for path in corpus() {
            let model = crate::corpus::model(&path);
            for index in 0..model.commands().len() {
                // The module of this command, with its skolem relations.
                let (command, body, syntax) = model.get_command(index).unwrap();
                if !supported_for(&syntax, body) || !syntax.temporal_for(body) {
                    continue;
                }
                let label = format!("{} {}", path.display(), command.label);
                let (expected, _) = Translator::new(&syntax, command, 50_000_000)
                    .solve(command, body)
                    .expect(&label);
                let mut translator = Translator::new(&syntax, command, 50_000_000);
                translator.symmetry = true;
                let (status, instance) = translator.solve(command, body).expect(&label);
                assert_eq!(status, expected, "{label}");
                if let Some(instance) = &instance {
                    let check = model
                        .check_instance(index, instance, 50_000_000)
                        .unwrap_or_else(|error| panic!("{label}: {error:?}"));
                    let expected = match command.kind {
                        Kind::Run => (CheckStatus::Matched, None),
                        Kind::Check => (CheckStatus::Mismatch, Some(CheckReason::Property)),
                    };
                    assert_eq!((check.status, check.reason), expected, "{label}");
                    instances += 1;
                }
                compared += 1;
            }
        }
        eprintln!("temporal second stage: {compared} compared, {instances} instances");
        assert!(compared > 100 && instances > 40, "{compared} {instances}");
    }

    /// The same with symmetry broken from the start, so the lex-leader and
    /// the orders fixed to a chain meet on every command, not only on the
    /// ones the plain slice leaves undecided (plans 0144a, 0183).
    #[test]
    fn sat_with_symmetry_breaking_agrees_with_the_enumerator_on_the_corpus() {
        let (compared, instances, beyond) = differential(true);
        eprintln!(
            "symmetric differential: {compared} compared, {instances} instances, {beyond} beyond"
        );
        assert!(
            compared > 150 && instances > 90,
            "{compared} {instances} {beyond}"
        );
    }

    /// Signatures of a known count hold fixed atoms (plan 0184-sat-selection). Every shape
    /// of hierarchy keeps the answers of the enumerator, with and without
    /// the lex-leader, which may swap only the atoms left over. Each command
    /// with a name `yes` has an instance or a counterexample.
    #[test]
    fn placed_signatures_keep_every_answer() {
        let models = [
            // Members of an enum, each picked alone by a field.
            "abstract sig E {} one sig E1, E2, E3 extends E {}
             one sig W { s: set E, n: E -> lone E }
             yes1: run { W.s = E1 and no W.n } for exactly 3 E, 0 Int
             yes2: run { W.s = E2 and W.n = E2 -> E3 } for exactly 3 E, 0 Int
             yes3: run { W.s = E3 and W.n = E3 -> E1 } for 0 Int
             yes4: run { W.s = E1 + E3 and W.n = E1 -> E2 + E2 -> E1 } for 0 Int
             no1: run { some E - E1 - E2 - E3 } for 3 but 0 Int
             no2: run { some E1 & E2 or E1 = E3 } for 3 but 0 Int
             no3: check { E1 + E2 + E3 = E and #E = 3 } for 3 but 3 Int",
            // Members beside atoms of their own signature.
            "sig S {} one sig M, N extends S {}
             one sig W { s: set S }
             yes1: run { S = M + N } for 3 but 0 Int
             yes2: run { some S - M - N and W.s = S - M - N } for 3 but 0 Int
             yes3: run { W.s = N + (S - M - N) and #S = 4 } for 4 but 4 Int
             yes4: check { S = M + N } for 3 but 0 Int
             no1: check { M != N and M + N in S } for 4 but 0 Int
             no2: run { some S - M - N } for exactly 2 S, 0 Int",
            // Children of an exact, a bounded and an unknown count.
            "abstract sig A {} sig B, C extends A {} one sig D extends A {}
             lone sig L extends A {}
             one sig W { s: set A }
             yes1: run { #B = 2 and no C and no L } for 4 but exactly 2 B, 4 Int
             yes2: run { some C and some L and W.s = C + L } for 4 but exactly 1 B, 4 Int
             yes3: run { no L and #C = 2 } for 4 but exactly 1 B, 2 C, 4 Int
             yes4: run { no B and some C } for 4 but 2 B, 2 C, 0 Int
             yes5: run { A = D } for 4 but 2 B, 2 C, 0 Int
             no1: run { #B = 1 } for 4 but exactly 2 B, 1 C, 4 Int
             no2: run { some B & (C + D + L) } for 4 but exactly 1 B, 2 C, 0 Int",
            // Two levels: a sum of an enum and a signature with a member.
            "abstract sig Any {} abstract sig E extends Any {}
             one sig E1, E2 extends E {} sig P extends Any {}
             one sig P1 extends P {}
             one sig W { f: Any -> lone Any, s: set Any }
             yes1: run { W.f = E1 -> P1 and W.s = P - P1 and some W.s }
               for exactly 5 Any, exactly 3 P, 0 Int
             yes2: run { E2.(W.f) = E1 and P1.(W.f) in P - P1 and some P1.(W.f) }
               for exactly 5 Any, exactly 3 P, 0 Int
             yes3: run { W.s = E2 + P1 and no W.f and P = P1 } for 5 but 3 P, 0 Int
             no1: run { E != E1 + E2 or some E & P or P1 not in P } for 5 but 3 P, 0 Int
             no2: run { Any != E + P } for exactly 5 Any, exactly 3 P, 0 Int",
            // Subset signatures overlap, also when they hold one atom.
            "sig S {} one sig M extends S {} one sig B, C in S {} some sig T in S {}
             yes1: run { B = C and B = M } for 3 but 0 Int
             yes2: run { B != C and B != M and C != M } for 3 but 0 Int
             yes3: run { T = S - M and no T & (B + C) } for 3 but 0 Int
             yes4: check { B = C or B = M or C = M } for exactly 3 S, 0 Int
             no1: run { #S = 1 and B != C } for 3 but 4 Int",
            // A child of a member is the member's atom.
            "abstract sig A {} one sig B, D extends A {} one sig C extends B {}
             one sig W { s: set A }
             yes1: run { B = C and W.s = D } for 3 but 0 Int
             yes2: run { W.s = C } for 3 but 0 Int
             no1: run { B != C or some C & D } for 3 but 0 Int",
        ];
        let mut answered = (0, 0);
        for source in models {
            let model = Model::parse(source).unwrap();
            for index in 0..model.commands().len() {
                let (command, body, _) = model.get_command(index).unwrap();
                let label = format!("{}: {source}", command.label);
                let enumerated = enumerate(&model.syntax, command, body, 50_000_000).status;
                for symmetric in [false, true] {
                    let (status, instance) = solve(&model, index, &label, symmetric);
                    assert_eq!(status, enumerated, "symmetric={symmetric} {label}");
                    assert_eq!(instance, command.label.starts_with("yes"), "{label}");
                }
                match command.label.starts_with("yes") {
                    true => answered.0 += 1,
                    false => answered.1 += 1,
                }
            }
        }
        assert_eq!(answered, (22, 11));
    }

    /// The members of an enum are constants: no input chooses their atoms.
    #[test]
    fn a_member_of_an_enum_is_a_constant() {
        let source = "abstract sig E {} one sig E1, E2, E3 extends E {} sig S {}
             one sig W { s: set E }
             run { W.s = E2 } for 2 S, 0 Int";
        let model = Model::parse(source).unwrap();
        let (command, _, _) = model.get_command(0).unwrap();
        let translator = Translator::new(&model.syntax, command, 1_000_000);
        for name in ["E", "E1", "E2", "E3", "W"] {
            let members = &translator.signatures[name].tuples;
            let count = if name == "E" { 3 } else { 1 };
            assert_eq!(members.len(), count, "{name}");
            assert!(members.values().all(|gate| *gate == super::TRUE), "{name}");
        }
        assert!(
            translator.signatures["S"]
                .tuples
                .values()
                .all(|gate| *gate != super::TRUE)
        );
    }
}
