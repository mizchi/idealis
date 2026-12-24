//! The box join of a compound expression (hotel3, chord of the upstream
//! models): `e[x]` is `x.e`, and the dot binds tighter than the box, so
//! `a.e[x]` is `x.(a.e)`.
use ralloy::{Model, Status};

fn status(body: &str) -> Status {
    Model::parse(&format!(
        "sig B {{}} sig C {{}} sig A {{ f: B -> C }} check {{ {body} }} for 3"
    ))
    .unwrap()
    .analyze(0, 2_000_000)
    .unwrap()
    .status
}

#[test]
fn a_compound_expression_is_box_joined_like_a_name() {
    for body in [
        "all a: A, b: B | (a.f)[b] = b.(a.f)",
        "all a: A, b: B | a.(f + f)[b] = b.(a.f)",
        "all a: A, b: B | (f + f)[a, b] = b.(a.f)",
        "all a: A, b: B | (f + f)[a][b] = b.(a.f)",
    ] {
        assert_eq!(status(body), Status::NoCounterexample, "{body}");
    }
    assert_eq!(
        status("all a: A, b: B | a.(f + f)[b] = a.(b.f)"),
        Status::Counterexample
    );
}

/// In a signature fact, `f[x]` of the signature's own field is
/// `(this.f)[x]`, as `f` alone is `this.f` (hotel3).
#[test]
fn a_box_join_of_a_field_in_its_signature_fact_starts_from_this() {
    let model = "sig B {} sig C {} sig A { f: B -> C } { all b: B | lone f[b] }
                 check { all a: A, b: B | lone b.(a.f) } for 3";
    assert_eq!(
        Model::parse(model)
            .unwrap()
            .analyze(0, 2_000_000)
            .unwrap()
            .status,
        Status::NoCounterexample
    );
}
