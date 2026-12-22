//! A small CDCL SAT solver: two watched literals, first-UIP clause
//! learning, non-chronological backjumping, activity-ordered decisions with
//! saved phases and Luby restarts. Every propagated literal and every
//! conflict spends one unit of work.
//!
//! Copied from ralloy's solver (plan 0085) for `solve_cdcl` (plan 0176), and
//! extended with clauses added between solves. Not shared as a crate: rusmt
//! stays free of ralloy, and a crate of its own for 350 lines would add a
//! Wasm package and a support ledger to maintain.
use crate::Stats;

const ABSENT: usize = usize::MAX;

/// A theory check of a partial assignment, by variable: a clause of false
/// literals when it is inconsistent.
/// A theory check of the assignment: the values, the trail, and how much
/// of the trail is unchanged since the last check, so that a theory can
/// keep what it derived from that prefix (plan 0177).
pub(crate) type Theory<'t> =
    dyn FnMut(&[Option<bool>], &[Lit], usize, &mut Budget<'_>) -> Result<Option<Vec<Lit>>, ()> + 't;

pub(crate) struct Budget<'a> {
    pub stats: &'a mut Stats,
    pub limit: u32,
}
impl Budget<'_> {
    pub(crate) fn tick(&mut self) -> Result<(), ()> {
        self.stats.tick(self.limit)
    }
}

/// `variable * 2 + negated`.
pub(crate) type Lit = u32;
pub(crate) fn var(lit: Lit) -> usize {
    (lit >> 1) as usize
}
pub(crate) fn negate(lit: Lit) -> Lit {
    lit ^ 1
}

pub(crate) struct Solver {
    clauses: Vec<Vec<Lit>>,
    /// Clauses watching each literal; visited when it becomes false.
    watches: Vec<Vec<usize>>,
    /// Per variable: `None` unassigned, `Some(value)`.
    values: Vec<Option<bool>>,
    levels: Vec<usize>,
    reasons: Vec<Option<usize>>,
    trail: Vec<Lit>,
    limits: Vec<usize>,
    /// The shortest the trail has been since the last theory check.
    kept: usize,
    head: usize,
    activity: Vec<f64>,
    /// Unassigned variables (and some assigned ones, skipped when popped),
    /// a max-heap by activity; `position` is each one's index or `ABSENT`.
    heap: Vec<usize>,
    position: Vec<usize>,
    /// Scratch marks of `analyze`, all false between conflicts.
    seen: Vec<bool>,
    increment: f64,
    phases: Vec<bool>,
    /// An empty clause or a contradiction among units was added.
    contradiction: bool,
}

