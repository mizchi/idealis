//! `behavior b(params) includes a(args) { … }` (issue #247): the checked
//! model is the one with a's guard and update written into b, and a is no
//! longer a step of its own.

const BASE: &str = "model Includes {
  enum Handler = A | B
  enum Mode = On | Off
  var reads: set Handler
  var count: one Nat
  var ti: one Nat
  var mode: one Mode
  var cursor: one Handler
  init { no reads, count = 0, ti = 0, mode = Off, cursor = A }
  behavior read(h: Handler) {
    guard { h not in reads }
    update {
      let next = count + 1
      reads = reads + h
      count = next
    }
  }
  behavior switch(m: Mode) {
    guard { m != mode }
    update { mode = m }
  }
  INCLUDING
  invariant Bounded { count <= 2 }
  scope Int = 0..3
}\n";

fn model(including: &str) -> String {
    BASE.replace("INCLUDING", including)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(including: &str, expanded: &str, removed: &[&str]) {
    let mut by_hand = model(expanded);
    for name in removed {
        let start = by_hand.find(&format!("behavior {name}(")).unwrap();
        let end = start + by_hand[start..].find("\n  }\n").unwrap() + 5;
        by_hand.replace_range(start..end, "");
    }
    let mut parsed = parse(&model(including));
    let expected = parse(&by_hand);
    // Written by hand, an alternative is a behavior of its own (#405), and
    // no value has an `x'` to keep by name (#410).
    for action in &mut parsed.actions {
        action.behavior = action.name.clone();
        action.named.clear();
    }
    assert_eq!(format!("{parsed:?}"), format!("{expected:?}"));
}

fn error(including: &str) -> String {
    let source = model(including);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

#[test]
fn an_include_conjoins_guards_and_unites_updates() {
    same(
        "behavior traceRead(x: Handler) includes read(x) {
  guard { ti < 2 }
  update { ti = ti + 1 }
}",
        "behavior traceRead(x: Handler) {
  guard { x not in reads, ti < 2 }
  update {
    reads = reads + x
    count = count + 1
    ti = ti + 1
  }
}",
        &["read"],
    );
}

#[test]
fn several_includes_are_conjoined_in_order() {
    same(
        "behavior both(h: Handler, m: Mode) includes read(h), switch(m) {
  update { ti = ti + 1 }
}",
        "behavior both(h: Handler, m: Mode) {
  guard { h not in reads, m != mode }
  update {
    reads = reads + h
    count = count + 1
    mode = m
    ti = ti + 1
  }
}",
        &["read", "switch"],
    );
}

#[test]
fn an_argument_may_be_an_enum_member_and_includes_nest() {
    same(
        "behavior readA() includes read(A) {}
behavior traceA() includes readA() {
  guard { ti = 0 }
  update { ti = 1 }
}",
        "behavior traceA() {
  guard { A not in reads, ti = 0 }
  update {
    reads = reads + A
    count = count + 1
    ti = 1
  }
}",
        &["read"],
    );
}

#[test]
fn an_empty_body_keeps_the_included_behavior_as_a_step_under_a_new_name() {
    same(
        "behavior again(h: Handler) includes read(h) {}",
        "behavior again(h: Handler) {
  guard { h not in reads }
  update {
    reads = reads + h
    count = count + 1
  }
}",
        &["read"],
    );
}

#[test]
fn the_same_variable_cannot_be_assigned_twice() {
    let message = error(
        "behavior traceRead(h: Handler) includes read(h) {
  update { count = 0 }
}",
    );
    assert!(
        message.contains("traceRead: count assigned twice"),
        "{message}"
    );
    let message = error(
        "behavior readMore(h: Handler) includes read(h) {}
behavior twice(h: Handler) includes read(h), readMore(h) {}",
    );
    assert!(message.contains("twice: reads assigned twice"), "{message}");
}

