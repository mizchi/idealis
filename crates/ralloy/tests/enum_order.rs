//! An enum's members in declaration order (#208). Alloy opens
//! `util/ordering` over each enum; the answers are replayed against Alloy in
//! the `enums` oracle group. These tests pin what ralloy does where Alloy
//! picks among names by type.
use ralloy::{Model, Status};

fn status(source: &str) -> Status {
    Model::parse(source)
        .unwrap()
        .analyze(0, 2_000_000)
        .unwrap()
        .status
}

fn refusal(source: &str) -> String {
    match Model::parse(source) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => error.to_string(),
    }
}

/// Alloy answers these by the type of `A1` and the arguments; ralloy cannot
/// tell the two orders apart there and refuses rather than guess.
#[test]
fn a_name_two_enums_order_is_refused_unless_a_join_picks_it() {
    let two = "enum A { A1, A2 } enum B { B1, B2 } ";
    for body in [
        "check { first = A1 }",
        "check { nexts[A1] = A2 }",
        "check { lt[B1, B2] }",
    ] {
        let message = refusal(&format!("{two}{body} for 0 Int"));
        assert!(
            message.contains("declared by several opened modules"),
            "{message}"
        );
    }
    // `next` relates each enum's own atoms, so the union of both joins the same.
    assert_eq!(
        status(&format!(
            "{two}check {{ A1.next = A2 and B1.next = B2 }} for 0 Int"
        )),
        Status::NoCounterexample
    );
}

/// The order is opened under a name no model can write, as Alloy's
/// `open$N`.
#[test]
fn the_order_is_not_a_module_a_model_can_name() {
    assert!(
        Model::parse("enum Color { Red, Green } check { Color/first = Red } for 0 Int").is_err()
    );
}

#[test]
fn local_names_like_the_order_s_stay_local() {
    assert_eq!(
        status("enum E { E1, E2 } sig S {} run { some next: S | some next } for 2 S, 0 Int"),
        Status::Instance
    );
    assert_eq!(
        status(
            "enum E { E1, E2 } sig S {}
             pred p[max: S] { some max }
             run { some s: S | p[s] } for 2 S, 0 Int"
        ),
        Status::Instance
    );
}

/// The order's 14 preds and funs are not the model's: at most 8 enums fit
/// in 16 signatures.
#[test]
fn the_order_does_not_count_against_the_declaration_limit() {
    let preds: Vec<String> = (0..128)
        .map(|i| format!("pred p{i} {{ some A }}"))
        .collect();
    let source = format!(
        "enum E {{ E1, E2 }} enum F {{ F1, F2 }} sig A {{}}\n{}\nrun {{ p0 and E1.next = E2 }} for 2 A, 0 Int",
        preds.join("\n")
    );
    assert_eq!(status(&source), Status::Instance);
}

#[test]
fn the_outline_shows_only_the_order_the_model_reaches() {
    let names = |source: &str| -> Vec<String> {
        Model::read_outline(source, &Default::default())
            .unwrap()
            .predicates
            .into_iter()
            .map(|predicate| predicate.name)
            .collect()
    };
    assert_eq!(
        names("enum Color { Red, Green } run {}"),
        Vec::<String>::new()
    );
    assert_eq!(
        names("enum Color { Red, Green } pred later[c: Color] { lt[first, c] } run {}"),
        [
            "Color$ordering/first",
            "Color$ordering/lt",
            "Color$ordering/next",
            "Color$ordering/prevs",
            "later"
        ]
        .map(str::to_owned)
        .to_vec()
    );
}
