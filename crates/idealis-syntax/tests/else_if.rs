//! `else if { c } then { … }` between the statement-level `if` blocks of
//! `update` (#313) parses to the model of `else { if { c } then { … } … }`.

const BASE: &str = "model ElseIf {
  var n: one Nat
  var m: one Nat
  init { n = 0, m = 0 }
  BEHAVIOR
  scope Int = 0..3
}\n";

fn model(behavior: &str) -> String {
    BASE.replace("BEHAVIOR", behavior)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(new: &str, old: &str) {
    let (new, old) = (model(new), model(old));
    assert_ne!(new, old, "the two spellings are the same text");
    assert_eq!(format!("{:?}", parse(&new)), format!("{:?}", parse(&old)));
}

fn error(behavior: &str) -> String {
    let source = model(behavior);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

#[test]
fn the_issue_example_is_the_nested_conditional() {
    same(
        "behavior step() {
  update {
    if { n = 0 } then { n = 1 } else if { n = 1 } then { n = 2 } else { n = 0 }
  }
}",
        "behavior step() {
  update {
    if { n = 0 } then { n = 1 } else { if { n = 1 } then { n = 2 } else { n = 0 } }
  }
}",
    );
}

#[test]
fn a_chain_without_a_final_else_keeps_the_values() {
    same(
        "behavior step() {
  update {
    if { n = 0 } then {
      n = 1
    } else if { n = 1 } then {
      n = 2, m = 1
    } else if { n = 2 } then {
      m = 2
    }
  }
}",
        "behavior step() {
  update {
    if { n = 0 } then {
      n = 1
    } else {
      if { n = 1 } then {
        n = 2
        m = 1
      } else {
        if { n = 2 } then {
          m = 2
        }
      }
    }
  }
}",
    );
}

#[test]
fn an_else_if_arm_takes_lets_before_and_statements_after() {
    same(
        "behavior step() {
  update {
    let next = n + 1
    if { next = 1 } then { n = next } else if { next = 2 } then { m = next } else { n = 0, m = 0 }
  }
}",
        "behavior step() {
  update {
    let next = n + 1
    if { next = 1 } then { n = next } else { if { next = 2 } then { m = next } else { n = 0, m = 0 } }
  }
}",
    );
}

#[test]
fn an_else_if_takes_an_unreachable_expectation_on_its_arms() {
    same(
        "behavior step() {
  update {
    if { n = 0 } then { n = 1 } else if { n = 1 } then { n = 2 }
      else expect unreachable \"n stays below 2\" { n = 0 }
  }
}",
        "behavior step() {
  update {
    if { n = 0 } then { n = 1 } else {
      if { n = 1 } then { n = 2 } else expect unreachable \"n stays below 2\" { n = 0 }
    }
  }
}",
    );
}

#[test]
fn an_else_if_needs_then() {
    let message = error(
        "behavior step() { update { if { n = 0 } then { n = 1 } else if { n = 1 } { n = 2 } } }",
    );
    assert!(message.contains("then"), "{message}");
}