#[test]
fn arguments_are_checked_against_the_parameters() {
    for (including, expected) in [
        (
            "behavior t() includes missing() {}",
            "t includes unknown behavior missing",
        ),
        (
            "behavior t(h: Handler) includes read() {}",
            "t: read takes 1 argument, got 0",
        ),
        (
            "behavior t(m: Mode) includes read(m) {}",
            "t: argument 1 of read is Set[Mode], but h is Set[Handler]",
        ),
        (
            "behavior t() includes read(On) {}",
            "t: argument 1 of read is Set[Mode], but h is Set[Handler]",
        ),
        (
            "behavior t() includes read(missing) {}",
            "unknown name missing",
        ),
        (
            "behavior t() includes read(reads) {}",
            "t: argument 1 of read needs one value of Handler",
        ),
        (
            "behavior t(h: Handler) includes t(h) {}",
            "t includes itself",
        ),
        (
            "behavior t(h: Handler) includes u(h) {}
behavior u(h: Handler) includes t(h) {}",
            "includes itself",
        ),
    ] {
        let message = error(including);
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

#[test]
fn an_included_behavior_is_not_a_step() {
    let message = error(
        "behavior traceRead(h: Handler) includes read(h) {}
fairness weak read",
    );
    assert!(
        message.contains("fairness refers to read, which traceRead includes"),
        "{message}"
    );
}

/// `transition … on a` judges every step that includes `a` (#311): the
/// included behavior is not a step, but its effect is part of those steps.
#[test]
fn a_transition_on_an_included_behavior_judges_the_steps_that_include_it() {
    let model = parse(&model(
        "behavior traceRead(h: Handler) includes read(h) { update { ti = ti + 1 } }
behavior other(m: Mode) includes switch(m) {}
transition Grows on read { after(count) > count and h in after(reads) }",
    ));
    assert_eq!(model.transitions[0].actions, ["traceRead"]);
}

#[test]
fn a_transition_follows_nested_includes_and_alternatives() {
    let nested = parse(&model(
        "behavior inner(h: Handler) includes read(h) {}
behavior outer(h: Handler) includes inner(h) {}
transition Grows on read { h in after(reads) }",
    ));
    assert_eq!(nested.transitions[0].actions, ["outer"]);
    let split = parse(&model(&format!(
        "{ALTERNATIVES}\ntransition Grows on read {{ after(count) > count }}"
    )));
    assert_eq!(split.transitions[0].actions, ["t_read"]);
}

#[test]
fn a_transition_reads_a_parameter_only_where_the_step_passes_it_under_its_name() {
    // The transition does not read h, so the argument's name does not matter.
    let model = parse(&model(
        "behavior traceRead(g: Handler) includes read(g) {}
transition Grows on read { after(count) > count }",
    ));
    assert_eq!(model.transitions[0].actions, ["traceRead"]);
    let message = error(
        "behavior traceRead(g: Handler) includes read(g) {}
transition Grows on read { h in after(reads) }",
    );
    assert!(
        message.contains(
            "transition Grows reads h, a parameter of read, which traceRead does not pass as its own parameter h"
        ),
        "{message}"
    );
    let message = error(
        "behavior traceRead(h: Handler) includes read(A) {}
transition Grows on read { h in after(reads) }",
    );
    assert!(
        message.contains("which traceRead does not pass"),
        "{message}"
    );
}

#[test]
fn a_name_bound_in_the_included_behavior_cannot_be_a_parameter() {
    let source = BASE
        .replace(
            "guard { h not in reads }",
            "guard { h not in reads, all x: Handler | x in reads implies count > 0 }",
        )
        .replace("INCLUDING", "behavior t(x: Handler) includes read(x) {}");
    let message = match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted"),
        Err(diagnostic) => diagnostic.error.message,
    };
    assert!(
        message.contains("t: read binds x, a parameter of t; rename one"),
        "{message}"
    );
}

// A bounded quantifier (#242) in an included behavior: its domain names the
// included parameter, so the argument must be substituted there too.
#[test]
fn an_include_substitutes_its_argument_into_a_binder_domain() {
    let head = "model Domains {
  enum Handler = A | B
  var reads: set Handler
  var picked: set Handler
  init { no reads, no picked }\n";
    let tail = "scope Int = 0..2\n}\n";
    let including = format!(
        "{head}behavior probe(h: Handler) {{
  guard {{ all x: {{h}} | x not in reads }}
  update {{ picked = select(y: {{h}} + reads | y not in picked) }}
}}
behavior trace(k: Handler) includes probe(k) {{
  update {{ reads = reads + k }}
}}
{tail}"
    );
    let expanded = format!(
        "{head}behavior trace(k: Handler) {{
  guard {{ all x: {{k}} | x not in reads }}
  update {{
    picked = select(y: {{k}} + reads | y not in picked)
    reads = reads + k
  }}
}}
{tail}"
    );
    assert_eq!(
        format!("{:?}", parse(&including)),
        format!("{:?}", parse(&expanded))
    );
}

