//! Skips a branch of Next when an earlier parent had the same values in every
//! variable the branch read: its successors are already known.

use super::BranchCursor;
use crate::CoreError;
use crate::ir::{Branch, Expression, SafetyProgram, Scalar, Step};
use crate::safety_expressions::{ClosedValue, EvalContext, can_repeat_suffix, visit_branch};
use crate::safety_values::Arena;
use std::collections::HashMap;

/// Takes the successors of one parent, in the order in which Next yields them.
pub(super) trait Successors<'p> {
    fn emit(
        &mut self,
        values: &[Option<Scalar>],
        action: usize,
        arena: &mut Arena<'p>,
    ) -> Result<(), CoreError>;
    /// Counts successors that repeat ones emitted for an earlier parent.
    fn repeat(&mut self, count: u64);
    /// Successors emitted and repeated so far.
    fn generated(&self) -> u64;
    fn stopped(&self) -> bool;
}

#[derive(Clone, Copy)]
struct RepeatedWork {
    stamp: Option<ClosedValue<Scalar>>,
    epoch: u64,
    cost: usize,
    generated: u64,
}

impl RepeatedWork {
    fn applies(&self, arena: &Arena) -> bool {
        self.epoch == arena.memo_epoch
            && self.stamp == arena.stamp()
            && arena.allows_local_skip(self.cost)
    }
    fn replay<'p>(
        self,
        arena: &mut Arena<'p>,
        enabled: &mut bool,
        out: &mut impl Successors<'p>,
    ) -> Result<(), CoreError> {
        arena.consume(self.cost)?;
        out.repeat(self.generated);
        *enabled |= self.generated != 0;
        Ok(())
    }
}

/// What an entry takes besides the values in its key.
const ENTRY_SIZE: usize = 96;

/// The entries of every table. A key starts with the number of its group.
struct Stored {
    entries: HashMap<Vec<Scalar>, RepeatedWork>,
    groups: i32,
    space: usize,
}

#[derive(Default)]
struct Patterns {
    filtered: bool,
    sibling: Option<usize>,
    /// The variables read and the number of the group that they form.
    groups: Vec<(u64, i32)>,
    misses: usize,
    hits: usize,
}
impl Patterns {
    fn group_calls(entries: &mut [Self], branches: &[Branch]) {
        let mut sites: HashMap<&Step, Vec<usize>> = HashMap::new();
        for (index, (entry, branch)) in entries.iter().zip(branches).enumerate() {
            if !entry.filtered {
                continue;
            }
            let [
                _,
                _,
                Step::Bind { slot: 1, .. },
                call @ Step::Call {
                    arguments,
                    captures,
                    ..
                },
            ] = branch.steps.as_slice()
            else {
                continue;
            };
            if captures.is_empty()
                && arguments
                    .iter()
                    .any(|v| matches!(v, Expression::Bound { slot: 1 }))
                && arguments.iter().all(|v| {
                    matches!(
                        v,
                        Expression::Bound { slot: 1 } | Expression::Literal { .. }
                    )
                })
            {
                sites.entry(call).or_default().push(index);
            }
        }
        for siblings in sites.values().filter(|set| set.len() > 1) {
            for &index in siblings {
                entries[index].sibling = Some(siblings[0]);
            }
        }
    }

