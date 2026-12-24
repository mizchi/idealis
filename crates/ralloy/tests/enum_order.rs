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

/// Alloy answers this by the types of both arguments; ralloy picks a pred
/// or fun by its one argument only and refuses rather than guess.
#[test]
fn a_name_two_enums_order_is_refused_unless_a_join_picks_it() {
    let two = "enum A { A1, A2 } enum B { B1, B2 } ";
    for body in ["check { lt[B1, B2] }", "check { A2 in larger[A1, A2] }"] {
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

/// The order's 14 preds and funs are not the model's: at most 31 enums
/// fit in 62 signatures.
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

fn status_with(source: &str, modules: &[(&str, &str)]) -> Status {
    let modules = modules
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    Model::parse_with_modules(source, &modules)
        .unwrap()
        .analyze(0, 2_000_000)
        .unwrap()
        .status
}

/// A member named as one of the order's names stays the member; the order
/// still relates it (review of #363).
#[test]
fn members_named_like_the_order_s_names_are_members() {
    assert_eq!(
        status(
            "enum E { first, second } check { E.next = second and first.next = second } for 0 Int"
        ),
        Status::NoCounterexample
    );
}

/// With two enums, names both orders declare can still be bound locally.
#[test]
fn local_names_like_two_orders_names_stay_local() {
    let two = "enum A { A1, A2 } enum B { B1, B2 } ";
    assert_eq!(
        status(&format!(
            "{two}run {{ some next: A | some next }} for 0 Int"
        )),
        Status::Instance
    );
    assert_eq!(
        status(&format!(
            "{two}pred p[max: A] {{ some max }} run {{ some a: A | p[a] }} for 0 Int"
        )),
        Status::Instance
    );
    // A use outside the binding is still the union of both orders.
    assert_eq!(
        status(&format!(
            "{two}check {{ (some next: A | some next) and A1.next = A2 and B1.next = B2 }} for 0 Int"
        )),
        Status::NoCounterexample
    );
}

/// A field of a module opened into the shared namespace is one of the
/// names an enum's order sits beside.
#[test]
fn a_shared_module_s_field_sits_beside_the_order() {
    let m = "module m\nsig Node { next: set Node }";
    assert_eq!(
        status_with(
            "open m\nenum E { E1, E2 }\nrun { some Node.next } for 2 Node, 0 Int",
            &[("m", m)]
        ),
        Status::Instance
    );
    assert_eq!(
        status_with(
            "open m\nenum E { E1, E2 }\ncheck { E1.next = E2 and no Node.next } for 2 Node, 0 Int",
            &[("m", m)]
        ),
        Status::Counterexample
    );
}

/// Two enums of one name are a duplicate signature, not a panic.
#[test]
fn an_enum_declared_twice_is_an_error() {
    let message = refusal("enum E { A } enum E { B } run {}");
    assert!(message.contains("duplicate signature E"), "{message}");
}

/// `next[E1]` and `E1.next` name the same union when the model declares a
/// fun `next` of its own.
#[test]
fn a_fun_of_the_model_unites_with_the_order_in_a_box_join() {
    assert_eq!(
        status(
            "enum E { E1, E2 } sig S {} fun next: S -> S { none -> none }
             check { next[E1] = E1.next and E1.next = E2 } for 0 Int"
        ),
        Status::NoCounterexample
    );
}

/// `this/next` selects the model's field alone.
#[test]
fn a_qualified_name_is_not_united() {
    assert_eq!(
        status("enum E { E1, E2 } sig S { next: lone S } check { some this/next } for 2 S, 0 Int"),
        Status::Counterexample
    );
    assert_eq!(
        status("enum E { E1, E2 } sig S { next: lone S } check { E1.next = E2 } for 2 S, 0 Int"),
        Status::NoCounterexample
    );
}

/// Funs unite only where their declared domains are disjoint signatures,
/// each restricted to its own: then a join picks the one Alloy picks.
#[test]
fn funs_unite_only_over_disjoint_declared_domains() {
    let p = "module p[T]\nfun f: T -> T { univ -> T }";
    let q = "module q[T]\nfun f: T -> T { T -> T }";
    // Over A and B: `a.f` is p's `f` restricted to A.
    assert_eq!(
        status_with(
            "open p[A] as pa\nopen p[B] as pb\nsig A {} sig B {}
             check { all a: A | a.f = A } for 2 but 0 Int",
            &[("p", p)]
        ),
        Status::NoCounterexample
    );
    // Over the same signature Alloy cannot pick; ralloy refuses.
    let message = refusal_with(
        "open p[A] as pa\nopen q[A] as qa\nsig A {}\nrun { some f } for 2",
        &[("p", p), ("q", q)],
    );
    assert!(message.contains("several opened modules"), "{message}");
    // A domain that is not a signature is refused too.
    let u = "module u[T]\nfun f: univ -> T { univ -> T }";
    let message = refusal_with(
        "open u[A] as ua\nopen u[B] as ub\nsig A {} sig B {}\nrun { some f } for 2",
        &[("u", u)],
    );
    assert!(message.contains("several opened modules"), "{message}");
}

fn refusal_with(source: &str, modules: &[(&str, &str)]) -> String {
    let modules = modules
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    match Model::parse_with_modules(source, &modules) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => error.to_string(),
    }
}

/// Outside a join nothing picks among `next`s by type; Alloy refuses the
/// name as ambiguous (#398).
#[test]
fn a_name_of_the_order_and_a_field_is_refused_outside_a_join() {
    for source in [
        "enum Color { R, G } sig Node { next: lone Node } run { no next and some Node } for 3",
        "enum A { A1, A2 } enum B { B1, B2 } check { next in A -> A } for 2",
        "enum A { A1, A2 } enum B { B1, B2 } check { #next = 2 } for 2",
        "enum A { A1, A2 } enum B { B1, B2 } run { some prev } for 2",
        "enum A { A1, A2 } enum B { B1, B2 } run { some ^next } for 2",
    ] {
        let message = refusal(source);
        assert!(message.contains("ambiguous outside a join"), "{message}");
    }
}

/// A command's label is the model's name, not the order's (#397).
#[test]
fn a_command_named_like_the_order_keeps_its_name() {
    let labels = |source: &str| -> Vec<String> {
        Model::parse(source)
            .unwrap()
            .commands()
            .iter()
            .map(|command| command.label.clone())
            .collect()
    };
    assert_eq!(
        labels("enum A { A1, A2 } run first { some A } for 2 check last { some A } for 2"),
        ["first", "last"].map(str::to_owned).to_vec()
    );
    assert_eq!(
        labels("enum A { A1, A2 } min: run { some A } for 2"),
        ["min"].map(str::to_owned).to_vec()
    );
}

/// Through a transpose or closure, a join still picks by type.
#[test]
fn a_join_through_a_closure_picks_the_order_by_type() {
    assert_eq!(
        status(
            "enum A { A1, A2, A3 } enum B { B1, B2 }
             check { A3.*(~next) = A } for 0 Int"
        ),
        Status::NoCounterexample
    );
}

/// Where the other side of a comparison or set operation, or a parameter,
/// has a type, it picks the order of that type, as Alloy does (hotel1,
/// ringElection1 of the upstream models).
#[test]
fn the_type_of_the_other_side_picks_the_order() {
    let two = "enum A { A1, A2, A3 } enum B { B1, B2 } sig S { f: A } ";
    for body in [
        "check { first = A1 }",
        "check { first in B and B1 = first }",
        "check { A - last = A1 + A2 }",
        "check { last & B = B2 }",
        "pred head[a: A] { no a.prev } check { head[first] }",
        "check { all a: A - last | a.next in A }",
        "check { f.first = f.A1 }",
        "check { nexts[A1] = A2 + A3 and A1.nexts = A2 + A3 }",
        "check { min[A2 + A3] = A2 and max[B] = B2 }",
    ] {
        assert_eq!(
            status(&format!("{two}{body} for 2 but 0 Int")),
            Status::NoCounterexample,
            "{body}"
        );
    }
    assert_eq!(
        status(&format!("{two}check {{ first = A2 }} for 2 but 0 Int")),
        Status::Counterexample
    );
}

/// A side with no type, or a type both orders share, picks nothing.
#[test]
fn a_side_without_a_type_of_one_order_is_refused() {
    let two = "enum A { A1, A2 } enum B { B1, B2 } ";
    for body in [
        "check { some first }",
        "check { first = last }",
        "check { first in univ }",
    ] {
        let message = refusal(&format!("{two}{body} for 0 Int"));
        assert!(
            message.contains("several opened modules"),
            "{body}: {message}"
        );
    }
}
