use super::reuse::{Reuse, Successors};
use super::{REUSE_CAPACITY, Recording, Search, violated_invariant};
use crate::CoreError;
use crate::ir::{SafetyProgram, Scalar, Step};
use crate::safety_expressions::{EvalContext, visit_branch};
use crate::safety_symmetry::visit_representatives;
use crate::safety_values::{Arena, ValueDelta};
use crate::safety_work::{WORK_BLOCK, WorkBudget};
use rayon::iter::{
    IndexedParallelIterator, IntoParallelIterator, IntoParallelRefMutIterator, ParallelIterator,
};
use rayon::slice::ParallelSlice;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

enum Event {
    Candidate {
        parent: usize,
        action: usize,
        start: usize,
    },
    /// Successors that repeat ones this worker listed before.
    Repeated(u64),
    Deadlock(usize),
    Error(CoreError),
}

#[derive(Default)]
struct Candidates {
    events: Vec<Event>,
    values: Vec<Option<Scalar>>,
    generated: u64,
}

impl Candidates {
    fn clear(&mut self) {
        self.events.clear();
        self.values.clear();
        self.generated = 0;
    }
    fn push(&mut self, parent: usize, action: usize, values: &[Option<Scalar>]) {
        self.events.push(Event::Candidate {
            parent,
            action,
            start: self.values.len(),
        });
        self.values.extend_from_slice(values);
        self.generated += 1;
    }
    fn repeat(&mut self, count: u64) {
        self.generated += count;
        match self.events.last_mut() {
            _ if count == 0 => {}
            Some(Event::Repeated(total)) => *total += count,
            _ => self.events.push(Event::Repeated(count)),
        }
    }
}

/// Lists the successors of `parent` for the root to accept in this order.
struct Listing<'a> {
    candidates: &'a mut Candidates,
    parent: usize,
}

impl<'p> Successors<'p> for Listing<'_> {
    fn emit(
        &mut self,
        values: &[Option<Scalar>],
        action: usize,
        _arena: &mut Arena<'p>,
    ) -> Result<(), CoreError> {
        self.candidates.push(self.parent, action, values);
        Ok(())
    }
    fn repeat(&mut self, count: u64) {
        self.candidates.repeat(count);
    }
    fn generated(&self) -> u64 {
        self.candidates.generated
    }
    fn stopped(&self) -> bool {
        false
    }
}

struct Buffer {
    candidates: Candidates,
    next: Vec<Option<Scalar>>,
    reuse: Option<Reuse>,
    /// This round recorded a closed definition that the root does not know.
    recorded: bool,
    #[cfg(test)]
    sums: usize,
}

impl Buffer {
    fn new(width: usize) -> Self {
        Self {
            candidates: Candidates::default(),
            next: vec![None; width],
            reuse: None,
            recorded: false,
            #[cfg(test)]
            sums: 0,
        }
    }
    fn reset(&mut self) {
        self.candidates.clear();
        self.next.fill(None);
    }
}

const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;
/// Some 2,600 entries. Larger tables were not faster and took more memory than
/// the states of a small model.
const WORKER_REUSE_CAPACITY: usize = 250_000;

pub(super) struct Workers {
    pool: rayon::ThreadPool,
    buffers: Vec<Buffer>,
    chunk: usize,
    /// Rounds that may still be repeated on the root.
    repeats: usize,
}

impl Workers {
    fn new(workers: usize, width: usize) -> Result<Self, CoreError> {
        Ok(Self {
            pool: rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .stack_size(WORKER_STACK_BYTES)
                .build()
                .map_err(|error| CoreError::protocol(&format!("Safety worker pool: {error}")))?,
            buffers: (0..workers).map(|_| Buffer::new(width)).collect(),
            chunk: 64,
            repeats: 0,
        })
    }

    pub(super) fn for_search<R: Recording>(
        workers: usize,
        search: &Search<'_, '_, R>,
    ) -> Result<Self, CoreError> {
        let program = search.program;
        let mut created = Self::new(workers, search.store.width)?;
        created.repeats = 2 * program.definitions.as_ref().map_or(0, Vec::len);
        if search.reuse.is_some() {
            for buffer in &mut created.buffers {
                let capacity = (REUSE_CAPACITY / workers).min(WORKER_REUSE_CAPACITY);
                buffer.reuse.insert(Reuse::new(program, capacity)).reserve();
            }
        }
        Ok(created)
    }
}

