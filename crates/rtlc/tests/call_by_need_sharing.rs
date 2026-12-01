#![cfg(not(target_arch = "wasm32"))]

use rtlc::{SafetyBounds, SafetyProgram, SafetyResult};
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|calls| calls.set(calls.get() + 1));
}

fn allocations() -> usize {
    ALLOCATIONS.try_with(Cell::get).unwrap_or(0)
}

struct PeakAllocator;

fn grow(bytes: usize) {
    let live = LIVE.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for PeakAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            grow(layout.size());
            count_allocation();
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = unsafe { System.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            count_allocation();
            if new_size >= layout.size() {
                grow(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        resized
    }
}

#[global_allocator]
static ALLOCATOR: PeakAllocator = PeakAllocator;

const NODES_AT_BUDGET_1000: usize = (1 << 14) + (1 << 7);
const ALLOCATIONS_PER_WORK_ABOVE_BEFORE: usize = 382;
const WORK_BUDGET: u64 = 1_000;
const BEFORE_ALLOCATIONS_X12: usize = 2_167;
const BEFORE_ALLOCATIONS_X13: usize = 2_279;
const BEFORE_ALLOCATIONS_ARGUMENT_FREE: [(usize, usize); 2] = [(32, 358), (64, 622)];
const PAIR_BYTES_UPPER: usize = std::mem::size_of::<rtlc::ir::Scalar>() + 32;
const VEC_HEADER_BYTES: usize = 24;
const PEAK_BOUND_BYTES: usize =
    2 * NODES_AT_BUDGET_1000 * (2 * PAIR_BYTES_UPPER + VEC_HEADER_BYTES);

fn int(value: i32) -> Value {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn text(value: &str) -> Value {
    json!({"op":"data","value":{"type":"string","value":value}})
}

fn doubling_definitions(levels: usize) -> Vec<Value> {
    let parameter = json!({"op":"parameter","slot":0});
    let mut definitions = vec![
        json!({"id":0,"parameterCount":1,"captureCount":0,"bodyKind":"expression","localScope":0,"body":parameter.clone()}),
    ];
    definitions.extend((1..=levels).map(|level| {
        json!({"id":level,"parameterCount":1,"captureCount":0,"bodyKind":"expression","localScope":0,
            "body":{"op":"call","definition":level - 1,"captures":[],
                "arguments":[{"op":"record","fields":[["l", parameter.clone()],["r", parameter.clone()]]}]}})
    }));
    definitions
}

fn program(levels: usize, init: Value, invariant: Value) -> SafetyProgram {
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":2,"name":"Doubling",
        "variables":["x"],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":init}]}],
        "next":[{"name":"Next","steps":[{"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}}]}],
        "invariants":[{"name":"Inv","expression":invariant}],
        "assumptions":[],"checkDeadlock":false,
        "definitions":doubling_definitions(levels)
    }))
    .unwrap()
}

fn domain_program(levels: usize) -> SafetyProgram {
    let applied = json!({"op":"call","definition":levels,"captures":[],"arguments":[{"op":"read","slot":0,"next":false}]});
    program(
        levels,
        int(0),
        json!({"op":"eq","left":{"op":"domain","argument":applied},
            "right":{"op":"set","values":[text("l"), text("r")]}}),
    )
}

fn value_program(levels: usize) -> SafetyProgram {
    let applied = json!({"op":"call","definition":levels,"captures":[],"arguments":[int(0)]});
    program(
        levels,
        applied,
        json!({"op":"eq","left":{"op":"cardinality","argument":{"op":"set","values":[
            {"op":"read","slot":0,"next":false},{"op":"read","slot":0,"next":false}]}},"right":int(1)}),
    )
}

struct Measured {
    result: SafetyResult,
    peak: usize,
    allocations: usize,
    elapsed: Duration,
}

fn measure(program: SafetyProgram, max_work: u64) -> Measured {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let before = LIVE.load(Ordering::Relaxed);
            PEAK.store(before, Ordering::Relaxed);
            ALLOCATIONS.with(|calls| calls.set(0));
            let started = Instant::now();
            let result = program
                .check(SafetyBounds {
                    max_depth: 8,
                    max_states: 100,
                    max_work,
                    max_temporal_nodes: None,
                })
                .unwrap();
            let elapsed = started.elapsed();
            let peak = PEAK.load(Ordering::Relaxed).saturating_sub(before);
            let allocations = allocations();
            std::mem::forget(program);
            Measured {
                result,
                peak,
                allocations,
                elapsed,
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn doubling_records_keep_exponential_work_beyond_the_size_cap_within_the_memory_bound() {
    let _serial = serial();
    let mut found = vec![];

    let reused = measure(domain_program(12), 100_000_000);
    let observed = (
        reused.result.status.as_str().to_string(),
        reused.result.states,
        reused.result.generated,
        reused.result.work,
    );
    let expected = ("complete".to_string(), 1, 2, DOMAIN_BEFORE - 16_104);
    if observed != expected {
        found.push(format!(
            "R11a: expected {expected:?}, observed {observed:?}"
        ));
    }

    let capped = measure(domain_program(20), 1_000);
    if (
        capped.result.status.as_str(),
        capped.result.reason.as_deref(),
        capped.result.work,
    ) != ("bounded", Some("work"), 1_000)
    {
        found.push(format!(
            "X12: expected bounded/work at 1000, observed {}/{:?} work={}",
            capped.result.status, capped.result.reason, capped.result.work
        ));
    }
    if capped.peak > PEAK_BOUND_BYTES {
        found.push(format!(
            "X12: peak {} exceeds {PEAK_BOUND_BYTES}",
            capped.peak
        ));
    }
    if capped.elapsed > Duration::from_secs(1) {
        found.push(format!("X12: wall time {:?} exceeds 1s", capped.elapsed));
    }
    found.extend(allocation_findings(
        "X12",
        capped.allocations,
        BEFORE_ALLOCATIONS_X12,
    ));

    let value = measure(value_program(20), 1_000);
    if (
        value.result.status.as_str(),
        value.result.reason.as_deref(),
        value.result.work,
    ) != ("bounded", Some("work"), 1_000)
    {
        found.push(format!(
            "X13: expected bounded/work at 1000, observed {}/{:?} work={}",
            value.result.status, value.result.reason, value.result.work
        ));
    }
    if value.peak > PEAK_BOUND_BYTES {
        found.push(format!(
            "X13: peak {} exceeds {PEAK_BOUND_BYTES}",
            value.peak
        ));
    }
    if value.elapsed > Duration::from_secs(1) {
        found.push(format!("X13: wall time {:?} exceeds 1s", value.elapsed));
    }
    found.extend(allocation_findings(
        "X13",
        value.allocations,
        BEFORE_ALLOCATIONS_X13,
    ));
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

const DOMAIN_BEFORE: u64 = 16_403;

fn allocation_findings(label: &str, observed: usize, before: usize) -> Option<String> {
    if observed == 0 || before == 0 {
        return Some(format!(
            "{label}: allocation count missing or zero (observed {observed}, before {before})"
        ));
    }
    let bound = before + ALLOCATIONS_PER_WORK_ABOVE_BEFORE * WORK_BUDGET as usize;
    (observed > bound).then(|| format!("{label}: {observed} allocations exceed {bound}"))
}

#[test]
fn a_value_that_only_the_larger_cap_can_finish_completes_within_the_work_budget() {
    let _serial = serial();
    let value = measure(value_program(20), 100_000);
    let observed = (
        value.result.status.as_str().to_string(),
        value.result.reason.clone(),
        value.result.states,
        value.result.generated,
    );
    assert_eq!(
        observed,
        ("complete".to_string(), None, 1, 2),
        "X13b: work {}",
        value.result.work
    );
    assert!(
        (65_577..=100_000).contains(&value.result.work),
        "X13b: work {} outside 65,576 plus the fixed cost, up to the budget",
        value.result.work
    );
    assert!(
        value.elapsed <= Duration::from_secs(300),
        "X13b: wall time {:?} exceeds 300s",
        value.elapsed
    );
}

fn argument_free_calls_program(calls: usize) -> SafetyProgram {
    let mut definitions = vec![
        json!({"id":0,"parameterCount":0,"captureCount":0,"bodyKind":"expression","localScope":0,
        "body":{"op":"eq",
            "left":{"op":"cardinality","argument":{"op":"set","values":(1..=calls)
                .map(|id| json!({"op":"call","definition":id,"captures":[],"arguments":[]}))
                .collect::<Vec<_>>()}},
            "right":int(i32::try_from(calls).unwrap())}}),
    ];
    definitions.extend((1..=calls).map(|id| {
        json!({"id":id,"parameterCount":0,"captureCount":0,"bodyKind":"expression","localScope":0,
            "body":int(i32::try_from(id).unwrap())})
    }));
    serde_json::from_value(json!({
        "format":"modelt.safety-program","version":2,"name":"ArgumentFreeCalls",
        "variables":["x"],
        "initial":[{"name":"Init","steps":[{"kind":"assign","slot":0,"value":int(0)}]}],
        "next":[{"name":"Next","steps":[{"kind":"assign","slot":0,"value":{"op":"read","slot":0,"next":false}}]}],
        "invariants":[{"name":"Inv","expression":{"op":"call","definition":0,"captures":[],"arguments":[]}}],
        "assumptions":[],"checkDeadlock":false,
        "definitions":definitions
    }))
    .unwrap()
}

#[test]
fn calls_without_arguments_or_captures_allocate_as_often_as_before() {
    let _serial = serial();
    let found: Vec<String> = BEFORE_ALLOCATIONS_ARGUMENT_FREE
        .iter()
        .filter_map(|&(calls, before)| {
            let measured = measure(argument_free_calls_program(calls), 1_000_000);
            let status = measured.result.status.as_str();
            if status != "complete" {
                return Some(format!("{calls} calls: status {status}"));
            }
            (before == 0 || measured.allocations != before).then(|| {
                format!(
                    "{calls} calls: expected {before} allocations, observed {}",
                    measured.allocations
                )
            })
        })
        .collect();
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
