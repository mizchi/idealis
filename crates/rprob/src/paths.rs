//! Answer `always reachable` questions (#441): whether, from every reachable
//! state, some path leads to a state where a condition holds.
use crate::{
    Combinations, Kept, Unsupported, Written, bits,
    compile::{self, Environment, Predicate},
    witness::{Call, Layout, Search, Target},
};
use idealis_semantics::reference::{
    Data, Outcome, Report, SearchBudget, StopReason, Trapped, Verdict, WitnessResult,
};
use idealis_syntax::{Check, CheckKind, Model};
use std::borrow::Cow;

/// How much is done to judge the values of the parameters (#443): the times
/// the condition or its `unless` is read, and the steps followed (#451). It
/// takes some seconds, or a minute or two when each read tests hundreds of
/// members.
const WORK: u64 = if cfg!(test) { 10_000 } else { 300_000_000 };
/// The most steps between the states of one configuration that are kept, in
/// four bytes each. An invariant keeps none.
const STEPS: usize = if cfg!(test) { 1_000 } else { 1 << 28 };

pub(crate) fn is_always_reachable(check: &Check) -> bool {
    check.kind == CheckKind::AlwaysReachable
}

/// Check whether rprob can answer the `always reachable` question. The
/// model's other questions do not matter.
pub fn always_reachable_support(model: &Model, name: &str) -> Result<(), Unsupported> {
    (alone(model, name)?.lower(|model| compile::lower_for_witness(model, false))).map(|_| ())
}

/// Answer the `always reachable` question `name`. It is the only verdict of
/// the report, and `trapped` has what a violated one lacks.
pub fn always_reachable(
    model: &Model,
    name: &str,
    max_states: usize,
) -> Result<Report, Unsupported> {
    let budget = SearchBudget::for_states(max_states);
    search::<false>(model, name, budget, false, None).map(|(report, _)| report)
}

/// A witness of an `always reachable` question for one value of its
/// parameters (#448), given in their order. `max_arguments` limits the
/// operation bindings tried, and the work to judge the states, as it does in
/// [`crate::witness_with_budget`].
pub fn witness_for_arguments(
    model: &Model,
    name: &str,
    args: &[Data],
    max_states: usize,
    max_arguments: Option<u64>,
) -> Result<WitnessResult, Unsupported> {
    let mut budget = SearchBudget::for_states(max_states);
    if let Some(arguments) = max_arguments {
        budget.arguments = arguments;
    }
    witness(model, name, budget, max_arguments.is_some(), Some(args))
}

pub(crate) fn witness(
    model: &Model,
    name: &str,
    budget: SearchBudget,
    counts_arguments: bool,
    only: Option<&[Data]>,
) -> Result<WitnessResult, Unsupported> {
    let (report, witness) = search::<true>(model, name, budget, counts_arguments, only)?;
    let unjudged = !report.unjudged.is_empty();
    Ok(WitnessResult {
        outcome: report.verdicts[0].outcome,
        complete: matches!(report.scope, Outcome::Holds | Outcome::Empty) && !unjudged,
        scope: report.scope,
        declarations: report.declarations,
        stop: (report.stop).or(unjudged.then_some(StopReason::ArgumentBudget)),
        args: (report.trapped.get(name))
            .map_or(Vec::new(), |trapped| trapped.nearest().args.clone()),
        witness,
    })
}

/// The model with the question alone, so that no other one can keep it from
/// its answer or slow the search.
fn alone(model: &Model, name: &str) -> Result<Written<'static>, Unsupported> {
    let mut asked = model.clone();
    (asked.checks).retain(|check| is_always_reachable(check) && check.name == name);
    asked.transitions.clear();
    asked.temporal.clear();
    if asked.checks.is_empty() {
        return Err(Unsupported::new(format!(
            "no always reachable question named {name}"
        )));
    }
    Written::whole(Cow::Owned(asked))
}

