//! `derive name(p: T, …) = e` (#266): a call is the body with the arguments
//! in place of the parameters. The checked model is the one with every call
//! written out by hand, and has no derive with parameters left.

const BASE: &str = "model Derive {
  enum Slot = A | B | C
  var level: one Int
  var marked: set Slot
  var done: set Slot
  init { level = 0, no marked, no done }
  DECLARATIONS
  scope Int = 0..3
}\n";

fn model(declarations: &str) -> String {
    BASE.replace("DECLARATIONS", declarations)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(with_derives: &str, by_hand: &str) {
    let parsed = parse(&model(with_derives));
    assert!(parsed.derivations.is_empty(), "{:?}", parsed.derivations);
    assert_eq!(
        format!("{parsed:?}"),
        format!("{:?}", parse(&model(by_hand)))
    );
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

const CLAMP: &str = "derive clamp(x: Int, lo: Int, hi: Int) =
  if { x < lo } then lo else (if { x > hi } then hi else x)";

#[test]
fn a_call_is_the_body_with_the_arguments_in_place() {
    same(
        &format!(
            "{CLAMP}
behavior raise(n: Int) {{ update {{ level = clamp(level + n, level, n) }} }}"
        ),
        "behavior raise(n: Int) {
  update { level = if { level + n < level } then level else (if { level + n > n } then n else level + n) }
}",
    );
}

#[test]
fn a_predicate_is_a_condition_in_guards_and_properties() {
    same(
        "derive open(s: Slot) = bool { s not in done, s in marked }
behavior close(s: Slot) {
  guard { open(s) }
  update { done = done + s }
}
invariant Closed { all s: Slot | not open(s) or s in marked }",
        "behavior close(s: Slot) {
  guard { (if { s not in done, s in marked } then true else false) = true }
  update { done = done + s }
}
invariant Closed { all s: Slot | not ((if { s not in done, s in marked } then true else false) = true) or s in marked }",
    );
}

#[test]
fn a_set_parameter_takes_a_set_and_calls_nest() {
    same(
        "derive open(s: set Slot) = s - done
derive pending(s: set Slot, t: Slot) = select(k: Slot | k in open(s) and k != t)
behavior finish(t: Slot) {
  guard { some pending(marked, t) }
  update { done = done + pending(marked, t) }
}",
        "behavior finish(t: Slot) {
  guard { some select(k: Slot | k in marked - done and k != t) }
  update { done = done + select(k: Slot | k in marked - done and k != t) }
}",
    );
}

#[test]
fn a_body_binder_that_meets_a_caller_binder_is_renamed() {
    // The quantifier's k is not an argument, so the body's k is renamed as
    // in a derive without parameters, and the checked model has no
    // shadowing.
    let parsed = parse(&model(
        "derive any(s: set Slot) = bool { some k: Slot | k in s }
invariant Each { all k: Slot | any(done) or k not in marked }",
    ));
    let text = format!("{:?}", parsed.checks);
    assert!(text.contains("_rmodel_bound_0"), "{text}");
}

#[test]
fn a_derive_cannot_call_itself_or_a_later_derive() {
    assert_eq!(
        error("derive grow(x: Int) = grow(x)"),
        "derive grow calls itself; a derive cannot be recursive"
    );
    assert_eq!(
        error("derive first(x: Int) = second(x)\nderive second(x: Int) = x"),
        "derive first calls second, which is declared after it; declare second first"
    );
}

/// A binder of the body gets another name where the argument reads its own
/// (#394).
#[test]
fn a_body_binder_does_not_capture_an_argument() {
    same(
        "derive any(s: set Slot) = bool { some k: Slot | k in s }
invariant Each { all k: Slot | any(k) or k not in marked }",
        "invariant Each { all k: Slot | (bool { some _rmodel_bound_0: Slot | _rmodel_bound_0 in k } = true) or k not in marked }",
    );
    // Through a second derive, and past the relation parameter of a caller.
    same(
        "derive count(s: set Slot) = sum(k: Slot | if { k in s } then 1 else 0)
derive twice(k: set Slot) = count(k) + sum(s: k | count(s))
invariant Few { all k: Slot | twice(k + marked) <= 9 }",
        "invariant Few { all k: Slot |
  sum(_rmodel_bound_0: Slot | if { _rmodel_bound_0 in k + marked } then 1 else 0)
    + sum(s: k + marked | sum(_rmodel_bound_0: Slot | if { _rmodel_bound_0 in s } then 1 else 0)) <= 9 }",
    );
    parse(&model(
        "derive size(s: set Slot) = sum(r: Slot | if { r in s } then 1 else 0)
derive all_of(r: Slot -> one Int, k: Slot) = k.r + size(k) + size(select(m: Slot | m.r > 0))
invariant Few { all r: Slot | all_of(Slot -> 1, r) <= 9 }",
    ));
}

#[test]
fn each_argument_is_checked_against_its_parameter() {
    assert_eq!(
        error(&format!(
            "{CLAMP}\nbehavior raise() {{ update {{ level = clamp(level, 0) }} }}"
        )),
        "clamp takes 3 arguments, got 2"
    );
    assert_eq!(
        error(&format!(
            "{CLAMP}\nbehavior raise(s: Slot) {{ update {{ level = clamp(s, 0, 3) }} }}"
        )),
        "clamp: argument 1 is Set[Slot], but x is Set[Int]"
    );
    assert_eq!(
        error(
            "derive close(s: Slot) = done + s\nbehavior shut() { update { done = close(marked) } }"
        ),
        "close: argument 1 needs one value of Slot; declare s: set Slot to pass a set"
    );
}

#[test]
fn a_body_reads_only_its_parameters_and_the_model() {
    assert_eq!(
        error("derive leak(x: Int) = x + n\nbehavior raise(n: Int) { update { level = leak(n) } }"),
        "unknown name n"
    );
    assert_eq!(
        error("derive shadow(level: Int) = level"),
        "level shadows another name"
    );
    assert_eq!(
        error(&format!(
            "{CLAMP}\nbehavior raise() {{ update {{ level = clamp }} }}"
        )),
        "clamp is a derive with parameters; call it as clamp(…)"
    );
    assert_eq!(
        error("derive fixed() = 1"),
        "derive fixed() has no parameters; write derive fixed = …"
    );
}

#[test]
fn a_literal_argument_compared_is_the_literal_written_there() {
    same(
        "derive atLeast(s: set Slot, n: Int) = bool { #s >= n }
invariant Two { atLeast(marked, 2) or #marked < 2 }",
        "invariant Two { ((if { #marked >= 2 } then true else false) = true) or #marked < 2 }",
    );
}

#[test]
fn an_integer_parameter_needs_an_int_scope() {
    let source = "model Counts {
  enum Slot = A | B
  var marked: set Slot
  init { no marked }
  derive atLeast(s: set Slot, n: Int) = bool { #s >= n }
  invariant Two { atLeast(marked, 2) or #marked < 2 }
}\n";
    let error = idealis_syntax::parse(source).unwrap_err();
    assert_eq!(error.message, "atLeast: n: Int needs a scope Int = lo..hi");
}
