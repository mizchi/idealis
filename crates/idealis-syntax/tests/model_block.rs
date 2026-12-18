//! `model NAME { … }`: a model's declarations sit inside braces, like an
//! `export model` component's.

fn error(source: &str) -> String {
    match idealis_syntax::parse(source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_model_declares_its_contents_inside_braces() {
    let model = idealis_syntax::parse(
        "model Counter {
  var count: one Nat
  init { count = 0 }
  behavior inc() { guard { count < 2 } update { count = count + 1 } }
  reachable Two { count = 2 }
  scope Int = 0..2
}",
    )
    .unwrap();
    assert_eq!(model.name, "Counter");
    assert_eq!(model.actions.len(), 1);
    assert_eq!(model.checks.len(), 1);
}

#[test]
fn shared_types_precede_the_braced_model() {
    let model = idealis_syntax::parse(
        "enum Mode = On | Off
model Switch {
  var mode: one Mode
  init { mode = Off }
}",
    )
    .unwrap();
    assert_eq!(model.name, "Switch");
    assert_eq!(model.enums.len(), 1);
}

#[test]
fn a_model_without_braces_is_an_error_that_shows_the_braced_form() {
    let message = error("model Counter\nvar count: one Nat\ninit { count = 0 }");
    assert!(message.contains("model Counter { … }"), "{message}");
}

#[test]
fn nothing_follows_the_closing_brace() {
    let message =
        error("model Counter {\n  var count: one Nat\n  init { count = 0 }\n}\nvar extra: one Nat");
    assert!(
        message.contains("after the closing brace of model Counter"),
        "{message}"
    );
}

#[test]
fn an_unclosed_model_is_an_error() {
    let message = error("model Counter {\n  var count: one Nat\n  init { count = 0 }");
    assert!(message.contains("model Counter {"), "{message}");
}
