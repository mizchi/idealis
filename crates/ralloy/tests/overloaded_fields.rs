//! Fields of one name in several signatures (hotel1, hotel2 of the
//! upstream models). Alloy picks the field by the type of the expression
//! it joins; the upstream group replays the answers against Alloy.
use ralloy::{Model, Status};

const MODEL: &str = "sig K {}
sig R { keys: set K } { some keys }
sig G { keys: K -> K }
";

fn status(body: &str) -> Status {
    Model::parse(&format!("{MODEL}{body}"))
        .unwrap()
        .analyze(0, 2_000_000)
        .unwrap()
        .status
}

#[test]
fn the_joined_type_picks_the_field() {
    for body in [
        "check { all r: R | some r.keys } for 3",
        "check { all g: G | g.keys in K -> K } for 3",
        "check { R.keys in K and G.keys in K -> K } for 3",
        "check { R <: keys in R -> K } for 3",
    ] {
        assert_eq!(status(body), Status::NoCounterexample, "{body}");
    }
    assert_eq!(
        status("check { all g: G | some g.keys } for 3"),
        Status::Counterexample
    );
}

#[test]
fn a_field_without_a_joined_type_is_refused() {
    for body in ["run { some keys } for 3", "run { #keys > 1 } for 3"] {
        let message = match Model::parse(&format!("{MODEL}{body}")) {
            Ok(_) => panic!("accepted: {body}"),
            Err(error) => error.to_string(),
        };
        assert!(message.contains("keys"), "{body}: {message}");
    }
}

/// The last column of a join through a field of several columns is the
/// type that picks (`x.(i.qi).iids` in com).
#[test]
fn a_join_through_a_wider_field_picks_by_its_last_column() {
    assert_eq!(
        status(
            "sig H { q: K -> R } check { all h: H, k: K | some k.(h.q).keys or no k.(h.q) } for 3"
        ),
        Status::NoCounterexample
    );
}

/// A field on the left of a join is picked by the type on its right, and
/// a closure or transpose of one by the type it joins (hotel3, chord).
#[test]
fn a_closure_a_transpose_and_a_field_on_the_left_pick_by_type() {
    let parse = |source: &str| {
        Model::parse(source)
            .unwrap()
            .analyze(0, 2_000_000)
            .unwrap()
            .status
    };
    for source in [
        "sig K {} sig T {} sig R { keys: set K } sig G { keys: K -> T }
         check { all t: T | keys.t in G -> K } for 3",
        "sig N { next: N } sig D { next: lone D }
         check { all n: N, d: D | n.*next in N and n.^next in N and d.~next in D } for 3",
    ] {
        assert_eq!(parse(source), Status::NoCounterexample, "{source}");
    }
}
