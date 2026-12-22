//! `solve_cdcl` (plan 0176): the formula in clauses over its Boolean and
//! difference-constraint atoms, solved by CDCL; each full assignment is
//! checked against the difference constraints, and a negative cycle adds the
//! clause that rules out its atoms together.
//!
//! The splitting search of `solve` copies the state at every disjunction and
//! never learns, so refuting a formula of a dozen Booleans can exhaust the
//! work budget. It is kept as `solve` because saved runs replay its exact
//! work and models.
use crate::cdcl::{Budget, Lit, Solver, negate};
use crate::lia::{self, Outcome, Row};
use crate::{Edge, Formula, Inequality, Problem, Solution, Stats, Variable};
use num_bigint::BigInt;
use num_traits::Zero;
use std::collections::HashMap;
use std::sync::Arc;

const POSITIVE: u8 = 1;
const NEGATIVE: u8 = 2;

fn swap(polarity: u8) -> u8 {
    (polarity & POSITIVE) << 1 | (polarity & NEGATIVE) >> 1
}

struct Clauses {
    clauses: Vec<Vec<Lit>>,
    variables: usize,
    /// The literal of each encoded formula node, by address, and the
    /// polarities (`POSITIVE`, `NEGATIVE`) whose clauses it has.
    encoded: HashMap<*const Formula, (Lit, u8)>,
    /// The polarities in which each edge atom's variable occurs.
    occurs: HashMap<usize, u8>,
    /// The literal of each difference constraint `to - from <= bound`.
    edges: HashMap<(usize, usize, BigInt), Lit>,
    /// The edge of each edge literal's variable.
    atoms: Vec<(usize, Edge)>,
    /// The literal of each linear constraint, and the constraint of each
    /// linear literal's variable (plan 0177).
    linears: HashMap<(Vec<(usize, BigInt)>, BigInt), Lit>,
    linear_atoms: Vec<(usize, Inequality)>,
    truth: Option<Lit>,
}

