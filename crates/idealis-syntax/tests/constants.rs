//! `const NAME: shape` (#319): a rel that every config must pin. A config
//! that leaves a const out is an error at the config, as TLC rejects a cfg
//! that leaves a CONSTANT unassigned. A plain `rel` stays free.

const BODY: &str = "var n: one Nat
init { n = 0 }
behavior step() {
  guard { n < limit }
  update { n = n + 1 }
}
reachable ReachesLimit { n = limit, n > 0 }
";

fn model(declaration: &str, rest: &str) -> String {
    format!("model Constants {{\n  {declaration}\n  {BODY}{rest}\n}}")
}

fn error(source: &str) -> idealis_syntax::ParseDiagnostic {
    match idealis_syntax::parse_diagnostic(source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic,
    }
}

/// The zero-based character offset of the first occurrence of `text`.
fn offset_of(source: &str, text: &str) -> usize {
    let byte = source.find(text).unwrap_or_else(|| panic!("{text}"));
    source[..byte].chars().count()
}

#[test]
fn a_config_that_leaves_a_const_unpinned_is_an_error_at_the_config() {
    let source = model(
        "const limit: one Nat",
        "config intended { limit = 2, scope Int = 0..2 }\nconfig forgot { scope Int = 0..2 }\n",
    );
    let diagnostic = error(&source);
    assert_eq!(
        diagnostic.error.message,
        "config forgot: const limit is not pinned; every config pins a const with limit = value"
    );
    assert_eq!(diagnostic.offset, Some(offset_of(&source, "config forgot")));
}

#[test]
fn every_config_pinning_a_const_is_accepted_and_the_const_is_marked() {
    let source = model(
        "const limit: one Nat",
        "config two { limit = 2, scope Int = 0..2 }\nconfig single { limit = 1, scope Int = 0..2 }\n",
    );
    let parsed = idealis_syntax::parse(&source).unwrap();
    let limit = parsed.relation("limit").unwrap();
    assert!(limit.constant && !limit.var);
    let configured = parsed.configured("single").unwrap();
    assert!(configured.relation("limit").unwrap().constant);
}

#[test]
fn a_plain_rel_that_a_config_leaves_out_stays_free() {
    let source = model(
        "rel limit: one Nat",
        "config intended { limit = 2, scope Int = 0..2 }\nconfig forgot { scope Int = 0..2 }\n",
    );
    let parsed = idealis_syntax::parse(&source).unwrap();
    assert!(!parsed.relation("limit").unwrap().constant);
}

#[test]
fn a_const_without_configs_needs_a_fact_that_pins_it() {
    let source = model("const limit: one Nat", "scope Int = 0..2\n");
    let diagnostic = error(&source);
    assert_eq!(
        diagnostic.error.message,
        "const limit is not pinned; a model without configs pins it with fact { limit = value }"
    );
    assert_eq!(diagnostic.offset, Some(offset_of(&source, "const limit")));
    // A fact that only constrains the value does not pin it.
    let bounded = model(
        "const limit: one Nat",
        "fact { limit > 1, limit < 3 }\nscope Int = 0..2\n",
    );
    assert!(
        error(&bounded)
            .error
            .message
            .starts_with("const limit is not pinned")
    );
    for pin in [
        "fact { limit = 2 }",
        "fact { limit = 1 + 1 }",
        "derive two = 2\nfact { limit = two }",
    ] {
        let pinned = model(
            "const limit: one Nat",
            &format!("{pin}\nscope Int = 0..2\n"),
        );
        idealis_syntax::parse(&pinned).unwrap_or_else(|error| panic!("{pin}: {error}"));
    }
}

#[test]
fn a_fact_pin_counts_in_every_config() {
    let source = model(
        "const limit: one Nat",
        "fact { limit = 2 }\nconfig small { scope Int = 0..2 }\n",
    );
    idealis_syntax::parse(&source).unwrap();
}

#[test]
fn consts_of_every_shape_are_pinned_like_rels() {
    let source = "model Shapes {
  enum Lock = L1 | L2
  enum Actor = A1 | A2
  const owner: Lock -> one Actor
  const allowed: set Actor
  const spare: lone Actor
  const cap: one Nat
  var held: set Lock
  init { no held }
  behavior take(l: Lock) {
    guard { l not in held, l.owner in allowed, #held < cap }
    update { held = held + l }
  }
  reachable Both { held = Lock }
  config wide { L1.owner = A1, L2.owner = A2, allowed = Actor, no spare, cap = 2, scope Int = 0..2 }
  config narrow { owner = L1 -> A1 + L2 -> A1, allowed = {A1}, spare = A2, cap = 1, scope Int = 0..2 }
}\n";
    let parsed = idealis_syntax::parse(source).unwrap();
    for name in ["owner", "allowed", "spare", "cap"] {
        assert!(parsed.relation(name).unwrap().constant, "{name}");
    }
    let partial = source.replace(", no spare", "");
    let diagnostic = error(&partial);
    assert_eq!(
        diagnostic.error.message,
        "config wide: const spare is not pinned; every config pins a const with spare = value"
    );
}