impl Workers {
    fn observe(&mut self, parents: usize, candidates: usize) {
        self.chunk = (1024 * parents / candidates.max(1)).clamp(16, 128);
    }
}

pub(super) fn is_expensive(program: &SafetyProgram) -> bool {
    program
        .next
        .iter()
        .flat_map(|branch| &branch.steps)
        .any(|step| match step {
            Step::Assign { value, .. } => !value.is_scalar_cost(),
            Step::Guard { expression } => !expression.is_scalar_cost(),
            Step::Frame { .. } | Step::Call { .. } | Step::Bind { .. } | Step::Choose { .. } => {
                true
            }
        })
        || program
            .invariants
            .iter()
            .any(|predicate| !predicate.expression.is_scalar_cost())
}

/// Accepting a candidate must not spend work of its own: the invariants of
/// earlier states would then run after it and cut the budget elsewhere.
pub(super) fn defers_invariants(program: &SafetyProgram) -> bool {
    program.symmetry.is_none()
        && program.constraints.is_empty()
        && program.action_constraints.is_empty()
        && program
            .invariants
            .iter()
            .any(|predicate| !predicate.expression.is_scalar_cost())
}

/// A new state whose invariants are still to be evaluated.
pub(super) struct Pending {
    pub(super) index: usize,
    /// Successors generated up to and including this state.
    pub(super) generated: u64,
}

const PENDING_PER_WORKER: usize = 8;

