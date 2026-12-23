//! `derive name(p: T) = let a = e … value` (#393): a name for a part of the
//! value. The checked model is the one with the part written out, and holds
//! no `let`.

const BASE: &str = "model Derive {
  enum Slot = A | B | C
  var level: one Int
  var next: Slot -> one Nat
  var top: Slot -> lone Nat
  var marked: set Slot
  init { level = 0, next = Slot -> 1, no top, no marked }
  DECLARATIONS
  scope Int = 0..9
}\n";

fn model(declarations: &str) -> String {
    BASE.replace("DECLARATIONS", declarations)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(with_let: &str, by_hand: &str) {
    assert_eq!(
        format!("{:?}", parse(&model(with_let))),
        format!("{:?}", parse(&model(by_hand)))
    );
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => {
            let at = diagnostic.offset.unwrap_or(0);
            let line = source.chars().take(at).filter(|c| *c == '\n').count() + 1;
            format!("{line}: {}", diagnostic.error.message)
        }
    }
}

const GO: &str = "behavior go(s: Slot) { update { level = f(s.next) } }";

#[test]
fn a_binding_stands_for_its_value() {
    same(
        &format!("derive f(k: Int) = let m = k + 1 m * m\n{GO}"),
        &format!("derive f(k: Int) = (k + 1) * (k + 1)\n{GO}"),
    );
    // Without parameters, and a condition as the value.
    same(
        "derive full = let n = #marked n > 1 and n < 3\ninvariant I { full or no marked }",
        "derive full = #marked > 1 and #marked < 3\ninvariant I { full or no marked }",
    );
}

#[test]
fn a_binding_reads_the_earlier_ones() {
    for separator in ["\n", ", ", " "] {
        same(
            &format!(
                "derive f(k: Int) = let m = k + 1{separator}let n = m * 2{separator}(n - m)\n{GO}"
            ),
            &format!("derive f(k: Int) = (k + 1) * 2 - (k + 1)\n{GO}"),
        );
    }
    assert_eq!(
        error(&format!(
            "derive f(k: Int) = let n = m * 2 let m = k n\n{GO}"
        )),
        "8: unknown name m"
    );
}

/// As a `let` of an update (#387), a binding is as many values as the
/// expression it names.
#[test]
fn a_binding_keeps_the_multiplicity_of_its_value() {
    same(
        "derive raised(r: Slot -> one Int, s: Slot) =
    let now = r ++ s -> (s.r + 1)
    s.now + sum(t: Slot | t.now)
behavior go(s: Slot) { update { level = raised(next, s) } }",
        "derive raised(r: Slot -> one Int, s: Slot) =
    s.(r ++ s -> (s.r + 1)) + sum(t: Slot | t.(r ++ s -> (s.r + 1)))
behavior go(s: Slot) { update { level = raised(next, s) } }",
    );
    same(
        "derive height(s: Slot) = let h = s.top if { some h } then h + 1 else 0
behavior go(s: Slot) { update { level = height(s) } }",
        "derive height(s: Slot) = if { some s.top } then s.top + 1 else 0
behavior go(s: Slot) { update { level = height(s) } }",
    );
}

#[test]
fn a_binding_and_the_names_of_the_caller_are_apart() {
    // The caller's `m` and `p`, and those of the derive.
    same(
        "derive f(k: set Slot) = let m = select(p: Slot | p not in k) #select(p: Slot | p in m)
behavior go(m: Slot) { update { level = sum(p: Slot | f(p + m)) } }",
        "derive f(k: set Slot) = #select(p: Slot | p in select(p2: Slot | p2 not in k))
behavior go(m: Slot) { update { level = sum(p: Slot | #select(q: Slot | q in select(r: Slot | r not in p + m))) } }"
            .replace("derive f(k: set Slot) = #select(p: Slot | p in select(p2: Slot | p2 not in k))\n", "")
            .replace("q: Slot | q in", "_rmodel_bound_0: Slot | _rmodel_bound_0 in")
            .replace("select(r: Slot | r not in", "select(_rmodel_bound_1: Slot | _rmodel_bound_1 not in")
            .as_str(),
    );
}

#[test]
fn a_binding_takes_a_new_name() {
    for name in ["k", "level", "Slot", "A"] {
        assert_eq!(
            error(&format!(
                "derive f(k: Int) =\n    let {name} = 1\n    k\n{GO}"
            )),
            format!("9: {name} shadows another name")
        );
    }
    assert_eq!(
        error(&format!("derive f(k: Int) = let m = 1 let m = 2 m\n{GO}")),
        "8: m shadows another name"
    );
    assert_eq!(
        error(&format!(
            "derive f(k: Int) = let m = k sum(m: Slot | 1)\n{GO}"
        )),
        "8: m shadows another name"
    );
    assert_eq!(
        error("derive f = let m = level m\ninvariant I { m = 0 }"),
        "9: unknown name m"
    );
}

#[test]
fn bindings_need_a_value_after_them() {
    let message = "derive f has bindings but no value after them; put a comma before a value that starts with -";
    for body in ["let m = k", "let m = k\n    -m"] {
        assert!(
            error(&format!("derive f(k: Int) = {body}\n{GO}")).ends_with(message),
            "{body}"
        );
    }
    same(
        &format!("derive f(k: Int) = let m = k, -m\n{GO}"),
        &format!("derive f(k: Int) = -k\n{GO}"),
    );
}

#[test]
fn let_is_still_a_name() {
    let source = model(
        "var let: one Nat\n  derive twice = let + let\n  derive same = let\n  invariant I { twice >= same }",
    );
    parse(&source.replace("level = 0,", "level = 0, let = 1,"));
}

#[test]
fn calls_in_a_binding_follow_the_order_of_the_derives() {
    assert!(
        error("derive f(k: Int) = let m = g(k) m\nderive g(k: Int) = k")
            .ends_with("derive f calls g, which is declared after it; declare g first")
    );
    assert!(
        error("derive f(k: Int) = let m = f(k) m")
            .ends_with("derive f calls itself; a derive cannot be recursive")
    );
}

/// Bindings that double their value each time stop at the size limit.
#[test]
fn an_expansion_is_bounded() {
    let mut body = "let a0 = k + k".to_owned();
    for i in 1..40 {
        body.push_str(&format!("\n let a{i} = a{} + a{}", i - 1, i - 1));
    }
    let message = error(&format!("derive f(k: Int) = {body}\n a39\n{GO}"));
    assert!(message.contains("exceed"), "{message}");
}

/// The bindings of a derive are found by its name, which no other
/// declaration has.
#[test]
fn a_derive_and_a_behavior_do_not_share_bindings() {
    let message = error(
        "derive go = let m = level m\nbehavior go(s: Slot) { update { let m = 2 level = m } }",
    );
    assert!(message.contains("go"), "{message}");
}

#[test]
fn a_range_ends_at_a_derive_with_bindings() {
    let model = parse(
        "model M {
  const extra: one Nat
  fact { extra = 1 }
  derive size = let k = 1 let m = k + extra m + 1
  entity Seat = 1..size
  var next: Seat -> one Nat
  init { next = Seat -> 1 }
  invariant I { all s: Seat | s.next < 4 }
  scope Int = 0..5
}",
    );
    assert_eq!(model.range_bounds("Seat"), Some((1, 3)));
}