impl Clauses {
    fn fresh(&mut self) -> Lit {
        self.variables += 1;
        ((self.variables - 1) as Lit) << 1
    }
    fn truth(&mut self) -> Lit {
        if let Some(lit) = self.truth {
            return lit;
        }
        let lit = self.fresh();
        self.clauses.push(vec![lit]);
        self.truth = Some(lit);
        lit
    }
    fn edge(&mut self, edge: &Edge) -> Lit {
        let key = (edge.from, edge.to, edge.bound.clone());
        if let Some(lit) = self.edges.get(&key) {
            return *lit;
        }
        // Over the integers, `not (to - from <= b)` is `from - to <= -b - 1`.
        let complement = (edge.to, edge.from, -&edge.bound - 1);
        if let Some(lit) = self.edges.get(&complement) {
            return negate(*lit);
        }
        let lit = self.fresh();
        self.edges.insert(key, lit);
        self.atoms.push((self.variables - 1, edge.clone()));
        lit
    }
    fn linear(&mut self, inequality: &Inequality) -> Lit {
        let key = (inequality.terms.clone(), inequality.bound.clone());
        if let Some(lit) = self.linears.get(&key) {
            return *lit;
        }
        // Over the integers, `not (sum <= b)` is `-sum <= -b - 1`.
        let complement = (
            inequality
                .terms
                .iter()
                .map(|(slot, c)| (*slot, -c))
                .collect(),
            -&inequality.bound - 1,
        );
        if let Some(lit) = self.linears.get(&complement) {
            return negate(*lit);
        }
        let lit = self.fresh();
        self.linears.insert(key, lit);
        self.linear_atoms
            .push((self.variables - 1, inequality.clone()));
        lit
    }
    /// Plaisted-Greenbaum: a literal that implies `formula` when the
    /// literal is true (`POSITIVE`) and is implied by it (`NEGATIVE`), as
    /// `polarity` asks. A full Tseitin encoding makes every atom occur in
    /// both polarities, so the theory check had to assert the negation of
    /// every false atom, such as the rank comparisons of a reachability
    /// that only ever need to hold, not to fail (plan 0177).
    fn encode(&mut self, formula: &Arc<Formula>, polarity: u8) -> Lit {
        let address = Arc::as_ptr(formula);
        let (lit, done) = match self.encoded.get(&address) {
            Some(found) => *found,
            None => {
                let lit = match formula.as_ref() {
                    Formula::Constant(value) => {
                        let truth = self.truth();
                        if *value { truth } else { negate(truth) }
                    }
                    Formula::Boolean(slot) => (*slot as Lit) << 1,
                    Formula::Edge(edge) => self.edge(edge),
                    Formula::Linear(inequality) => self.linear(inequality),
                    Formula::Not(_) | Formula::And(_) | Formula::Or(_) | Formula::Iff(..) => {
                        self.fresh()
                    }
                };
                (lit, 0)
            }
        };
        let need = polarity & !done;
        self.encoded.insert(address, (lit, done | polarity));
        if need == 0 {
            return lit;
        }
        match formula.as_ref() {
            Formula::Constant(_) | Formula::Boolean(_) => {}
            Formula::Edge(_) | Formula::Linear(_) => {
                // The atom's own variable, in the polarity it occurs.
                let flipped = lit & 1 == 1;
                let occurs = if flipped { swap(need) } else { need };
                *self.occurs.entry((lit >> 1) as usize).or_default() |= occurs;
            }
            Formula::Not(inner) => {
                let inner = self.encode(inner, swap(need));
                if need & POSITIVE != 0 {
                    self.clauses.push(vec![negate(lit), negate(inner)]);
                }
                if need & NEGATIVE != 0 {
                    self.clauses.push(vec![lit, inner]);
                }
            }
            Formula::And(children) | Formula::Or(children) => {
                let conjunction = matches!(formula.as_ref(), Formula::And(_));
                let children: Vec<Lit> = children
                    .iter()
                    .map(|child| self.encode(child, need))
                    .collect();
                // lit -> each child (and) / some child (or), and back.
                if need & POSITIVE != 0 {
                    if conjunction {
                        for child in &children {
                            self.clauses.push(vec![negate(lit), *child]);
                        }
                    } else {
                        let mut some = children.clone();
                        some.push(negate(lit));
                        self.clauses.push(some);
                    }
                }
                if need & NEGATIVE != 0 {
                    if conjunction {
                        let mut all: Vec<Lit> = children.iter().map(|c| negate(*c)).collect();
                        all.push(lit);
                        self.clauses.push(all);
                    } else {
                        for child in &children {
                            self.clauses.push(vec![lit, negate(*child)]);
                        }
                    }
                }
            }
            Formula::Iff(left, right) => {
                let both = POSITIVE | NEGATIVE;
                let (a, b) = (self.encode(left, both), self.encode(right, both));
                if need & POSITIVE != 0 {
                    self.clauses.extend([
                        vec![negate(lit), negate(a), b],
                        vec![negate(lit), a, negate(b)],
                    ]);
                }
                if need & NEGATIVE != 0 {
                    self.clauses
                        .extend([vec![lit, a, b], vec![lit, negate(a), negate(b)]]);
                }
            }
        }
        lit
    }
}

/// The difference constraints of the assigned atoms, with the literal each
/// comes from (none for the anchors). An atom whose assigned polarity the
/// formula lacks is left out: the formula is monotone in it, so its value
/// cannot make the formula false.
fn constraints<'e>(
    anchors: &'e [Edge],
    atoms: &'e [Choice],
    value: impl Fn(usize) -> Option<bool>,
) -> (Vec<&'e Edge>, Vec<Option<Lit>>) {
    let mut edges: Vec<&Edge> = anchors.iter().collect();
    let mut sources: Vec<Option<Lit>> = vec![None; edges.len()];
    for choice in atoms {
        let Some(assigned) = value(choice.variable) else {
            continue;
        };
        let lit = (choice.variable as Lit) << 1;
        let (edge, lit) = if assigned {
            (&choice.holds, lit)
        } else {
            (&choice.fails, negate(lit))
        };
        if let Some(edge) = edge {
            edges.push(edge);
            sources.push(Some(lit));
        }
    }
    (edges, sources)
}

