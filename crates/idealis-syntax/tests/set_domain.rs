//! A set expression as a behavior parameter's domain (#321):
//! `behavior step(d: -k..k)`. The parameter's sort is the element sort of
//! the set, and the checked behavior is the one with the whole sort and the
//! guard `d in -k..k` as its last condition, plus the domain itself.

const BASE: &str = "model Domain {
  enum Status = Draft | Open | Closed
  entity Job
  rel k: one Nat
  rel link: Status -> set Status
  var u: one Int
  var status: one Status
  var queue: set Job
  init { u = 0, status = Draft, queue = Job }
  fact { k = 1 }
  DECLARATIONS
  scope Job = 2, Int = -1..3
}\n";

fn model(declarations: &str) -> String {
    BASE.replace("DECLARATIONS", declarations)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

/// The checked model without the domains is the guard form.
fn same_as_guard(with_domain: &str, guarded: &str) {
    let mut parsed = parse(&model(with_domain));
    for action in &mut parsed.actions {
        assert!(!action.domains.is_empty(), "{}: no domain", action.name);
        action.domains.clear();
    }
    assert_eq!(
        format!("{parsed:?}"),
        format!("{:?}", parse(&model(guarded)))
    );
}

#[test]
fn a_domain_is_the_whole_sort_and_a_last_guard() {
    same_as_guard(
        "behavior step(d: -k..k) { update { u = u + d } }
behavior create(s: Open + Closed) { guard { status = Draft } update { status = s } }",
        "behavior step(d: Int) { guard { d in -k..k } update { u = u + d } }
behavior create(s: Status) { guard { status = Draft, s in Open + Closed } update { status = s } }",
    );
}

#[test]
fn the_sort_is_the_element_sort_of_the_set() {
    let parsed = parse(&model(
        "behavior a(d: -k..k) { update { u = d } }
behavior b(n: 0..k) { update { u = n } }
behavior c(s: Open + Closed) { update { status = s } }
behavior d(j: queue) { update { queue = queue - j } }
behavior e(s: Draft) { update { status = s } }",
    ));
    let sorts: Vec<(&str, &str)> = parsed
        .actions
        .iter()
        .map(|action| (action.params[0].0.as_str(), action.params[0].1.as_str()))
        .collect();
    assert_eq!(
        sorts,
        [
            ("d", "Int"),
            ("n", "Nat"),
            ("s", "Status"),
            ("j", "Job"),
            ("s", "Status")
        ]
    );
    // A plain sort name stays a sort; a relation or a member is a set.
    let plain = parse(&model("behavior f(s: Status) { update { status = s } }"));
    assert!(plain.actions[0].domains.is_empty());
    let named = parse(&model(
        "behavior f(j: queue) { update { queue = queue - j } }",
    ));
    assert_eq!(
        named.actions[0].domains.get("j"),
        Some(&idealis_syntax::Expr::Name("queue".into()))
    );
}

#[test]
fn a_domain_reads_the_parameters_before_it() {
    same_as_guard(
        "behavior hop(from: status, to: from.link) { update { status = to } }",
        "behavior hop(from: Status, to: Status) { guard { from in status, to in from.link } update { status = to } }",
    );
    assert!(
        error("behavior hop(to: from.link, from: status) { update { status = to } }")
            .contains("the domain of to reads from, a later parameter of hop"),
    );
    assert!(
        error("behavior f(d: 0..d) { update { u = d } }")
            .contains("the domain of d reads d itself"),
    );
    // A bare name is a later parameter before it is a sort.
    assert!(
        error("behavior take(j: k2, k2: queue) { update { queue = queue - j } }")
            .contains("the domain of j reads k2, a later parameter of take"),
    );
}

#[test]
fn a_nullary_derivation_is_a_domain() {
    same_as_guard(
        "derive pending = queue
behavior take(j: pending) { update { queue = queue - j } }",
        "derive pending = queue
behavior take(j: Job) { guard { j in pending } update { queue = queue - j } }",
    );
}

#[test]
fn a_hand_written_guard_equal_to_the_domain_is_kept_once() {
    let parsed = parse(&model(
        "behavior step(d: -k..k) { guard { d in -k..k } update { u = d } }",
    ));
    assert_eq!(parsed.actions[0].guards.len(), 1);
}

#[test]
fn a_domain_of_no_known_sort_or_of_pairs_is_an_error() {
    assert!(
        error("behavior f(s: none) { update { status = s } }")
            .contains("the domain of s has no known sort"),
    );
    assert!(
        error("behavior f(s: link) { update { status = Draft } }")
            .contains("the domain of s is a binary relation"),
    );
}

#[test]
fn an_integer_domain_needs_the_integer_scope() {
    let source = "model NoScope {
  var u: one Int
  init { u = 0 }
  behavior step(d: 0..2) { update { u = d } }
}\n";
    let Err(diagnostic) = idealis_syntax::parse_diagnostic(source) else {
        panic!(
            "accepted:
{source}"
        )
    };
    let message = diagnostic.error.message;
    assert!(message.contains("scope Int"), "{message}");
}

#[test]
fn only_behavior_parameters_take_a_domain() {
    let message = error(
        "behavior tick() { update { u = u } }
eventually Done(j: queue) { no queue }",
    );
    assert!(message.contains("needs an atom sort"), "{message}");
    let message = error(
        "behavior tick() { update { u = u } }
eventually Done(j: Open + Closed) { no queue }",
    );
    assert!(
        message.contains("needs a type, not a set expression: write j: Open"),
        "{message}"
    );
    let message = error(
        "behavior tick() { update { u = u } }
eventually Done(j: Open k: Open) { no queue }",
    );
    assert!(message.contains("expected )"), "{message}");
}

#[test]
fn a_field_label_in_a_domain_is_no_parameter_read() {
    let source = |behavior: &str| {
        format!(
            "model Field {{
  enum Status = Draft | Open
  data Slot = {{ value: Status }}
  var r: one Slot
  var status: one Status
  init {{ r = Slot {{ value: Open }}, status = Draft }}
  {behavior}
}}\n"
        )
    };
    for (with_domain, guarded) in [
        (
            "behavior f(v: r.value) { update { status = v } }",
            "behavior f(v: Status) { guard { v in r.value } update { status = v } }",
        ),
        (
            "behavior f(value: r.value) { update { status = value } }",
            "behavior f(value: Status) { guard { value in r.value } update { status = value } }",
        ),
    ] {
        let mut parsed = parse(&source(with_domain));
        parsed.actions[0].domains.clear();
        assert_eq!(
            format!("{parsed:?}"),
            format!("{:?}", parse(&source(guarded))),
            "{with_domain}"
        );
    }
}
