//! Shrink an input struct with the host's own candidates, as a hand-written loop would do.
use idealis_connect::oracle::shrink_input;
use roracle::{Case, FailureSignature, Observation, OracleGroup};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
struct Input {
    numbers: Vec<u64>,
    text: String,
}

/// Cut half of each field, then smaller parts.
fn smaller(input: &Input) -> Vec<Input> {
    let mut all = vec![];
    let mut size = input.numbers.len().max(input.text.len()).div_ceil(2);
    while size > 0 {
        for at in (0..input.numbers.len()).step_by(size) {
            let mut next = input.clone();
            next.numbers.drain(at..(at + size).min(input.numbers.len()));
            all.push(next);
        }
        for at in (0..input.text.len()).step_by(size) {
            let mut next = input.clone();
            next.text.drain(at..(at + size).min(input.text.len()));
            all.push(next);
        }
        size = if size == 1 { 0 } else { size.div_ceil(2) };
    }
    all
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut group = OracleGroup::new("total");
    group
        .reference("sum", |input: &Input| {
            Observation::value(input.numbers.iter().sum::<u64>() + input.text.len() as u64)
        })
        .test_function("port", |input| {
            // Forgets numbers above 100.
            let kept = input.numbers.iter().filter(|number| **number <= 100);
            Observation::value(kept.sum::<u64>() + input.text.len() as u64)
        });
    let original = Case {
        id: "found".into(),
        input: Input {
            numbers: vec![4, 250, 7, 9],
            text: "abc".into(),
        },
    };
    let report = group.check_stream([original.clone()], Default::default())?;
    let signature = FailureSignature::of(&report.failures().next().expect("a failure"))?;
    let shrunk = shrink_input(&mut group, signature, original, None, smaller, 1000)?;
    let fixture = shrunk.counterexample;
    assert_eq!(fixture.case.input.numbers, [250]);
    assert!(fixture.case.input.text.is_empty());
    println!("{}", serde_json::to_string_pretty(&fixture)?);
    Ok(())
}
