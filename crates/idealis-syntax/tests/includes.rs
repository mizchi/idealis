//! `behavior b(params) includes a(args) { … }` (issue #247): the checked
//! model is the one with a's guard and update written into b, and a is no
//! longer a step of its own.

const BASE: &str = "model Includes
enum Handler = A | B
enum Mode = On | Off
var reads: set Handler
var count: one Nat
var ti: one Nat
var mode: one Mode
init { no reads, count = 0, ti = 0, mode = Off }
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
";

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
        let end = start + by_hand[start..].find("\n}\n").unwrap() + 3;
        by_hand.replace_range(start..end, "");
    }
    let parsed = parse(&model(including));
    let expected = parse(&by_hand);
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
            "t: argument m of read is a Mode, not a Handler",
        ),
        (
            "behavior t() includes read(On) {}",
            "t: argument On of read is not a parameter of t or a member of Handler",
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
    let message = error(
        "behavior traceRead(h: Handler) includes read(h) {}
transition Grows on read { after(count) > count }",
    );
    assert!(
        message.contains("transition Grows refers to read, which traceRead includes"),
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
    let head = "model Domains
enum Handler = A | B
var reads: set Handler
var picked: set Handler
init { no reads, no picked }
";
    let tail = "scope Int = 0..2\n";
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
        error("not step switch\ntransition Flips on switch { mode' != mode }"),
        "transition Flips refers to switch, which is not a step; it runs only through includes"
    );
}