/// The answer, and with `TRACE` a shortest path to a state without one.
fn search<const TRACE: bool>(
    model: &Model,
    name: &str,
    budget: SearchBudget,
    counts_arguments: bool,
    only: Option<&[Data]>,
) -> Result<(Report, Option<idealis_semantics::reference::Witness>), Unsupported> {
    let written = alone(model, name)?;
    let (model, (mut compiled, layout)) =
        written.lower(|model| compile::lower_for_witness(model, counts_arguments))?;
    let mut goal = compiled.goal.take().expect("lowered question");
    let params = &model.checks[0].params;
    let atoms = layout.atoms(model)?;
    if let Some(only) = only {
        goal.narrow(params, only, &layout, &atoms)?;
    }
    let mut search = Search::for_target(Target::State(0));
    let work = if counts_arguments {
        budget.arguments
    } else {
        WORK
    };
    let mut paths = Paths {
        goal: &goal,
        work_left: (goal.count() as u64 <= budget.arguments).then_some(work),
        graph: Graph::new(compiled.state.len()),
        trapped: Vec::new(),
        nearest: None,
    };
    let mut report = compiled.analyze_with::<TRACE, _>(budget, &mut search, &mut paths);
    let unjudged = paths.work_left.is_none();
    report.verdicts.push(Verdict {
        check: name.to_owned(),
        outcome: match (paths.nearest, report.scope) {
            (Some((depth, _)), _) => Outcome::Violated { depth },
            (None, Outcome::Empty) => Outcome::Empty,
            (None, Outcome::Holds) if !unjudged => Outcome::Holds,
            _ => Outcome::Unknown,
        },
    });
    if unjudged {
        report.unjudged.insert(name.to_owned());
    }
    let trapped = Trapped::new(&paths.trapped, |number| {
        (params.iter().zip(goal.binding(number)))
            .map(|((name, sort), code)| (name.clone(), layout.value(sort, code, &atoms)))
            .collect()
    });
    (report.trapped).extend(trapped.map(|trapped| (name.to_owned(), trapped)));
    let witness = search.into_witness(model, &layout)?;
    Ok((report, witness))
}

/// The condition to reach, read with the values of the parameters.
pub(crate) struct Goal {
    pub(crate) condition: Predicate,
    /// Holds in the states that need no path to it (#442).
    pub(crate) unless: Option<Predicate>,
    /// By parameter: its values in the order of its type.
    pub(crate) domains: Vec<bits::Candidates>,
}

impl Goal {
    /// How many bindings the parameters have; one without parameters.
    fn count(&self) -> usize {
        (self.domains.iter()).fold(1, |count: usize, domain| count.saturating_mul(domain.len()))
    }

    /// The binding of that number: the last parameter varies fastest.
    fn binding(&self, mut number: usize) -> Vec<u64> {
        let mut codes: Vec<_> = (self.domains.iter().rev())
            .map(|domain| {
                let code = domain.get(number % domain.len());
                number /= domain.len();
                code.expect("a value of the domain")
            })
            .collect();
        codes.reverse();
        codes
    }

    /// Asks about the one value for each parameter.
    fn narrow(
        &mut self,
        params: &[(String, String)],
        only: &[Data],
        layout: &Layout<'_>,
        atoms: &[Data],
    ) -> Result<(), Unsupported> {
        if params.is_empty() || params.len() != only.len() {
            return Err(Unsupported::new(
                "the question does not take these arguments",
            ));
        }
        for ((domain, (name, sort)), value) in self.domains.iter_mut().zip(params).zip(only) {
            let code = (0..domain.len())
                .filter_map(|index| domain.get(index))
                .find(|&code| layout.value(sort, code, atoms) == *value)
                .ok_or_else(|| Unsupported::new(format!("no such value of {name}")))?;
            *domain = bits::Candidates::Table(vec![code]);
        }
        Ok(())
    }
}