impl<'program, R: Recording> Search<'program, '_, R> {
    /// Evaluates the invariants of the states accepted in this round. The
    /// workers only establish that all of them hold within the budget;
    /// anything else is left to `settle`, which decides in state order. So is
    /// a round that records a closed definition: only the root keeps the
    /// record, and every later round would pay for the definition again.
    fn settle_parallel(
        &mut self,
        pool: &rayon::ThreadPool,
        workers: usize,
        arena: &mut Arena<'program>,
    ) -> Result<(), CoreError> {
        let active = workers.min(self.pending.len() / PENDING_PER_WORKER);
        if active > 1
            && let Some(deltas) = self.evaluate_pending(pool, active, arena)
        {
            for delta in deltas {
                arena.work += delta.work;
                arena.merge_charged(delta)?;
            }
            self.pending.clear();
            return Ok(());
        }
        self.settle(arena)
    }

    fn evaluate_pending(
        &self,
        pool: &rayon::ThreadPool,
        active: usize,
        arena: &Arena<'program>,
    ) -> Option<Vec<ValueDelta>> {
        let chunk = self.pending.len().div_ceil(active);
        let (remaining, budget) = self.round_budget(active, arena);
        let failed = AtomicBool::new(false);
        let deltas: Vec<ValueDelta> = pool.install(|| {
            self.pending
                .par_chunks(chunk)
                .map(|states| {
                    let mut fork = arena.fork_with_records(&budget);
                    for state in states {
                        if failed.load(Ordering::Relaxed) {
                            break;
                        }
                        let values = self.store.state(state.index);
                        let outcome = violated_invariant(self.program, values, &mut fork);
                        if !matches!(outcome, Ok(None)) || fork.recorded_closed {
                            failed.store(true, Ordering::Relaxed);
                        }
                    }
                    fork.into_delta()
                })
                .collect()
        });
        let work = deltas.iter().map(|delta| delta.work).sum::<u64>();
        (!failed.into_inner() && work <= remaining).then_some(deltas)
    }

    /// The remaining work, and what `workers` may borrow for one round. None of
    /// them is refused before all of them together have spent more than what
    /// remains, so whether that happens does not depend on who borrows first.
    fn round_budget(&self, workers: usize, arena: &Arena) -> (u64, WorkBudget) {
        let remaining = self.bounds.max_work - arena.work;
        let lent = remaining + workers as u64 * WORK_BLOCK;
        (remaining, WorkBudget::new(lent))
    }

    /// Evaluates the pending invariants in state order. A violation or an
    /// error leaves the counts as they were when its state was accepted.
    fn settle(&mut self, arena: &mut Arena<'program>) -> Result<(), CoreError> {
        for state in std::mem::take(&mut self.pending) {
            let outcome = violated_invariant(self.program, self.store.state(state.index), arena);
            if matches!(outcome, Ok(None)) {
                continue;
            }
            self.result.states = state.index + 1;
            self.result.generated = state.generated;
            self.result.depth = self.nodes[state.index].depth;
            if let Some(name) = outcome? {
                self.violate("invariant-violation", name, state.index, arena)?;
            }
            break;
        }
        Ok(())
    }

    pub(super) fn parallel_frontier(
        &mut self,
        frontier: Range<usize>,
        workers: &mut Workers,
        arena: &mut Arena<'program>,
    ) -> Result<(), CoreError> {
        let mut start = frontier.start;
        while start < frontier.end {
            let active = workers
                .buffers
                .len()
                .min((frontier.end - start).div_ceil(8));
            let chunk = (frontier.end - start).div_ceil(active).min(workers.chunk);
            let end = (start + chunk * active).min(frontier.end);
            let ranges: Vec<_> = (start..end)
                .step_by(chunk)
                .map(|first| first..(first + chunk).min(end))
                .collect();
            let (remaining, budget) = self.round_budget(ranges.len(), arena);
            let expansions: Vec<_> = workers.pool.install(|| {
                ranges
                    .into_par_iter()
                    .zip(workers.buffers.par_iter_mut())
                    .map(|(range, buffer)| {
                        let delta = self.expand_range(range, arena, &budget, buffer);
                        #[cfg(test)]
                        {
                            buffer.sums =
                                crate::safety_definition_tests::repeated_successors::take();
                        }
                        delta
                    })
                    .collect()
            });
            #[cfg(test)]
            for buffer in workers.buffers.iter_mut().take(expansions.len()) {
                let sums = std::mem::take(&mut buffer.sums);
                crate::safety_definition_tests::repeated_successors::add(sums);
            }
            let work = expansions.iter().map(|delta| delta.work).sum::<u64>();
            let recorded = workers.repeats > 0
                && workers.buffers[..expansions.len()]
                    .iter()
                    .any(|buffer| buffer.recorded);
            if work > remaining || recorded {
                workers.repeats -= usize::from(recorded);
                self.expand_on_root(start..end, arena)?;
                if self.stopped() {
                    return Ok(());
                }
                start = end;
                continue;
            }
            arena.work += work;
            let candidates = workers
                .buffers
                .iter()
                .take(expansions.len())
                .map(|buffer| buffer.candidates.values.len() / self.store.width)
                .sum();
            workers.observe(end - start, candidates);
            // Accepting can spend work, so first take back what was charged twice.
            let mappings = expansions
                .into_iter()
                .map(|delta| arena.merge_charged(delta))
                .collect::<Result<Vec<_>, _>>()?;
            for (mapping, buffer) in mappings.into_iter().zip(&mut workers.buffers) {
                for value in buffer.candidates.values.iter_mut().flatten() {
                    *value = mapping.get(*value);
                }
                for event in buffer.candidates.events.drain(..) {
                    match event {
                        Event::Candidate {
                            parent,
                            action,
                            start,
                        } => {
                            let accepted = self.accept(
                                &buffer.candidates.values[start..start + self.store.width],
                                Some(parent),
                                action,
                                arena,
                            );
                            if accepted.is_err() || self.stopped() {
                                self.settle(arena)?;
                                return if self.stopped() { Ok(()) } else { accepted };
                            }
                        }
                        Event::Repeated(count) => self.result.generated += count,
                        Event::Deadlock(parent) => {
                            self.settle(arena)?;
                            if !self.stopped() {
                                self.deadlock(parent, arena)?;
                            }
                            return Ok(());
                        }
                        Event::Error(error) => {
                            self.settle(arena)?;
                            return if self.stopped() { Ok(()) } else { Err(error) };
                        }
                    }
                }
            }
            self.settle_parallel(&workers.pool, workers.buffers.len(), arena)?;
            if self.stopped() {
                return Ok(());
            }
            start = end;
        }
        Ok(())
    }

    /// Expands the parents of a round as a single worker does. The closed
    /// definitions that this records stay on the root for later rounds.
    fn expand_on_root(
        &mut self,
        parents: Range<usize>,
        arena: &mut Arena<'program>,
    ) -> Result<(), CoreError> {
        let mut current = vec![Scalar::Int(0); self.store.width];
        let mut next = vec![None; self.store.width];
        let defers = std::mem::replace(&mut self.defers, false);
        for parent in parents {
            self.expand(parent, arena, &mut current, &mut next)?;
            if self.stopped() {
                break;
            }
        }
        self.defers = defers;
        Ok(())
    }

    fn expand_range(
        &self,
        range: Range<usize>,
        base: &Arena,
        budget: &WorkBudget,
        buffer: &mut Buffer,
    ) -> ValueDelta {
        buffer.reset();
        let mut arena = base.fork_with_records(budget);
        self.list_successors(range, &mut arena, buffer);
        buffer.recorded = arena.recorded_closed;
        if arena.memo_epoch != base.memo_epoch
            && let Some(reuse) = &mut buffer.reuse
        {
            reuse.clear();
        }
        arena.into_delta()
    }

    fn list_successors<'p>(
        &'p self,
        range: Range<usize>,
        arena: &mut Arena<'p>,
        buffer: &mut Buffer,
    ) {
        for parent in range {
            let current = self.store.state(parent);
            let mut enabled = false;
            if let Some(reuse) = &mut buffer.reuse {
                let mut listing = Listing {
                    candidates: &mut buffer.candidates,
                    parent,
                };
                let settles = self.nodes[parent].depth < self.bounds.max_depth;
                match reuse.expand(
                    self.program,
                    current,
                    settles,
                    &mut buffer.next,
                    arena,
                    &mut listing,
                ) {
                    Ok(any) => enabled = any,
                    Err(error) => {
                        buffer.candidates.events.push(Event::Error(error));
                        return;
                    }
                }
                if !enabled && self.program.check_deadlock {
                    buffer.candidates.events.push(Event::Deadlock(parent));
                    return;
                }
                continue;
            }
            for (action, branch) in self.program.next.iter().enumerate() {
                let context = EvalContext::new(current, &[]);
                let members = if self.options.symmetry_actions {
                    self.symmetry
                        .as_ref()
                        .unwrap()
                        .action_members(branch, context, arena)
                } else {
                    Ok(None)
                };
                let result = match members {
                    Err(error) => Err(error),
                    Ok(Some(members)) => visit_representatives(
                        branch,
                        context,
                        &mut buffer.next,
                        arena,
                        &members,
                        &mut |values, _arena| {
                            enabled = true;
                            buffer.candidates.push(parent, action, values);
                            Ok(false)
                        },
                    ),
                    Ok(None) => visit_branch(
                        branch,
                        0,
                        EvalContext::new(current, &[]),
                        &mut buffer.next,
                        arena,
                        &mut |values, _arena| {
                            enabled = true;
                            buffer.candidates.push(parent, action, values);
                            Ok(false)
                        },
                    ),
                };
                match result {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(error) => {
                        buffer.candidates.events.push(Event::Error(error));
                        return;
                    }
                }
            }
            if !enabled && self.program.check_deadlock {
                buffer.candidates.events.push(Event::Deadlock(parent));
                return;
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::ir::SafetyBounds;
    use serde_json::json;
    use std::cell::Cell;

    thread_local! {
        static EVALUATED: Cell<usize> = const { Cell::new(0) };
    }

    /// Counts the states whose invariants this thread evaluates.
    pub(in crate::safety) fn record_evaluation() {
        EVALUATED.set(EVALUATED.get() + 1);
    }

    /// `x` starts in 0..63 and moves to `x + 64` below 256: 320 states.
    fn columns(limit: i32) -> SafetyProgram {
        let int =
            |value: i32| json!({"op":"literal","value":{"type":"int","value":value.to_string()}});
        let x = json!({"op":"read","slot":0,"next":false});
        serde_json::from_value(json!({
            "format":"modelt.safety-program","version":1,"name":"Columns","variables":["x"],
            "initial":[{"name":"Init","steps":[
                {"kind":"choose","slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(63)}}
            ]}],
            "next":[{"name":"Step","steps":[
                {"kind":"assign","slot":0,"value":{"op":"if",
                    "condition":{"op":"lt","left":x,"right":int(256)},
                    "consequent":{"op":"add","left":x,"right":int(64)},
                    "alternative":x}}
            ]}],
            "invariants":[{"name":"Small","expression":{"op":"forall",
                "bounds":[{"slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(3)}}],
                "body":{"op":"lt","left":{"op":"add","left":x,"right":{"op":"bound","slot":0}},"right":int(limit)}}}],
            "assumptions":[],"checkDeadlock":true
        }))
        .unwrap()
    }

    fn check(
        program: &SafetyProgram,
        workers: usize,
        max_work: u64,
    ) -> (crate::SafetyResult, usize) {
        EVALUATED.set(0);
        let bounds = SafetyBounds {
            max_depth: 100,
            max_states: 1000,
            max_work,
            max_temporal_nodes: None,
        };
        let result = program.check_parallel(bounds, workers).unwrap();
        (result, EVALUATED.get())
    }

    #[test]
    fn workers_evaluate_the_invariants_of_new_states() {
        let program = columns(1000);
        let (expected, on_root) = check(&program, 1, 1_000_000);
        assert_eq!((expected.states, on_root), (320, 320));
        for workers in [2, 4] {
            let (actual, on_root) = check(&program, workers, 1_000_000);
            assert_eq!(actual, expected);
            assert_eq!(on_root, 64, "only the initial states stay on the root");
        }
    }

    #[test]
    fn workers_start_from_the_definitions_recorded_on_the_root() {
        let mut program = columns(1000);
        // D == 1..200, and the invariant compares its size in every state.
        program.version = 2;
        let int =
            |value: i32| json!({"op":"literal","value":{"type":"int","value":value.to_string()}});
        program.definitions = serde_json::from_value(json!([{
            "id":0,"parameterCount":0,"captureCount":0,"localScope":0,"bodyKind":"expression",
            "body":{"op":"interval","lower":int(1),"upper":int(200)}
        }]))
        .unwrap();
        program.invariants.push(
            serde_json::from_value(json!({"name":"Sized","expression":{"op":"eq",
                "left":{"op":"cardinality","argument":{"op":"cup",
                    "left":{"op":"call","definition":0,"arguments":[],"captures":[]},
                    "right":{"op":"set","values":[int(1)]}}},
                "right":int(200)}}))
            .unwrap(),
        );
        let (expected, _) = check(&program, 1, 1_000_000);
        assert_eq!(
            (expected.status.as_str(), expected.states),
            ("complete", 320)
        );
        for workers in [2, 4] {
            let (actual, on_root) = check(&program, workers, 1_000_000);
            assert_eq!(actual, expected);
            assert_eq!(on_root, 64, "only the initial states stay on the root");
        }
    }

    #[test]
    fn only_a_failing_round_is_evaluated_again_on_the_root() {
        // The first state above 200 is number 201, in the round 192..256.
        let program = columns(203);
        let (expected, _) = check(&program, 1, 1_000_000);
        assert_eq!(expected.status, "invariant-violation");
        for workers in [2, 4] {
            let (actual, on_root) = check(&program, workers, 1_000_000);
            assert_eq!(actual.violation, expected.violation);
            assert_eq!(
                (actual.states, actual.generated),
                (expected.states, expected.generated)
            );
            assert_eq!(on_root, 64 + (expected.states - 192));
        }
    }

    fn int(value: i32) -> serde_json::Value {
        json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
    }

    fn read(slot: usize) -> serde_json::Value {
        json!({"op":"read","slot":slot,"next":false})
    }

    fn assign(slot: usize, value: serde_json::Value) -> serde_json::Value {
        json!({"kind":"assign","slot":slot,"value":value})
    }

    /// `x` starts in 0..63 with `y` = 0. `Step` moves `x` by 64 while it is
    /// below 256, and the other branches read `y` alone. The quantified
    /// invariant makes the rounds parallel.
    fn rows(others: serde_json::Value) -> SafetyProgram {
        serde_json::from_value(rows_json(others)).unwrap()
    }

    fn rows_json(others: serde_json::Value) -> serde_json::Value {
        let mut next = vec![json!({"name":"Step","steps":[
            {"kind":"guard","expression":{"op":"lt","left":read(0),"right":int(256)}},
            assign(0, json!({"op":"add","left":read(0),"right":int(64)})),
            assign(1, read(1))
        ]})];
        next.extend(others.as_array().unwrap().iter().cloned());
        json!({
            "format":"modelt.safety-program","version":1,"name":"Rows","variables":["x","y"],
            "initial":[{"name":"Init","steps":[
                {"kind":"choose","slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(63)}},
                assign(1, int(0))
            ]}],
            "next":next,"invariants":[{"name":"Small","expression":{"op":"forall",
                "bounds":[{"slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(3)}}],
                "body":{"op":"lt","left":read(1),"right":int(1)}}}],
            "assumptions":[],"checkDeadlock":true
        })
    }

    fn sum(slot: usize, value: i32) -> serde_json::Value {
        json!({"op":"add","left":read(slot),"right":int(value)})
    }

    fn additions(program: &SafetyProgram, workers: usize) -> (crate::SafetyResult, usize) {
        use crate::safety_definition_tests::repeated_successors;
        let bounds = SafetyBounds {
            max_depth: 100,
            max_states: 1000,
            max_work: 1_000_000,
            max_temporal_nodes: None,
        };
        repeated_successors::take();
        let result = program.check_parallel(bounds, workers).unwrap();
        (result, repeated_successors::take())
    }

    #[test]
    fn workers_reuse_a_branch_whose_reads_repeat() {
        // `Never` is disabled, and `Reset` always leads to the state <<0, 0>>.
        // `Step` disables itself at the last level, where `Reset` alone keeps
        // the states from being deadlocks.
        let program = rows(json!([
            {"name":"Never","steps":[
                {"kind":"guard","expression":{"op":"lt","left":int(5),"right":sum(1, 1)}},
                assign(0, int(0)), assign(1, int(0))
            ]},
            {"name":"Reset","steps":[assign(0, sum(1, 0)), assign(1, int(0))]}
        ]));
        let exhaustive = program
            .check_with_coverage(SafetyBounds {
                max_depth: 100,
                max_states: 1000,
                max_work: 1_000_000,
                max_temporal_nodes: None,
            })
            .unwrap()
            .result;
        assert_eq!(
            (
                exhaustive.status.as_str(),
                exhaustive.states,
                exhaustive.generated
            ),
            ("complete", 320, 64 + 256 + 320)
        );
        // 256 additions of Step, and one of each other branch per table.
        assert_eq!(additions(&program, 1), (exhaustive.clone(), 256 + 2));
        for workers in [2, 4] {
            let (result, sums) = additions(&program, workers);
            assert_eq!(result, exhaustive);
            assert_eq!(sums, 256 + 2 * workers);
        }
    }

    #[test]
    fn a_reused_branch_without_successors_leaves_a_deadlock() {
        let program = rows(json!([{"name":"Never","steps":[
            {"kind":"guard","expression":{"op":"lt","left":int(5),"right":sum(1, 1)}},
            assign(0, int(0)), assign(1, int(0))
        ]}]));
        let (expected, _) = additions(&program, 1);
        assert_eq!(expected.status, "deadlock");
        for workers in [2, 4] {
            let (result, _) = additions(&program, workers);
            assert_eq!(result.violation, expected.violation);
            assert_eq!(
                (result.states, result.generated),
                (expected.states, expected.generated)
            );
        }
    }

    #[test]
    fn a_round_beyond_the_budget_stops_where_a_single_worker_does() {
        let program = rows(json!([
            {"name":"Reset","steps":[assign(0, sum(1, 0)), assign(1, int(0))]}
        ]));
        let (complete, _) = check(&program, 1, 1_000_000);
        assert_eq!(complete.status, "complete");
        // Each of the four rounds is cut short once, and so is the last unit.
        let cuts = (1..=8).map(|part| complete.work * part / 8 - 1);
        for max_work in cuts.chain([complete.work]) {
            let (expected, _) = check(&program, 1, max_work);
            for workers in [2, 4] {
                let (actual, _) = check(&program, workers, max_work);
                assert_eq!(actual.status, expected.status);
                assert_eq!(
                    (&actual.reason, actual.work),
                    (&expected.reason, expected.work)
                );
                assert_eq!(actual, check(&program, workers, max_work).0);
            }
        }
    }

    /// Definition 0 is the constant Cardinality(1..200).
    fn rows_with_a_constant(others: serde_json::Value) -> SafetyProgram {
        let mut program = rows_json(others);
        program["version"] = json!(2);
        program["definitions"] = json!([{
            "id":0,"parameterCount":0,"captureCount":0,"localScope":0,"bodyKind":"expression",
            "body":{"op":"cardinality","argument":{"op":"interval","lower":int(1),"upper":int(200)}}
        }]);
        serde_json::from_value(program).unwrap()
    }

    #[test]
    fn a_definition_first_met_by_a_worker_is_evaluated_once() {
        let constant = json!({"op":"call","definition":0,"arguments":[],"captures":[]});
        let program = rows_with_a_constant(json!([{"name":"Reset","steps":[
            {"kind":"guard","expression":{"op":"lt","left":read(1),"right":constant}},
            assign(0, sum(1, 0)), assign(1, int(0))
        ]}]));
        let (expected, _) = check(&program, 1, 1_000_000);
        assert_eq!(expected.status, "complete");
        for workers in [2, 4] {
            let (actual, _) = check(&program, workers, 1_000_000);
            assert_eq!(actual, expected);
        }
    }

    fn limited(
        program: &SafetyProgram,
        workers: usize,
        max_states: u32,
        max_work: u64,
    ) -> crate::SafetyResult {
        let bounds = SafetyBounds {
            max_depth: 100,
            max_states,
            max_work,
            max_temporal_nodes: None,
        };
        program.check_parallel(bounds, workers).unwrap()
    }

    #[test]
    fn a_round_cut_in_its_expansions_counts_like_a_single_worker() {
        let program = rows(json!([]));
        for level in 1..=4 {
            // Stops at the first parent of the level, and then a little later.
            let start = limited(&program, 1, 64 * level, 1_000_000).work;
            for max_work in [start, start + 40, start + 80] {
                let expected = limited(&program, 1, 1000, max_work);
                assert_eq!(expected.reason.as_deref(), Some("work"));
                for workers in [2, 4] {
                    assert_eq!(limited(&program, workers, 1000, max_work), expected);
                }
            }
        }
    }

    #[test]
    fn a_worker_may_spend_more_than_the_whole_budget_before_it_is_refused() {
        // Every parent costs a few hundred, and `Never` reads only `y`.
        let costly = json!({"op":"forall",
            "bounds":[{"slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(99)}}],
            "body":{"op":"lt","left":read(0),"right":int(64)}});
        let program = rows(json!([
            {"name":"Costly","steps":[
                {"kind":"guard","expression":costly}, assign(0, read(0)), assign(1, read(1))
            ]},
            {"name":"Never","steps":[
                {"kind":"guard","expression":{"op":"lt","left":int(0),"right":read(1)}},
                assign(0, int(0)), assign(1, int(0))
            ]}
        ]));
        let start = limited(&program, 1, 64, 1_000_000).work;
        for max_work in [start, start + 1, start + 100, start + 1000] {
            let expected = limited(&program, 1, 1000, max_work);
            assert_eq!(expected.reason.as_deref(), Some("work"));
            for workers in [2, 4] {
                assert_eq!(limited(&program, workers, 1000, max_work), expected);
            }
        }
    }

    #[test]
    fn a_value_registered_by_every_worker_is_charged_once() {
        let mut program = rows_json(json!([]));
        program["variables"] = json!(["x", "y", "level"]);
        program["initial"][0]["steps"]
            .as_array_mut()
            .unwrap()
            .push(assign(2, int(0)));
        let level = json!({"op":"set","values":[json!({"op":"set","values":[read(2)]})]});
        program["next"][0]["steps"]
            .as_array_mut()
            .unwrap()
            .push(assign(2, level));
        program["checkDeadlock"] = json!(false);
        let program: SafetyProgram = serde_json::from_value(program).unwrap();
        let (expected, _) = check(&program, 1, 1_000_000);
        assert_eq!(
            (expected.status.as_str(), expected.states),
            ("complete", 320)
        );
        for workers in [2, 4] {
            assert_eq!(check(&program, workers, 1_000_000).0, expected);
        }
    }

    /// In every level the states with `y` = 0 read the constant below nested
    /// additions, and then those with `y` = 1 read it through forwarded
    /// parameters. Neither recorded value is valid at the other place.
    fn alternating(levels: i32) -> SafetyProgram {
        let constant = json!({"op":"call","definition":0,"arguments":[],"captures":[]});
        let deep = (0..12).fold(
            constant.clone(),
            |value, _| json!({"op":"add","left":value,"right":int(0)}),
        );
        let forwarded = json!({"op":"call","definition":1,"arguments":[constant],"captures":[]});
        let branch = |name: &str, y: i32, value: serde_json::Value| {
            json!({"name":name,"steps":[
                {"kind":"guard","expression":{"op":"eq","left":read(1),"right":int(y)}},
                {"kind":"guard","expression":{"op":"eq","left":value,"right":int(200)}},
                assign(0, int(0)), assign(1, read(1))
            ]})
        };
        let mut program = rows_json(json!([
            branch("Deep", 0, deep),
            branch("Forwarded", 1, forwarded)
        ]));
        program["version"] = json!(2);
        program["initial"] = json!([0, 1].map(|y| json!({"name":"Init","steps":[
            {"kind":"choose","slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(63)}},
            assign(1, int(y))
        ]})));
        program["next"][0]["steps"][0]["expression"]["right"] = int(64 * levels);
        program["invariants"][0]["expression"]["body"]["right"] = int(2);
        let parameter = json!({"op":"parameter","slot":0});
        let mut definitions = vec![json!({
            "id":0,"parameterCount":0,"captureCount":0,"localScope":0,"bodyKind":"expression",
            "body":{"op":"cardinality","argument":{"op":"interval","lower":int(1),"upper":int(200)}}
        })];
        definitions.extend((1..=8).map(|id| {
            let body = if id == 8 {
                parameter.clone()
            } else {
                json!({"op":"call","definition":id + 1,"arguments":[parameter],"captures":[]})
            };
            json!({"id":id,"parameterCount":1,"captureCount":0,"localScope":0,"bodyKind":"expression","body":body})
        }));
        program["definitions"] = json!(definitions);
        serde_json::from_value(program).unwrap()
    }

    #[test]
    fn a_reused_branch_costs_what_the_recorded_definitions_allow() {
        let program = alternating(6);
        let bounds = SafetyBounds {
            max_depth: 100,
            max_states: 10_000,
            max_work: 10_000_000,
            max_temporal_nodes: None,
        };
        let exhaustive = program.check_with_coverage(bounds).unwrap().result;
        assert_eq!(
            (exhaustive.status.as_str(), exhaustive.states),
            ("complete", 896)
        );
        // The constant is evaluated twice in every level.
        assert!(exhaustive.work > 2 * 7 * 200);
        for workers in [1, 2, 4] {
            let result = program.check_parallel(bounds, workers).unwrap();
            assert_eq!(result, exhaustive, "{workers}");
        }
    }

    #[test]
    fn records_that_replace_each_other_do_not_keep_every_round_on_the_root() {
        let program = alternating(30);
        let expected = limited(&program, 1, 10_000, 10_000_000);
        assert_eq!(
            (expected.status.as_str(), expected.states),
            ("complete", 31 * 128)
        );
        EVALUATED.set(0);
        let result = limited(&program, 2, 10_000, 10_000_000);
        assert_eq!(
            (result.status, result.states, result.generated, result.depth),
            (
                expected.status,
                expected.states,
                expected.generated,
                expected.depth
            )
        );
        // The initial states, and twice as many rounds as there are definitions.
        assert_eq!(EVALUATED.get(), 128 + 2 * 9 * 128);
    }

    #[test]
    fn candidates_keep_snapshots_and_order_when_buffers_are_reused() {
        let mut buffer = Candidates::default();
        let mut values = [Some(Scalar::Int(1)), Some(Scalar::Int(2))];
        buffer.push(3, 0, &values);
        values[0] = Some(Scalar::Int(7));
        buffer.push(4, 1, &values);
        assert_eq!(
            buffer.values,
            [
                Some(Scalar::Int(1)),
                Some(Scalar::Int(2)),
                Some(Scalar::Int(7)),
                Some(Scalar::Int(2))
            ]
        );
        for (event, expected) in buffer.events.iter().zip([(3, 0, 0), (4, 1, 2)]) {
            let Event::Candidate {
                parent,
                action,
                start,
                ..
            } = event
            else {
                panic!("expected candidate")
            };
            assert_eq!((*parent, *action, *start), expected);
        }
        buffer.clear();
        buffer.push(5, 2, &values);
        assert_eq!(buffer.values, values);
        assert_eq!(buffer.events.len(), 1);
    }

    #[inline(never)]
    fn occupy(levels: usize) -> usize {
        let mut frame = [0_u8; 32 * 1024];
        std::hint::black_box(&mut frame);
        if levels == 0 {
            0
        } else {
            occupy(levels - 1) + 1 + usize::from(frame[0])
        }
    }

    #[test]
    fn workers_run_on_a_stack_larger_than_the_default() {
        let workers = Workers::new(2, 1).unwrap();
        let levels = 6 * 1024 / 32;
        assert_eq!(workers.pool.install(|| occupy(levels)), levels);
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn batch_tracks_fanout_and_stays_bounded() {
        let mut workers = Workers::new(2, 1).unwrap();
        assert_eq!(workers.chunk, 64);
        workers.observe(64, 2048);
        assert_eq!(workers.chunk, 32);
        workers.observe(64, 1);
        assert_eq!(workers.chunk, 128);
        workers.observe(64, 100_000);
        assert_eq!(workers.chunk, 16);
        workers.observe(64, 0);
        assert_eq!(workers.chunk, 128);
    }
}