    fn key(group: i32, mut mask: u64, state: &[Scalar]) -> Vec<Scalar> {
        let mut key = Vec::with_capacity(1 + mask.count_ones() as usize);
        key.push(Scalar::Int(group));
        while mask != 0 {
            key.push(state[mask.trailing_zeros() as usize]);
            mask &= mask - 1;
        }
        key
    }
    fn can_record(&self) -> bool {
        self.misses < 4096 || self.hits > 0
    }
    fn get(&mut self, state: &[Scalar], arena: &Arena, stored: &Stored) -> Option<RepeatedWork> {
        for &(mask, group) in &self.groups {
            if let Some(output) = stored.entries.get(&Self::key(group, mask, state)) {
                if !output.applies(arena) {
                    continue;
                }
                self.hits += 1;
                return Some(*output);
            }
        }
        self.misses += 1;
        None
    }
    fn store(&mut self, mask: u64, state: &[Scalar], out: RepeatedWork, stored: &mut Stored) {
        if mask.count_ones() as usize >= state.len() || out.cost == 0 && out.generated == 0 {
            return;
        }
        let size = mask.count_ones() as usize + ENTRY_SIZE;
        if size > stored.space {
            return;
        }
        let known = self.groups.iter().find(|(reads, _)| *reads == mask);
        let group = if let Some(&(_, group)) = known {
            group
        } else if self.groups.len() < 4 {
            self.groups.push((mask, stored.groups));
            stored.groups += 1;
            stored.groups - 1
        } else {
            return;
        };
        stored.space -= size;
        stored.entries.insert(Self::key(group, mask, state), out);
    }
}

/// The tables of one thread. `Search` keeps one, and so does every worker.
pub(super) struct Reuse {
    capacity: usize,
    patterns: Vec<Patterns>,
    parents: Option<Patterns>,
    parent_reads: u64,
    parent_excluded: u64,
    calls: HashMap<(usize, Scalar), RepeatedWork>,
    stored: Stored,
    epoch: u64,
    /// The parent is not at the depth limit, where a new successor is dropped.
    settles: bool,
}

impl Reuse {
    /// `capacity` bounds the stored keys.
    pub(super) fn new(program: &SafetyProgram, capacity: usize) -> Self {
        let mut patterns: Vec<_> = program
            .next
            .iter()
            .map(|branch| Patterns {
                filtered: can_repeat_suffix(branch),
                ..Patterns::default()
            })
            .collect();
        let mut parents = None;
        if program.version == 2 && !patterns.is_empty() {
            Patterns::group_calls(&mut patterns, &program.next);
            if patterns.iter().all(|entry| entry.filtered) {
                parents = Some(Patterns::default());
            }
        }
        Self {
            capacity,
            patterns,
            parents,
            parent_reads: 0,
            parent_excluded: 0,
            calls: HashMap::new(),
            stored: Stored {
                entries: HashMap::new(),
                groups: 0,
                space: capacity,
            },
            epoch: 0,
            settles: false,
        }
    }

    /// Drops every entry: their costs assume the closed definitions that were
    /// recorded when they were stored.
    pub(super) fn clear(&mut self) {
        for table in self.patterns.iter_mut().chain(&mut self.parents) {
            table.groups.clear();
        }
        self.stored.entries.clear();
        self.stored.groups = 0;
        self.stored.space = self.capacity;
    }

