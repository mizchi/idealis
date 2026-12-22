//! `a / b` and `a % b` (#384): integers, by a positive literal or a `const`.
use idealis_syntax::parse;

fn model(declarations: &str, expression: &str) -> String {
    format!(
        "model M {{
  {declarations}
  var n: one Int
  init {{ n = 0 }}
  behavior down() {{ guard {{ n > -4 }} update {{ n = n - 1 }} }}
  invariant A {{ {expression} }}
  scope Int = -4..4
}}"
    )
}

fn error(declarations: &str, expression: &str) -> String {
    let source = model(declarations, expression);
    match parse(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_literal_or_a_pinned_const_divides() {
    for expression in ["n / 3 <= 1", "n % 3 <= 2", "#{n} / 2 = 0"] {
        parse(&model("", expression)).unwrap_or_else(|e| panic!("{expression}: {e}"));
    }
    for pin in ["k = 2", "k = 1 + 1", "k = max({1, 2})"] {
        let declarations = format!("const k: one Nat fact {{ {pin} }}");
        let result = parse(&model(&declarations, "n / k <= 2"));
        if pin.contains("max") {
            assert!(result.unwrap_err().to_string().contains("k"), "{pin}");
        } else {
            result.unwrap_or_else(|e| panic!("{pin}: {e}"));
        }
    }
}

#[test]
fn any_other_divisor_is_a_type_error() {
    for divisor in ["0", "-2", "n", "(1 + 1)", "k"] {
        for operator in ["/", "%"] {
            let message = error(
                "rel k: one Nat fact { k = 2 }",
                &format!("n {operator} {divisor} = 0"),
            );
            assert!(
                message.contains(&format!(
                    "{operator} needs a positive integer literal or a const"
                )),
                "{operator} {divisor}: {message}"
            );
        }
    }
}

#[test]
fn a_const_divisor_is_positive_in_every_config() {
    for pin in ["k = 0", "k = 1 - 1", "k = 0 - 2"] {
        let message = error(&format!("const k: one Int fact {{ {pin} }}"), "n / k = 0");
        assert!(message.contains("divisor k"), "{pin}: {message}");
    }
    let source = "model M {
  const k: one Nat
  var n: one Nat
  init { n = 0 }
  behavior up() { guard { n % k < 1 } update { n = 1 } }
  config good { k = 2, scope Int = 0..3 }
  config bad { k = 0, scope Int = 0..3 }
}";
    let message = parse(source).unwrap_err().to_string();
    assert!(
        message.contains("config bad") && message.contains("divisor k"),
        "{message}"
    );
}

/// A parameter's domain is checked too: it is enumerated, not only guarded.
#[test]
fn a_domain_does_not_divide_by_a_zero_const() {
    let source = "model M {
  const k: one Nat
  fact { k = 0 }
  var n: one Nat
  init { n = 0 }
  behavior jump(d: 0..2 / k) { update { n = d } }
  scope Int = 0..3
}";
    let message = parse(source).unwrap_err().to_string();
    assert!(message.contains("divisor k"), "{message}");
}

#[test]
fn only_integers_divide() {
    let message = error("enum E = X | Y", "X / 2 = X");
    assert!(message.contains("/ needs integers"), "{message}");
    let message = error("", "(0..3) % 2 = 0");
    assert!(message.contains("% needs integers"), "{message}");
}

/// `/` starts a comment only when it is doubled.
#[test]
fn two_slashes_are_still_a_comment() {
    parse(&model("", "n / 2 <= 2 // 3 = 4\n")).unwrap();
}