/// An edge atom with the edge each assignment adds, none where the formula
/// lacks that polarity. Deciding these once spares every theory check a
/// lookup and a copy of the bound per atom (plan 0177).
struct Choice {
    variable: usize,
    holds: Option<Edge>,
    fails: Option<Edge>,
}

fn choices(atoms: &[(usize, Edge)], occurs: &HashMap<usize, u8>) -> Vec<Choice> {
    atoms
        .iter()
        .map(|(variable, edge)| {
            let occurs = occurs.get(variable).copied().unwrap_or(0);
            Choice {
                variable: *variable,
                holds: (occurs & POSITIVE != 0).then(|| edge.clone()),
                fails: (occurs & NEGATIVE != 0).then(|| Edge {
                    from: edge.to,
                    to: edge.from,
                    bound: -&edge.bound - 1,
                }),
            }
        })
        .collect()
}

/// Shortest paths from a virtual source to every node, relaxing only the
/// edges out of nodes whose distance changed (a queue-based Bellman-Ford):
/// the distances, or the indices of the edges of one negative cycle.
/// Relaxing every edge in every pass spent nearly all the work on a
/// closure over 80 atoms, whose conditions have tens of thousands of edges.
///
/// The search starts from `start`, distances that satisfied the edges of an
/// earlier check (plan 0177). They satisfy every subset of those edges, so
/// only the edges they break are relaxed first: a check after one more
/// assignment touches the nodes that assignment moves, not every node.
fn distances(
    nodes: usize,
    edges: &[&Edge],
    start: &[BigInt],
    budget: &mut Budget<'_>,
) -> Result<Result<Vec<BigInt>, Vec<usize>>, ()> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    for (index, edge) in edges.iter().enumerate() {
        out[edge.from].push(index);
    }
    let mut values = start.to_vec();
    let mut through: Vec<Option<usize>> = vec![None; nodes];
    // Edges on the path that last lowered each node.
    let mut length = vec![0usize; nodes];
    let mut queued = vec![false; nodes];
    let mut queue = std::collections::VecDeque::new();
    for edge in edges {
        if !queued[edge.from] && &values[edge.from] + &edge.bound < values[edge.to] {
            queued[edge.from] = true;
            queue.push_back(edge.from);
        }
    }
    while let Some(node) = queue.pop_front() {
        queued[node] = false;
        for &index in &out[node] {
            budget.tick()?;
            budget.stats.relaxations += 1;
            let edge = &edges[index];
            let candidate = &values[node] + &edge.bound;
            if candidate >= values[edge.to] {
                continue;
            }
            values[edge.to] = candidate;
            through[edge.to] = Some(index);
            length[edge.to] = length[node] + 1;
            if length[edge.to] >= nodes
                && let Some(cycle) = cycle_through(edge.to, nodes, edges, &through)
            {
                return Ok(Err(cycle));
            }
            if !queued[edge.to] {
                queued[edge.to] = true;
                queue.push_back(edge.to);
            }
        }
    }
    Ok(Ok(values))
}

/// A cycle of the edges that last lowered each node, reached by walking
/// back from `node`; every such cycle is negative.
fn cycle_through(
    node: usize,
    nodes: usize,
    edges: &[&Edge],
    through: &[Option<usize>],
) -> Option<Vec<usize>> {
    let mut visited = vec![false; nodes];
    let mut at = node;
    while !visited[at] {
        visited[at] = true;
        at = edges[through[at]?].from;
    }
    let start = at;
    let mut cycle = vec![];
    loop {
        let index = through[at]?;
        cycle.push(index);
        at = edges[index].from;
        if at == start {
            return Some(cycle);
        }
    }
}

impl Problem {
    /// Solves like `solve`, by clause learning over the Boolean structure
    /// and difference logic for the integers (plan 0176). Answers agree with
    /// `solve`; the work counted and the model found can differ.
    pub fn solve_cdcl(&self, max_work: u32) -> Solution {
        self.solve_cdcl_with(max_work, vec![(self.root.clone(), true)])
    }

