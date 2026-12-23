use super::{Recording, Search, violated_invariant};
use crate::CoreError;
use crate::ir::{SafetyProgram, Scalar, Step};
use crate::safety_expressions::{EvalContext, visit_branch};
use crate::safety_symmetry::visit_representatives;
use crate::safety_values::{Arena, ValueDelta};
use crate::safety_work::WorkBudget;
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
    Deadlock(usize),
    Error(CoreError),
}

#[derive(Default)]
struct Candidates {
    events: Vec<Event>,
    values: Vec<Option<Scalar>>,
}

impl Candidates {
    fn clear(&mut self) {
        self.events.clear();
        self.values.clear();
    }
    fn push(&mut self, parent: usize, action: usize, values: &[Option<Scalar>]) {
        self.events.push(Event::Candidate {
            parent,
            action,
            start: self.values.len(),
        });
        self.values.extend_from_slice(values);
    }
}

struct Buffer {
    candidates: Candidates,
    next: Vec<Option<Scalar>>,
}

impl Buffer {
    fn new(width: usize) -> Self {
        Self {
            candidates: Candidates::default(),
            next: vec![None; width],
        }
    }
    fn reset(&mut self) {
        self.candidates.clear();
        self.next.fill(None);
    }
}

const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

pub(super) struct Workers {
    pool: rayon::ThreadPool,
    buffers: Vec<Buffer>,
    chunk: usize,
}

impl Workers {
    pub(super) fn new(workers: usize, width: usize) -> Result<Self, CoreError> {
        Ok(Self {
            pool: rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .stack_size(WORKER_STACK_BYTES)
                .build()
                .map_err(|error| CoreError::protocol(&format!("Safety worker pool: {error}")))?,
            buffers: (0..workers).map(|_| Buffer::new(width)).collect(),
            chunk: 64,
        })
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
        let budget = WorkBudget::new(self.bounds.max_work - arena.work, active);
        let failed = AtomicBool::new(false);
        let deltas = pool.install(|| {
            self.pending
                .par_chunks(chunk)
                .enumerate()
                .map(|(worker, states)| {
                    let mut fork = arena.fork_with_records(&budget, worker);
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
        (!failed.into_inner()).then_some(deltas)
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
            let budget = WorkBudget::new(self.bounds.max_work - arena.work, ranges.len());
            let expansions: Vec<_> = workers.pool.install(|| {
                ranges
                    .into_par_iter()
                    .zip(workers.buffers.par_iter_mut())
                    .enumerate()
                    .map(|(worker, (range, buffer))| {
                        self.expand_range(range, arena, &budget, worker, buffer)
                    })
                    .collect()
            });
            arena.work += expansions.iter().map(|delta| delta.work).sum::<u64>();
            let candidates = workers
                .buffers
                .iter()
                .take(expansions.len())
                .map(|buffer| buffer.candidates.values.len() / self.store.width)
                .sum();
            workers.observe(end - start, candidates);
            for (delta, buffer) in expansions.into_iter().zip(&mut workers.buffers) {
                let mapping = arena.merge(delta)?;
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

    fn expand_range(
        &self,
        range: Range<usize>,
        base: &Arena,
        budget: &WorkBudget,
        worker: usize,
        buffer: &mut Buffer,
    ) -> ValueDelta {
        buffer.reset();
        let mut arena = base.fork(budget, worker);
        for parent in range {
            let current = self.store.state(parent);
            let mut enabled = false;
            for (action, branch) in self.program.next.iter().enumerate() {
                let context = EvalContext::new(current, &[]);
                let members = if self.options.symmetry_actions {
                    self.symmetry
                        .as_ref()
                        .unwrap()
                        .action_members(branch, context, &mut arena)
                } else {
                    Ok(None)
                };
                let result = match members {
                    Err(error) => Err(error),
                    Ok(Some(members)) => visit_representatives(
                        branch,
                        context,
                        &mut buffer.next,
                        &mut arena,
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
                        &mut arena,
                        &mut |values, _arena| {
                            enabled = true;
                            buffer.candidates.push(parent, action, values);
                            Ok(false)
                        },
                    ),
                };
                match result {
                    Ok(true) => return arena.into_delta(),
                    Ok(false) => {}
                    Err(error) => {
                        buffer.candidates.events.push(Event::Error(error));
                        return arena.into_delta();
                    }
                }
            }
            if !enabled && self.program.check_deadlock {
                buffer.candidates.events.push(Event::Deadlock(parent));
                break;
            }
        }
        arena.into_delta()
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
