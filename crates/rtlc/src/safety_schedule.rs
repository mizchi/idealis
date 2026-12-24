use super::{Recording, Search};
use crate::ir::{SafetyProgram, Step};
use crate::safety_values::Arena;
use std::ops::Range;

/// The narrowest range of states that is expanded on the workers.
const FRONTIER: usize = 16;
/// Workers pay for themselves from about this cost of a range, and only where
/// each generated state costs this much: the root compares and stores them
/// alone. Plan 0182 has the measurements.
const RANGE_COST: u64 = 24_000;
const GENERATED_COST: u64 = 12;
/// Starting the workers takes as long as expanding a range of this cost. So
/// they start once the ranges that they would have been worth cost as much.
const START_COST: u64 = 48_000;
/// `work` leaves out what it takes to allocate and hash the elements of a set
/// or function.
const ALLOCATED_COST: u64 = 5;

/// Decides who expands the waiting states. It reads no clock, so that equal
/// requests spend equal work and stop at the same state.
pub(super) struct Schedule {
    parallel: bool,
    width: usize,
    pace: Option<Pace>,
}

/// What expanding a range of states has cost.
struct Pace {
    /// Totals at the end of that range.
    parents: usize,
    cost: u64,
    generated: u64,
    last: Option<Cost>,
    /// Cost of the ranges for the workers before they start.
    missed: u64,
}

#[derive(Clone, Copy)]
struct Cost {
    parents: u64,
    cost: u64,
    generated: u64,
}

impl Cost {
    /// What `parents` more states will cost, if workers are worth it for them.
    fn for_workers(self, parents: usize) -> Option<u64> {
        let expected = self.cost.saturating_mul(parents as u64) / self.parents;
        let worth =
            expected >= RANGE_COST && self.cost >= self.generated.saturating_mul(GENERATED_COST);
        worth.then_some(expected)
    }
}

impl Schedule {
    pub(super) fn new<R: Recording>(
        workers: usize,
        search: &Search<'_, '_, R>,
        arena: &Arena,
    ) -> Self {
        let (program, options) = (search.program, search.options);
        let parallel = !R::ENABLED
            && !options.partial_order
            && workers > 1
            && is_expensive(program)
            && program.action_properties.is_empty()
            && program.properties.is_empty()
            && program.fairness.is_empty();
        let symmetric = search.symmetry.is_some();
        Self {
            parallel,
            width: if symmetric { 64 } else { FRONTIER },
            pace: (parallel && options.adaptive_workers && !symmetric).then(|| Pace {
                parents: 0,
                cost: cost(arena),
                generated: search.result.generated,
                last: None,
                missed: 0,
            }),
        }
    }

    /// The end of the range to expand next, and whether on the workers. All
    /// states before `waiting` are expanded, at a total of `generated`.
    pub(super) fn next(
        &mut self,
        waiting: Range<usize>,
        generated: u64,
        arena: &Arena,
    ) -> (usize, bool) {
        let wide = self.parallel && waiting.len() >= self.width;
        let Some(pace) = &mut self.pace else {
            return (waiting.end, wide);
        };
        pace.observe(waiting.start, cost(arena), generated);
        match pace.last {
            Some(_) => (waiting.end, wide && pace.starts(waiting.len())),
            // A few of the initial states tell about the others.
            None => (waiting.end.min(FRONTIER), false),
        }
    }
}

fn cost(arena: &Arena) -> u64 {
    arena.work + ALLOCATED_COST * arena.allocated
}

impl Pace {
    fn starts(&mut self, parents: usize) -> bool {
        let Some(expected) = self.last.and_then(|last| last.for_workers(parents)) else {
            return false;
        };
        self.missed = self.missed.saturating_add(expected);
        self.missed >= START_COST
    }

    fn observe(&mut self, parents: usize, cost: u64, generated: u64) {
        if parents == self.parents {
            return;
        }
        self.last = Some(Cost {
            parents: (parents - self.parents) as u64,
            cost: cost - self.cost,
            generated: generated - self.generated,
        });
        (self.parents, self.cost, self.generated) = (parents, cost, generated);
    }
}

