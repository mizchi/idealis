//! Answer `always reachable` questions (#441): whether, from every reachable
//! state, some path leads to a state where a condition holds.
use crate::{
    Combinations, Kept, Unsupported, bits,
    compile::{self, Environment, Predicate},
    witness::{Call, Layout, Search, Target},
};
use idealis_semantics::reference::{
    Data, Outcome, Report, SearchBudget, StopReason, Trapped, Verdict, WitnessResult,
};
use idealis_syntax::{Check, CheckKind, Model};

/// The most pairs of a state and a value of the parameters (#443) that are
/// judged, which takes some seconds.
const PAIRS: u64 = 100_000_000;
/// The most steps between the states of one configuration that are kept, in
/// eight bytes each. An invariant keeps none.
const STEPS: usize = if cfg!(test) { 1_000 } else { 1 << 26 };

pub(crate) fn is_always_reachable(check: &Check) -> bool {
    check.kind == CheckKind::AlwaysReachable
}

/// Check whether rprob can answer the `always reachable` question. The
/// model's other questions do not matter.
pub fn always_reachable_support(model: &Model, name: &str) -> Result<(), Unsupported> {
    compile::lower_for_witness(&alone(model, name)?, false).map(|_| ())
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
/// operation bindings tried and the states judged, as
/// [`crate::witness_with_budget`] does.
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
fn alone(model: &Model, name: &str) -> Result<Model, Unsupported> {
    let mut asked = model.clone();
    (asked.checks).retain(|check| is_always_reachable(check) && check.name == name);
    asked.transitions.clear();
    asked.temporal.clear();
    if asked.checks.is_empty() {
        return Err(Unsupported::new(format!(
            "no always reachable question named {name}"
        )));
    }
    let unrolled = idealis_semantics::written_out(&asked).map_err(Unsupported::new)?;
    Ok(unrolled.into_owned())
}

/// The answer, and with `TRACE` a shortest path to a state without one.
fn search<const TRACE: bool>(
    model: &Model,
    name: &str,
    budget: SearchBudget,
    counts_arguments: bool,
    only: Option<&[Data]>,
) -> Result<(Report, Option<idealis_semantics::reference::Witness>), Unsupported> {
    let model = &alone(model, name)?;
    let (mut compiled, layout) = compile::lower_for_witness(model, counts_arguments)?;
    let mut goal = compiled.goal.take().expect("lowered question");
    let params = &model.checks[0].params;
    let atoms = layout.atoms(model)?;
    if let Some(only) = only {
        goal.narrow(params, only, &layout, &atoms)?;
    }
    let mut search = Search::for_target(Target::State(0));
    let pairs = if counts_arguments {
        budget.arguments
    } else {
        PAIRS
    };
    let mut paths = Paths {
        goal: &goal,
        pairs_left: (goal.count() as u64 <= budget.arguments).then_some(pairs),
        graph: Graph::new(compiled.state.len()),
        trapped: Vec::new(),
        nearest: None,
    };
    let mut report = compiled.analyze_with::<TRACE, _>(budget, &mut search, &mut paths);
    let unjudged = paths.pairs_left.is_none() && paths.nearest.is_none();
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
    /// How many more pairs of a state and a binding are judged. `None` when
    /// there are too many. A question without parameters costs no more than
    /// an invariant, which is not counted.
    pairs_left: Option<u64>,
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
        self.graph.searched += 1;
        self.graph.steps.len() < STEPS
    }

    fn step(&mut self, _from: &[u64], to: &[u64], _call: Call) {
        self.graph.step(to);
    }

    fn exit(&mut self) {
        self.graph.exits.push(self.graph.searched - 1);
    }

    fn finish(&mut self, config: &[u64]) -> Option<(usize, &[u64])> {
        let known = self.graph.depths.len();
        let count = self.goal.count();
        let pairs = if self.goal.domains.is_empty() {
            0
        } else {
            (known as u64).saturating_mul(count as u64)
        };
        self.pairs_left = self.pairs_left?.checked_sub(pairs);
        self.pairs_left?;
        self.trapped.resize(count, None);
        let mut bindings = Combinations::new(&self.goal.domains);
        let mut nearest = None;
        for (block, trapped) in self.trapped.chunks_mut(64).enumerate() {
            let bindings: Vec<Vec<u64>> = (trapped.iter())
                .map(|_| bindings.next().expect("a counted binding").to_vec())
                .collect();
            let read = |id: usize, binding: usize| Environment {
                config,
                before: self.graph.states.get(id),
                after: &[],
                arguments: &bindings[binding],
            };
            let all = u64::MAX >> (64 - bindings.len());
            // By state: the bindings whose condition a path from it may lead
            // to. Any may hold past a step that was not followed.
            let mut reaches: Vec<u64> = (0..known)
                .map(|id| {
                    (0..bindings.len())
                        .filter(|&binding| self.goal.condition.evaluate(read(id, binding)))
                        .fold(0, |mask, binding| mask | (1 << binding))
                })
                .collect();
            for &id in &self.graph.exits {
                reaches[id] = all;
            }
            self.graph.spread(&mut reaches);
            for (id, reaches) in reaches.into_iter().enumerate() {
                for binding in bits::indices(all & !reaches) {
                    if (self.goal.unless.as_ref())
                        .is_some_and(|unless| unless.evaluate(read(id, binding)))
                    {
                        continue;
                    }
                    let depth = self.graph.depths[id] as usize;
                    let (least, states) = trapped[binding].get_or_insert((depth, 0));
                    *least = depth.min(*least);
                    *states += 1;
                    let here = (depth, block * 64 + binding);
                    if self.nearest.is_none_or(|known| here < known) {
                        self.nearest = Some(here);
                        nearest = Some((depth, id));
                    }
                }
            }
        }
        nearest.map(|(depth, id)| (depth, self.graph.states.get(id)))
    }
}

