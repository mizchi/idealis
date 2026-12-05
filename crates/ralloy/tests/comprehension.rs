//! Set comprehensions `{x: A | f}` and `{x: A, y: B | f}`: the tuples of
//! the declared domains for which the formula holds.
use ralloy::{ErrorKind, Model, Status};

/// Both backends give `status` for command `index`.
fn both(source: &str, index: usize, status: Status) {
    let model = Model::parse(source).unwrap();
    for use_sat in [false, true] {
        let result = model
            .analyze_backend(index, 20_000_000, use_sat)
            .unwrap()
            .unwrap_or_else(|| panic!("command {index}: no answer from SAT {use_sat}"));
        assert_eq!(result.status, status, "command {index}, SAT {use_sat}");
    }
}

const GRAPH: &str = "
sig A { r: set A }
fun sources: set A { {a: A | some a.r} }
check { sources = r.A } for 3 but 0 Int
check { {a, b: A | b in a.r} = r } for 3 but 0 Int
check { {a: A | no a.r} = A } for 3 but 0 Int
check { {disj a, b: A | b in a.r} = r - iden } for 3 but 0 Int
run { some {a: A | a in a.r} and no {a: A | a not in a.r} } for 3 but 0 Int
check { all x: A | x.{a, b: A | b in a.r} = x.r } for 3 but 0 Int
";

#[test]
fn a_comprehension_is_the_set_of_tuples_that_satisfy_it() {
    both(GRAPH, 0, Status::NoCounterexample);
    both(GRAPH, 1, Status::NoCounterexample);
    both(GRAPH, 2, Status::Counterexample);
    both(GRAPH, 3, Status::NoCounterexample);
    both(GRAPH, 4, Status::Instance);
    both(GRAPH, 5, Status::NoCounterexample);
}

#[test]
fn a_comprehension_needs_unary_domains_and_a_formula() {
    for source in [
        "sig A { r: set A } run { some {a: A -> A | some a} } for 2",
        "sig A { r: set A } run { some {a: A | a.r} } for 2",
    ] {
        let error = Model::parse(source).err().unwrap();
        assert!(
            matches!(error.kind, ErrorKind::Type | ErrorKind::Unsupported),
            "{source}: {:?} {}",
            error.kind,
            error.message
        );
    }
}
