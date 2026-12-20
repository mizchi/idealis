//! The specification layer refers to models and models never refer back
//! (#326): a model holds no rule, term binding or context membership.

fn error(declaration: &str) -> String {
    let source = format!(
        "model Ack {{\n  var acked: set Nat\n  init {{ no acked }}\n  {declaration}\n  scope Int = 0..1\n}}\n"
    );
    idealis_syntax::parse(&source)
        .err()
        .unwrap_or_else(|| panic!("{declaration} parsed"))
        .to_string()
}

#[test]
fn a_rule_in_a_model_points_at_the_specification() {
    let message = error(
        "rule #ack.kept {\n    text = \"Kept\"\n    terms = [#ack]\n    invariant Kept { no acked }\n  }",
    );
    assert!(
        message.contains(
            "a rule belongs to the specification: write it with its claims in a .spec.ideal file"
        ),
        "{message}"
    );
}

#[test]
fn a_term_binding_in_a_model_points_at_the_specification() {
    let message = error("term \"acked\" for acked");
    assert!(
        message.contains("a term binding belongs to the specification"),
        "{message}"
    );
    assert!(message.contains("model = [{ path:"), "{message}");
}

#[test]
fn belongs_to_points_at_the_context_of_the_specification() {
    let message = error("belongs_to #delivery #delivery-queue");
    assert!(
        message.contains(
            "belongs_to is no longer read: list the instance in `models` of its context in the specification"
        ),
        "{message}"
    );
}