impl Solver {
    pub(crate) fn new(variables: usize) -> Self {
        Self {
            clauses: Vec::new(),
            watches: vec![Vec::new(); variables * 2],
            values: vec![None; variables],
            levels: vec![0; variables],
            reasons: vec![None; variables],
            trail: Vec::new(),
            limits: Vec::new(),
            kept: 0,
            head: 0,
            activity: vec![0.0; variables],
            heap: (0..variables).collect(),
            position: (0..variables).collect(),
            seen: vec![false; variables],
            increment: 1.0,
            phases: vec![false; variables],
            contradiction: false,
        }
    }
    fn value(&self, lit: Lit) -> Option<bool> {
        self.values[var(lit)].map(|value| value != (lit & 1 == 1))
    }
    fn level(&self) -> usize {
        self.limits.len()
    }
    fn assign(&mut self, lit: Lit, reason: Option<usize>) {
        let variable = var(lit);
        self.values[variable] = Some(lit & 1 == 0);
        self.levels[variable] = self.level();
        self.reasons[variable] = reason;
        self.trail.push(lit);
    }
    /// Adds a clause, also after a solve: the search returns to level 0,
    /// and literals fixed there are dropped. Duplicate literals and
    /// tautologies are removed.
    pub(crate) fn add(&mut self, clause: &[Lit]) {
        self.backjump(0);
        if clause.iter().any(|lit| self.value(*lit) == Some(true)) {
            return;
        }
        let mut lits: Vec<Lit> = clause
            .iter()
            .copied()
            .filter(|lit| self.value(*lit).is_none())
            .collect();
        lits.sort_unstable();
        lits.dedup();
        if lits.windows(2).any(|pair| pair[0] == negate(pair[1])) {
            return;
        }
        match lits.len() {
            0 => self.contradiction = true,
            1 => match self.value(lits[0]) {
                Some(true) => {}
                Some(false) => self.contradiction = true,
                None => self.assign(lits[0], None),
            },
            _ if self.contradiction => {}
            _ => {
                let index = self.clauses.len();
                self.watches[lits[0] as usize].push(index);
                self.watches[lits[1] as usize].push(index);
                self.clauses.push(lits);
            }
        }
    }
    /// Stores a clause whose literals are all false, watching the two
    /// assigned last, and returns its index for conflict analysis.
    fn push_conflict(&mut self, mut clause: Vec<Lit>) -> usize {
        clause.sort_by_key(|lit| std::cmp::Reverse(self.levels[var(*lit)]));
        let index = self.clauses.len();
        if clause.len() >= 2 {
            self.watches[clause[0] as usize].push(index);
            self.watches[clause[1] as usize].push(index);
        }
        self.clauses.push(clause);
        index
    }
    /// Unit propagation from the trail; returns a conflicting clause.
    fn propagate(&mut self, budget: &mut Budget) -> Result<Option<usize>, ()> {
        while self.head < self.trail.len() {
            budget.tick()?;
            let falsified = negate(self.trail[self.head]);
            self.head += 1;
            let watching = std::mem::take(&mut self.watches[falsified as usize]);
            let mut kept = Vec::with_capacity(watching.len());
            let mut conflict = None;
            for (position, &index) in watching.iter().enumerate() {
                if conflict.is_some() {
                    kept.extend_from_slice(&watching[position..]);
                    break;
                }
                let clause = &mut self.clauses[index];
                if clause[0] == falsified {
                    clause.swap(0, 1);
                }
                let other = clause[0];
                if self.values[var(other)].map(|value| value != (other & 1 == 1)) == Some(true) {
                    kept.push(index);
                    continue;
                }
                let replacement = (2..clause.len()).find(|&candidate| {
                    let lit = clause[candidate];
                    self.values[var(lit)].map(|value| value != (lit & 1 == 1)) != Some(false)
                });
                if let Some(candidate) = replacement {
                    clause.swap(1, candidate);
                    let watched = clause[1];
                    self.watches[watched as usize].push(index);
                    continue;
                }
                kept.push(index);
                match self.value(other) {
                    Some(false) => conflict = Some(index),
                    _ => self.assign(other, Some(index)),
                }
            }
            self.watches[falsified as usize] = kept;
            if conflict.is_some() {
                return Ok(conflict);
            }
        }
        Ok(None)
    }
    /// First-UIP learning; returns the learnt clause (asserting literal
    /// first) and the level to jump back to.
    fn analyze(&mut self, conflict: usize) -> (Vec<Lit>, usize) {
        let mut seen = std::mem::take(&mut self.seen);
        let mut touched = Vec::new();
        let mut learnt = vec![0];
        let mut pending = 0usize;
        let mut implied: Option<Lit> = None;
        let mut clause_index = conflict;
        let mut index = self.trail.len();
        let asserting = loop {
            let clause = self.clauses[clause_index].clone();
            for &lit in &clause {
                let variable = var(lit);
                if implied.is_some_and(|implied| var(implied) == variable)
                    || seen[variable]
                    || self.levels[variable] == 0
                {
                    continue;
                }
                seen[variable] = true;
                touched.push(variable);
                self.bump(variable);
                if self.levels[variable] == self.level() {
                    pending += 1;
                } else {
                    learnt.push(lit);
                }
            }
            loop {
                index -= 1;
                if seen[var(self.trail[index])] {
                    break;
                }
            }
            let lit = self.trail[index];
            seen[var(lit)] = false;
            pending -= 1;
            if pending == 0 {
                break lit;
            }
            implied = Some(lit);
            clause_index = self.reasons[var(lit)].expect("implied literal");
        };
        for variable in touched {
            seen[variable] = false;
        }
        self.seen = seen;
        learnt[0] = negate(asserting);
        let jump = learnt[1..]
            .iter()
            .map(|lit| self.levels[var(*lit)])
            .max()
            .unwrap_or(0);
        if let Some(position) = learnt[1..]
            .iter()
            .position(|lit| self.levels[var(*lit)] == jump)
        {
            learnt.swap(1, position + 1);
        }
        self.increment *= 1.05;
        (learnt, jump)
    }
    fn bump(&mut self, variable: usize) {
        self.activity[variable] += self.increment;
        if self.position[variable] != ABSENT {
            self.sift_up(self.position[variable]);
        }
        if self.activity[variable] > 1e100 {
            for activity in &mut self.activity {
                *activity *= 1e-100;
            }
            self.increment *= 1e-100;
        }
    }
    fn backjump(&mut self, level: usize) {
        if self.level() <= level {
            return;
        }
        let start = self.limits[level];
        self.kept = self.kept.min(start);
        let undone: Vec<Lit> = self.trail.drain(start..).collect();
        for lit in undone {
            let variable = var(lit);
            self.phases[variable] = lit & 1 == 0;
            self.values[variable] = None;
            self.reasons[variable] = None;
            if self.position[variable] == ABSENT {
                self.position[variable] = self.heap.len();
                self.heap.push(variable);
                self.sift_up(self.heap.len() - 1);
            }
        }
        self.limits.truncate(level);
        self.head = self.trail.len();
    }
    fn decide(&mut self) -> Option<Lit> {
        // A linear scan per decision was quadratic in the variables, which
        // a closure over 80 atoms reaches by the tens of thousands.
        loop {
            let variable = self.pop()?;
            if self.values[variable].is_none() {
                return Some((variable as Lit) << 1 | Lit::from(!self.phases[variable]));
            }
        }
    }
    fn higher(&self, a: usize, b: usize) -> bool {
        self.activity[self.heap[a]] > self.activity[self.heap[b]]
    }
    fn swap(&mut self, a: usize, b: usize) {
        self.heap.swap(a, b);
        self.position[self.heap[a]] = a;
        self.position[self.heap[b]] = b;
    }
    fn sift_up(&mut self, mut at: usize) {
        while at > 0 {
            let parent = (at - 1) / 2;
            if !self.higher(at, parent) {
                break;
            }
            self.swap(at, parent);
            at = parent;
        }
    }
    fn pop(&mut self) -> Option<usize> {
        if self.heap.is_empty() {
            return None;
        }
        let last = self.heap.len() - 1;
        self.swap(0, last);
        let top = self.heap.pop().expect("nonempty");
        self.position[top] = ABSENT;
        let mut at = 0;
        loop {
            let (left, right) = (2 * at + 1, 2 * at + 2);
            let mut best = at;
            if left < self.heap.len() && self.higher(left, best) {
                best = left;
            }
            if right < self.heap.len() && self.higher(right, best) {
                best = right;
            }
            if best == at {
                return Some(top);
            }
            self.swap(at, best);
            at = best;
        }
    }
    /// A satisfying assignment, `None` when unsatisfiable, or `Err` when the
    /// budget runs out.
    #[cfg(test)]
    pub(crate) fn solve(&mut self, budget: &mut Budget) -> Result<Option<Vec<bool>>, ()> {
        self.solve_with(budget, &mut |_, _, _, _| Ok(None))
    }
    /// Solves, asking `theory` after every propagation whether the
    /// assignment so far is consistent. It returns a clause whose literals
    /// are all false to reject it (plan 0177): checking only complete
    /// assignments found one inconsistency per solve, thousands of solves
    /// for the ranks of a reachability over 17 nodes.
    /// Asks `theory` about the assignment, with the trail kept since the
    /// last check.
    fn check(
        &mut self,
        theory: &mut Theory<'_>,
        budget: &mut Budget,
    ) -> Result<Option<Vec<Lit>>, ()> {
        let kept = std::mem::replace(&mut self.kept, self.trail.len());
        theory(&self.values, &self.trail, kept, budget)
    }

