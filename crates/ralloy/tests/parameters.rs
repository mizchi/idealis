use ralloy::{ErrorKind, Model, Status};

#[test]
fn preds_and_funs_take_set_lone_and_some_parameters_in_calls() {
    let model = Model::parse(
        "sig S { next: lone S }
         fun tops[es: set S]: set S { es - es.next }
         pred nonempty[x: some S] { some x }
         pred maybe[x: lone S] { lone x }
         check { all a, b: S | tops[a + b] in a + b } for 3 but 0 Int
         run { some a, b: S | a != b and nonempty[a + b] and maybe[none] } for 2 but 0 Int",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn running_a_pred_with_a_set_parameter_is_unsupported() {
    // `run P` quantifies P's parameters; a set parameter would quantify
    // over sets, which is higher order.
    let error = Model::parse("sig S {}\npred P[x: set S] { some x }\nrun P")
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}

#[test]
fn private_declarations_are_read_as_ordinary_ones() {
    let model = Model::parse(
        "private sig S { private f: lone S }
         private pred p[s: S] { some s.f }
         private fun g: set S { S }
         run { some s: S | p[s] and s in g } for 2 but 0 Int",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn let_binds_names_in_formulas_and_expressions() {
    let model = Model::parse(
        "sig S { next: lone S }
         check { let n = next | all s: S | s.n = s.next } for 3 but 0 Int
         check { let n = next, m = ~n | m = ~next } for 3 but 0 Int
         check { all s: S | let t = s.next { t = s.next } } for 3 but 0 Int
         run { some s: S | let t = s.next | some t and t != s } for 2 but 0 Int
         -- an inner binder of the same name shadows the let
         check { let x = S | all x: S | one x } for 3 but 0 Int",
    )
    .unwrap();
    for (index, expected) in [
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::Instance,
        Status::NoCounterexample,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            model.analyze(index, 5_000_000).unwrap().status,
            expected,
            "{index}"
        );
    }
}
