//! `let` at the start of `guard` (issue #282): the checked model is the one
//! with each binding substituted where it is read, in the guard, the `when`
//! conditions and their include arguments, and the update.

const BASE: &str = "model GuardLet
enum Handler = A | B
enum Kind = Read | Decide
record Event { kind: Kind, handler: Handler }
sequence Trace = Event, max = 3
var trace: one Trace
var reads: set Handler
var decided: set Handler
var seen: set Handler
var ti: one Nat
init {
  trace = Trace[Event { kind: Read, handler: A }]
  no reads, no decided, no seen, ti = 1
}
behavior read(h: Handler) {
  guard { h not in reads }
  update { reads = reads + h }
}
behavior decide(h: Handler) {
  guard { all x: Handler | x in reads }
  update { decided = decided + h }
}
BEHAVIOR
scope Int = 0..3
";

fn model(behavior: &str) -> String {
    BASE.replace("BEHAVIOR", behavior)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(bound: &str, substituted: &str) {
    assert_eq!(
        format!("{:?}", parse(&model(bound))),
        format!("{:?}", parse(&model(substituted)))
    );
}

fn error(behavior: &str) -> String {
    let source = model(behavior);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

#[test]
fn a_guard_binding_is_substituted_in_the_guard_conditions_arguments_and_update() {
    same(
        "behavior t() {
  guard {
    let e = at(trace, ti - 1)
    let h = e.handler
    some e
    h not in seen
  }
  when { e.kind = Read } includes read(h)
  or when { e.kind = Decide } includes decide(e.handler)
  update {
    seen = seen + h
    ti = ti + 1
  }
}",
        "behavior t() {
  guard {
    some at(trace, ti - 1)
    at(trace, ti - 1).handler not in seen
  }
  when { at(trace, ti - 1).kind = Read } includes read(at(trace, ti - 1).handler)
  or when { at(trace, ti - 1).kind = Decide } includes decide(at(trace, ti - 1).handler)
  update {
    seen = seen + at(trace, ti - 1).handler
    ti = ti + 1
  }
}",
    );
}

#[test]
fn a_guard_binding_works_without_alternatives_and_with_an_update_binding() {
    same(
        "behavior t(h: Handler) {
  guard {
    let fresh = Handler - seen
    h in fresh
  }
  update {
    let next = ti + 1
    seen = seen + (fresh - h)
    ti = next
  }
}",
        "behavior t(h: Handler) {
  guard { h in Handler - seen }
  update {
    seen = seen + ((Handler - seen) - h)
    ti = ti + 1
  }
}",
    );
}

#[test]
fn an_included_behavior_may_bind_names_in_its_guard() {
    let bound = model("behavior t(h: Handler) includes read(h) {}").replace(
        "  guard { h not in reads }",
        "  guard {\n    let done = reads\n    h not in done\n  }",
    );
    assert_eq!(
        format!("{:?}", parse(&bound)),
        format!(
            "{:?}",
            parse(&model("behavior t(h: Handler) includes read(h) {}"))
        )
    );
}

#[test]
fn a_binding_that_may_be_empty_is_one_value_only_after_some() {
    // The condition `some e` in a `when` also shows it, for its includes.
    same(
        "behavior t() {
  guard { let e = at(trace, ti - 1) }
  when { some e } includes read(e.handler)
}",
        "behavior t() {
  when { some at(trace, ti - 1) } includes read(at(trace, ti - 1).handler)
}",
    );
    for behavior in [
        "behavior t() {
  guard { let e = at(trace, ti - 1) }
  when { ti < 3 } includes read(e.handler)
}",
        "behavior t() {
  guard {
    let e = at(trace, ti - 1)
    let h = e.handler
  }
  when { ti < 3 } includes read(h)
}",
    ] {
        let message = error(behavior);
        assert!(
            message.contains(
                "t: argument 1 of read needs one value of Handler; check it with `some` in the guard or the `when` condition"
            ),
            "{message}"
        );
    }
}

#[test]
fn a_header_include_cannot_read_a_guard_binding() {
    let message = error(
        "behavior t() includes read(e.handler) {
  guard {
    let e = at(trace, ti - 1)
    some e
  }
}",
    );
    assert!(
        message.contains(
            "t: argument 1 of read reads e, a binding of t's guard; includes after the parameters are checked before the guard, so include read in `when { … } includes read(…)`"
        ),
        "{message}"
    );
}

#[test]
fn a_guard_binding_cannot_shadow_another_name() {
    for (behavior, expected) in [
        (
            "behavior t() {
  guard { let ti = 0 }
}",
            "ti shadows another name",
        ),
        (
            "behavior t(h: Handler) {
  guard { let h = A }
}",
            "h shadows another name",
        ),
        (
            "behavior t() {
  guard {
    let e = at(trace, ti - 1)
    let e = at(trace, ti)
  }
}",
            "e shadows another name",
        ),
        (
            "behavior t() {
  guard { let h = A }
  update {
    let h = B
    seen = seen + h
  }
}",
            "t: update binding h shadows a binding of t's guard; rename one",
        ),
        (
            "behavior t() {
  guard {
    let h = A
    all h: Handler | h in Handler
  }
}",
            "h shadows another name",
        ),
        (
            "behavior t() {
  guard { let x = A }
  when { x in reads } includes decide(x)
}",
            "t: decide binds x, a binding of t's guard; rename one",
        ),
        (
            "behavior t() includes decide(A) {
  guard { let x = A }
}",
            "t: decide binds x, a binding of t's guard; rename one",
        ),
    ] {
        let message = error(behavior);
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

#[test]
fn a_guard_binding_is_local_to_its_behavior() {
    let message = error(
        "behavior t() {
  guard { let e = A }
}
behavior u() {
  guard { e in reads }
}",
    );
    assert!(message.contains("unknown name e"), "{message}");
}

#[test]
fn a_binding_after_a_condition_is_a_syntax_error() {
    let message = error(
        "behavior t() {
  guard {
    ti < 3
    let e = at(trace, ti - 1)
  }
}",
    );
    assert!(
        message.contains("let bindings come at the start of guard, before its conditions"),
        "{message}"
    );
}