#[test]
fn const_is_still_a_name_outside_a_declaration_start() {
    let source = "model Named {
  data Entry = { const: Nat }
  var const: one Nat
  var log: set Entry
  init { const = 0, no log }
  behavior bump() {
    guard { const < 1 }
    update {
      const = const + 1
      log = log + Entry { const: const }
    }
  }
  reachable Bumped { const = 1 }
  scope Int = 0..1
}\n";
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn a_const_cannot_be_written() {
    let source = model(
        "const limit: one Nat",
        "behavior raise() { update { limit = 3 } }\nconfig c { limit = 2, scope Int = 0..3 }\n",
    );
    assert!(idealis_syntax::parse(&source).is_err());
}

#[test]
fn a_model_built_outside_the_parser_pins_its_consts_with_facts() {
    let source = model(
        "const limit: one Nat",
        "config c { limit = 2, scope Int = 0..2 }\n",
    );
    let configured = idealis_syntax::parse(&source)
        .unwrap()
        .configured("c")
        .unwrap();
    idealis_syntax::validate(configured.clone()).unwrap();
    let mut unpinned = configured;
    unpinned.facts.clear();
    let error = idealis_syntax::validate(unpinned).unwrap_err();
    assert_eq!(
        error.message,
        "const limit is not pinned; a model without configs pins it with fact { limit = value }"
    );
}

#[test]
fn a_const_pinned_to_a_rel_name_is_a_pin_without_a_fixed_value() {
    let source = model(
        "const limit: one Nat\nrel other: one Nat",
        "config c { limit = other, other = 1, scope Int = 0..2 }\n",
    );
    let diagnostic = error(&source);
    assert!(
        diagnostic
            .error
            .message
            .starts_with("config c: a pin needs a fixed value"),
        "{}",
        diagnostic.error.message
    );
}

fn unpinned(source: &str, name: &str) {
    let message = error(source).error.message;
    assert!(
        message.contains(&format!("const {name} is not pinned")),
        "{message}\n{source}"
    );
}

fn accepted(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// Only a conjunct of a fact pins; a fact under `or`, `implies`, `not` or a
/// quantifier constrains the value without fixing it.
#[test]
fn a_fact_under_a_connective_or_a_quantifier_does_not_pin() {
    for fact in [
        "fact { limit = 2 or limit = 1 }",
        "fact { limit > 0 implies limit = 2 }",
        "fact { not (limit = 1) }",
        "fact { all x: Bool | limit = 1 }",
    ] {
        unpinned(
            &model(
                "const limit: one Nat",
                &format!("{fact}\nscope Int = 0..3\n"),
            ),
            "limit",
        );
    }
}

#[test]
fn no_c_in_a_fact_pins_a_const_without_configs() {
    accepted(&model(
        "const spare: lone Bool\nconst limit: one Nat",
        "fact { no spare, limit = 2 }\nscope Int = 0..3\n",
    ));
}

#[test]
fn a_pin_through_a_derive_of_a_free_rel_does_not_pin() {
    unpinned(
        &model(
            "const limit: one Nat\nrel free: one Nat\nderive f = free",
            "fact { limit = f }\nscope Int = 0..3\n",
        ),
        "limit",
    );
}

/// Pins do not depend on which properties a config checks (#304).
#[test]
fn a_config_must_pin_a_const_whatever_it_checks() {
    let checks = model(
        "const limit: one Nat",
        "invariant Small { n <= 3 }\nconfig a { scope Int = 0..3, checks { Small } }\n",
    );
    let diagnostic = error(&checks);
    assert!(
        diagnostic
            .error
            .message
            .starts_with("config a: const limit is not pinned"),
        "{}",
        diagnostic.error.message
    );
    // `limit` is read only by an unchecked property.
    let unchecked = "model U {
  const limit: one Nat
  var n: one Nat
  init { n = 0 }
  behavior step() { guard { n < 2 } update { n = n + 1 } }
  invariant A { n <= 2 }
  unchecked invariant B { n <= limit }
  config a { scope Int = 0..3 }
  config b { limit = 1, scope Int = 0..3, checks { B } }
}\n";
    let diagnostic = error(unchecked);
    assert!(
        diagnostic
            .error
            .message
            .starts_with("config a: const limit is not pinned"),
        "{}",
        diagnostic.error.message
    );
    assert_eq!(diagnostic.offset, Some(offset_of(unchecked, "config a")));
}

