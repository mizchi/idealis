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
    format!("model Constants\n{declaration}\n{BODY}{rest}")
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
    let source = "model Shapes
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
";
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
    let source = "model Named
record Entry { const: Nat }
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
";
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
