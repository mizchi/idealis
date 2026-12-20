//! `sum(x: S | e)` (plan 0166): typing and conservative integer bounds.

fn model(scope: &str, property: &str) -> String {
    format!(
        "model Ledger {{
  enum Month = M1 | M2 | M3
  rel amount: Month -> one Int
  var paid: set Month
  var total: one Int
  init {{ no paid }}
  invariant P {{ {property} }}
  scope Int = {scope}
}}\n"
    )
}

fn error(scope: &str, property: &str) -> String {
    match idealis_syntax::parse(&model(scope, property)) {
        Ok(_) => panic!("accepted {property}"),
        Err(error) => error.message,
    }
}

#[test]
fn the_sort_of_the_domain_is_recorded() {
    let parsed = idealis_syntax::parse(&model("0..7", "sum(m: paid | m.amount) <= 7")).unwrap();
    let text = format!("{:?}", parsed.checks[0].formula);
    assert!(
        text.contains("Sum(\"m\", \"Month\", Name(\"paid\")"),
        "{text}"
    );
}

#[test]
fn the_body_must_be_one_integer_per_binding() {
    let message = error("0..7", "sum(m: Month | paid) = 0");
    assert!(
        message.contains("sum needs exactly one integer for each binding"),
        "{message}"
    );
    let message = error("0..7", "sum(m: Month | m) = 0");
    assert!(message.contains("This value is Set[Month]"), "{message}");
}

#[test]
fn the_domain_must_be_atoms() {
    let message = error("0..7", "sum(m: amount | 1) = 0");
    assert!(
        message.contains("sum ranges over a sort or a set of atoms"),
        "{message}"
    );
    let message = error("0..7", "sum(n: Nat | n) = 0");
    assert!(message.contains("Nat is a sort of values"), "{message}");
}

#[test]
fn the_variable_must_not_shadow_a_name() {
    let message = error("0..7", "sum(paid: Month | 1) = 0");
    assert!(message.contains("paid shadows another name"), "{message}");
}

#[test]
fn the_bound_counts_every_atom_of_the_sort() {
    // Each of the three months may add up to the scope's maximum, so three
    // times a third of the 64-bit range still fits and a larger maximum
    // does not.
    let range = |high: i64| format!("{}..{high}", high - 10);
    let third = i64::MAX / 3;
    idealis_syntax::parse(&model(&range(third), "sum(m: Month | m.amount) >= total")).unwrap();
    let message = error(&range(third + 1), "sum(m: Month | m.amount) >= total");
    assert!(
        message.contains("may exceed the supported integer range"),
        "{message}"
    );
    // A negative body bounds the sum from below.
    let low = |low: i64| format!("{low}..{}", low + 10);
    idealis_syntax::parse(&model(&low(i64::MIN / 3), "sum(m: paid | total) <= total")).unwrap();
    let message = error(&low(i64::MIN / 3 - 1), "sum(m: paid | total) <= total");
    assert!(
        message.contains("may exceed the supported integer range"),
        "{message}"
    );
}

fn integers(property: &str) -> Result<idealis_syntax::Model, String> {
    idealis_syntax::parse(&format!(
        "model Integers {{
  var x: one Nat
  init {{ x = 0 }}
  invariant P {{ {property} }}
  scope Int = 0..0
}}\n"
    ))
    .map_err(|error| error.message)
}

fn assert_out_of_range(property: &str) {
    match integers(property) {
        Ok(_) => panic!("accepted {property}"),
        Err(message) => assert!(
            message.contains("may exceed the supported integer range"),
            "{property}: {message}"
        ),
    }
}

#[test]
fn an_explicit_sum_domain_counts_its_own_elements() {
    // The scope has one integer, the domain two: both are added.
    assert_out_of_range("sum(n: {1, 2} | 9223372036854775807) > 0");
    integers("sum(n: {1} | 9223372036854775807) > 0").unwrap();
    integers("sum(n: {1, 2} | 4611686018427387903) > 0").unwrap();
    // A duplicate element is one binding.
    integers("sum(n: {1, 1} | 9223372036854775807) > 0").unwrap();
}

#[test]
fn a_binder_body_ranges_over_its_explicit_domain() {
    let max = i64::MAX;
    for property in [
        format!("all n: {{{max}}} | n + 1 > n"),
        format!("some n: {{{max}}} | n + 1 > n"),
        format!("#select(n: {{{max}}} | n + 1 > n) = 1"),
        format!("sum(n: {{{max}}} | n + 1) > 0"),
        format!("all n: {{1, {max}}} | n + 1 > n"),
        format!("all n: {{{max}}} + {{1}} | n + 1 > n"),
        format!("all m: {{1}} | all n: {{{max}}} | n + m > n"),
    ] {
        assert_out_of_range(&property);
    }
    let below = i64::MAX - 1;
    integers(&format!("all n: {{{below}}} | n + 1 > n")).unwrap();
    integers(&format!("sum(n: {{{below}}} | n + 1) > 0")).unwrap();
    // A sibling binder of the same name ranges over the scope again.
    integers(&format!(
        "(all n: {{{max}}} | n > 0) and (all n: Nat | n + 1 > n)"
    ))
    .unwrap();
}

#[test]
fn a_binder_over_value_literals_ranges_over_their_integers() {
    let property = |formula: &str| {
        idealis_syntax::parse(&format!(
            "model Values {{
  data Pair = {{ a: Int, b: Int }}
  var pairs: set Pair
  init {{ no pairs }}
  invariant P {{ {formula} }}
  scope Int = 0..0
}}\n"
        ))
        .map_err(|error| error.message)
    };
    let max = i64::MAX;
    for formula in [
        format!("all r: {{Pair {{ a: {max}, b: 0 }}}} | r.a + 1 > r.a"),
        format!("all r: pairs + Pair {{ a: {max}, b: 0 }} | r.a + 1 > r.a"),
        format!("sum(r: {{Pair {{ a: {max}, b: 0 }}}} | r.a + 1) > 0"),
    ] {
        match property(&formula) {
            Ok(_) => panic!("accepted {formula}"),
            Err(message) => assert!(
                message.contains("may exceed the supported integer range"),
                "{formula}: {message}"
            ),
        }
    }
    let below = i64::MAX - 1;
    property(&format!(
        "all r: {{Pair {{ a: {below}, b: 0 }}}} | r.a + 1 > r.a"
    ))
    .unwrap();
    property("all r: pairs | r.a + 1 > r.a").unwrap();
}