/// Judges each configuration's states once they are all known, for up to 64
/// bindings at a time.
struct Paths<'a> {
    goal: &'a Goal,
    /// How much more work is done. `None` when there was too much of it: no
    /// other binding is judged then. A question without parameters costs no
    /// more than an invariant, which is not counted.
    work_left: Option<u64>,
    graph: Graph,
    /// By binding, once a configuration was judged: the depth of the nearest
    /// state without a path to the condition, and how many there are.
    trapped: Vec<Option<(usize, usize)>>,
    /// The depth of the nearest of these states, and the first binding it has
    /// no path for.
    nearest: Option<(usize, usize)>,
}

impl Kept for Paths<'_> {
    const CALLS: bool = false;

    fn start(&mut self, _config: &[u64]) {
        self.graph = Graph::new(self.graph.states.width);
    }

    fn initial(&mut self, state: &[u64]) {
        self.graph.number(state, 0);
    }

    fn visit(&mut self) -> bool {
        self.graph.visit();
        self.graph.next.len() < STEPS
    }

    fn step(&mut self, _from: &[u64], to: &[u64], _call: Call) {
        self.graph.step(to);
    }

    fn exit(&mut self) {
        self.graph.exits.push(self.graph.current());
    }

    fn finish(&mut self, config: &[u64]) -> Option<(usize, &[u64])> {
        self.work_left?;
        let groups = self.graph.group();
        self.trapped.resize(self.goal.count(), None);
        let mut bindings = Combinations::new(&self.goal.domains);
        let mut nearest = None;
        for (block, trapped) in self.trapped.chunks_mut(64).enumerate() {
            let asked = Block {
                goal: self.goal,
                config,
                bindings: (trapped.iter())
                    .map(|_| bindings.next().expect("a counted binding").to_vec())
                    .collect(),
            };
            let mut left = match self.goal.domains.as_slice() {
                [] => u64::MAX,
                _ => self.work_left?,
            };
            let lacking = asked.lacking(&self.graph, &groups, &mut left);
            if !self.goal.domains.is_empty() {
                self.work_left = lacking.is_some().then_some(left);
            }
            let Some(lacking) = lacking else {
                break;
            };
            for (id, lacks) in lacking {
                let depth = self.graph.depths[id] as usize;
                for binding in bits::indices(lacks) {
                    let (least, states) = trapped[binding].get_or_insert((depth, 0));
                    *least = depth.min(*least);
                    *states += 1;
                }
                let here = (depth, block * 64 + lacks.trailing_zeros() as usize);
                if self.nearest.is_none_or(|known| here < known) {
                    self.nearest = Some(here);
                    nearest = Some((depth, id));
                }
            }
        }
        nearest.map(|(depth, id)| (depth, self.graph.states.get(id)))
    }
}

/// Up to 64 bindings of a question in one configuration. A set of them is a
/// mask of their places.
struct Block<'a> {
    goal: &'a Goal,
    config: &'a [u64],
    bindings: Vec<Vec<u64>>,
}