/// The states of one configuration, numbered in the order they are found,
/// which is the order they are searched in, and the steps between them.
struct Graph {
    states: States,
    /// By state: the fewest steps to it from an initial one.
    depths: Vec<u32>,
    /// By state: the last of the `steps` into it, or `NONE`.
    into: Vec<u32>,
    /// The state each step leaves, and the step into the same state before
    /// it, or `NONE`.
    steps: Vec<(u32, u32)>,
    /// The states with a step that was not followed.
    exits: Vec<usize>,
    /// How many states were searched, the current one included.
    searched: usize,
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
            into: Vec::new(),
            steps: Vec::new(),
            exits: Vec::new(),
            searched: 0,
        }
    }

    /// The number of a state, which is new at this depth or known.
    fn number(&mut self, state: &[u64], depth: u32) -> usize {
        let id = self.states.number(state, self.depths.len());
        if id == self.depths.len() {
            self.depths.push(depth);
            self.into.push(NONE);
        }
        id
    }

    /// A step from the current state. One that stays there leads nowhere.
    fn step(&mut self, to: &[u64]) {
        let from = self.searched - 1;
        let to = self.number(to, self.depths[from] + 1);
        let last = self.into[to];
        // The steps of one state come together, so the last one shows
        // whether this is another way to the same state.
        if from != to && (last == NONE || self.steps[last as usize].0 != from as u32) {
            self.into[to] = self.steps.len() as u32;
            self.steps.push((from as u32, last));
        }
    }

    /// Gives every state what the states after it have.
    fn spread(&self, reaches: &mut [u64]) {
        let mut pending: Vec<usize> = (0..reaches.len()).filter(|&id| reaches[id] != 0).collect();
        while let Some(id) = pending.pop() {
            let found = reaches[id];
            let mut step = self.into[id];
            while step != NONE {
                let (from, before) = self.steps[step as usize];
                let from = from as usize;
                if found & !reaches[from] != 0 {
                    reaches[from] |= found;
                    pending.push(from);
                }
                step = before;
            }
        }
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
}