// #275: an argument is any expression of one value of the parameter's type,
// evaluated in the state before the step.
#[test]
fn an_argument_may_be_an_expression_of_one_value() {
    same(
        "behavior t() includes read(cursor) {
  update { ti = ti + 1 }
}",
        "behavior t() {
  guard { cursor not in reads }
  update {
    reads = reads + cursor
    count = count + 1
    ti = ti + 1
  }
}",
        &["read"],
    );
}

/// BASE with `cursor` possibly empty, `read` removed when `expanded`.
fn lone_cursor(including: &str, expanded: bool) -> String {
    let mut source = BASE
        .replace("var cursor: one Handler", "var cursor: lone Handler")
        .replace("INCLUDING", including);
    if expanded {
        source = source.replace(
            "behavior read(h: Handler) {
    guard { h not in reads }
    update {
      let next = count + 1
      reads = reads + h
      count = next
    }
  }
",
            "",
        );
    }
    source
}

fn rejected(source: &str) -> String {
    match idealis_syntax::parse_diagnostic(source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

// The included guards come before the behavior's own (#247), so only a
// `when` condition, which comes before its includes, can show that an
// argument is one value (#275 review).
#[test]
fn a_when_condition_that_checks_presence_makes_an_argument_one_value() {
    let including = lone_cursor(
        "behavior t() {
  guard { ti < 2 }
  when { some cursor } includes read(cursor)
}",
        false,
    );
    let expanded = lone_cursor(
        "behavior t() {
  guard { ti < 2, some cursor, cursor not in reads }
  update {
    reads = reads + cursor
    count = count + 1
  }
}",
        true,
    );
    assert_eq!(
        format!("{:?}", parse(&including)),
        format!("{:?}", parse(&expanded))
    );
}

#[test]
fn the_own_guard_cannot_show_that_a_header_argument_is_one_value() {
    for including in [
        "behavior t() includes read(cursor) { guard { some cursor } }",
        "behavior t() includes read(cursor) {}",
    ] {
        let message = rejected(&lone_cursor(including, false));
        assert!(
            message.contains(
                "t: argument 1 of read needs one value of Handler; t's own guard is checked after its includes, so check it with `some` in `when { … } includes read(…)`"
            ),
            "{message}"
        );
    }
}

#[test]
fn nested_includes_follow_the_same_order() {
    // m passes its parameter on; t's own guard still comes after m's.
    let message = rejected(&lone_cursor(
        "behavior m(h: Handler) includes read(h) {}
behavior t() includes m(cursor) { guard { some cursor } }",
        false,
    ));
    assert!(
        message.contains("t: argument 1 of m needs one value of Handler"),
        "{message}"
    );
    // A behavior whose one alternative checks presence can be included.
    let including = lone_cursor(
        "behavior m() {
  when { some cursor } includes read(cursor)
}
behavior t() includes m() {
  update { ti = ti + 1 }
}",
        false,
    );
    let expanded = lone_cursor(
        "behavior t() {
  guard { some cursor, cursor not in reads }
  update {
    reads = reads + cursor
    count = count + 1
    ti = ti + 1
  }
}",
        true,
    );
    assert_eq!(
        format!("{:?}", parse(&including)),
        format!("{:?}", parse(&expanded))
    );
}

const ALTERNATIVES: &str = "behavior t() {
  guard { ti < 2 }
  when { mode = On } includes read(cursor)
  or when { mode = Off } includes switch(On)
  update { ti = ti + 1 }
}";

const SPLIT: &str = "behavior t_read() {
  guard { ti < 2, mode = On, cursor not in reads }
  update {
    reads = reads + cursor
    count = count + 1
    ti = ti + 1
  }
}
behavior t_switch() {
  guard { ti < 2, mode = Off, On != mode }
  update {
    mode = On
    ti = ti + 1
  }
}";

// #275: each alternative is one action of the checked model, with the
// shared guard, its condition, its includes and the shared update.
#[test]
fn each_alternative_is_one_action() {
    same(ALTERNATIVES, SPLIT, &["read", "switch"]);
    let model = parse(&model(ALTERNATIVES));
    let behaviors = model.actions.iter().map(|a| (&*a.name, &*a.behavior));
    assert!(behaviors.eq([("t_read", "t"), ("t_switch", "t")]));
}