    pub(crate) fn solve_cdcl_with(
        &self,
        max_work: u32,
        todo: Vec<(Arc<Formula>, bool)>,
    ) -> Solution {
        let mut stats = Stats::default();
        let mut clauses = Clauses {
            clauses: vec![],
            variables: self.booleans,
            encoded: HashMap::new(),
            occurs: HashMap::new(),
            edges: HashMap::new(),
            atoms: vec![],
            linears: HashMap::new(),
            linear_atoms: vec![],
            truth: None,
        };
        for (formula, positive) in &todo {
            let polarity = if *positive { POSITIVE } else { NEGATIVE };
            let lit = clauses.encode(formula, polarity);
            clauses
                .clauses
                .push(vec![if *positive { lit } else { negate(lit) }]);
        }
        let mut solver = Solver::new(clauses.variables);
        for clause in &clauses.clauses {
            solver.add(clause);
        }
        let nodes = self.integers + 1;
        let choices = choices(&clauses.atoms, &clauses.occurs);
        let mut by_variable: Vec<Option<usize>> = vec![None; clauses.variables];
        for (at, choice) in choices.iter().enumerate() {
            by_variable[choice.variable] = Some(at);
        }
        // Distances that satisfy the last edges found consistent.
        let mut potential = vec![BigInt::zero(); nodes];
        loop {
            let mut budget = Budget {
                stats: &mut stats,
                limit: max_work,
            };
            let anchors = &self.anchors;
            let potential_in = &mut potential;
            // The edges of the trail so far, and how many there were before
            // each trail position: a check extends them by the new part of
            // the trail instead of visiting every atom.
            let mut edges: Vec<&Edge> = anchors.iter().collect();
            let mut sources: Vec<Option<Lit>> = vec![None; edges.len()];
            let mut marks: Vec<usize> = Vec::new();
            let by_variable = &by_variable;
            let choices = &choices;
            let mut theory =
                |_: &[Option<bool>], trail: &[Lit], kept: usize, budget: &mut Budget<'_>| {
                    if kept < marks.len() {
                        edges.truncate(marks[kept]);
                        sources.truncate(marks[kept]);
                        marks.truncate(kept);
                    }
                    for &lit in &trail[marks.len()..] {
                        marks.push(edges.len());
                        let Some(at) = by_variable.get((lit >> 1) as usize).copied().flatten()
                        else {
                            continue;
                        };
                        let choice: &Choice = &choices[at];
                        let edge = if lit & 1 == 0 {
                            &choice.holds
                        } else {
                            &choice.fails
                        };
                        if let Some(edge) = edge {
                            edges.push(edge);
                            sources.push(Some(lit));
                        }
                    }
                    Ok(match distances(nodes, &edges, potential_in, budget)? {
                        Ok(found) => {
                            *potential_in = found;
                            None
                        }
                        Err(cycle) => Some(
                            cycle
                                .iter()
                                .filter_map(|index| sources[*index].map(negate))
                                .collect(),
                        ),
                    })
                };
            let model = match solver.solve_with(&mut budget, &mut theory) {
                Err(()) => return Self::finished("unknown", stats, Some("work")),
                Ok(None) => return Self::finished("unsat", stats, None),
                Ok(Some(model)) => model,
            };
            budget.stats.branches += 1;
            let (edges, sources) = constraints(&self.anchors, choices, |v| Some(model[v]));
            match distances(nodes, &edges, &potential, &mut budget) {
                Err(()) => return Self::finished("unknown", stats, Some("work")),
                Ok(Err(cycle)) => {
                    let blocked: Vec<Lit> = cycle
                        .iter()
                        .filter_map(|index| sources[*index].map(negate))
                        .collect();
                    if blocked.is_empty() {
                        return Self::finished("unsat", stats, None);
                    }
                    solver.add(&blocked);
                }
                Ok(Ok(values)) => {
                    let integers = match linear(
                        &clauses.linear_atoms,
                        &clauses.occurs,
                        &model,
                        &edges,
                        &sources,
                        nodes,
                        &mut budget,
                    ) {
                        Err(()) => return Self::finished("unknown", stats, Some("work")),
                        Ok(Err(blocked)) => {
                            if blocked.is_empty() {
                                return Self::finished("unsat", stats, None);
                            }
                            solver.add(&blocked);
                            continue;
                        }
                        Ok(Ok(integers)) => integers,
                    };
                    let mut solution = Self::finished("sat", stats, None);
                    for (name, (variable, _)) in self.variables.iter() {
                        match variable {
                            Variable::Int(slot) => {
                                let value = integers
                                    .get(slot)
                                    .cloned()
                                    .unwrap_or_else(|| &values[*slot] - &values[0]);
                                solution.values.insert(name.clone(), value.to_string());
                            }
                            Variable::Bool(slot) => {
                                solution.booleans.insert(name.clone(), model[*slot]);
                            }
                        }
                    }
                    return solution;
                }
            }
        }
    }
}

