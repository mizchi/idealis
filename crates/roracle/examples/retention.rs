//! Peak heap and time of a full check, a streamed check and a replay with large outputs.
//! Run with `cargo run --release --example retention`.
use roracle::{Case, Observation, OracleGroup, Retention, StreamConfig};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Peak;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Peak {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Peak = Peak;

const CASES: usize = 200;
const BYTES: usize = 1 << 20;

fn measure<R>(name: &str, run: impl FnOnce() -> R) -> R {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let start = Instant::now();
    let result = run();
    let elapsed = start.elapsed();
    let peak = (PEAK.load(Relaxed) - before) as f64 / BYTES as f64;
    println!(
        "{name}: peak +{peak:.1} MiB, {:.1} ms",
        elapsed.as_secs_f64() * 1e3
    );
    result
}

fn group<'a>() -> OracleGroup<'a, Vec<u8>, Vec<u8>> {
    let mut group = OracleGroup::new("retention");
    group
        .reference("oracle", |input: &Vec<u8>| {
            Observation::value(input.clone())
        })
        .test_function("target", |input| Observation::value(input.clone()));
    group
}

fn main() -> Result<(), roracle::Error> {
    let input = |index: usize| vec![index as u8; BYTES];
    let mut full = group();
    for index in 0..CASES {
        full.case(index.to_string(), input(index));
    }
    let saved = measure("check", || full.check())?;
    measure("replay", || full.replay(&saved))?.assert_matched();
    let mut broken = saved;
    broken.status = roracle::Status::Mismatch;
    assert!(measure("replay, rejected record", || full.replay(&broken)).is_err());
    let cases = (0..CASES).map(|index| Case {
        id: index.to_string(),
        input: input(index),
    });
    let config = StreamConfig {
        retain: Retention::FIRST_FAILURE,
        stop_after_failed_cases: None,
    };
    measure("check_stream", || group().check_stream(cases, config))?.assert_matched();
    Ok(())
}
