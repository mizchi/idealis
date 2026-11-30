use crate::CoreError;
use crate::ir::{
    DefinitionBody, Expression, SafetyBounds, SafetyProgram, SafetyTraceStep, SafetyViolation,
    Scalar, TemporalFormula,
};
use crate::safety_expressions::{
    CallFrame, EvalContext, validate_constant_bindings, visit_bindings,
};
use crate::safety_values::Arena;
use std::collections::{HashMap, HashSet, VecDeque};

mod fairness;
use fairness::{Fairness, Labels};

impl TemporalFormula {
    pub(crate) fn validate(&self, variables: usize, depth: usize) -> Result<(), CoreError> {
        self.validate_locals(variables, depth, 0)
    }
    fn validate_locals(
        &self,
        variables: usize,
        depth: usize,
        locals: usize,
    ) -> Result<(), CoreError> {
        if depth > 40 {
            return Err(CoreError::protocol("Temporal formula nesting exceeds 40"));
        }
        match self {
            Self::Frame { .. } | Self::Call { .. } => {
                return Err(CoreError::protocol(
                    "Operator references require safety IR v2",
                ));
            }
            Self::Atom { expression } => expression.validate_locals(variables, 1, locals)?,
            Self::Not { formula } | Self::Always { formula } | Self::Eventually { formula } => {
                formula.validate_locals(variables, depth + 1, locals)?
            }
            Self::And { left, right } | Self::Or { left, right } => {
                left.validate_locals(variables, depth + 1, locals)?;
                right.validate_locals(variables, depth + 1, locals)?;
            }
            Self::Forall { bounds, formula } | Self::Exists { bounds, formula } => {
                let locals = validate_constant_bindings(bounds, variables, locals)?;
                formula.validate_locals(variables, depth + 1, locals)?;
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(crate) struct GraphEdge {
    pub target: usize,
    pub action: Option<usize>,
}

struct LexicalSnapshot {
    locals: Vec<Scalar>,
    frame: Option<CallFrame>,
    old: Option<Scalar>,
}

enum Formula<'a> {
    True,
    False,
    Atom(&'a Expression, bool, LexicalSnapshot),
    And(usize, usize),
    Or(usize, usize),
    Until(usize, usize),
    Release(usize, usize),
    Recurring(EdgePredicate),
}

/// A propositional condition on the current graph edge.
#[derive(Clone, Copy)]
enum EdgePredicate {
    Atom(usize),
    Either(usize, usize),
}

struct Pool<'a> {
    formulas: Vec<Formula<'a>>,
    definitions: &'a [crate::ir::Definition],
    acceptance: Vec<usize>,
    frame_sequence: usize,
    entries: Vec<Vec<usize>>,
    active_entries: Vec<usize>,
    lower_entered: HashSet<usize>,
}
impl<'a> Pool<'a> {
    fn add(&mut self, formula: Formula<'a>) -> usize {
        match &formula {
            Formula::And(left, right) => {
                if matches!(self.formulas[*left], Formula::False)
                    || matches!(self.formulas[*right], Formula::True)
                {
                    return *left;
                }
                if matches!(self.formulas[*right], Formula::False)
                    || matches!(self.formulas[*left], Formula::True)
                {
                    return *right;
                }
            }
            Formula::Or(left, right) => {
                if matches!(self.formulas[*left], Formula::True)
                    || matches!(self.formulas[*right], Formula::False)
                {
                    return *left;
                }
                if matches!(self.formulas[*right], Formula::True)
                    || matches!(self.formulas[*left], Formula::False)
                {
                    return *right;
                }
            }
            _ => {}
        }
        let index = self.formulas.len();
        if matches!(formula, Formula::Until(..)) {
            self.acceptance.push(index);
        }
        self.formulas.push(formula);
        self.entries.push(self.active_entries.clone());
        index
    }
    fn edge_predicate(&self, id: usize) -> Option<EdgePredicate> {
        let is_atom = |id: usize| matches!(self.formulas[id], Formula::Atom(..));
        match self.formulas[id] {
            Formula::Atom(..) => Some(EdgePredicate::Atom(id)),
            Formula::Or(left, right) if is_atom(left) && is_atom(right) => {
                Some(EdgePredicate::Either(left, right))
            }
            _ => None,
        }
    }

    fn lower(
        &mut self,
        formula: &'a TemporalFormula,
        negative: bool,
        context: EvalContext<'_>,
        entries: &[usize],
        arena: &mut Arena,
    ) -> Result<usize, CoreError> {
        let previous = std::mem::replace(&mut self.active_entries, entries.to_vec());
        let result = self.lower_inner(formula, negative, context, entries, arena);
        self.active_entries = previous;
        result
    }
    fn lower_inner(
        &mut self,
        formula: &'a TemporalFormula,
        negative: bool,
        mut context: EvalContext<'_>,
        entries: &[usize],
        arena: &mut Arena,
    ) -> Result<usize, CoreError> {
        context.descend(arena)?;
        arena.tick()?;
        Ok(match formula {
            TemporalFormula::Call {
                arguments,
                captures,
                definition,
            } => {
                let definitions = self.definitions;
                let DefinitionBody::Temporal(formula) = &definitions
                    .get(*definition)
                    .ok_or_else(|| CoreError::protocol("Unknown safety definition ID"))?
                    .body
                else {
                    return Err(CoreError::protocol("Invalid safety call body kind"));
                };
                let frame = CallFrame::new(arguments, captures, context);
                let mut entries = entries.to_vec();
                entries.push(self.frame_sequence);
                self.frame_sequence += 1;
                self.lower(
                    formula,
                    negative,
                    EvalContext {
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..context
                    },
                    &entries,
                    arena,
                )?
            }
            TemporalFormula::Frame {
                arguments,
                captures,
                formula,
                ..
            } => {
                let frame = CallFrame::new(arguments, captures, context);
                let mut entries = entries.to_vec();
                entries.push(self.frame_sequence);
                self.frame_sequence += 1;
                self.lower(
                    formula,
                    negative,
                    EvalContext {
                        locals: &[],
                        frame: Some(&frame),
                        old: None,
                        ..context
                    },
                    &entries,
                    arena,
                )?
            }
            TemporalFormula::Atom { expression } => self.add(Formula::Atom(
                expression,
                negative,
                LexicalSnapshot {
                    locals: context.locals.to_vec(),
                    frame: context.frame.cloned(),
                    old: context.old,
                },
            )),
            TemporalFormula::Not { formula } => {
                self.lower(formula, !negative, context, entries, arena)?
            }
            TemporalFormula::And { left, right } | TemporalFormula::Or { left, right } => {
                let left = self.lower(left, negative, context, entries, arena)?;
                let right = self.lower(right, negative, context, entries, arena)?;
                if matches!(formula, TemporalFormula::And { .. }) != negative {
                    self.add(Formula::And(left, right))
                } else {
                    self.add(Formula::Or(left, right))
                }
            }
            TemporalFormula::Always { formula: inner }
            | TemporalFormula::Eventually { formula: inner } => {
                let child = self.lower(inner, negative, context, entries, arena)?;
                if matches!(formula, TemporalFormula::Eventually { .. }) != negative {
                    let truth = self.add(Formula::True);
                    self.add(Formula::Until(truth, child))
                } else if let Formula::Until(truth, condition) = self.formulas[child]
                    && matches!(self.formulas[truth], Formula::True)
                    && let Some(predicate) = self.edge_predicate(condition)
                {
                    // The freshly lowered eventuality has an acceptance
                    // entry. Reuse it for GF p, whose loop must visit p.
                    self.formulas[child] = Formula::Recurring(predicate);
                    child
                } else {
                    let falsity = self.add(Formula::False);
                    self.add(Formula::Release(falsity, child))
                }
            }
            TemporalFormula::Forall {
                bounds,
                formula: inner,
            }
            | TemporalFormula::Exists {
                bounds,
                formula: inner,
            } => {
                let conjunction = matches!(formula, TemporalFormula::Forall { .. }) != negative;
                let mut result = self.add(if conjunction {
                    Formula::True
                } else {
                    Formula::False
                });
                for entry in entries {
                    if self.lower_entered.insert(*entry) {
                        arena.consume(1)?;
                    }
                }
                visit_bindings(bounds, 0, context, arena, &mut |ctx, arena| {
                    let child = self.lower(inner, negative, ctx, entries, arena)?;
                    result = self.add(if conjunction {
                        Formula::And(result, child)
                    } else {
                        Formula::Or(result, child)
                    });
                    Ok(true)
                })?;
                result
            }
        })
    }
}
fn evaluate_atom(
    expression: &Expression,
    negative: bool,
    lexical: &LexicalSnapshot,
    ctx: EvalContext<'_>,
    arena: &mut Arena,
) -> Result<bool, CoreError> {
    let value = expression
        .eval(
            EvalContext {
                locals: &lexical.locals,
                frame: lexical.frame.as_ref(),
                old: lexical.old,
                reuse: false,
                ..ctx
            },
            arena,
        )?
        .boolean()?;
    Ok(value != negative)
}

#[derive(Clone, Copy)]
struct EdgePosition {
    source: usize,
    edge: usize,
}

#[derive(Clone, Copy)]
enum CachedTruth {
    Missing,
    False,
    True,
}

type AtomRows = Vec<Option<Vec<CachedTruth>>>;
const ATOM_CACHE_BYTES: usize = 64 * 1024 * 1024;
const _: () = assert!(std::mem::size_of::<CachedTruth>() == 1);

struct AtomCache {
    states: AtomRows,
    edges: AtomRows,
    state_count: usize,
    edge_count: usize,
    remaining: usize,
}

impl AtomCache {
    fn new(formulas: usize, state_count: usize, edge_count: usize) -> Self {
        Self {
            states: vec![None; formulas],
            edges: vec![None; formulas],
            state_count,
            edge_count,
            remaining: ATOM_CACHE_BYTES,
        }
    }

    fn evaluate(
        &mut self,
        pool: &Pool<'_>,
        id: usize,
        ctx: EvalContext<'_>,
        position: EdgePosition,
        arena: &mut Arena,
    ) -> Result<bool, CoreError> {
        let lookup = |row: &Option<Vec<CachedTruth>>, index: usize| match row.as_ref()?[index] {
            CachedTruth::Missing => None,
            CachedTruth::False => Some(false),
            CachedTruth::True => Some(true),
        };
        if let Some(value) = lookup(&self.states[id], position.source)
            .or_else(|| lookup(&self.edges[id], position.edge))
        {
            return Ok(value);
        }

        let Formula::Atom(expression, negative, lexical) = &pool.formulas[id] else {
            unreachable!("checked temporal atom");
        };
        let outer_reads_next = std::mem::replace(&mut arena.reads_next, false);
        let result = evaluate_atom(expression, *negative, lexical, ctx, arena);
        let reads_next = arena.reads_next;
        arena.reads_next |= outer_reads_next;
        let value = result?;

        // A top-level ENABLED in an edge context builds its own candidate successors.
        // Reads of those candidates do not read the graph edge's target.
        let enabled_here = matches!(expression, Expression::Enabled { .. })
            && !ctx.current.is_empty()
            && !ctx.prime;
        let (row, index, len) = if !reads_next || enabled_here {
            (&mut self.states[id], position.source, self.state_count)
        } else {
            (&mut self.edges[id], position.edge, self.edge_count)
        };
        if row.is_none() && len <= self.remaining {
            let mut values = Vec::new();
            if values.try_reserve_exact(len).is_ok() {
                values.resize(len, CachedTruth::Missing);
                *row = Some(values);
                self.remaining -= len;
            }
        }
        if let Some(values) = row {
            values[index] = if value {
                CachedTruth::True
            } else {
                CachedTruth::False
            };
        }
        Ok(value)
    }
}

impl EdgePredicate {
    fn evaluate(
        self,
        pool: &Pool<'_>,
        ctx: EvalContext<'_>,
        entered: &mut HashSet<usize>,
        cache: &mut AtomCache,
        position: EdgePosition,
        arena: &mut Arena,
    ) -> Result<bool, CoreError> {
        let mut atom = |id: usize, arena: &mut Arena| {
            arena.tick()?;
            enter(&pool.entries[id], entered, arena)?;
            cache.evaluate(pool, id, ctx, position, arena)
        };
        match self {
            Self::Atom(id) => atom(id, arena),
            Self::Either(left, right) => {
                let left = atom(left, arena)?;
                let right = atom(right, arena)?;
                Ok(left || right)
            }
        }
    }
}

fn enter(
    entries: &[usize],
    entered: &mut HashSet<usize>,
    arena: &mut Arena,
) -> Result<(), CoreError> {
    for entry in entries {
        if entered.insert(*entry) {
            arena.consume(1)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
enum Seen {
    Dense([u64; 4]),
    Sparse(HashSet<usize>),
}
impl Seen {
    fn new(formulas: usize) -> Self {
        if formulas <= 256 {
            Self::Dense([0; 4])
        } else {
            Self::Sparse(HashSet::new())
        }
    }
    fn insert(&mut self, id: usize) -> bool {
        match self {
            Self::Dense(words) => {
                let word = &mut words[id / 64];
                let mask = 1 << (id % 64);
                let fresh = *word & mask == 0;
                *word |= mask;
                fresh
            }
            Self::Sparse(set) => set.insert(id),
        }
    }
    fn contains(&self, id: usize) -> bool {
        match self {
            Self::Dense(words) => words[id / 64] & (1 << (id % 64)) != 0,
            Self::Sparse(set) => set.contains(&id),
        }
    }
}
#[derive(Clone)]
struct Expansion {
    todo: Vec<usize>,
    seen: Seen,
    entered: HashSet<usize>,
    next: Vec<usize>,
    pending: Vec<usize>,
}
struct Alternative {
    next: Vec<usize>,
    pending: Vec<usize>,
}
fn expand(
    pool: &Pool<'_>,
    required: &[usize],
    ctx: EvalContext<'_>,
    cache: &mut AtomCache,
    position: EdgePosition,
    arena: &mut Arena,
) -> Result<Vec<Alternative>, CoreError> {
    let mut stack = vec![Expansion {
        todo: required.to_vec(),
        seen: Seen::new(pool.formulas.len()),
        entered: HashSet::new(),
        next: vec![],
        pending: vec![],
    }];
    let mut result = vec![];
    'alternative: while let Some(mut state) = stack.pop() {
        while let Some(id) = state.todo.pop() {
            arena.tick()?;
            if !state.seen.insert(id) {
                continue;
            }
            enter(&pool.entries[id], &mut state.entered, arena)?;
            match &pool.formulas[id] {
                Formula::True => {}
                Formula::False => continue 'alternative,
                Formula::Atom(..) => {
                    if !cache.evaluate(pool, id, ctx, position, arena)? {
                        continue 'alternative;
                    }
                }
                Formula::And(left, right) => {
                    state.todo.push(*right);
                    state.todo.push(*left);
                }
                Formula::Or(left, right) => {
                    let mut other = state.clone();
                    other.todo.push(*right);
                    stack.push(other);
                    state.todo.push(*left);
                }
                Formula::Until(left, right) => {
                    let mut other = state.clone();
                    other.todo.push(*left);
                    other.next.push(id);
                    other.pending.push(id);
                    stack.push(other);
                    state.todo.push(*right);
                }
                Formula::Recurring(predicate) => {
                    state.next.push(id);
                    if !predicate.evaluate(pool, ctx, &mut state.entered, cache, position, arena)? {
                        state.pending.push(id);
                    }
                }
                Formula::Release(left, right) => {
                    let mut other = state.clone();
                    other.todo.push(*right);
                    other.next.push(id);
                    stack.push(other);
                    state.todo.push(*right);
                    state.todo.push(*left);
                }
            }
        }
        state.next.sort_unstable();
        state.next.dedup();
        state.pending.retain(|id| match pool.formulas[*id] {
            Formula::Until(_, right) => !state.seen.contains(right),
            Formula::Recurring(_) => true,
            _ => false,
        });
        state.pending.sort_unstable();
        state.pending.dedup();
        result.push(Alternative {
            next: state.next,
            pending: state.pending,
        });
    }
    Ok(result)
}
#[derive(Clone)]
struct ProductEdge {
    target: usize,
    graph_edge: usize,
    fairness: u64,
    pending: Vec<usize>,
}
impl ProductEdge {
    fn satisfies(&self, required: u64) -> bool {
        self.fairness & required == required
    }
}
type ProductLink = (usize, usize);
struct ProductNode {
    state: usize,
    required: Vec<usize>,
    parent: Option<ProductLink>,
}
struct Cycle {
    entry: usize,
    edges: Vec<ProductLink>,
}
struct Product {
    nodes: Vec<ProductNode>,
    edges: Vec<Vec<ProductEdge>>,
    lookup: HashMap<(usize, Vec<usize>), usize>,
    maximum: usize,
}
impl Product {
    fn node(
        &mut self,
        state: usize,
        required: Vec<usize>,
        parent: Option<ProductLink>,
    ) -> Result<usize, CoreError> {
        if let Some(index) = self.lookup.get(&(state, required.clone())) {
            return Ok(*index);
        }
        if self.nodes.len() == self.maximum {
            return Err(CoreError {
                code: "temporal-budget",
                message: "Temporal product node budget exhausted".into(),
            });
        }
        let index = self.nodes.len();
        self.lookup.insert((state, required.clone()), index);
        self.nodes.push(ProductNode {
            state,
            required,
            parent,
        });
        self.edges.push(vec![]);
        Ok(index)
    }
    fn path(
        &self,
        start: usize,
        end: usize,
        members: &HashSet<usize>,
        required: u64,
        arena: &mut Arena,
    ) -> Result<Vec<ProductLink>, CoreError> {
        if start == end {
            return Ok(vec![]);
        }
        let mut queue = VecDeque::from([start]);
        let mut parents = HashMap::from([(start, None)]);
        while let Some(source) = queue.pop_front() {
            arena.tick()?;
            for (index, edge) in self.edges[source].iter().enumerate() {
                if edge.satisfies(required)
                    && members.contains(&edge.target)
                    && !parents.contains_key(&edge.target)
                {
                    parents.insert(edge.target, Some((source, index)));
                    if edge.target == end {
                        let mut path = vec![];
                        let mut node = end;
                        while let Some(Some((source, index))) = parents.get(&node) {
                            path.push((*source, *index));
                            node = *source;
                        }
                        path.reverse();
                        return Ok(path);
                    }
                    queue.push_back(edge.target);
                }
            }
        }
        Err(CoreError::protocol("Broken temporal component"))
    }
    fn cycle_through(
        &self,
        component: &[usize],
        members: &HashSet<usize>,
        required: u64,
        selected: Vec<ProductLink>,
        arena: &mut Arena,
    ) -> Result<Cycle, CoreError> {
        let entry = component[0];
        let mut current = entry;
        let mut edges = vec![];
        for (source, index) in selected {
            edges.extend(self.path(current, source, members, required, arena)?);
            edges.push((source, index));
            current = self.edges[source][index].target;
        }
        edges.extend(self.path(current, entry, members, required, arena)?);
        Ok(Cycle { entry, edges })
    }

    fn accepting_cycle(
        &self,
        acceptance: &[usize],
        fairness: Option<&Fairness>,
        arena: &mut Arena,
    ) -> Result<Option<Cycle>, CoreError> {
        let mut scratch = Components::new(self.nodes.len());
        let components = scratch.find(self, 0..self.nodes.len(), |_| true, arena)?;
        let mut work: Vec<_> = components
            .into_iter()
            .rev()
            .map(|component| (component, 0))
            .collect();
        'component: while let Some((component, required)) = work.pop() {
            let entry = component[0];
            let members: HashSet<_> = component.iter().copied().collect();
            let within =
                |edge: &ProductEdge| edge.satisfies(required) && members.contains(&edge.target);
            if component.len() == 1 && !self.edges[entry].iter().any(within) {
                continue;
            }
            let mut selected = vec![];
            for obligation in acceptance {
                let mut witness = None;
                'find: for source in &component {
                    for (index, edge) in self.edges[*source].iter().enumerate() {
                        arena.tick()?;
                        if within(edge) && !edge.pending.contains(obligation) {
                            witness = Some((*source, index));
                            break 'find;
                        }
                    }
                }
                if let Some(edge) = witness {
                    selected.push(edge);
                } else {
                    continue 'component;
                }
            }

            if let Some(fairness) = fairness {
                let mut summary = ComponentLabels::new();
                for source in &component {
                    for (index, edge) in self.edges[*source].iter().enumerate() {
                        arena.tick()?;
                        if within(edge) {
                            summary.record(edge.fairness, (*source, index));
                        }
                    }
                }

                let mut witnesses = fairness.recurrence_bits();
                if witnesses & !summary.any != 0 {
                    continue;
                }
                let mut refined = required;
                for (q, p) in fairness.pair_bits() {
                    if summary.any & p != 0 {
                        witnesses |= p;
                    } else if summary.all & q == 0 {
                        // With no P edge in this component, a fair loop must
                        // stay entirely on Q edges. Recompute SCCs after the cut.
                        refined |= q;
                    }
                }
                if refined != required {
                    let components = scratch.find(
                        self,
                        component.iter().copied(),
                        |edge| edge.satisfies(refined) && members.contains(&edge.target),
                        arena,
                    )?;
                    work.extend(
                        components
                            .into_iter()
                            .rev()
                            .map(|component| (component, refined)),
                    );
                    continue;
                }
                for bit in set_bits(witnesses) {
                    selected.push(summary.witness[bit].expect("witness for a present label"));
                }
            }

            if selected.is_empty() {
                let Some(index) = self.edges[entry].iter().position(within) else {
                    continue;
                };
                selected.push((entry, index));
            }
            return self
                .cycle_through(&component, &members, required, selected, arena)
                .map(Some);
        }
        Ok(None)
    }
}

fn set_bits(mut mask: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let bit = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(bit)
    })
}

struct ComponentLabels {
    any: u64,
    all: u64,
    witness: [Option<ProductLink>; 64],
}

impl ComponentLabels {
    fn new() -> Self {
        Self {
            any: 0,
            all: u64::MAX,
            witness: [None; 64],
        }
    }