const OWNED: &str = "enum Lock = L1 | L2
enum Actor = A1 | A2
const owner: Lock -> one Actor
var held: set Lock
init { no held }
behavior take(l: Lock) { guard { l.owner = A1 } update { held = held + l } }
reachable Both { held = Lock }
";

/// The model of `OWNED` with `rest` among its declarations.
fn owned(rest: &str) -> String {
    format!("model Owned {{\n  {OWNED}{rest}}}\n")
}

/// `L1.owner = A1, L2.owner = A2` in a fact pins `owner` as the same pins
/// in a config do.
#[test]
fn per_member_pins_in_a_fact_pin_a_const() {
    accepted(&owned("fact { L1.owner = A1, L2.owner = A2 }\n"));
    accepted(&owned("fact { L1.owner = A1 }\nfact { L2.owner = A2 }\n"));
    let partial = owned("fact { L1.owner = A1 }\n");
    let diagnostic = error(&partial);
    assert_eq!(
        diagnostic.error.message,
        "owner pins L1 but not L2; pin every member of Lock"
    );
    assert_eq!(diagnostic.offset, Some(offset_of(&partial, "const owner")));
    // With configs, a partial fact pin is completed by nothing: the config
    // that pins no member reports it.
    let configured = owned("fact { L1.owner = A1 }\nconfig c { }\n");
    assert_eq!(
        error(&configured).error.message,
        "config c: owner pins L1 but not L2; pin every member of Lock"
    );
}

/// A pin may read consts that are pinned already, in any order.
#[test]
fn a_pin_may_read_pinned_consts() {
    for pins in [
        "fact { k = 1, limit = k, j = 0 }",
        "fact { limit = k, k = 1, j = 0 }",
        "fact { limit = k + 1, k = 1, j = 0 }",
        "fact { limit = j, j = k, k = 2 }",
    ] {
        accepted(&model(
            "const limit: one Nat\nconst k: one Nat\nconst j: one Nat",
            &format!("{pins}\nscope Int = 0..3\n"),
        ));
    }
    let configured = model(
        "const limit: one Nat\nconst k: one Nat",
        "config a { k = 2, limit = k, scope Int = 0..3 }\nconfig b { limit = k + 1, k = 1, scope Int = 0..3 }\n",
    );
    let parsed = accepted(&configured);
    // The config's pins are fixed values once the consts they read are.
    let pins = &parsed.configs[0].pins;
    assert!(
        format!("{pins:?}").contains("Literal(2)")
            && !format!("{:?}", pins[1]).contains("Name(\"k\")"),
        "{pins:?}"
    );
}

#[test]
fn pins_that_read_each_other_in_a_cycle_are_an_error() {
    let cycle = model(
        "const limit: one Nat\nconst k: one Nat",
        "fact { limit = k, k = limit }\nscope Int = 0..3\n",
    );
    assert_eq!(
        error(&cycle).error.message,
        "the pins of k, limit read each other in a cycle; pin one of them to a fixed value"
    );
    let own = model(
        "const limit: one Nat",
        "fact { limit = limit }\nscope Int = 0..3\n",
    );
    assert_eq!(
        error(&own).error.message,
        "the pins of limit read each other in a cycle; pin one of them to a fixed value"
    );
    let configured = model(
        "const limit: one Nat\nconst k: one Nat",
        "config a { limit = k, k = limit, scope Int = 0..3 }\n",
    );
    assert_eq!(
        error(&configured).error.message,
        "config a: the pins of k, limit read each other in a cycle; pin one of them to a fixed value"
    );
}

#[test]
fn a_pin_that_reads_a_free_rel_or_a_var_stays_unpinned() {
    unpinned(
        &model(
            "const limit: one Nat\nrel free: one Nat",
            "fact { limit = free }\nscope Int = 0..3\n",
        ),
        "limit",
    );
    // `limit = k` pins either one by the other, so neither has a value.
    assert_eq!(
        error(&model(
            "const limit: one Nat\nconst k: one Nat",
            "fact { limit = k }\nscope Int = 0..3\n",
        ))
        .error
        .message,
        "the pins of k, limit read each other in a cycle; pin one of them to a fixed value"
    );
    let read_var = model(
        "const limit: one Nat",
        "fact { limit = n }\nscope Int = 0..3\n",
    );
    assert!(idealis_syntax::parse(&read_var).is_err());
}