#[test]
fn fairness_of_a_behavior_with_alternatives_is_fairness_of_their_disjunction() {
    same(
        &format!("{ALTERNATIVES}\nfairness weak t"),
        &format!("{SPLIT}\nfairness weak (t_read | t_switch)"),
        &["read", "switch"],
    );
    same(
        &format!("{ALTERNATIVES}\nleads_to Done with {{ strong t }} {{ ti = 0 }} {{ ti = 2 }}"),
        &format!(
            "{SPLIT}\nleads_to Done with {{ strong (t_read | t_switch) }} {{ ti = 0 }} {{ ti = 2 }}"
        ),
        &["read", "switch"],
    );
}

#[test]
fn a_transition_on_a_behavior_with_alternatives_is_on_every_alternative() {
    let model = parse(&model(&format!(
        "{ALTERNATIVES}\ntransition Advances on t {{ after(ti) = before(ti) + 1 }}"
    )));
    assert_eq!(model.transitions[0].actions, ["t_read", "t_switch"]);
}

#[test]
fn alternatives_that_include_the_same_behavior_are_numbered() {
    let model = parse(&model(
        "behavior t() {
  when { mode = On } includes read(A)
  or when { mode = Off } includes read(B)
  or when { ti = 1 } includes read(A), switch(On)
}",
    ));
    let names: Vec<&str> = model.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["t_read_1", "t_read_2", "t_read_switch"]);
}

#[test]
fn alternatives_are_checked() {
    for (including, expected) in [
        (
            "behavior t() {
  when { mode = missing } includes read(A)
  or when { mode = Off } includes switch(On)
}",
            "unknown name missing",
        ),
        (
            "behavior t() {
  when { mode = On } includes read(A)
  or when { mode = Off } includes switch(On)
}
behavior u() includes t() {}",
            "u includes t, which has alternatives; include the behavior of one alternative",
        ),
        (
            "behavior t() {
  when { mode = On } includes read(A)
  or when { mode = Off } includes switch(On)
}
behavior t_read() {}",
            "t: alternative t_read is already declared; rename one",
        ),
        (
            "behavior t(h: Handler) {
  when { mode = On } includes read(h)
  or when { mode = Off } includes switch(On)
}
fairness weak t(*)",
            "fairness weak t(*): t has alternatives; per-argument fairness of several actions is not supported",
        ),
        (
            "behavior t() {
  when { mode = On } includes read(A)
  or when { mode = Off } includes switch(On)
  update { count = 0 }
}",
            "t: count assigned twice",
        ),
    ] {
        let message = error(including);
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

// `not step a, b` (issue #270), the lowered form of `instance fc = C steps …`:
// the named behaviors run only through `includes`.

#[test]
fn a_behavior_that_is_not_a_step_is_left_out_and_can_still_be_included() {
    same("not step switch", "", &["switch"]);
    same(
        "not step switch
behavior traceSwitch(m: Mode) includes switch(m) {
  update { ti = ti + 1 }
}",
        "behavior traceSwitch(m: Mode) {
  guard { m != mode }
  update {
    mode = m
    ti = ti + 1
  }
}",
        &["switch"],
    );
    // A behavior both included and named by `not step` is removed once.
    same(
        "not step read, switch
behavior traceRead(x: Handler) includes read(x) {}",
        "behavior traceRead(x: Handler) {
  guard { x not in reads }
  update {
    reads = reads + x
    count = count + 1
  }
}",
        &["read", "switch"],
    );
}

#[test]
fn not_step_names_each_known_behavior_once() {
    assert_eq!(
        error("not step nope"),
        "not step names unknown behavior nope"
    );
    assert_eq!(
        error("not step switch, switch"),
        "not step names switch twice"
    );
    assert_eq!(
        error("not step switch\nfairness weak switch"),
        "fairness refers to switch, which is not a step; it runs only through includes"
    );
    assert_eq!(
        error("not step switch\ntransition Flips on switch { after(mode) != mode }"),
        "transition Flips refers to switch, which is not a step; it runs only through includes"
    );
}

