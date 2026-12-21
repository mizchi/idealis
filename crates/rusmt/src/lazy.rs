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
use crate::{Edge, Formula, Problem, Solution, Stats, Variable};
use num_bigint::BigInt;
use num_traits::Zero;
use std::collections::HashMap;
use std::sync::Arc;

struct Clauses {
    clauses: Vec<Vec<Lit>>,
    variables: usize,
    /// The literal of each encoded formula node, by address.
    encoded: HashMap<*const Formula, Lit>,
    /// The literal of each difference constraint `to - from <= bound`.
    edges: HashMap<(usize, usize, BigInt), Lit>,
    /// The edge of each edge literal's variable.
    atoms: Vec<(usize, Edge)>,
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
    /// Tseitin: a literal equivalent to `formula`.
    fn encode(&mut self, formula: &Arc<Formula>) -> Lit {
        let address = Arc::as_ptr(formula);
        if let Some(lit) = self.encoded.get(&address) {
            return *lit;
        }
        let lit = match formula.as_ref() {
            Formula::Constant(value) => {
                let truth = self.truth();
                if *value { truth } else { negate(truth) }
            }
            Formula::Boolean(slot) => (*slot as Lit) << 1,
            Formula::Edge(edge) => self.edge(edge),
            Formula::Not(inner) => negate(self.encode(inner)),
            Formula::And(children) | Formula::Or(children) => {
                let conjunction = matches!(formula.as_ref(), Formula::And(_));
                // An `or` is the negated `and` of negated children.
                let children: Vec<Lit> = children
                    .iter()
                    .map(|child| {
                        let lit = self.encode(child);
                        if conjunction { lit } else { negate(lit) }
                    })
                    .collect();
                let all = self.fresh();
                for child in &children {
                    self.clauses.push(vec![negate(all), *child]);
                }
                let mut back: Vec<Lit> = children.iter().map(|child| negate(*child)).collect();
                back.push(all);
                self.clauses.push(back);
                if conjunction { all } else { negate(all) }
            }
            Formula::Iff(left, right) => {
                let (a, b) = (self.encode(left), self.encode(right));
                let same = self.fresh();
                self.clauses.extend([
                    vec![negate(same), negate(a), b],
                    vec![negate(same), a, negate(b)],
                    vec![same, a, b],
                    vec![same, negate(a), negate(b)],
                ]);
                same
            }
        };
        self.encoded.insert(address, lit);
        lit
    }
}

/// Bellman-Ford from a virtual source: the distances, or the indices of the
/// edges of one negative cycle.
fn distances(
    nodes: usize,
    edges: &[Edge],
    budget: &mut Budget<'_>,
) -> Result<Result<Vec<BigInt>, Vec<usize>>, ()> {
    let mut values = vec![BigInt::zero(); nodes];
    let mut through: Vec<Option<usize>> = vec![None; nodes];
    let mut last = None;
    for _ in 0..nodes {
        last = None;
        for (index, edge) in edges.iter().enumerate() {
            budget.tick()?;
            budget.stats.relaxations += 1;
            let candidate = &values[edge.from] + &edge.bound;
            if candidate < values[edge.to] {
                values[edge.to] = candidate;
                through[edge.to] = Some(index);
                last = Some(edge.to);
            }
        }
        if last.is_none() {
            return Ok(Ok(values));
        }
    }
    // A node relaxed in pass `nodes` leads back into a cycle within `nodes`
    // steps along the edges that last lowered each node.
    let mut node = last.expect("relaxed in the last pass");
    for _ in 0..nodes {
        node = edges[through[node].expect("lowered")].from;
    }
    let start = node;
    let mut cycle = vec![];
    loop {
        let index = through[node].expect("lowered");
        cycle.push(index);
        node = edges[index].from;
        if node == start {
            return Ok(Err(cycle));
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
            edges: HashMap::new(),
            atoms: vec![],
            truth: None,
        };
        for (formula, positive) in &todo {
            let lit = clauses.encode(formula);
            clauses
                .clauses
                .push(vec![if *positive { lit } else { negate(lit) }]);
        }
        let mut solver = Solver::new(clauses.variables);
        for clause in &clauses.clauses {
            solver.add(clause);
        }
        let nodes = self.integers + 1;
        loop {
            let mut budget = Budget {
                stats: &mut stats,
                limit: max_work,
            };
            let model = match solver.solve(&mut budget) {
                Err(()) => return Self::finished("unknown", stats, Some("work")),
                Ok(None) => return Self::finished("unsat", stats, None),
                Ok(Some(model)) => model,
            };
            budget.stats.branches += 1;
            let mut edges = self.anchors.clone();
            let mut sources: Vec<Option<Lit>> = vec![None; edges.len()];
            for (variable, edge) in &clauses.atoms {
                let lit = (*variable as Lit) << 1;
                if model[*variable] {
                    edges.push(edge.clone());
                    sources.push(Some(lit));
                } else {
                    edges.push(Edge {
                        from: edge.to,
                        to: edge.from,
                        bound: -&edge.bound - 1,
                    });
                    sources.push(Some(negate(lit)));
                }
            }
            match distances(nodes, &edges, &mut budget) {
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
                    let mut solution = Self::finished("sat", stats, None);
                    for (name, (variable, _)) in self.variables.iter() {
                        match variable {
                            Variable::Int(slot) => {
                                solution.values.insert(
                                    name.clone(),
                                    (&values[*slot] - &values[0]).to_string(),
                                );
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