impl Block<'_> {
    fn all(&self) -> u64 {
        u64::MAX >> (64 - self.bindings.len())
    }

    /// For which of the bindings `asked` the condition holds in a state.
    fn holds(
        &self,
        condition: &Predicate,
        state: &[u64],
        asked: u64,
        left: &mut u64,
    ) -> Option<u64> {
        spend(left, asked.count_ones() as usize)?;
        let holds = |binding: &usize| {
            condition.evaluate(Environment {
                config: self.config,
                before: state,
                after: &[],
                arguments: &self.bindings[*binding],
                locals: None,
            })
        };
        Some((bits::indices(asked).filter(holds)).fold(0, |mask, binding| mask | (1 << binding)))
    }

    /// The states without a path to the condition, and the bindings each
    /// lacks one for. `None` when no work is left.
    fn lacking(&self, graph: &Graph, groups: &Groups, left: &mut u64) -> Option<Vec<(usize, u64)>> {
        let reached = self.reached(graph, groups, left)?;
        let mut lacking = Vec::new();
        if reached.iter().all(|&reached| reached == self.all()) {
            return Some(lacking);
        }
        for (id, &group) in groups.of.iter().enumerate() {
            let mut lacks = self.all() & !reached[group as usize];
            if let Some(unless) = &self.goal.unless {
                lacks &= !self.holds(unless, graph.states.get(id), lacks, left)?;
            }
            if lacks != 0 {
                lacking.push((id, lacks));
            }
        }
        Some(lacking)
    }

    /// By group: the bindings with a path from its states to the condition.
    /// Any may have one past a step that was not followed.
    fn reached(&self, graph: &Graph, groups: &Groups, left: &mut u64) -> Option<Vec<u64>> {
        let mut reached = vec![0; groups.ends.len()];
        spend(left, graph.exits.len())?;
        for &id in &graph.exits {
            reached[groups.of[id] as usize] = self.all();
        }
        for group in 0..reached.len() {
            let mut found = reached[group];
            let mut followed = 0;
            let steps = (groups.members(group).iter())
                .flat_map(|&id| &graph.next[graph.steps(id as usize)]);
            for &to in steps {
                if found == self.all() {
                    break;
                }
                found |= reached[to as usize];
                followed += 1;
            }
            spend(left, followed)?;
            for &id in groups.members(group) {
                let asked = self.all() & !found;
                if asked == 0 {
                    break;
                }
                let state = graph.states.get(id as usize);
                found |= self.holds(&self.goal.condition, state, asked, left)?;
            }
            reached[group] = found;
        }
        Some(reached)
    }
}

/// Takes `work` from what is `left`; `None` when that is less.
fn spend(left: &mut u64, work: usize) -> Option<()> {
    *left = left.checked_sub(work as u64)?;
    Some(())
}

/// The states of one configuration, numbered in the order they are found,
/// which is the order they are searched in, and the steps between them.
struct Graph {
    states: States,
    /// By state: the fewest steps to it from an initial one.
    depths: Vec<u32>,
    /// The states a step leads to, without those that stay: the ones of the
    /// first state searched, then of the second and so on.
    next: Vec<u32>,
    /// By searched state: where its part of `next` starts.
    starts: Vec<u32>,
    /// By state: the last searched state with a step to it, or `NONE`.
    entered: Vec<u32>,
    /// The states with a step that was not followed.
    exits: Vec<usize>,
}

const NONE: u32 = u32::MAX;

impl Graph {
    fn new(width: usize) -> Self {
        Self {
            states: States {
                width,
                words: Vec::new(),
                slots: vec![NONE; 16],
            },
            depths: Vec::new(),
            next: Vec::new(),
            starts: Vec::new(),
            entered: Vec::new(),
            exits: Vec::new(),
        }
    }

    /// The number of a state, which is new at this depth or known.
    fn number(&mut self, state: &[u64], depth: u32) -> usize {
        let id = self.states.number(state, self.depths.len());
        if id == self.depths.len() {
            self.depths.push(depth);
            self.entered.push(NONE);
        }
        id
    }

    /// The next state is searched.
    fn visit(&mut self) {
        self.starts.push(self.next.len() as u32);
    }

    fn current(&self) -> usize {
        self.starts.len() - 1
    }

    /// A step from the current state. One that stays there leads nowhere.
    fn step(&mut self, to: &[u64]) {
        let from = self.current();
        let to = self.number(to, self.depths[from] + 1);
        if from != to && self.entered[to] != from as u32 {
            self.entered[to] = from as u32;
            self.next.push(to as u32);
        }
    }

    /// Where the steps of a state are in `next`.
    fn steps(&self, id: usize) -> std::ops::Range<usize> {
        let end = self.starts.get(id + 1).copied();
        self.starts[id] as usize..end.map_or(self.next.len(), |end| end as usize)
    }

