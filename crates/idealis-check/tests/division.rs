//! `a / b` rounds down and `a % b` is what is left (#384), as TLA+'s `\div`
//! and `%` do. Every checker answers the same table, written by hand.
use idealis_check::inductive::{Answer, DEFAULT_WORK, inductive};
use idealis_check::{Selection, Verdict, check};

/// (n, n / 3, n % 3).
const TABLE: &[(i64, i64, i64)] = &[
    (-7, -3, 2),
    (-6, -2, 0),
    (-5, -2, 1),
    (-4, -2, 2),
    (-3, -1, 0),
    (-2, -1, 1),
    (-1, -1, 2),
    (0, 0, 0),
    (1, 0, 1),
    (2, 0, 2),
    (3, 1, 0),
    (4, 1, 1),
    (5, 1, 2),
    (6, 2, 0),
    (7, 2, 1),
];

fn table(divisor: &str, wrong: bool) -> String {
    let mut rows = String::new();
    for &(n, quotient, rest) in TABLE {
        let quotient = quotient + i64::from(wrong && n == -7);
        rows +=
            &format!("    n = {n} implies n / {divisor} = {quotient} and n % {divisor} = {rest}\n");
    }
    format!(
        "model Table {{
  const three: one Nat
  fact {{ three = 3 }}
  var n: one Int
  init {{ n = -7 }}
  behavior up() {{ guard {{ n < 7 }} update {{ n = n + 1 }} }}
  invariant Rows {{
{rows}  }}
  scope Int = -7..7
}}"
    )
}

fn verdict(model: &idealis_model::Model, question: &str, checker: &str) -> Verdict {
    let report = check(
        model,
        question,
        &Selection::Named(checker.to_owned()),
        Default::default(),
    )
    .unwrap_or_else(|error| panic!("{checker}: {error}"));
    report.answers[0].verdict.clone()
}

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

#[test]
fn every_checker_rounds_down() {
    for divisor in ["3", "three"] {
        let model = idealis_model::parse(&table(divisor, false)).unwrap();
        let wrong = idealis_model::parse(&table(divisor, true)).unwrap();
        for checker in CHECKERS {
            assert_eq!(
                verdict(&model, "Rows", checker),
                Verdict::Holds,
                "{checker} {divisor}"
            );
            assert_eq!(
                verdict(&wrong, "Rows", checker),
                Verdict::Violated,
                "{checker} {divisor}"
            );
        }
    }
}

/// `*`, `/` and `%` bind alike, from the left, and more than `+`.
#[test]
fn precedence_follows_multiplication() {
    let source = "model M {
  var n: one Int
  init { n = 7 }
  behavior stay() { update { n = n } }
  invariant A { n / 2 * 2 = 6 and 2 * n / 4 = 3 and 1 + n / 2 = 4 and -n / 2 = -4 and n - n % 4 = 4 }
  scope Int = 0..7
}";
    let model = idealis_model::parse(source).unwrap();
    for checker in CHECKERS {
        assert_eq!(verdict(&model, "A", checker), Verdict::Holds, "{checker}");
    }
}

#[test]
fn the_growth_fixture_has_its_expected_verdicts() {
    let model =
        idealis_model::parse(include_str!("../../../fixtures/division/growth.ideal")).unwrap();
    for config in ["fast", "slow"] {
        let model = model.configured(config).unwrap();
        for question in idealis_check::questions(&model) {
            let expected = model.expected(&question.name).unwrap();
            for checker in CHECKERS {
                assert_eq!(
                    verdict(&model, &question.name, checker).as_str(),
                    expected.as_str(),
                    "{config} {checker} {}",
                    question.name
                );
            }
        }
        // Alloy's div rounds toward zero and ralloy has no SAT encoding of it.
        let report = check(
            &model,
            "TwoElites",
            &Selection::Named("sat".into()),
            Default::default(),
        );
        let text = format!("{report:?}");
        assert!(
            text.contains("integer division has no Alloy lowering"),
            "{text}"
        );
    }
}

#[test]
fn division_survives_the_ir() {
    let model = idealis_model::parse(&table("three", false)).unwrap();
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let json = serde_json::to_string(&ir).unwrap();
    let (back, _) = idealis_check::ir::parse(&json).unwrap();
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    assert_eq!(verdict(&back, "Rows", "reference"), Verdict::Holds);
    // A zero divisor is refused, not evaluated.
    let zero = json.replace(r#""literal","value":3"#, r#""literal","value":0"#);
    assert_ne!(zero, json);
    let error = idealis_check::ir::parse(&zero).unwrap_err().to_string();
    assert!(error.contains("divisor"), "{error}");
}

/// For every integer, not only those of the scope.
#[test]
fn inductive_divides_unbounded_integers() {
    let source = |invariant: &str| {
        format!(
            "model Down {{
  var n: one Int
  init {{ n = 0 }}
  behavior down() {{ update {{ n = n - 3 }} }}
  invariant A {{ {invariant} }}
  scope Int = -6..6
}}"
        )
    };
    let mut got = Vec::new();
    for (invariant, expected) in [
        ("0 <= n % 3 and n % 3 < 3", Answer::Inductive),
        ("n = 3 * (n / 3) + n % 3", Answer::Inductive),
        ("n <= 0 and n / 3 <= 0", Answer::Inductive),
        ("n / 3 < 1", Answer::Inductive),
        ("n % 2 = 0", Answer::NotInductive),
        // A divisibility needs a reason about multiples that rusmt lacks;
        // it stops at its budget instead of answering.
        ("n % 3 = 0", Answer::Budget),
    ] {
        let model = idealis_model::parse(&source(invariant)).unwrap();
        let report = inductive(&model, DEFAULT_WORK);
        got.push((invariant, report.status, expected));
    }
    assert!(
        got.iter().all(|(_, status, expected)| status == expected),
        "{got:#?}"
    );
}

#[test]
fn a_line_may_start_or_end_with_the_operators() {
    let source = "model M {\n  derive a =\n    7\n      / 2\n  derive b =\n    7 %\n      2\n}\n";
    assert_eq!(
        idealis_check::project::format_source(source).unwrap(),
        source
    );
}

#[test]
fn a_range_sort_may_end_at_a_quotient() {
    let source = |k: i64| {
        format!(
            "model Ends {{\n  const k: one Int\n  fact {{ k = {k} }}\n  entity M = 1..5 / k\n  \
             var n: one Int\n  init {{ n = 0 }}\n  behavior set_to(m: M) {{ update {{ n = m }} }}\n  \
             reachable Top {{ n = 2 }}\n  reachable Past {{ n = 3 }}\n  scope Int = 0..5\n}}\n"
        )
    };
    let model = idealis_model::parse(&source(2)).unwrap();
    assert_eq!(model.range_bounds("M"), Some((1, 2)));
    let error = idealis_model::parse(&source(0)).unwrap_err();
    assert!(error.message.contains("entity M"), "{}", error.message);
}