    fn record(&mut self, mask: u64, edge: ProductLink) {
        for bit in set_bits(mask & !self.any) {
            self.witness[bit] = Some(edge);
        }
        self.any |= mask;
        self.all &= mask;
    }
}

struct Components {
    visited: Vec<bool>,
    reverse: Vec<Vec<usize>>,
}

impl Components {
    fn new(size: usize) -> Self {
        Self {
            visited: vec![false; size],
            reverse: vec![vec![]; size],
        }
    }

    /// The filter keeps traversal within the supplied nodes and, during
    /// refinement, restricts it to edges that survived earlier cuts.
    fn find(
        &mut self,
        product: &Product,
        nodes: impl Iterator<Item = usize> + Clone,
        allows: impl Fn(&ProductEdge) -> bool,
        arena: &mut Arena,
    ) -> Result<Vec<Vec<usize>>, CoreError> {
        let mut order = vec![];
        for root in nodes.clone() {
            if self.visited[root] {
                continue;
            }
            self.visited[root] = true;
            let mut stack = vec![(root, 0)];
            while let Some((node, position)) = stack.last_mut() {
                arena.tick()?;
                if let Some(edge) = product.edges[*node].get(*position) {
                    *position += 1;
                    if !self.visited[edge.target] && allows(edge) {
                        self.visited[edge.target] = true;
                        stack.push((edge.target, 0));
                    }
                } else {
                    order.push(*node);
                    stack.pop();
                }
            }
        }
        for source in nodes.clone() {
            self.visited[source] = false;
            for edge in &product.edges[source] {
                arena.tick()?;
                if allows(edge) {
                    self.reverse[edge.target].push(source);
                }
            }
        }
        let mut components = vec![];
        for root in order.into_iter().rev() {
            if self.visited[root] {
                continue;
            }
            self.visited[root] = true;
            let mut component = vec![];
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                arena.tick()?;
                component.push(node);
                for parent in &self.reverse[node] {
                    if !self.visited[*parent] {
                        self.visited[*parent] = true;
                        stack.push(*parent);
                    }
                }
            }
            component.sort_unstable();
            components.push(component);
        }
        for source in nodes {
            self.visited[source] = false;
            self.reverse[source].clear();
        }
        Ok(components)
    }
}