fn listed(list: &str) -> String {
    format!(
        "model Listed {{\n  var n: one Nat\n  init {{ n = 0 }}\n  {list}\n  unchecked invariant J {{ n = 0 }}\n  scope Int = 0..1\n}}\n"
    )
}

/// After a list's `|`, a word that may name a member is a member when the
/// next line starts with `unchecked <property>`, as when it starts with a
/// declaration (#304).
#[test]
fn a_member_before_an_unchecked_property_on_the_next_line_ends_its_list() {
    for member in ["const", "unchecked"] {
        for list in [
            format!("enum E = A | {member}"),
            format!("variant E = A | {member}"),
        ] {
            let parsed = accepted(&listed(&list));
            assert!(parsed.unchecked.contains("J"), "{list}");
        }
    }
    // `rel` and `var` never name a member; the error is the one a following
    // declaration gives, not a declaration read from the keyword.
    for member in ["rel", "var"] {
        let source = listed(&format!("enum E = A | {member}"));
        assert_eq!(
            error(&source).error.message,
            format!("expected a name, got {member:?}"),
        );
        let declared = source.replace("unchecked invariant J", "invariant J");
        assert_eq!(
            error(&declared).error.message,
            format!("expected a name, got {member:?}"),
        );
    }
}

/// `#members = n` reads the const `members` inside a count (CodeRabbit on
/// #327), as `n = #members` does.
#[test]
fn a_pin_may_read_a_const_inside_a_count() {
    for pins in [
        "fact { members = true, #members = n }",
        "fact { members = true, n = #members }",
    ] {
        accepted(&format!(
            "model Counted {{\n  const members: set Bool\n  const n: one Nat\n  var m: one Nat\n  init {{ m = 0 }}\n  reachable R {{ m = n }}\n  {pins}\n  scope Int = 0..2\n}}\n"
        ));
    }
}

/// When both sides of a pin are consts, either one fixes the other.
#[test]
fn a_pin_between_two_consts_fixes_either_one() {
    for pins in [
        "fact { a = 1, a = b }",
        "fact { a = 1, b = a }",
        "fact { a = b, b = 1 }",
    ] {
        accepted(&model(
            "const limit: one Nat\nconst a: one Nat\nconst b: one Nat",
            &format!("{pins}\nfact {{ limit = 2 }}\nscope Int = 0..2\n"),
        ));
    }
}

/// Members whose pins read each other are a cycle, not a partial pin.
#[test]
fn per_member_pins_that_read_each_other_are_a_cycle() {
    let source = "model Members {
  enum Lock = L1 | L2
  const a: Lock -> one Nat
  const b: Lock -> one Nat
  var n: one Nat
  init { n = 0 }
  reachable R { n = L1.a }
  fact { L1.a = L1.b, L2.a = L2.b, L1.b = L1.a, L2.b = L2.a }
  scope Int = 0..2
}\n";
    assert_eq!(
        error(source).error.message,
        "the pins of a, b read each other in a cycle; pin one of them to a fixed value"
    );
}

/// Substituting pinned consts is bounded: a chain that doubles its value
/// at every step is an error, not an exponential allocation.
#[test]
fn substituting_pins_is_bounded() {
    let steps = 14;
    let mut declarations = String::new();
    let mut facts = String::from("fact { c0 = true }\n");
    for step in 0..=steps {
        declarations.push_str(&format!("const c{step}: set Bool\n"));
        if step > 0 {
            let previous = step - 1;
            facts.push_str(&format!(
                "fact {{ c{step} = union(c{previous}, c{previous}) }}\n"
            ));
        }
    }
    let source = format!(
        "model Doubling {{\n  {declarations}var n: one Bool\n  init {{ n = true }}\n  reachable R {{ n in c{steps} }}\n  {facts}\n}}"
    );
    let message = error(&source).error.message;
    assert!(
        message.starts_with("the pin of c")
            && message.ends_with(
                "exceeds the parser's size limits once the consts it reads are substituted; \
                 a larger --limit nodes may allow it"
            ),
        "{message}"
    );
    let mut ints = String::from(
        "model Sums {\n  const k0: one Nat\n  var n: one Nat\n  init { n = 0 }\n  reachable R { n = k0 }\n  fact { k0 = 1 }\n",
    );
    for step in 1..=steps {
        let previous = step - 1;
        ints.push_str(&format!(
            "const k{step}: one Nat\nfact {{ k{step} = k{previous} + k{previous} }}\n"
        ));
    }
    ints.push_str("scope Int = 0..2\n}\n");
    let message = error(&ints).error.message;
    assert!(
        message.contains("exceeds the parser's size limits"),
        "{message}"
    );
}

