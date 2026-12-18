//! Surface forms that parse to the same model as an older spelling (plan 0164).

fn same(new: &str, old: &str) {
    assert_ne!(new, old, "the replacement did not apply");
    let parsed = idealis_syntax::parse(new).unwrap_or_else(|error| panic!("{error}\n{new}"));
    let expected = idealis_syntax::parse(old).unwrap_or_else(|error| panic!("{error}\n{old}"));
    assert_eq!(format!("{parsed:?}"), format!("{expected:?}"));
}

const BASE: &str = "model Trail {
  enum Status = Draft | Done
  enum User = U1 | U2
  enum Group = G1 | G2
  variant Result = Ok(User) | Failed
  data Pair = { left: User, right: User }
  sequence Log = User, max = 2
  var status: one Status
  var member: User -> set Group
  var admin: set Group
  var pair: lone Pair
  var log: one Log
  init { status = Draft, no member, admin = G1, no pair, log = Log[] }
  behavior join(u: User, g: Group) {
    guard { g not in u.member }
    update { member = member + u -> g }
  }
  behavior remember(a: User, b: User) {
    update {
      pair = Pair { left: a, right: b }
      log = Log[a, b]
    }
  }
  invariant NoAdmins { all u: User | all g: Group | g in admin implies g not in u.member }
  invariant Some2 { some u: User | some v: User | u != v }
  scope Int = 0..2, steps = 3
}\n";

#[test]
fn record_values_take_a_trailing_comma() {
    same(
        &BASE.replace(
            "Pair { left: a, right: b }",
            "Pair {\n      left: a,\n      right: b,\n    }",
        ),
        BASE,
    );
}

#[test]
fn sequences_parameters_and_scope_take_a_trailing_comma() {
    let new = BASE
        .replace("Log[a, b]", "Log[a, b,]")
        .replace(
            "behavior remember(a: User, b: User)",
            "behavior remember(\n  a: User,\n  b: User,\n)",
        )
        .replace(
            "scope Int = 0..2, steps = 3",
            "scope Int = 0..2, steps = 3,",
        );
    same(&new, BASE);
}

#[test]
fn enum_and_variant_alternatives_take_leading_and_trailing_bars() {
    let new = BASE
        .replace(
            "enum Status = Draft | Done",
            "enum Status =\n  | Draft\n  | Done",
        )
        .replace("enum User = U1 | U2", "enum User = U1 | U2 |")
        .replace(
            "variant Result = Ok(User) | Failed",
            "variant Result =\n  | Ok(User)\n  | Failed\n  |",
        );
    same(&new, BASE);
}

#[test]
fn a_trailing_bar_before_any_declaration_ends_the_list() {
    let new = BASE.replace("enum Group = G1 | G2", "enum Group = G1 | G2 |");
    same(&new, BASE);
    let last = "model Last {\n  enum A = X | Y |\n}";
    same(last, "model Last {\n  enum A = X | Y\n}");
}

#[test]
fn a_quantifier_binds_several_variables_of_different_sorts() {
    let new = BASE.replace(
        "all u: User | all g: Group | g in admin",
        "all u: User, g: Group | g in admin",
    );
    same(&new, BASE);
}

#[test]
fn a_quantifier_binds_several_variables_of_one_sort() {
    let new = BASE.replace(
        "some u: User | some v: User | u != v",
        "some u, v: User | u != v",
    );
    same(&new, BASE);
    let mixed = BASE.replace(
        "invariant Some2 { some u: User | some v: User | u != v }",
        "invariant Some2 { some u, v: User, g: Group | u != v and g in admin }",
    );
    let nested = BASE.replace(
        "invariant Some2 { some u: User | some v: User | u != v }",
        "invariant Some2 { some u: User | some v: User | some g: Group | u != v and g in admin }",
    );
    same(&mixed, &nested);
}

#[test]
fn a_comma_after_the_body_still_separates_conditions() {
    let new = BASE.replace(
        "invariant Some2 { some u: User | some v: User | u != v }",
        "invariant Some2 { some u, v: User | u != v, some admin }",
    );
    let old = BASE.replace(
        "invariant Some2 { some u: User | some v: User | u != v }",
        "invariant Some2 { some u: User | some v: User | u != v, some admin }",
    );
    same(&new, &old);
}

const EXPECT: &str = "model Expect {
  enum User = U1 | U2
  var seen: set User
  init { no seen }
  behavior see(u: User) { update { seen = seen + u } }
  invariant Few expect violated { lone seen }
  reachable Nobody expect unreachable { some u: User | u in seen and u not in seen }
  reachable Both { seen = U1 + U2 }
  invariant Known { seen in User }
  transition Grows expect holds on see { before(seen) in seen }
  leads_to Settles(u: User) expect holds { u in seen } { u in seen }
}\n";

#[test]
fn a_property_states_its_expected_verdict() {
    use idealis_syntax::Expectation::{Holds, Reachable, Unreachable, Violated};
    let model = idealis_syntax::parse(EXPECT).unwrap();
    assert_eq!(model.expected("Few"), Some(Violated));
    assert_eq!(model.expected("Nobody"), Some(Unreachable));
    assert_eq!(model.expected("Both"), Some(Reachable));
    assert_eq!(model.expected("Known"), Some(Holds));
    assert_eq!(model.expected("Grows"), Some(Holds));
    assert_eq!(model.expected("Settles"), Some(Holds));
    assert_eq!(model.expected("Missing"), None);
    assert_eq!(model.expected(idealis_syntax::DECLARATIONS), Some(Holds));
    assert_eq!(Violated.as_str(), "violated");
}

#[test]
fn an_expectation_must_fit_the_kind_of_property() {
    let wrong = EXPECT.replace(
        "invariant Few expect violated",
        "invariant Few expect unreachable",
    );
    let error = idealis_syntax::parse(&wrong).unwrap_err().to_string();
    assert!(error.contains("Few"), "{error}");
    let wrong = EXPECT.replace("reachable Both {", "reachable Both expect holds {");
    assert!(idealis_syntax::parse(&wrong).is_err());
}

/// Words that start declarations were valid member names before trailing
/// bars, and still are when a member follows the bar.
#[test]
fn a_member_named_like_a_declaration_is_still_a_member() {
    for word in [
        "data",
        "rule",
        "term",
        "description",
        "entity",
        "behavior",
        "sequence",
        "variant",
        "transition",
        "belongs_to",
    ] {
        for source in [
            format!(
                "model M {{\n  enum Kind = code | {word}\n  var kind: one Kind\n  init {{ kind = code }}\n}}\n"
            ),
            format!("model M {{\n  enum Kind = code | {word}\n}}"),
            format!(
                "model M {{\n  enum P = P1\n  variant V = Code | {word}(P)\n  var v: lone V\n  init {{ no v }}\n}}\n"
            ),
            format!(
                "model M {{\n  variant V = Code | {word}\n  var v: lone V\n  init {{ no v }}\n}}\n"
            ),
        ] {
            let model = idealis_syntax::parse(&source)
                .unwrap_or_else(|error| panic!("{word}: {error}\n{source}"));
            let members: Vec<_> = model
                .enums
                .iter()
                .flat_map(|(_, members)| members.clone())
                .chain(
                    model
                        .variants
                        .iter()
                        .flat_map(|v| v.cases.iter().map(|c| c.tag.clone())),
                )
                .collect();
            assert!(
                members.contains(&word.to_owned()),
                "{word}: {members:?}\n{source}"
            );
        }
    }
}