    pub(crate) fn solve_with(
        &mut self,
        budget: &mut Budget,
        theory: &mut Theory<'_>,
    ) -> Result<Option<Vec<bool>>, ()> {
        if self.contradiction {
            return Ok(None);
        }
        let mut conflicts = 0u64;
        let mut restart = 1u64;
        let mut limit = luby(restart) * 64;
        loop {
            let conflict = match self.propagate(budget)? {
                Some(conflict) => Some(conflict),
                None => match self.check(theory, budget)? {
                    None => None,
                    Some(clause) => {
                        let level = clause
                            .iter()
                            .map(|lit| self.levels[var(*lit)])
                            .max()
                            .unwrap_or(0);
                        if level == 0 {
                            return Ok(None);
                        }
                        self.backjump(level);
                        Some(self.push_conflict(clause))
                    }
                },
            };
            if let Some(conflict) = conflict {
                budget.tick()?;
                if self.level() == 0 {
                    return Ok(None);
                }
                let (learnt, jump) = self.analyze(conflict);
                self.backjump(jump);
                if learnt.len() == 1 {
                    self.assign(learnt[0], None);
                } else {
                    let index = self.clauses.len();
                    self.watches[learnt[0] as usize].push(index);
                    self.watches[learnt[1] as usize].push(index);
                    let asserting = learnt[0];
                    self.clauses.push(learnt);
                    self.assign(asserting, Some(index));
                }
                conflicts += 1;
                if conflicts >= limit {
                    conflicts = 0;
                    restart += 1;
                    limit = luby(restart) * 64;
                    self.backjump(0);
                }
                continue;
            }
            match self.decide() {
                None => {
                    return Ok(Some(
                        self.values
                            .iter()
                            .map(|value| value == &Some(true))
                            .collect(),
                    ));
                }
                Some(lit) => {
                    self.limits.push(self.trail.len());
                    self.assign(lit, None);
                }
            }
        }
    }
}

