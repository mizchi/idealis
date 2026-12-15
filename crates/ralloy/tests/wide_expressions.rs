// A chain of one associative operator is as long as the model needs: a
// disjunction of 2000 steps is answered like a disjunction of two
// (issue #303). Only the height of the parsed tree is bounded, since every
// pass recurses on it.
use ralloy::{ErrorKind, Model, Status};

const WIDE: usize = 2000;

fn chain(operator: &str, operands: &[&str]) -> String {
    operands.join(&format!(" {operator} "))
}

fn wide(operand: &str, last: &str) -> Vec<String> {
    let mut operands = vec![operand.to_owned(); WIDE - 1];
    operands.push(last.to_owned());
    operands
}

/// On a stack the size of a Wasm module's default.
fn small_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap()
}

fn source(body: &str) -> String {
    format!("sig A {{}} check {{ {body} }} for exactly 1 A, 0 Int")
}

/// The status from the enumerator and from SAT.
fn check(body: &str) -> [Status; 2] {
    let source = source(body);
    small_stack(move || {
        let model = Model::parse(&source).unwrap();
        [false, true].map(|use_sat| {
            model
                .analyze_backend(0, 2_000_000, use_sat)
                .unwrap()
                .unwrap()
                .status
        })
    })
}

/// The resource error from parsing or analysing, if any.
fn refusal(body: &str) -> Option<String> {
    let source = source(body);
    small_stack(move || {
        let error = match Model::parse(&source) {
            Ok(model) => model.analyze(0, 2_000_000).err()?,
            Err(error) => error,
        };
        assert_eq!(error.kind, ErrorKind::Resource, "{}", error.message);
        Some(error.message)
    })
}

#[test]
fn a_wide_disjunction_is_answered_by_both_backends() {
    let operands = wide("no A", "some A");
    let operands: Vec<&str> = operands.iter().map(String::as_str).collect();
    let held = chain("or", &operands);
    assert_eq!(check(&held), [Status::NoCounterexample; 2]);
    let refuted = chain("or", &vec!["no A"; WIDE]);
    assert_eq!(check(&refuted), [Status::Counterexample; 2]);
}

#[test]
fn a_wide_conjunction_is_answered_by_both_backends() {
    let held = chain("and", &vec!["some A"; WIDE]);
    assert_eq!(check(&held), [Status::NoCounterexample; 2]);
    let operands = wide("some A", "no A");
    let operands: Vec<&str> = operands.iter().map(String::as_str).collect();
    assert_eq!(check(&chain("&&", &operands)), [Status::Counterexample; 2]);
}

#[test]
fn wide_unions_and_intersections_keep_their_value() {
    let union = chain("+", &vec!["A"; WIDE]);
    assert_eq!(
        check(&format!("{union} = A")),
        [Status::NoCounterexample; 2]
    );
    let mut operands = vec!["A"; WIDE];
    operands.push("none");
    let intersection = chain("&", &operands);
    assert_eq!(
        check(&format!("{intersection} = A")),
        [Status::Counterexample; 2]
    );
}

#[test]
fn a_mixed_chain_keeps_precedence() {
    // `or` binds loosest: one true disjunct of conjunctions holds.
    let mut operands = vec!["no A and some A"; WIDE];
    operands.push("some A and some A");
    assert_eq!(
        check(&chain("or", &operands)),
        [Status::NoCounterexample; 2]
    );
}

#[test]
fn a_chain_of_a_non_associative_operator_is_bounded_by_its_height() {
    let difference = |operands: usize| format!("{} = none", chain("-", &vec!["A"; operands]));
    assert_eq!(check(&difference(40)), [Status::NoCounterexample; 2]);
    // Type checking refuses a tree higher than 64, as before #303. Up to the
    // parser's bound, the passes that run first stay within the stack.
    assert_eq!(
        refusal(&difference(127)).as_deref(),
        Some("type checking limit")
    );
    assert_eq!(
        refusal(&difference(128)).as_deref(),
        Some("expression height exceeds 128")
    );
    // Near the 100000-token bound of a source, the parser stops the chain
    // before the tree grows that high.
    for operands in [WIDE, 49_000] {
        assert_eq!(
            refusal(&difference(operands)).as_deref(),
            Some("expression height exceeds 128")
        );
    }
}
