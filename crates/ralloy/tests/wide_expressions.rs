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
    refusal_of(source(body))
}

/// The resource error from parsing a whole model or analysing its first
/// command with either backend, if any.
fn refusal_of(source: String) -> Option<String> {
    small_stack(move || {
        let error = match Model::parse(&source) {
            Ok(model) => [false, true]
                .into_iter()
                .find_map(|use_sat| model.analyze_backend(0, 2_000_000, use_sat).err())?,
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
    // The block, `=` and the chain: 62 operands are 64 levels.
    assert_eq!(check(&difference(62)), [Status::NoCounterexample; 2]);
    assert_eq!(
        refusal(&difference(63)).as_deref(),
        Some("expression height exceeds 64")
    );
    // Near the 100000-token bound of a source, the parser stops the chain
    // before the tree grows that high.
    for operands in [WIDE, 49_000] {
        assert_eq!(
            refusal(&difference(operands)).as_deref(),
            Some("expression height exceeds 64")
        );
    }
}

/// Every pass has one limit (issue #307): a tree the parser admits, type
/// checking and both backends answer on a 1 MiB stack; one it refuses is
/// refused for its height, whichever pass sees it.
#[test]
fn every_pass_has_the_same_height_limit() {
    for operands in 1..=70 {
        let body = format!("{} = none", chain("-", &vec!["A"; operands]));
        match refusal(&body) {
            None => assert!(operands <= 62, "{operands} operands answered"),
            Some(message) => {
                assert_eq!(message, "expression height exceeds 64", "{operands}");
                assert!(operands > 62, "{operands} operands refused");
            }
        }
    }
    // A prefix operator nests a call of the parser as well as a level of the
    // tree: the parser's own bound of 48 nested calls comes first.
    let nots = |count: usize| format!("{}some A", "not ".repeat(count));
    assert_eq!(check(&nots(40)), [Status::NoCounterexample; 2]);
    assert_eq!(
        refusal(&nots(70)).as_deref(),
        Some("expression nesting exceeds 48")
    );
}

/// `name[a, b, …]` of a relation is the box join `b.(a.name)`, one level per
/// argument, so the parser bounds the arguments of a call by the same height.
#[test]
fn a_box_join_of_many_arguments_is_bounded_by_its_height() {
    let arguments = |count: usize| vec!["A"; count].join(", ");
    assert_eq!(check("some iden[A]"), [Status::NoCounterexample; 2]);
    for body in [
        format!("some iden[{}]", arguments(WIDE)),
        format!("some A.iden[{}]", arguments(WIDE)),
        format!("let r = iden | some r[{}]", arguments(WIDE)),
    ] {
        assert_eq!(
            refusal(&body).as_deref(),
            Some("expression height exceeds 64"),
            "{}",
            &body[..24]
        );
    }
    // The arguments past a fun's parameters box-join its value.
    let fun = format!(
        "sig A {{}} fun f[a: A]: set A {{ a }} check {{ some f[{}] }} for exactly 1 A, 0 Int",
        arguments(WIDE)
    );
    assert_eq!(
        refusal_of(fun).as_deref(),
        Some("expression height exceeds 64")
    );
}

/// Each binding of a `let` sees the earlier ones, so substitution can build
/// a tree higher than any expression written in it.
#[test]
fn a_chain_of_let_bindings_is_bounded_by_its_height() {
    let bindings = |count: usize| {
        let mut bindings = vec!["a0 = A".to_owned()];
        bindings.extend((1..count).map(|index| format!("a{index} = a{} - A", index - 1)));
        format!("let {} | no a{}", bindings.join(", "), count - 1)
    };
    assert_eq!(check(&bindings(20)), [Status::NoCounterexample; 2]);
    for count in [200, WIDE] {
        assert_eq!(
            refusal(&bindings(count)).as_deref(),
            Some("expression height exceeds 64")
        );
    }
}

/// A binding used twice doubles the tree each time it is bound again: 60
/// bindings would substitute 2^60 nodes.
#[test]
fn a_let_that_doubles_its_tree_is_bounded_by_its_size() {
    let doubling = |count: usize| {
        let mut bindings = vec!["a0 = A".to_owned()];
        bindings.extend((1..count).map(|index| format!("a{index} = a{0} & a{0}", index - 1)));
        format!("let {} | some a{}", bindings.join(", "), count - 1)
    };
    assert_eq!(check(&doubling(8)), [Status::NoCounterexample; 2]);
    assert_eq!(
        refusal(&doubling(60)).as_deref(),
        Some("let substitution exceeds 1048576 nodes")
    );
}

/// Both backends expand a pred at each call, so a chain of calls is as deep
/// as the bodies along it together. Type checking meets the preds in name
/// order and checks each body once; a body checked before still counts as
/// deep at its call.
#[test]
fn a_chain_of_pred_calls_is_bounded_by_its_expanded_height() {
    let chain = |preds: usize| {
        let mut source = String::from("sig A {} pred p000 { some A }\n");
        for index in 1..preds {
            // `iff` nests to the left: the call sits 41 levels down.
            let body = format!("p{:03}{}", index - 1, " iff some A".repeat(39));
            source.push_str(&format!("pred p{index:03} {{ {body} }}\n"));
        }
        source.push_str(&format!(
            "check {{ p{:03} }} for exactly 1 A, 0 Int",
            preds - 1
        ));
        source
    };
    let source = chain(2);
    let answered = small_stack(move || {
        let model = Model::parse(&source).unwrap();
        [false, true].map(|use_sat| {
            model
                .analyze_backend(0, 2_000_000, use_sat)
                .unwrap()
                .unwrap()
                .status
        })
    });
    assert_eq!(answered, [Status::NoCounterexample; 2]);
    // 87 levels and more: refused before the backends run.
    for preds in [3, 4, 5, 100] {
        assert_eq!(
            refusal_of(chain(preds)).as_deref(),
            Some("expression height exceeds 64")
        );
    }
}
