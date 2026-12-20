//! A condition written where a Bool value goes (#323) parses to the model
//! of the same condition inside `bool { … }`.

const BASE: &str = "model Values {
  enum Stage = Run | Finished | Stopped
  variant Outcome = Flag(Bool) | Empty
  data Mark = { ok: Bool, n: Nat }
  sequence Bits = Bool, max = 2
  var stage: one Stage
  var n: one Nat
  var flag: one Bool
  var other: one Bool
  var mark: one Mark
  var outcome: one Outcome
  var bools: set Bool
  var bits: one Bits
  init { stage = Run, n = 0, flag = false, other = false, mark = Mark { ok: false, n: 0 }, outcome = Empty(), no bools, bits = Bits[] }
  DECLARATIONS
  scope Int = 0..2
}\n";

fn model(declarations: &str) -> String {
    BASE.replace("DECLARATIONS", declarations)
}

fn same(new: &str, old: &str) {
    let (new, old) = (model(new), model(old));
    assert_ne!(new, old, "the two spellings are the same text");
    let parsed = idealis_syntax::parse(&new).unwrap_or_else(|error| panic!("{error}\n{new}"));
    let expected = idealis_syntax::parse(&old).unwrap_or_else(|error| panic!("{error}\n{old}"));
    assert_eq!(format!("{parsed:?}"), format!("{expected:?}"));
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

fn update(statements: &str) -> String {
    format!("behavior t() {{ update {{ {statements} }} }}")
}

#[test]
fn an_update_assigns_a_condition_as_the_bool_block_of_it() {
    for (new, old) in [
        ("flag = flag or other", "flag = bool { flag or other }"),
        ("flag = n < 1", "flag = bool { n < 1 }"),
        ("flag = n + 1 >= 2", "flag = bool { n + 1 >= 2 }"),
        (
            "flag = stage in Finished + Stopped",
            "flag = bool { stage in Finished + Stopped }",
        ),
        (
            "flag = stage not in Finished",
            "flag = bool { stage not in Finished }",
        ),
        ("flag = stage != Run", "flag = bool { stage != Run }"),
        ("flag = not flag", "flag = bool { not flag }"),
        (
            "flag = no stage & Finished",
            "flag = bool { no stage & Finished }",
        ),
        (
            "flag = flag and other implies n > 0",
            "flag = bool { flag and other implies n > 0 }",
        ),
        ("flag = flag iff other", "flag = bool { flag iff other }"),
        (
            "flag = all s: Stage | s in stage",
            "flag = bool { all s: Stage | s in stage }",
        ),
        (
            "flag = is(outcome, Flag)",
            "flag = bool { is(outcome, Flag) }",
        ),
        ("flag = (stage = Run)", "flag = bool { stage = Run }"),
        (
            "flag = (stage = Run) or other",
            "flag = bool { stage = Run or other }",
        ),
    ] {
        same(&update(new), &update(old));
    }
}

#[test]
fn the_condition_ends_where_the_next_assignment_starts() {
    same(
        &update("flag = n < 1\n other = not flag\n n = n + 1"),
        &update("flag = bool { n < 1 }\n other = bool { not flag }\n n = n + 1"),
    );
}

#[test]
fn the_arms_of_a_conditional_value_take_conditions() {
    same(
        &update("flag = if { n = 0 } then flag or other else not other"),
        &update("flag = if { n = 0 } then bool { flag or other } else bool { not other }"),
    );
}

#[test]
fn a_derive_body_a_let_a_record_field_and_arguments_take_conditions() {
    same(
        "derive done = stage in Finished + Stopped
derive over(k: Nat) = n >= k
behavior t() {
  update {
    let early = not over(1)
    flag = early and not done
    mark = Mark { ok: flag or n > 0, n: n }
    outcome = Flag(n < 1)
    other = over(n)
  }
}",
        "derive done = bool { stage in Finished + Stopped }
derive over(k: Nat) = bool { n >= k }
behavior t() {
  update {
    let early = bool { not over(1) }
    flag = bool { early and not done }
    mark = Mark { ok: bool { flag or n > 0 }, n: n }
    outcome = Flag(bool { n < 1 })
    other = over(n)
  }
}",
    );
}

#[test]
fn a_pin_compares_with_one_condition() {
    // In a condition, `=` binds tighter than `and`, `or` and `implies`, so
    // its right side is one comparison or one negated condition.
    same(
        "behavior t() { guard { flag = n < 1, other = not flag } update { n = n + 1 } }",
        "behavior t() { guard { flag = bool { n < 1 }, other = bool { not flag } } update { n = n + 1 } }",
    );
    same(
        "invariant I { (flag = stage in Finished) and n < 2 }",
        "invariant I { (flag = bool { stage in Finished }) and n < 2 }",
    );
    same(
        "invariant I { (n < 1) = flag }",
        "invariant I { bool { n < 1 } = flag }",
    );
}

#[test]
fn a_bare_equality_in_a_value_needs_parentheses() {
    for statements in [
        "flag = stage = Run",
        "flag = other and stage = Run",
        "flag = n = 1",
        "flag = other\n other = flag and n = 1",
    ] {
        let message = error(&update(statements));
        assert!(
            message.contains("parentheses") && message.contains("bool {"),
            "{statements}: {message}"
        );
    }
    let message = error("derive d = stage = Run");
    assert!(message.contains("parentheses"), "{message}");
    let message = error("invariant I { flag = stage = Run }");
    assert!(message.contains("parentheses"), "{message}");
}

#[test]
fn an_equality_of_bools_beside_and_or_or_needs_parentheses() {
    // `flag = a or b` assigns `a or b` in `update`, but in a condition it
    // reads `(flag = a) or b`: the same text would mean two things.
    for declarations in [
        "invariant I { flag = other or flag }",
        "invariant I { flag != other and n > 0 }",
        "invariant I { other or flag = other }",
        "invariant I { n > 0 and flag != other }",
        "invariant I { flag = n < 1 and other }",
        "reachable R { stage = Run, flag = other or other }",
        "behavior t() { guard { flag = other or flag } update { n = n + 1 } }",
        "behavior t() { update { flag = bool { other = flag or flag } } }",
        "invariant I { all s: Stage | flag = other or s in stage }",
        "invariant I { flag = other implies flag }",
        "invariant I { flag implies other = flag }",
    ] {
        let message = error(declarations);
        assert!(
            message.contains("(a = b) or c") && message.contains("a = (b or c)"),
            "{declarations}: {message}"
        );
    }
}

#[test]
fn parentheses_or_non_bool_operands_keep_an_equality_beside_or() {
    for declarations in [
        "invariant I { (flag = other) or flag }",
        "invariant I { flag = (other or flag) }",
        "invariant I { other or (flag = other) }",
        "invariant I { stage = Run or stage = Finished }",
        "invariant I { n = 0 or stage != Run and n = 1 }",
        "invariant I { flag = other, other }",
        "invariant I { flag = other iff flag }",
        "invariant I { flag implies (other = flag) }",
    ] {
        let source = model(declarations);
        idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"));
    }
    let parse =
        |declarations: &str| format!("{:?}", idealis_syntax::parse(&model(declarations)).unwrap());
    assert_ne!(
        parse("invariant I { (flag = other) or flag }"),
        parse("invariant I { flag = (other or flag) }")
    );
}

#[test]
fn a_condition_after_the_else_arm_of_a_value_if_needs_parentheses() {
    // `if { a } then b else c or a` reads `(if … else c) or a` or
    // `if … else (c or a)`; neither reading is right in every place.
    for declarations in [
        "invariant I { if { flag } then other else flag or other }",
        "invariant I { if { flag } then other else flag != other }",
        "invariant I { other = if { flag } then other else other or flag }",
        "invariant I { if { flag } then 1 else 2 = n or n >= 0 }",
        "invariant I { if { flag } then n else 1 < 2 }",
        "behavior t() { update { flag = if { n = 0 } then other else other or flag } }",
        "behavior t() { update { flag = if { n = 0 } then other else not other and flag } }",
        "invariant I { if { flag } then other else other implies flag }",
    ] {
        let message = error(declarations);
        assert!(
            message.contains("else") && message.contains("parentheses"),
            "{declarations}: {message}"
        );
    }
    for (declarations, written_out) in [
        (
            "invariant I { (if { flag } then other else flag) or other }",
            "invariant I { ((if { flag } then other else flag) = true) or other }",
        ),
        (
            "behavior t() { update { flag = if { n = 0 } then other or flag else (other or flag) } }",
            "behavior t() { update { flag = if { n = 0 } then bool { other or flag } else bool { other or flag } } }",
        ),
        (
            "behavior t() { update { flag = if { n = 0 } then other else not other } }",
            "behavior t() { update { flag = if { n = 0 } then other else bool { not other } } }",
        ),
    ] {
        same(declarations, written_out);
    }
}

#[test]
fn set_elements_take_conditions() {
    same(
        "behavior t() { update { bools = {n < 1, flag or other} } }",
        "behavior t() { update { bools = {bool { n < 1 }, bool { flag or other }} } }",
    );
}

#[test]
fn later_arguments_of_sequence_and_set_operations_take_conditions() {
    for (written, block) in [
        (
            "bits = append(bits, not flag)",
            "bits = append(bits, bool { not flag })",
        ),
        (
            "bits = removeAll(bits, n < 1)",
            "bits = removeAll(bits, bool { n < 1 })",
        ),
        (
            "bools = union(bools, flag or other)",
            "bools = union(bools, bool { flag or other })",
        ),
        (
            "bools = difference(bools, n > 0)",
            "bools = difference(bools, bool { n > 0 })",
        ),
    ] {
        same(
            &format!("behavior t() {{ update {{ {written} }} }}"),
            &format!("behavior t() {{ update {{ {block} }} }}"),
        );
    }
}

#[test]
fn integer_and_relation_arguments_still_reject_conditions() {
    for update in [
        "bits = take(bits, n < 1)",
        "bits = removeAt(bits, flag or other)",
        "flag = at(bits, not flag)",
    ] {
        error(&format!("behavior t() {{ update {{ {update} }} }}"));
    }
}
