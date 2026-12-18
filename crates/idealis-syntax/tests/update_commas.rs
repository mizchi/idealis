//! Commas separate the statements of `update` as they separate the
//! conditions of `guard` and `init` (#323); newlines still do, and both
//! may be mixed.

const BASE: &str = "model Commas {
  enum Stage = Run | Done
  var stage: one Stage
  var n: one Nat
  var m: one Nat
  init { stage = Run, n = 0, m = 0 }
  BEHAVIOR
  scope Int = 0..3
}\n";

fn model(behavior: &str) -> String {
    BASE.replace("BEHAVIOR", behavior)
}

fn same(new: &str, old: &str) {
    let (new, old) = (model(new), model(old));
    assert_ne!(new, old, "the two spellings are the same text");
    let parsed = idealis_syntax::parse(&new).unwrap_or_else(|error| panic!("{error}\n{new}"));
    let expected = idealis_syntax::parse(&old).unwrap_or_else(|error| panic!("{error}\n{old}"));
    assert_eq!(format!("{parsed:?}"), format!("{expected:?}"));
}

fn error(behavior: &str) -> String {
    let source = model(behavior);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

#[test]
fn commas_separate_assignments_on_one_line() {
    same(
        "behavior t() { update { n = n + 1, m = m + 1, stage = Done } }",
        "behavior t() { update { n = n + 1\n m = m + 1\n stage = Done } }",
    );
}

#[test]
fn commas_and_newlines_mix_and_a_trailing_comma_is_allowed() {
    same(
        "behavior t() {\n  update {\n    n = n + 1, m = m + 1,\n    stage = Done,\n  }\n}",
        "behavior t() { update { n = n + 1 m = m + 1 stage = Done } }",
    );
}

#[test]
fn commas_follow_let_bindings_and_conditional_blocks() {
    same(
        "behavior t() {
  update {
    let next = n + 1, let last = bool { next = 3 },
    if { last } then { stage = Done, m = m + 1 } else { m = 0 },
    n = next,
  }
}",
        "behavior t() {
  update {
    let next = n + 1
    let last = bool { next = 3 }
    if { last } then { stage = Done
      m = m + 1 } else { m = 0 }
    n = next
  }
}",
    );
}

#[test]
fn a_comma_separates_a_guard_binding_from_the_conditions() {
    same(
        "behavior t() { guard { let next = n + 1, next < 3 } update { n = next } }",
        "behavior t() { guard { let next = n + 1\n next < 3 } update { n = next } }",
    );
}

#[test]
fn an_empty_statement_is_an_error() {
    for behavior in [
        "behavior t() { update { n = n + 1,, m = 0 } }",
        "behavior t() { update { , n = n + 1 } }",
    ] {
        error(behavior);
    }
}

#[test]
fn a_comma_cannot_come_before_else() {
    let message = error("behavior t() { update { if { n = 0 } then { n = 1 }, else { m = 1 } } }");
    assert!(
        message.contains("comma") && message.contains("else"),
        "{message}"
    );
}
