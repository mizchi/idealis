//! `let` at the start of `guard` (issue #282): the checked model is the one
//! with each binding substituted where it is read, in the guard, the `when`
//! conditions and their include arguments, and the update.

const BASE: &str = "model GuardLet {
  enum Handler = A | B
  enum Kind = Read | Decide
  data Event = { kind: Kind, handler: Handler }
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
}\n";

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

/// The message of the error in `source` and the source line it points at.
fn located(source: &str) -> (String, String) {
    match idealis_syntax::parse_diagnostic(source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => {
            let offset = diagnostic
                .offset
                .unwrap_or_else(|| panic!("no location: {}", diagnostic.error.message));
            let start = source[..offset].rfind('\n').map_or(0, |at| at + 1);
            let end = source[offset..]
                .find('\n')
                .map_or(source.len(), |at| offset + at);
            (diagnostic.error.message, source[start..end].to_owned())
        }
    }
}

#[test]
fn an_error_in_a_binding_points_at_its_let() {
    for (behavior, expected, line) in [
        (
            "behavior t() {
  guard {
    let e = at(trace, ti - 1)
    let ti = 0
    some e
  }
}",
            "ti shadows another name",
            "    let ti = 0",
        ),
        (
            "behavior t() {
  guard {
    let e = at(trace, ti - 1)
    let f = missing
  }
}",
            "unknown name missing",
            "    let f = missing",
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
            "    let h = B",
        ),
        (
            "behavior t() {
  guard { ti < 3 }
  update {
    let seen = A
    reads = reads + seen
  }
}",
            "seen shadows another name",
            "    let seen = A",
        ),
    ] {
        let (message, at) = located(&model(behavior));
        assert!(message.contains(expected), "{expected}: {message}");
        assert_eq!(at, line, "{expected}");
    }
}

/// `let a1 = a0 + a0` and so on: each binding doubles the expansion.
fn doubling(count: usize) -> String {
    let mut lets = String::from("    let a0 = reads\n");
    for index in 1..=count {
        lets.push_str(&format!(
            "    let a{index} = a{} + a{}\n",
            index - 1,
            index - 1
        ));
    }
    lets
}

/// `located` on a thread with the stack of a main thread: checking an
/// expression near the depth limit recurses deeper than the 2 MiB of a test
/// thread in an unoptimized build.
fn deep(source: String) -> (String, String) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || located(&source))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn expansions_past_the_size_limits_are_errors_at_their_source() {
    // The bindings themselves outgrow the declaration.
    let (message, at) = deep(model(&format!(
        "behavior t(h: Handler) {{\n  guard {{\n{}    h not in a30\n  }}\n}}",
        doubling(30)
    )));
    assert!(
        message.contains("expanded guard bindings exceed the declaration size limit"),
        "{message}"
    );
    assert!(at.starts_with("    let a"), "{at}");
    // A condition that reads a binding many times.
    let uses = vec!["a6"; 100].join(" + ");
    let (message, at) = deep(model(&format!(
        "behavior t(h: Handler) {{\n  guard {{\n{}    h not in {uses}\n  }}\n}}",
        doubling(6)
    )));
    assert!(
        message.contains("expanded guard bindings exceed the declaration size limit"),
        "{message}"
    );
    assert!(at.starts_with("    h not in a6"), "{at}");
    // Bindings that nest past the depth limit, read in the guard and in a
    // `when` condition.
    let mut nested = String::from("    let a0 = reads\n");
    for index in 1..=61 {
        nested.push_str(&format!("    let a{index} = (a{} + h)\n", index - 1));
    }
    let nested_read = "not (not (not (not (h not in a61))))";
    for (behavior, line) in [
        (
            format!("behavior t(h: Handler) {{\n  guard {{\n{nested}    {nested_read}\n  }}\n}}"),
            format!("    {nested_read}"),
        ),
        (
            format!(
                "behavior t(h: Handler) {{\n  guard {{\n{nested}    ti < 3\n  }}\n  when {{ {nested_read} }} includes read(h)\n}}"
            ),
            format!("  when {{ {nested_read} }} includes read(h)"),
        ),
    ] {
        let (message, at) = deep(model(&behavior));
        assert!(
            message.contains("expanded guard expression exceeds the parser's size limits"),
            "{message}"
        );
        assert_eq!(at, line);
    }
}

#[test]
fn some_in_one_alternative_does_not_show_one_value_in_another() {
    let (message, at) = located(&model(
        "behavior t() {
  guard { let e = at(trace, ti - 1) }
  when { some e, e.kind = Read } includes read(e.handler)
  or when { ti = 2 } includes decide(e.handler)
}",
    ));
    assert!(
        message.contains("t: argument 1 of decide needs one value of Handler"),
        "{message}"
    );
    assert_eq!(at, "  or when { ti = 2 } includes decide(e.handler)");
}