    /// Allocates the whole table at once, so that it does not leave smaller
    /// ones behind as it grows.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn reserve(&mut self) {
        self.stored.entries.reserve(self.capacity / ENTRY_SIZE);
    }

    /// Visits the successors of `current` and returns whether there are any.
    pub(super) fn expand<'p>(
        &mut self,
        program: &'p SafetyProgram,
        current: &[Scalar],
        settles: bool,
        next: &mut [Option<Scalar>],
        arena: &mut Arena<'p>,
        out: &mut impl Successors<'p>,
    ) -> Result<bool, CoreError> {
        self.calls.clear();
        self.parent_reads = 0;
        self.parent_excluded = 0;
        self.settles = settles;
        arena.state_reads = 0;
        let mut enabled = false;
        let record = settles && self.parents.as_ref().is_some_and(Patterns::can_record);
        if record
            && let Some(hit) = self
                .parents
                .as_mut()
                .and_then(|table| table.get(current, arena, &self.stored))
        {
            hit.replay(arena, &mut enabled, out)?;
            return Ok(enabled);
        }
        let before = arena.work - arena.registered_work;
        let generated = out.generated();
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        for (index, definition) in program.next.iter().enumerate() {
            let branch = BranchCursor { definition, index };
            self.walk(arena, branch, current, next, &mut enabled, out)?;
            if out.stopped() {
                return Ok(enabled);
            }
        }
        if record
            && let Some(table) = self.parents.as_mut()
            && self.parent_reads | arena.state_reads != u64::MAX
            && arena.memo_epoch == epoch
            && arena.stamp() == stamp
            && let Ok(cost) =
                usize::try_from(arena.work - arena.registered_work - before - self.parent_excluded)
        {
            table.store(
                self.parent_reads | arena.state_reads,
                current,
                RepeatedWork {
                    cost,
                    epoch,
                    stamp,
                    generated: out.generated() - generated,
                },
                &mut self.stored,
            );
        }
        Ok(enabled)
    }

    fn walk<'p>(
        &mut self,
        arena: &mut Arena<'p>,
        branch: BranchCursor<'p>,
        current: &[Scalar],
        next: &mut [Option<Scalar>],
        enabled: &mut bool,
        out: &mut impl Successors<'p>,
    ) -> Result<(), CoreError> {
        if self.epoch != arena.memo_epoch {
            self.clear();
            self.epoch = arena.memo_epoch;
        }
        let context = EvalContext::new(current, &[]);
        let table = &mut self.patterns[branch.index];
        if table.filtered {
            return self.walk_filtered(arena, branch, context, next, enabled, out);
        }
        let trial = table.can_record();
        if trial && let Some(hit) = table.get(current, arena, &self.stored) {
            return hit.replay(arena, enabled, out);
        }
        if trial && self.stored.space > ENTRY_SIZE {
            if let Some(known) =
                self.record_outputs(arena, branch, 0, context, next, enabled, out)?
            {
                self.patterns[branch.index].store(
                    arena.state_reads,
                    current,
                    known,
                    &mut self.stored,
                );
            }
            return Ok(());
        }
        visit_branch(
            branch.definition,
            0,
            context,
            next,
            arena,
            &mut |values, arena| {
                *enabled = true;
                out.emit(values, branch.index, arena)?;
                Ok(out.stopped())
            },
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn record_outputs<'p>(
        &mut self,
        arena: &mut Arena<'p>,
        branch: BranchCursor<'p>,
        position: usize,
        context: EvalContext<'_, 'p>,
        next: &mut [Option<Scalar>],
        enabled: &mut bool,
        out: &mut impl Successors<'p>,
    ) -> Result<Option<RepeatedWork>, CoreError> {
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        let count = out.generated();
        let mut excluded = arena.work - arena.registered_work;
        let mut settled = self.settles;
        self.parent_reads |= arena.state_reads;
        arena.state_reads = 0;
        let stopped = visit_branch(
            branch.definition,
            position,
            context,
            next,
            arena,
            &mut |values, arena| {
                let reads = arena.state_reads;
                let prior = arena.stamp();
                let start = arena.work - arena.registered_work;
                *enabled = true;
                out.emit(values, branch.index, arena)?;
                excluded += arena.work - arena.registered_work - start;
                self.parent_excluded += arena.work - arena.registered_work - start;
                if prior != arena.stamp() {
                    self.parent_reads = u64::MAX;
                }
                settled &= prior == arena.stamp();
                arena.state_reads = reads;
                Ok(out.stopped())
            },
        )?;
        if settled
            && !stopped
            && !out.stopped()
            && arena.state_reads != u64::MAX
            && epoch == arena.memo_epoch
            && stamp == arena.stamp()
            && let Ok(cost) = usize::try_from(arena.work - arena.registered_work - excluded)
        {
            return Ok(Some(RepeatedWork {
                epoch,
                stamp,
                cost,
                generated: out.generated() - count,
            }));
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_calls<'p>(
        &mut self,
        arena: &mut Arena<'p>,
        branch: BranchCursor<'p>,
        group: usize,
        mut context: EvalContext<'_, 'p>,
        next: &mut [Option<Scalar>],
        enabled: &mut bool,
        out: &mut impl Successors<'p>,
    ) -> Result<Option<RepeatedWork>, CoreError> {
        let [
            _,
            _,
            Step::Bind {
                slot: 1,
                domain,
                tuple_size,
            },
            _,
        ] = branch.definition.steps.as_slice()
        else {
            return Err(CoreError::protocol("Invalid action binding"));
        };
        let [outer] = context.locals else {
            return Err(CoreError::protocol("Unbound action variable"));
        };
        if arena.bind_run(branch.definition, 2).is_some() {
            return self.record_outputs(arena, branch, 2, context, next, enabled, out);
        }
        let epoch = arena.memo_epoch;
        let stamp = arena.stamp();
        let start = arena.work - arena.registered_work;
        self.parent_reads |= arena.state_reads;
        arena.state_reads = 0;
        context.descend(arena)?;
        arena.tick()?;
        let values = domain.values(EvalContext { next, ..context }, arena)?;
        let delta = arena.work - arena.registered_work - start;
        let mut whole = usize::try_from(delta)
            .ok()
            .filter(|_| {
                arena.state_reads != u64::MAX && epoch == arena.memo_epoch && stamp == arena.stamp()
            })
            .map(|cost| RepeatedWork {
                cost,
                epoch,
                stamp,
                generated: 0,
            });
        for v in values {
            arena.check_tuple(v, *tuple_size)?;
            let key = (group, v);
            let recorded = self
                .calls
                .get(&key)
                .copied()
                .filter(|item| item.applies(arena));
            let piece = if let Some(hit) = recorded {
                hit.replay(arena, enabled, out)?;
                Some(hit)
            } else {
                let locals = [*outer, v];
                let item = self.record_outputs(
                    arena,
                    branch,
                    3,
                    EvalContext {
                        locals: &locals,
                        ..context
                    },
                    next,
                    enabled,
                    out,
                )?;
                if out.stopped() {
                    return Ok(None);
                }
                if let Some(value) = item
                    && self.calls.len() < 4096
                {
                    self.calls.insert(key, value);
                }
                item
            };
            whole = whole.zip(piece).and_then(|(mut total, part)| {
                if total.epoch != part.epoch || total.stamp != part.stamp {
                    return None;
                }
                total.cost = total.cost.checked_add(part.cost)?;
                total.generated = total.generated.checked_add(part.generated)?;
                Some(total)
            });
        }
        Ok(whole)
    }
    fn walk_filtered<'p>(
        &mut self,
        arena: &mut Arena<'p>,
        branch: BranchCursor<'p>,
        mut context: EvalContext<'_, 'p>,
        next: &mut [Option<Scalar>],
        enabled: &mut bool,
        out: &mut impl Successors<'p>,
    ) -> Result<(), CoreError> {
        let [
            Step::Bind {
                slot: 0,
                domain,
                tuple_size,
            },
            Step::Guard { expression },
            ..,
        ] = branch.definition.steps.as_slice()
        else {
            return Err(CoreError::protocol("Invalid guarded binding"));
        };
        context.descend(arena)?;
        arena.tick()?;
        let values = domain.values(EvalContext { next, ..context }, arena)?;
        let mut saved: Option<RepeatedWork> = None;
        for value in values {
            arena.check_tuple(value, *tuple_size)?;
            let locals = [value];
            let mut inside = EvalContext {
                locals: &locals,
                ..context
            };
            inside.descend(arena)?;
            arena.tick()?;
            if !expression
                .eval(EvalContext { next, ..inside }, arena)?
                .boolean()?
            {
                continue;
            }
            if let Some(hit) = saved.filter(|known| known.applies(arena)) {
                hit.replay(arena, enabled, out)?;
            } else {
                saved = if let Some(group) = self.patterns[branch.index].sibling {
                    self.walk_calls(arena, branch, group, inside, next, enabled, out)?
                } else {
                    self.record_outputs(arena, branch, 2, inside, next, enabled, out)?
                };
            }
            if out.stopped() {
                break;
            }
        }
        Ok(())
    }
}