/// The Luby sequence 1, 1, 2, 1, 1, 2, 4, ...
fn luby(mut index: u64) -> u64 {
    loop {
        let mut size = 1u64;
        while size < index + 1 {
            size = size * 2 + 1;
        }
        let half = size / 2;
        if index + 1 == size {
            return half + 1;
        }
        index -= half;
    }
}

#[cfg(test)]
mod tests {
    use super::Budget;
    use super::{Lit, Solver};
    use crate::Stats;

    fn satisfies(clauses: &[Vec<Lit>], model: &[bool]) -> bool {
        clauses.iter().all(|clause| {
            clause
                .iter()
                .any(|lit| model[(lit >> 1) as usize] != (lit & 1 == 1))
        })
    }

    /// Random formulas against exhaustive enumeration of all assignments.
    #[test]
    fn agrees_with_exhaustive_enumeration_on_random_formulas() {
        let mut state = 0x0085_u64;
        let mut next = |bound: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % bound
        };
        let (mut satisfiable, mut unsatisfiable) = (0, 0);
        for _ in 0..2000 {
            let variables = 1 + next(10) as usize;
            let count = next(45) as usize;
            let clauses: Vec<Vec<Lit>> = (0..count)
                .map(|_| {
                    (0..1 + next(4))
                        .map(|_| (next(variables as u64) as Lit) << 1 | next(2) as Lit)
                        .collect()
                })
                .collect();
            let exhaustive = (0u32..1 << variables).any(|bits| {
                let model: Vec<bool> = (0..variables).map(|v| bits >> v & 1 == 1).collect();
                satisfies(&clauses, &model)
            });
            let mut solver = Solver::new(variables);
            for clause in &clauses {
                solver.add(clause);
            }
            let mut stats = Stats::default();
            let mut budget = Budget {
                stats: &mut stats,
                limit: 10_000_000,
            };
            match solver.solve(&mut budget).unwrap() {
                Some(model) => {
                    assert!(exhaustive, "{clauses:?}");
                    assert!(satisfies(&clauses, &model), "{clauses:?}");
                    satisfiable += 1;
                }
                None => {
                    assert!(!exhaustive, "{clauses:?}");
                    unsatisfiable += 1;
                }
            }
        }
        assert!(
            satisfiable > 300 && unsatisfiable > 300,
            "{satisfiable} {unsatisfiable}"
        );
    }
}
