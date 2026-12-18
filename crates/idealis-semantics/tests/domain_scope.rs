//! The static estimate of whether a behavior parameter's domain (#321)
//! holds an integer outside `scope Int`, for which every checker refuses
//! the model.
use idealis_semantics::parameter_domain_outside_scope;

fn model(param: &str) -> idealis_syntax::Model {
    let source = format!(
        "model Pick {{
  record P {{ n: Int }}
  var hit: one Int
  init {{ hit = 0 }}
  behavior pick({param}) {{ update {{ hit = 1 }} }}
  scope Int = 0..2
}}\n"
    );
    idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

#[test]
fn a_record_member_with_a_field_outside_the_scope_is_refused() {
    let outside = model("v: {P { n: 3 }}");
    let reason = Some("pick: the domain of v may hold integers outside the scope Int".to_owned());
    assert_eq!(parameter_domain_outside_scope(&outside), reason);
    let inside = model("v: {P { n: 2 }}");
    assert_eq!(parameter_domain_outside_scope(&inside), None);
}

#[test]
fn an_integer_member_outside_the_scope_is_refused() {
    let outside = model("d: -1..1");
    assert_eq!(
        parameter_domain_outside_scope(&outside),
        Some("pick: the domain of d may hold integers outside the scope Int".to_owned())
    );
}