fn is_expensive(program: &SafetyProgram) -> bool {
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

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::ir::SafetyBounds;
    use crate::{SafetyOptions, SafetyResult};
    use serde_json::{Value, json};
    use std::cell::Cell;

    thread_local! {
        static ON_WORKERS: Cell<usize> = const { Cell::new(0) };
    }

    /// Counts the states that a search from this thread expands on its workers.
    pub(in crate::safety) fn record_on_workers(states: usize) {
        ON_WORKERS.set(ON_WORKERS.get() + states);
    }

    fn int(value: usize) -> Value {
        json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
    }

    fn read(slot: usize) -> Value {
        json!({"op":"read","slot":slot,"next":false})
    }

    fn compare(op: &str, left: Value, right: usize) -> Value {
        json!({"op":op,"left":left,"right":int(right)})
    }

    /// `x` starts in 0..width-1, and `y` counts the levels from 0 to `last`. A
    /// step at a level in `costly` compares a hundred numbers first.
    fn levels(width: usize, last: usize, costly: Range<usize>, third: Value) -> SafetyProgram {
        let inside = json!({"op":"and",
            "left":compare("ge", read(1), costly.start),"right":compare("lt", read(1), costly.end)});
        let numbers =
            json!({"op":"if","condition":inside,"consequent":int(99),"alternative":int(0)});
        let assign = |slot: usize, value: Value| json!({"kind":"assign","slot":slot,"value":value});
        serde_json::from_value(json!({
            "format":"modelt.safety-program","version":1,"name":"Levels","variables":["x","y","z"],
            "initial":[{"name":"Init","steps":[
                {"kind":"choose","slot":0,"domain":{"kind":"range","lower":int(0),"upper":int(width - 1)}},
                assign(1, int(0)), assign(2, int(0))
            ]}],
            "next":[{"name":"Step","steps":[
                {"kind":"guard","expression":compare("lt", read(1), last)},
                {"kind":"guard","expression":{"op":"forall",
                    "bounds":[{"slot":0,"domain":{"kind":"range","lower":int(0),"upper":numbers}}],
                    "body":compare("lt", json!({"op":"bound","slot":0}), 100)}},
                assign(0, read(0)),
                assign(1, json!({"op":"add","left":read(1),"right":int(1)})),
                assign(2, third)
            ]}],
            "invariants":[],"assumptions":[],"checkDeadlock":false
        }))
        .unwrap()
    }

    const BOUNDS: SafetyBounds = SafetyBounds {
        max_depth: 100,
        max_states: 1_000_000,
        max_work: 100_000_000,
        max_temporal_nodes: None,
    };

    /// The result with four workers, and how many states they expanded.
    fn adaptive(program: &SafetyProgram, bounds: SafetyBounds) -> (SafetyResult, usize) {
        ON_WORKERS.set(0);
        let result = program.check_adaptive(bounds, 4).unwrap();
        (result, ON_WORKERS.get())
    }

    fn complete(program: &SafetyProgram, states: usize) -> SafetyResult {
        let expected = program.check(BOUNDS).unwrap();
        assert_eq!(
            (expected.status.as_str(), expected.states),
            ("complete", states)
        );
        expected
    }

    #[test]
    fn light_levels_stay_on_one_thread() {
        // The narrow ones cost too little together, and the wide ones each.
        for width in [64, 8192] {
            let program = levels(width, 3, 0..0, int(0));
            let expected = complete(&program, 4 * width);
            let cost = expected.work / expected.generated;
            assert!(cost < GENERATED_COST + 8, "{cost}");
            assert_eq!(adaptive(&program, BOUNDS), (expected, 0));
            ON_WORKERS.set(0);
            program.check_parallel(BOUNDS, 4).unwrap();
            assert_eq!(ON_WORKERS.get(), 4 * width);
        }
    }

    #[test]
    fn a_few_costly_states_send_all_others_to_the_workers() {
        let program = levels(512, 4, 0..4, int(0));
        let expected = complete(&program, 5 * 512);
        assert_eq!(adaptive(&program, BOUNDS), (expected, 5 * 512 - FRONTIER));
    }

    #[test]
    fn narrow_levels_stay_on_one_thread_however_many_there_are() {
        let program = levels(32, 60, 0..60, int(0));
        let expected = complete(&program, 61 * 32);
        assert!(expected.work > 2 * START_COST);
        assert_eq!(adaptive(&program, BOUNDS), (expected, 0));
    }

    #[test]
    fn the_workers_start_once_they_have_been_missed_enough() {
        // One range is worth the workers but not worth starting them.
        for (costly, on_workers) in [(1..2, 0), (1..3, 300)] {
            let program = levels(300, 8, costly, int(0));
            let expected = complete(&program, 9 * 300);
            assert_eq!(adaptive(&program, BOUNDS), (expected, on_workers));
        }
    }

    #[test]
    fn every_range_decides_for_the_next_one() {
        // The first range leaves 496 states of its level to the second, and so
        // on. The fourth and the fifth are costly, so the fifth and the sixth
        // are expanded on the workers, and the seventh no longer is.
        let program = levels(512, 8, 2..4, int(0));
        let expected = complete(&program, 9 * 512);
        assert_eq!(adaptive(&program, BOUNDS), (expected, 2 * 512));
    }

    #[test]
    fn allocating_values_counts_beside_the_work() {
        let set = json!({"op":"set","values":[json!({"op":"set","values":[read(0)]})]});
        let program = levels(4096, 3, 0..0, set);
        let expected = complete(&program, 4 * 4096);
        let light = complete(&levels(4096, 3, 0..0, int(0)), 4 * 4096);
        assert!(light.work < expected.work);
        assert_eq!(adaptive(&program, BOUNDS), (expected, 4 * 4096 - FRONTIER));
    }

    #[test]
    fn a_search_cut_around_a_change_stops_where_one_thread_does() {
        let program = levels(512, 8, 2..4, int(0));
        let expected = complete(&program, 9 * 512);
        let cut = |bounds: SafetyBounds| {
            let expected = program.check(bounds).unwrap();
            assert_eq!(expected.status, "bounded");
            let (mut actual, _) = adaptive(&program, bounds);
            if expected.reason.as_deref() == Some("states") {
                // The workers have expanded the whole round by then.
                assert!(actual.work >= expected.work);
                actual.work = expected.work;
            }
            assert_eq!(actual, expected, "{bounds:?}");
        };
        for part in 1..=40 {
            let max_work = expected.work * part / 40 - 1;
            cut(SafetyBounds { max_work, ..BOUNDS });
            let max_states = u32::try_from(expected.states as u64 * part / 40).unwrap() - 1;
            cut(SafetyBounds {
                max_states,
                ..BOUNDS
            });
        }
        for max_depth in 0..8 {
            cut(SafetyBounds {
                max_depth,
                ..BOUNDS
            });
        }
    }

    #[test]
    fn the_option_is_off_unless_asked_for() {
        assert!(!SafetyOptions::default().adaptive_workers);
        let program = levels(64, 3, 0..0, int(0));
        for (adaptive_workers, states) in [(false, 4 * 64), (true, 0)] {
            let options = SafetyOptions {
                workers: 2,
                adaptive_workers,
                ..Default::default()
            };
            ON_WORKERS.set(0);
            program.check_with_options(BOUNDS, options).unwrap();
            assert_eq!(ON_WORKERS.get(), states);
        }
    }
}
