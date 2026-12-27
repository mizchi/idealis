//! Time a kernel inside the implementation and compare it with an allowed rounding error.
use roracle::{
    CheckedOutput, Comparator, FloatTolerance, Measured, MeasuredConfig, Observation, OracleGroup,
};
use std::hint::black_box;
use std::time::Instant;

fn repeat(input: &[f64], iterations: u32, kernel: impl Fn(&[f64]) -> f64) -> Measured<f64> {
    let mut last = 0.0;
    let start = Instant::now();
    for _ in 0..iterations {
        last = black_box(kernel(black_box(input)));
    }
    Measured {
        observation: Observation::value(last),
        elapsed_ns: start.elapsed().as_nanos() as u64,
        iterations: iterations.into(),
        checked: CheckedOutput::Last,
    }
}

fn main() -> Result<(), roracle::Error> {
    let mut group = OracleGroup::new("float sum");
    group
        .case("tenths", vec![0.1; 1000])
        .compare_with(Comparator::float(FloatTolerance {
            relative: 1e-12,
            ..FloatTolerance::default()
        })?)
        .reference("product", |input: &Vec<f64>| {
            Observation::value(input[0] * input.len() as f64)
        })
        .measured_function("in order", |input, iterations| {
            repeat(input, iterations, |input| input.iter().sum())
        })
        .measured_function("by eight", |input, iterations| {
            repeat(input, iterations, |input| {
                let mut lanes = [0.0; 8];
                for chunk in input.chunks(8) {
                    lanes.iter_mut().zip(chunk).for_each(|(lane, x)| *lane += x);
                }
                lanes.iter().sum()
            })
        });
    let report = group.bench_measured(MeasuredConfig {
        baseline: "in order".into(),
        ..MeasuredConfig::default()
    })?;
    report.assert_matched();
    for target in &report.cases[0].measurements {
        println!(
            "{}: {} iterations, median {:.1} ns, speedup {:.2}",
            target.id,
            target.iterations,
            target.statistics.as_ref().map_or(0.0, |all| all.median_ns),
            target.speedup.unwrap_or(0.0)
        );
    }
    Ok(())
}