    /// Finds the groups of states that lead to each other. `next` keeps only
    /// the steps out of a group, with the group each leads to.
    fn group(&mut self) -> Groups {
        let known = self.depths.len();
        let mut of = vec![NONE; known];
        let mut sizes: Vec<u32> = Vec::new();
        // Tarjan's algorithm. By state: the order it was entered in, then the
        // least of the states it leads to that have no group yet.
        let mut least = vec![NONE; known];
        let mut entered = 0;
        let mut pending: Vec<u32> = Vec::new();
        // The states on the way: the order, and the next step to follow.
        let mut way: Vec<(u32, u32, u32)> = Vec::new();
        for first in 0..known {
            if of[first] != NONE {
                continue;
            }
            let mut enter = Some(first);
            loop {
                if let Some(id) = enter.take() {
                    least[id] = entered;
                    pending.push(id as u32);
                    way.push((id as u32, entered, self.starts[id]));
                    entered += 1;
                }
                let Some((id, order, step)) = way.last_mut() else {
                    break;
                };
                let (id, order) = (*id as usize, *order);
                if (*step as usize) < self.steps(id).end {
                    let to = self.next[*step as usize] as usize;
                    *step += 1;
                    if least[to] == NONE {
                        enter = Some(to);
                    } else if of[to] == NONE {
                        least[id] = least[id].min(least[to]);
                    }
                    continue;
                }
                way.pop();
                if let Some(&(before, ..)) = way.last() {
                    let before = before as usize;
                    least[before] = least[before].min(least[id]);
                }
                if least[id] == order {
                    let mut size = 0;
                    loop {
                        let member = pending.pop().expect("a state of the group") as usize;
                        of[member] = sizes.len() as u32;
                        size += 1;
                        if member == id {
                            break;
                        }
                    }
                    sizes.push(size);
                }
            }
        }
        self.leave(&of);
        Groups::new(of, sizes)
    }

    /// Drops the steps within a group, and names the group of the others.
    fn leave(&mut self, of: &[u32]) {
        let mut kept = 0;
        for (id, &group) in of.iter().enumerate() {
            let steps = self.steps(id);
            self.starts[id] = kept as u32;
            for step in steps {
                let to = of[self.next[step] as usize];
                if to != group {
                    self.next[kept] = to;
                    kept += 1;
                }
            }
        }
        self.next.truncate(kept);
    }
}

/// The states of a graph by group. A step out of a group leads to one with a
/// lower number.
struct Groups {
    /// By state: its group.
    of: Vec<u32>,
    /// The states by group, nearest first, and where each group ends.
    members: Vec<u32>,
    ends: Vec<u32>,
}

impl Groups {
    fn new(of: Vec<u32>, sizes: Vec<u32>) -> Self {
        // Where each group starts, moved to its end as it is filled.
        let mut ends: Vec<u32> = (sizes.iter())
            .scan(0, |start, size| {
                let here = *start;
                *start += size;
                Some(here)
            })
            .collect();
        let mut members = vec![0; of.len()];
        for (id, &group) in of.iter().enumerate() {
            let place = &mut ends[group as usize];
            members[*place as usize] = id as u32;
            *place += 1;
        }
        Self { of, members, ends }
    }

    fn members(&self, group: usize) -> &[u32] {
        let start = match group {
            0 => 0,
            _ => self.ends[group - 1],
        };
        &self.members[start as usize..self.ends[group] as usize]
    }
}

/// States by number. A hash table of the numbers finds a known one.
struct States {
    width: usize,
    words: Vec<u64>,
    /// A power of two, at most half in use: a state's number, or `NONE`.
    slots: Vec<u32>,
}

impl States {
    fn get(&self, id: usize) -> &[u64] {
        &self.words[id * self.width..(id + 1) * self.width]
    }