struct TemporalGraph<'a> {
    values: &'a [Scalar],
    width: usize,
    edges: &'a [Vec<GraphEdge>],
    offsets: Vec<usize>,
    edge_count: usize,
}

impl TemporalGraph<'_> {
    fn state(&self, index: usize) -> &[Scalar] {
        &self.values[index * self.width..(index + 1) * self.width]
    }

    fn build_product(
        &self,
        pool: &Pool<'_>,
        root: usize,
        roots: &[usize],
        maximum: usize,
        mut labels: Option<Labels<'_>>,
        arena: &mut Arena,
    ) -> Result<Product, CoreError> {
        let mut cache = AtomCache::new(pool.formulas.len(), self.edges.len(), self.edge_count);
        let mut product = Product {
            nodes: vec![],
            edges: vec![],
            lookup: HashMap::new(),
            maximum,
        };
        for state in roots {
            product.node(*state, vec![root], None)?;
        }
        let mut index = 0;
        let mut next = Vec::with_capacity(self.width);
        while index < product.nodes.len() {
            arena.tick()?;
            let source = product.nodes[index].state;
            let required = product.nodes[index].required.clone();
            let current = self.state(source);
            for (ordinal, edge) in self.edges[source].iter().enumerate() {
                next.clear();
                next.extend(self.state(edge.target).iter().copied().map(Some));
                let ctx = EvalContext::new(current, &next);
                let position = EdgePosition {
                    source,
                    edge: self.offsets[source] + ordinal,
                };
                // The combined tableau evaluates fairness before the property
                // can prune this edge. Keep that evaluation for type errors.
                let fairness = match &mut labels {
                    Some(labels) => labels.evaluate(pool, ctx, &mut cache, position, arena)?,
                    None => 0,
                };
                for alternative in expand(pool, &required, ctx, &mut cache, position, arena)? {
                    arena.tick()?;
                    let link = (index, product.edges[index].len());
                    let target = product.node(edge.target, alternative.next, Some(link))?;
                    product.edges[index].push(ProductEdge {
                        target,
                        graph_edge: ordinal,
                        fairness,
                        pending: alternative.pending,
                    });
                }
            }
            index += 1;
        }
        Ok(product)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check(
    program: &SafetyProgram,
    bounds: SafetyBounds,
    values: &[Scalar],
    width: usize,
    graph: &[Vec<GraphEdge>],
    roots: &[usize],
    arena: &mut Arena,
) -> Result<Option<SafetyViolation>, CoreError> {
    let mut edge_count = 0;
    let offsets: Vec<_> = graph
        .iter()
        .map(|edges| {
            let offset = edge_count;
            edge_count += edges.len();
            offset
        })
        .collect();
    let graph = TemporalGraph {
        values,
        width,
        edges: graph,
        offsets,
        edge_count,
    };
    let maximum = bounds.max_temporal_nodes.unwrap_or(bounds.max_states) as usize;
    let force_tableau = std::env::var_os("RTLC_FAIRNESS_TABLEAU").is_some_and(|value| value == "1");
    for property in &program.properties {
        let mut pool = Pool {
            definitions: program.definitions.as_deref().unwrap_or_default(),
            formulas: vec![],
            acceptance: vec![],
            frame_sequence: 0,
            entries: vec![],
            active_entries: vec![],
            lower_entered: HashSet::new(),
        };
        let context = EvalContext::new(&[], &[]);
        let root = pool.lower(&property.formula, true, context, &[], arena)?;
        let property_acceptance = pool.acceptance.len();
        let mut combined = root;
        let mut conjuncts = Vec::with_capacity(program.fairness.len());
        for fairness in &program.fairness {
            let fairness = pool.lower(fairness, false, context, &[], arena)?;
            combined = pool.add(Formula::And(fairness, combined));
            conjuncts.push(fairness);
        }
        if matches!(pool.formulas[combined], Formula::False) {
            return Err(CoreError::protocol(
                "Temporal formula is a tautology (its negation is unsatisfiable)",
            ));
        }

        let mut separated = None;
        // A persistence clause introduces an Until. With recurrences alone,
        // the original tableau does not branch on fairness.
        if !force_tableau
            && pool.acceptance[property_acceptance..]
                .iter()
                .any(|id| matches!(pool.formulas[*id], Formula::Until(..)))
        {
            separated = Fairness::classify(&pool, conjuncts, arena)?;
        }
        let labels = separated
            .as_ref()
            .and_then(|fairness| Labels::new(fairness, graph.edge_count));
        let candidate = match labels {
            Some(labels) => {
                match graph.build_product(&pool, root, roots, maximum, Some(labels), arena) {
                    Ok(product) => Some(product),
                    // Separation can visit an expression that the original
                    // formula would prune. All work stays charged to the same budget.
                    Err(error) if matches!(error.code, "protocol" | "value") => None,
                    Err(error)
                        if error.code == "evaluation-budget" && arena.work < bounds.max_work =>
                    {
                        None
                    }
                    Err(error) => return Err(error),
                }
            }
            None => None,
        };
        let (product, acceptance, fairness) = if let Some(product) = candidate {
            (
                product,
                &pool.acceptance[..property_acceptance],
                separated.as_ref(),
            )
        } else {
            (
                graph.build_product(&pool, combined, roots, maximum, None, arena)?,
                pool.acceptance.as_slice(),
                None,
            )
        };

        if let Some(cycle) = product.accepting_cycle(acceptance, fairness, arena)? {
            let mut prefix = vec![];
            let mut current = cycle.entry;
            while let Some((source, index)) = product.nodes[current].parent {
                prefix.push((source, index));
                current = source;
            }
            prefix.reverse();
            let loop_start = prefix.len();
            let (closing, cycle) = cycle.edges.split_last().expect("nonempty temporal cycle");
            let label = |(source, index): ProductLink| {
                let edge = &product.edges[source][index];
                graph.edges[product.nodes[source].state][edge.graph_edge]
                    .action
                    .map(|index| program.next[index].name.clone())
                    .unwrap_or_else(|| "<stuttering>".into())
            };
            let trace_step = |node: usize, action| -> Result<SafetyTraceStep, CoreError> {
                Ok(SafetyTraceStep {
                    action,
                    values: graph
                        .state(product.nodes[node].state)
                        .iter()
                        .map(|value| arena.portable(*value))
                        .collect::<Result<_, _>>()?,
                })
            };
            let mut trace = vec![trace_step(current, None)?];
            for (source, index) in prefix.into_iter().chain(cycle.iter().copied()) {
                let edge = &product.edges[source][index];
                trace.push(trace_step(edge.target, Some(label((source, index))))?);
            }
            return Ok(Some(SafetyViolation {
                name: property.name.clone(),
                trace,
                loop_start: Some(loop_start),
                loop_action: Some(label(*closing)),
            }));
        }
    }
    Ok(None)
}