#[test]
fn a_binding_in_a_when_condition_is_a_syntax_error() {
    let message = error(
        "behavior t() {
  when {
    let e = at(trace, ti - 1)
    some e
  } includes read(e.handler)
}",
    );
    assert!(
        message
            .contains("a when condition cannot bind names; put let bindings at the start of guard"),
        "{message}"
    );
}

#[test]
fn a_local_name_cannot_take_the_name_of_a_derive_with_parameters() {
    for behavior in [
        "behavior t(h: Handler) {
  guard {
    let g = reads
    h not in g
  }
}",
        "behavior t(h: Handler) {
  update {
    let g = A
    seen = seen + g
  }
}",
        "behavior t(g: Handler) {
  guard { g not in reads }
}",
    ] {
        for derive in ["derive g(x: Handler) = x + reads", "derive g = reads"] {
            // Before and after the behavior.
            for source in [
                model(&format!("{derive}\n{behavior}")),
                model(&format!("{behavior}\n{derive}")),
            ] {
                let message = match idealis_syntax::parse_diagnostic(&source) {
                    Ok(_) => panic!("accepted:\n{source}"),
                    Err(diagnostic) => diagnostic.error.message,
                };
                assert!(
                    message.contains("g shadows another name"),
                    "{message}\n{source}"
                );
            }
        }
    }
}

/// A model without `scope Int`, where only cardinalities are integers.
const COUNTS: &str = "model Counts {
  entity S
  var seen: set S
  init { no seen }
  BEHAVIOR
  invariant Safe { seen in S }
  scope S = 2
}\n";

#[test]
fn a_binding_of_a_count_compares_as_the_count_written_out() {
    for (bound, substituted) in [
        (
            "behavior t() {
  guard {
    let n = #seen
    n <= #S
  }
  update { seen = S }
}",
            "behavior t() {
  guard { #seen <= #S }
  update { seen = S }
}",
        ),
        (
            "behavior t() {
  guard {
    let n = #seen
    n > 0
  }
  update { seen = S }
}",
            "behavior t() {
  guard { #seen > 0 }
  update { seen = S }
}",
        ),
        (
            "behavior t() {
  guard {
    let n = #seen
    n = 1
  }
  update { seen = S }
}",
            "behavior t() {
  guard { #seen = 1 }
  update { seen = S }
}",
        ),
    ] {
        let parsed = parse(&COUNTS.replace("BEHAVIOR", bound));
        let expected = parse(&COUNTS.replace("BEHAVIOR", substituted));
        assert_eq!(format!("{parsed:?}"), format!("{expected:?}"), "{bound}");
    }
}

#[test]
fn a_binding_of_a_literal_compares_as_the_literal_written_out() {
    same(
        "behavior t() {
  guard {
    let k = 1
    ti < k
  }
}",
        "behavior t() {
  guard { ti < 1 }
}",
    );
}

#[test]
fn a_derive_of_a_count_compares_as_the_count_written_out() {
    for (derived, substituted) in [
        (
            "derive n = #seen\nbehavior t() {\n  guard { n <= #S }\n  update { seen = S }\n}",
            "behavior t() {\n  guard { #seen <= #S }\n  update { seen = S }\n}",
        ),
        (
            "derive n = #seen\nbehavior t() {\n  guard { n < 2 }\n  update { seen = S }\n}",
            "behavior t() {\n  guard { #seen < 2 }\n  update { seen = S }\n}",
        ),
        (
            "derive n = #seen\nbehavior t() {\n  guard { n = 1, n != 2 }\n  update { seen = S }\n}",
            "behavior t() {\n  guard { #seen = 1, #seen != 2 }\n  update { seen = S }\n}",
        ),
    ] {
        let parsed = parse(&COUNTS.replace("BEHAVIOR", derived));
        let mut expected = parse(&COUNTS.replace("BEHAVIOR", substituted));
        // The derive itself stays a declaration of the checked model.
        expected.derivations = parsed.derivations.clone();
        assert_eq!(format!("{parsed:?}"), format!("{expected:?}"), "{derived}");
    }
    // `#seen + 1` is an integer value either way.
    for behavior in [
        "derive n = #seen + 1\nbehavior t() {\n  guard { n <= 2 }\n}",
        "behavior t() {\n  guard { #seen + 1 <= 2 }\n}",
    ] {
        let source = COUNTS.replace("BEHAVIOR", behavior);
        let message = match idealis_syntax::parse_diagnostic(&source) {
            Ok(_) => panic!("accepted:\n{source}"),
            Err(diagnostic) => diagnostic.error.message,
        };
        assert!(
            message.contains("an integer value needs a scope Int = lo..hi"),
            "{message}"
        );
    }
}