    /// The slot that holds the state, or the free one for it.
    fn slot(&self, state: &[u64]) -> usize {
        let hash = state.iter().fold(0u64, |hash, word| {
            let mixed = (hash ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            mixed ^ (mixed >> 32)
        });
        let mask = self.slots.len() - 1;
        let mut slot = hash as usize & mask;
        while self.slots[slot] != NONE && self.get(self.slots[slot] as usize) != state {
            slot = (slot + 1) & mask;
        }
        slot
    }

    /// The number of a known state, or `next` for a new one.
    fn number(&mut self, state: &[u64], next: usize) -> usize {
        let slot = self.slot(state);
        if self.slots[slot] != NONE {
            return self.slots[slot] as usize;
        }
        self.slots[slot] = next as u32;
        self.words.extend_from_slice(state);
        if 2 * (next + 1) > self.slots.len() {
            self.slots = vec![NONE; 2 * self.slots.len()];
            for id in 0..=next {
                let slot = self.slot(self.get(id));
                self.slots[slot] = id as u32;
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A search that would keep too many steps stops without an answer.
    #[test]
    fn the_steps_kept_are_limited() {
        let source = |last: usize| {
            format!(
                "model Pair {{\n  var a: one Nat\n  var b: one Nat\n  init {{ a = 0, b = 0 }}\n  \
                 behavior move(to: Nat) {{ update {{ a = to }} }}\n  \
                 behavior swap() {{ update {{ a = b, b = a }} }}\n  \
                 always reachable Both(x: Nat) {{ a = x, b = x }}\n  scope Int = 0..{last}\n}}"
            )
        };
        // `move` leads from each of the n * n states to n - 1 others, and
        // `swap` from those with a != b to one more: 990 steps for 0..9.
        for (last, outcome, stop) in [
            (8, Outcome::Holds, None),
            (9, Outcome::Holds, None),
            (10, Outcome::Unknown, Some(StopReason::ArgumentBudget)),
        ] {
            let model = idealis_syntax::parse(&source(last)).unwrap();
            let report = always_reachable(&model, "Both", 10_000).unwrap();
            assert_eq!(report.verdicts[0].outcome, outcome, "{last}");
            assert_eq!(report.stop, stop, "{last}");
        }
    }

    /// The values judged before the limit are reported, and that there are
    /// more.
    #[test]
    fn the_values_judged_before_the_limit_are_reported() {
        let source = |last: usize| {
            format!(
                "model Ring {{\n  var n: one Nat\n  init {{ n = 0 }}\n  \
                 behavior next() {{ update {{ n = if {{ n < {last} }} then n + 1 else 0 }} }}\n  \
                 always reachable Never(a: Nat, b: Nat, c: Nat) {{ n = a, n != a }}\n  \
                 always reachable Early(a: Nat, b: Nat, c: Nat) {{ n = a or b > 0 or c > 0 }}\n  \
                 scope Int = 0..{last}\n}}"
            )
        };
        // By the number of states: that many values cubed, of which each is
        // read in every state. 14 times 64 of them take 9,856 reads.
        for (last, values, asked) in [(9, 1_000, 1_000), (10, 14 * 64, 1_331)] {
            let model = idealis_syntax::parse(&source(last)).unwrap();
            let report = always_reachable(&model, "Never", 1_000).unwrap();
            assert_eq!(
                report.verdicts[0].outcome,
                Outcome::Violated { depth: 0 },
                "{last}"
            );
            let trapped = &report.trapped["Never"];
            assert_eq!((trapped.values, trapped.asked), (values, asked));
            assert_eq!(report.unjudged.contains("Never"), values < asked);
            assert_eq!(report.stop, None);
            let report = always_reachable(&model, "Early", 1_000).unwrap();
            assert_eq!(report.verdicts[0].outcome, Outcome::Holds, "{last}");
        }
    }
}