#[test]
fn a_source_that_ends_inside_an_include_list_is_a_diagnostic() {
    for tail in [
        "behavior t() includes",
        "behavior t() includes read(A),",
        "behavior t() { when { mode = On } includes",
        "behavior t() { when { mode = On } includes read(A),",
    ] {
        // The behavior's own brace closes before the model's, so the
        // parser meets the end of the list, not of the model.
        let closing = if tail.contains('{') { "\n}" } else { "" };
        let source = BASE.replace(
            "INCLUDING\n  invariant Bounded { count <= 2 }\n  scope Int = 0..3\n",
            &format!("{tail}{closing}\n"),
        );
        let message = match idealis_syntax::parse_diagnostic(&source) {
            Ok(_) => panic!("accepted:\n{source}"),
            Err(diagnostic) => diagnostic.error.message,
        };
        assert!(message.contains("expected"), "{tail}: {message}");
    }
}

#[test]
fn arguments_that_double_at_each_include_level_hit_the_size_limit() {
    let mut chain = String::from("behavior f0(x: Int) { guard { x < 3 } }\n");
    for level in 1..40 {
        chain.push_str(&format!(
            "behavior f{level}(x: Int) includes f{}(x + x) {{}}\n",
            level - 1
        ));
    }
    let message = error(&chain);
    assert!(message.contains("size limit"), "{message}");
}

/// `x'` in the including behavior's update reads the value that an included
/// update gives `x` (#312): the checked model is the one with that value
/// written in its place.
#[test]
fn a_primed_name_reads_the_value_an_included_update_assigns() {
    same(
        "behavior traceRead(h: Handler) includes read(h) {
  update { ti = count' }
}",
        "behavior traceRead(h: Handler) {
  guard { h not in reads }
  update {
    reads = reads + h
    count = count + 1
    ti = count + 1
  }
}",
        &["read"],
    );
}

#[test]
fn a_primed_name_needs_an_included_update_that_assigns_it() {
    let message = error(
        "behavior traceRead(h: Handler) includes read(h) {
  update { ti = ti' }
}",
    );
    assert!(
        message.contains(
            "traceRead: ti' reads ti after the step, but no included behavior assigns it"
        ),
        "{message}"
    );
    let message = error(
        "behavior again(h: Handler) {
  guard { h not in reads }
  update { ti = count' }
}",
    );
    assert!(
        message.contains(
            "again: count' reads count after the step, but no included behavior assigns it"
        ),
        "{message}"
    );
}

#[test]
fn an_update_reads_the_state_after_the_step_only_through_a_prime() {
    let message = error(
        "behavior traceRead(h: Handler) includes read(h) {
  update { ti = after(count) }
}",
    );
    assert!(message.contains("write count'"), "{message}");
}

#[test]
fn a_model_built_outside_the_parser_cannot_read_the_state_after_the_step_in_an_update() {
    // Only the parser expands includes, which replaces `x'`; validation of
    // an IR model must not accept one it cannot replace.
    let mut model = parse(
        "model Primed {
  var x: one Nat
  var y: one Nat
  init { x = 0 y = 0 }
  behavior step() { update { x = 1 y = y } }
  scope Int = 0..1
}",
    );
    let (_, value) = model.actions[0]
        .assignments
        .iter_mut()
        .find(|(var, _)| var == "y")
        .unwrap();
    *value = idealis_syntax::Expr::At(
        idealis_syntax::Phase::After,
        Box::new(idealis_syntax::Expr::Name("x".to_owned())),
    );
    assert!(idealis_syntax::validate(model).is_err());
}

/// A balanced sum of `count` copies of `leaf`.
fn balanced_sum(leaf: &str, count: usize) -> String {
    if count == 1 {
        leaf.to_owned()
    } else {
        let half = count / 2;
        format!(
            "({} + {})",
            balanced_sum(leaf, half),
            balanced_sum(leaf, count - half)
        )
    }
}

#[test]
fn reading_an_included_value_with_a_prime_stays_within_the_declaration_size_limit() {
    // Each `x'` copies the included value, so the sources' sizes do not
    // bound the expanded update.
    let source = format!(
        "model Primed {{
  var x: one Int
  var y: one Int
  init {{ x = 0 y = 0 }}
  behavior fill() {{ update {{ x = {} }} }}
  behavior step() includes fill() {{ update {{ y = {} }} }}
  scope Int = 0..1
}}",
        balanced_sum("0", 512),
        balanced_sum("x'", 128),
    );
    let error = idealis_syntax::parse(&source).expect_err("over the limit");
    assert!(
        error
            .to_string()
            .contains("exceeds the declaration size limit"),
        "{error}"
    );
}
