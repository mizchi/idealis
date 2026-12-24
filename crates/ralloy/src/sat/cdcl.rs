//! A small CDCL SAT solver (plan 0085): two watched literals, first-UIP
//! clause learning, non-chronological backjumping, activity-ordered
//! decisions with saved phases and Luby restarts, and bounded variable
//! elimination before solving (plan 0184). Every propagated literal and
//! every conflict spends one unit of the analysis budget.
use crate::eval::Budget;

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
    head: usize,
    activity: Vec<f64>,
    increment: f64,
    phases: Vec<bool>,
    /// An empty clause or a contradiction among units was added.
    contradiction: bool,
    /// Variables `eliminate` removed: no clause mentions them, and the
    /// solver does not decide them. Empty until it removes one, so a solve
    /// without elimination decides as before (plan 0184a).
    eliminated: Vec<bool>,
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
            head: 0,
            activity: vec![0.0; variables],
            increment: 1.0,
            phases: vec![false; variables],
            contradiction: false,
            eliminated: Vec::new(),
        }
    }
    pub(crate) fn variables(&self) -> usize {
        self.values.len()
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
    /// Adds a clause before solving; duplicate literals and tautologies are
    /// removed.
    pub(crate) fn add(&mut self, clause: &[Lit]) {
        let mut lits = clause.to_vec();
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
            _ => {
                let index = self.clauses.len();
                self.watches[lits[0] as usize].push(index);
                self.watches[lits[1] as usize].push(index);
                self.clauses.push(lits);
            }
        }
    }
    /// Bounded variable elimination (SatELite, plan 0184): replaces the
    /// clauses of each variable that is not `frozen` by their resolvents
    /// when they are no more numerous and none is longer than
    /// `RESOLVENT_LENGTH`. The clauses left have a model exactly when the
    /// original ones do, and its values of the variables kept extend to a
    /// model of the original clauses. Each clause copied and each pair of
    /// clauses resolved spends one unit of the budget.
    pub(crate) fn eliminate(&mut self, frozen: &[bool], budget: &mut Budget) -> Result<(), ()> {
        if self.contradiction {
            return Ok(());
        }
        if self.propagate(budget)?.is_some() {
            self.contradiction = true;
            return Ok(());
        }
        // Without the clauses level 0 satisfies and the literals it makes
        // false; after propagation each clause left has two free literals.
        let variables = self.values.len();
        let mut clauses: Vec<Option<Vec<Lit>>> = Vec::with_capacity(self.clauses.len());
        for clause in std::mem::take(&mut self.clauses) {
            budget.tick()?;
            if clause.iter().any(|&lit| self.value(lit) == Some(true)) {
                continue;
            }
            let free = clause
                .into_iter()
                .filter(|&lit| self.value(lit).is_none())
                .collect();
            clauses.push(Some(free));
        }
        let mut occurs = vec![Vec::new(); variables * 2];
        for (index, clause) in clauses.iter().enumerate() {
            for &lit in clause.iter().flatten() {
                occurs[lit as usize].push(index);
            }
        }
        let mut candidates: Vec<usize> = (0..variables)
            .filter(|&variable| !frozen[variable] && self.values[variable].is_none())
            .collect();
        candidates.sort_by_key(|&variable| {
            (
                occurs[2 * variable].len() * occurs[2 * variable + 1].len(),
                variable,
            )
        });
        let mut eliminated = vec![false; variables];
        loop {
            let mut progress = false;
            for &variable in &candidates {
                if eliminated[variable] {
                    continue;
                }
                for lit in [2 * variable, 2 * variable + 1] {
                    occurs[lit].retain(|&index| clauses[index].is_some());
                }
                let (positive, negative) = (&occurs[2 * variable], &occurs[2 * variable + 1]);
                if positive.len() * negative.len() > RESOLVENT_PAIRS {
                    continue;
                }
                let bound = positive.len() + negative.len();
                let mut resolvents: Vec<Vec<Lit>> = Vec::new();
                let mut fits = true;
                'pairs: for &left in positive {
                    for &right in negative {
                        budget.tick()?;
                        let mut resolvent: Vec<Lit> = clauses[left]
                            .iter()
                            .chain(&clauses[right])
                            .flatten()
                            .copied()
                            .filter(|&lit| var(lit) != variable)
                            .collect();
                        resolvent.sort_unstable();
                        resolvent.dedup();
                        if resolvent.windows(2).any(|pair| pair[0] == negate(pair[1])) {
                            continue;
                        }
                        resolvents.push(resolvent);
                        if resolvents.last().unwrap().len() > RESOLVENT_LENGTH
                            || resolvents.len() > bound
                        {
                            fits = false;
                            break 'pairs;
                        }
                    }
                }
                if !fits {
                    continue;
                }
                for index in positive.iter().chain(negative).copied().collect::<Vec<_>>() {
                    clauses[index] = None;
                }
                for resolvent in resolvents {
                    if resolvent.is_empty() {
                        self.contradiction = true;
                        return Ok(());
                    }
                    for &lit in &resolvent {
                        occurs[lit as usize].push(clauses.len());
                    }
                    clauses.push(Some(resolvent));
                }
                eliminated[variable] = true;
                progress = true;
            }
            if !progress {
                break;
            }
        }
        // Watches anew; a unit clause is assigned at level 0, and the
        // propagation of the solve that follows reads it from the trail.
        self.watches = vec![Vec::new(); variables * 2];
        for clause in clauses.into_iter().flatten() {
            if let [lit] = clause[..] {
                match self.value(lit) {
                    Some(true) => {}
                    Some(false) => self.contradiction = true,
                    None => self.assign(lit, None),
                }
                continue;
            }
            let index = self.clauses.len();
            self.watches[clause[0] as usize].push(index);
            self.watches[clause[1] as usize].push(index);
            self.clauses.push(clause);
        }
        if eliminated.contains(&true) {
            self.eliminated = eliminated;
        }
        Ok(())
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
        let mut seen = vec![false; self.values.len()];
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
        learnt[0] = negate(asserting);
        let mut kept = 1;
        for position in 1..learnt.len() {
            let lit = learnt[position];
            if !self.implied_by(lit, &mut seen) {
                learnt[kept] = lit;
                kept += 1;
            }
        }
        learnt.truncate(kept);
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
    /// Whether `lit` of a learnt clause follows from the clause's other
    /// literals (`seen`) through reasons, so it can be dropped (MiniSat's
    /// recursive minimization). Proven variables are marked seen.
    fn implied_by(&self, lit: Lit, seen: &mut [bool]) -> bool {
        let Some(reason) = self.reasons[var(lit)] else {
            return false;
        };
        let mut stack = vec![reason];
        let mut proven = Vec::new();
        while let Some(clause) = stack.pop() {
            for &other in &self.clauses[clause] {
                let variable = var(other);
                if seen[variable] || self.levels[variable] == 0 || variable == var(lit) {
                    continue;
                }
                match self.reasons[variable] {
                    Some(next) => {
                        seen[variable] = true;
                        proven.push(variable);
                        stack.push(next);
                    }
                    None => {
                        for variable in proven {
                            seen[variable] = false;
                        }
                        return false;
                    }
                }
            }
        }
        true
    }
    fn bump(&mut self, variable: usize) {
        self.activity[variable] += self.increment;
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
        for lit in self.trail.drain(start..) {
            let variable = var(lit);
            self.phases[variable] = lit & 1 == 0;
            self.values[variable] = None;
            self.reasons[variable] = None;
        }
        self.limits.truncate(level);
        self.head = self.trail.len();
    }
    fn decide(&mut self) -> Option<Lit> {
        let free = (0..self.values.len()).filter(|variable| self.values[*variable].is_none());
        let variable = if self.eliminated.is_empty() {
            free.max_by(|left, right| self.activity[*left].total_cmp(&self.activity[*right]))?
        } else {
            free.filter(|variable| !self.eliminated[*variable])
                .max_by(|left, right| self.activity[*left].total_cmp(&self.activity[*right]))?
        };
        Some((variable as Lit) << 1 | Lit::from(!self.phases[variable]))
    }
    /// A satisfying assignment, `None` when unsatisfiable, or `Err` when the
    /// budget runs out.
    pub(crate) fn solve(&mut self, budget: &mut Budget) -> Result<Option<Vec<bool>>, ()> {
        if self.contradiction {
            return Ok(None);
        }
        let mut conflicts = 0u64;
        let mut restart = 1u64;
        let mut limit = luby(restart) * 64;
        loop {
            if let Some(conflict) = self.propagate(budget)? {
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

/// The longest resolvent `eliminate` adds (MiniSat's `clause_lim`).
const RESOLVENT_LENGTH: usize = 20;
/// `eliminate` skips a variable with more pairs of clauses to resolve.
const RESOLVENT_PAIRS: usize = 400;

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
    use super::{Lit, Solver};
    use crate::{Stats, eval::Budget};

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
            let mut budget = Budget {
                stats: Stats::default(),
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

    /// Plan 0184: eliminating the variables that are not frozen keeps the
    /// answer of random formulas, and the frozen values of a model extend to
    /// a model of the original clauses.
    #[test]
    fn elimination_keeps_the_answer_and_the_frozen_values() {
        let mut state = 0x0184_u64;
        let mut next = |bound: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % bound
        };
        let (mut satisfiable, mut unsatisfiable, mut eliminated) = (0, 0, 0);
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
            let frozen: Vec<bool> = (0..variables).map(|_| next(3) == 0).collect();
            let exhaustive = (0u32..1 << variables).any(|bits| {
                let model: Vec<bool> = (0..variables).map(|v| bits >> v & 1 == 1).collect();
                satisfies(&clauses, &model)
            });
            let mut solver = Solver::new(variables);
            for clause in &clauses {
                solver.add(clause);
            }
            let mut budget = Budget {
                stats: Stats::default(),
                limit: 10_000_000,
            };
            solver.eliminate(&frozen, &mut budget).unwrap();
            eliminated += solver.eliminated.iter().filter(|gone| **gone).count();
            match solver.solve(&mut budget).unwrap() {
                Some(model) => {
                    assert!(exhaustive, "{clauses:?} {frozen:?}");
                    let free: Vec<usize> = (0..variables).filter(|v| !frozen[*v]).collect();
                    let extends = (0u32..1 << free.len()).any(|bits| {
                        let mut extended = model.clone();
                        for (position, &variable) in free.iter().enumerate() {
                            extended[variable] = bits >> position & 1 == 1;
                        }
                        satisfies(&clauses, &extended)
                    });
                    assert!(extends, "{clauses:?} {frozen:?} {model:?}");
                    satisfiable += 1;
                }
                None => {
                    assert!(!exhaustive, "{clauses:?} {frozen:?}");
                    unsatisfiable += 1;
                }
            }
        }
        assert!(
            satisfiable > 300 && unsatisfiable > 300 && eliminated > 1000,
            "{satisfiable} {unsatisfiable} {eliminated}"
        );
    }
}