/// A config may write a pin with the const on the right, as a fact may.
#[test]
fn a_config_pin_may_put_the_const_on_the_right() {
    let source = "model Flag {
  const enabled: one Bool
  var on: one Bool
  init { on = false }
  behavior flip() { guard { enabled } update { on = true } }
  reachable On { on }
  config c { false = enabled }
  config d { enabled = true }
}\n";
    let parsed = accepted(source);
    let reversed = format!("{:?}", parsed.configs[0].pins);
    let written = format!(
        "{:?}",
        accepted(&source.replace("false = enabled", "enabled = false")).configs[0].pins
    );
    assert_eq!(reversed, written);
}

/// A config pin `limit = k` that reads a const a fact pins is the same pin
/// as `limit = 2`, though `k = limit` now pins `k` as well.
#[test]
fn a_config_pin_between_two_consts_keeps_its_const() {
    let source = |pin: &str| {
        model(
            "const limit: one Nat\nconst k: one Nat",
            &format!("fact {{ k = 2 }}\nconfig c {{ {pin}, scope Int = 0..2 }}\n"),
        )
    };
    let read = accepted(&source("limit = k"));
    let written = accepted(&source("limit = 2"));
    assert_eq!(read.configs[0].pins, written.configs[0].pins);
}

/// The bound on substitution holds inside a config too.
#[test]
fn substituting_config_pins_is_bounded() {
    let mut source = String::from(
        "model Sums {\n  const k0: one Nat\n  var n: one Nat\n  init { n = 0 }\n  reachable R { n = k0 }\n  fact { k0 = 1 }\n",
    );
    let mut pins = Vec::new();
    for step in 1..=14 {
        let previous = step - 1;
        source.push_str(&format!("const k{step}: one Nat\n"));
        pins.push(format!("k{step} = k{previous} + k{previous}"));
    }
    source.push_str(&format!(
        "config c {{ {}, scope Int = 0..2 }}\n}}\n",
        pins.join(", ")
    ));
    let message = error(&source).error.message;
    assert!(
        message.starts_with("config c: the pin of k")
            && message.contains("exceeds the parser's size limits"),
        "{message}"
    );
}

/// Every value a config can pin with `c = value` may also be written on the
/// left, including integers, which parse as an integer comparison: `1 = k`,
/// `-1 = k`, `1 + 2 = k` and `#s = k` mean the same as `k = 1`, `k = -1`,
/// `k = 1 + 2` and `k = #s`. A comparison that names no rel on either side
/// is still not a pin.
#[test]
fn a_reversed_config_pin_reads_like_the_forward_one() {
    let source = |pins: &str| {
        format!(
            "model Reversed {{
  enum C = X | Y
  data P = {{ x: Nat }}
  variant O = Packed | Sent(C)
  const k: one Int
  const s: set Bool
  const p: one P
  const o: one O
  var n: one Bool
  init {{ n = true }}
  reachable R {{ n }}
  config c {{ {pins}, scope Int = -1..3 }}
}}\n"
        )
    };
    let shared = "s = true + false, p = P { x: 1 }, o = Sent(X)";
    for (reversed, forward) in [
        ("1 = k", "k = 1"),
        ("-1 = k", "k = -1"),
        ("1 + 2 = k", "k = 1 + 2"),
        ("#s = k", "k = #s"),
    ] {
        let read = accepted(&source(&format!("{reversed}, {shared}")));
        let written = accepted(&source(&format!("{forward}, {shared}")));
        assert_eq!(read.configs[0].pins, written.configs[0].pins, "{reversed}");
    }
    let read = accepted(&source(
        "1 = k, true + false = s, P { x: 1 } = p, Sent(X) = o",
    ));
    let written = accepted(&source(&format!("k = 1, {shared}")));
    assert_eq!(read.configs[0].pins, written.configs[0].pins);
    for not_a_pin in ["1 = 2", "k < 2"] {
        assert_eq!(
            error(&source(&format!("{not_a_pin}, k = 1, {shared}")))
                .error
                .message,
            "config c: a pin is `rel = value` or `Member.rel = value`",
            "{not_a_pin}"
        );
    }
}
