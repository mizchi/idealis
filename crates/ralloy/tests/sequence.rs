//! Temporal sequence `a ; b` and step-scope ranges (#204). Alloy's answers
//! are replayed in the `sequence` oracle group; these tests pin what ralloy
//! refuses, as Alloy does or where it would need what ralloy lacks.
use ralloy::{ErrorKind, Model, Status};

fn refusal(source: &str) -> (ErrorKind, String) {
    match Model::parse(source) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => (error.kind, error.message),
    }
}

/// Alloy rejects these step ranges (`CommandScope`, `Alloy.cup`).
#[test]
fn step_ranges_alloy_rejects_are_errors() {
    for scope in ["5..3 steps", "0..3 steps", "2.. steps"] {
        let (kind, message) = refusal(&format!("var sig X {{}} run {{}} for 2 but {scope}"));
        assert_eq!(kind, ErrorKind::Scope, "{scope}: {message}");
    }
}

/// `1.. steps` needs complete model checking; `exactly L..N` and an
/// increment are refused rather than read one way; a range on a signature or
/// the bitwidth is not a trace length.
#[test]
fn other_ranges_are_unsupported() {
    for scope in [
        "1.. steps",
        "exactly 1..3 steps",
        "1..3:1 steps",
        "1..2 X",
        "1..2 Int",
    ] {
        let (kind, message) = refusal(&format!("var sig X {{}} run {{}} for 2 but {scope}"));
        assert_eq!(kind, ErrorKind::Unsupported, "{scope}: {message}");
    }
}

/// The trace has the largest length in the range (any shorter lasso is one
/// of that length unrolled), and `exactly N` has N states.
#[test]
fn a_range_or_exact_steps_set_the_trace_length() {
    for (scope, steps) in [("2..5 steps", 5), ("exactly 3 steps", 3), ("3..3 steps", 3)] {
        let model = Model::parse(&format!(
            "var sig X {{}} run {{ always no X }} for 2 but {scope}"
        ))
        .unwrap();
        assert_eq!(model.commands()[0].scope.steps, Some(steps), "{scope}");
        let analysis = model.analyze(0, 2_000_000).unwrap();
        assert_eq!(analysis.status, Status::Instance, "{scope}");
        assert_eq!(analysis.instance.unwrap().trace.len(), steps, "{scope}");
    }
    let (kind, _) = refusal("var sig X {} run {} for 2 but 2..33 steps");
    assert_eq!(kind, ErrorKind::Resource);
}

/// A comprehension's bar body ends before `;` and Alloy expects `}` there.
#[test]
fn a_comprehension_body_does_not_take_a_sequence() {
    let (kind, message) = refusal(
        "var sig X {} var sig Y {} run { some { x: X | x in Y ; no X } } for 2 but 3 steps",
    );
    assert_eq!(kind, ErrorKind::Syntax, "{message}");
}

/// A long chain is refused by the height bound, not by the stack.
#[test]
fn a_long_sequence_is_refused_by_the_height_bound() {
    let chain = vec!["no X"; 10_000].join(" ; ");
    let (kind, message) = refusal(&format!(
        "var sig X {{}} run {{ {chain} }} for 2 but 3 steps"
    ));
    assert_eq!(kind, ErrorKind::Resource, "{message}");
    // Within the bound the chain is accepted.
    let chain = vec!["no X"; 20].join(" ; ");
    let model = Model::parse(&format!(
        "var sig X {{}} run {{ {chain} }} for 2 but 3 steps"
    ))
    .unwrap();
    assert_eq!(
        model.analyze(0, 2_000_000).unwrap().status,
        Status::Instance
    );
}