fn find(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
}

/// The full assignment's linear constraints, with the difference
/// constraints that share a variable with them, decided by `lia`: integer
/// values for their variables, or the negated literals of a conflict. The
/// other difference constraints have no variable in common, so their
/// shortest-path values stand.
fn linear(
    atoms: &[(usize, Inequality)],
    occurs: &HashMap<usize, u8>,
    model: &[bool],
    edges: &[&Edge],
    sources: &[Option<Lit>],
    nodes: usize,
    budget: &mut Budget<'_>,
) -> Result<Result<HashMap<usize, BigInt>, Vec<Lit>>, ()> {
    let mut rows: Vec<Row> = Vec::new();
    let mut origins: Vec<Option<Lit>> = Vec::new();
    for (variable, inequality) in atoms {
        let assigned = model[*variable];
        let needed = if assigned { POSITIVE } else { NEGATIVE };
        if occurs.get(variable).copied().unwrap_or(0) & needed == 0 {
            continue;
        }
        let lit = (*variable as Lit) << 1;
        rows.push(if assigned {
            Row {
                terms: inequality.terms.clone(),
                bound: inequality.bound.clone(),
            }
        } else {
            Row {
                terms: inequality.terms.iter().map(|(s, c)| (*s, -c)).collect(),
                bound: -&inequality.bound - 1,
            }
        });
        origins.push(Some(if assigned { lit } else { negate(lit) }));
    }
    if rows.is_empty() {
        return Ok(Ok(HashMap::new()));
    }
    // Slot 0 is the constant zero and joins nothing.
    let mut parent: Vec<usize> = (0..nodes).collect();
    let join = |parent: &mut Vec<usize>, a: usize, b: usize| {
        if a != 0 && b != 0 {
            let (a, b) = (find(parent, a), find(parent, b));
            parent[a] = b;
        }
    };
    for row in &rows {
        for pair in row.terms.windows(2) {
            join(&mut parent, pair[0].0, pair[1].0);
        }
    }
    for edge in edges {
        join(&mut parent, edge.from, edge.to);
    }
    let linked: std::collections::HashSet<usize> = rows
        .iter()
        .flat_map(|row| row.terms.iter().map(|(slot, _)| *slot))
        .filter(|slot| *slot != 0)
        .map(|slot| find(&mut parent, slot))
        .collect();
    for (edge, source) in edges.iter().zip(sources) {
        let touches = [edge.from, edge.to]
            .iter()
            .any(|slot| *slot != 0 && linked.contains(&find(&mut parent, *slot)));
        if touches {
            rows.push(Row {
                terms: vec![(edge.to, BigInt::from(1)), (edge.from, BigInt::from(-1))],
                bound: edge.bound.clone(),
            });
            origins.push(*source);
        }
    }
    Ok(match lia::solve(&rows, budget)? {
        Outcome::Sat(values) => Ok(values.into_iter().collect()),
        Outcome::Conflict(indices) => Err(indices
            .iter()
            .filter_map(|index| origins[*index].map(negate))
            .collect()),
    })
}
