//! `let left = count'` in an update (#417): a binding reads what an included
//! behavior assigns, as the assignments after it do.
use idealis_syntax::{Model, parse, parse_diagnostic, validate};

const HEAD: &str = "enum Place = Shelf | Cart
  const rate: one Nat
  fact { rate = 2 }
  var count: Place -> one Nat
  var last: one Nat
  var low: set Place
  var held: lone Place
  init { count = Place -> 2, last = 2, no low, no held }
  derive total = Shelf.count + Cart.count
  behavior take(from: Place) -> left: Int {
    guard { from.count > 0 }
    update { count[from] = from.count - 1 }
    return from.(count')
  }
  behavior hold(from: Place) { update { held = from } }
  CONFIG
  scope Int = 0..4\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}  {body}\n}}\n")
}

/// The checked model, which a config, and a check without the source, keep.
fn model(body: &str) -> Model {
    let source = source(body);
    let read = |source: &str| parse(source).unwrap_or_else(|e| panic!("{e:?}\n{body}"));
    let plain = read(&source.replace("CONFIG", ""));
    let configs = read(&source.replace("CONFIG", "config small { }"));
    let shown = |model: &Model| format!("{:?}", model.actions);
    assert_eq!(shown(&configs), shown(&plain), "{body}");
    for model in [plain.clone(), configs.configured("small").unwrap()] {
        let again = validate(model).unwrap_or_else(|error| panic!("{error:?}\n{body}"));
        assert_eq!(shown(&again), shown(&plain), "{body}");
    }
    plain
}

/// A binding means its value: the behaviors are the same without it.
fn same(bound: &str, written: &str) {
    assert_eq!(
        format!("{:?}", model(bound).actions),
        format!("{:?}", model(written).actions),
        "{bound}"
    );
}

fn rejects(body: &str, message: &str) {
    match parse(&source(body).replace("CONFIG", "")) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => assert!(error.message.contains(message), "{body}\n{}", error.message),
    }
}

/// `sell`, which includes `take`, with this update.
fn sell(update: &str) -> String {
    format!("behavior sell(from: Place) includes take(from) {{ update {{ {update} }} }}")
}

#[test]
fn a_binding_reads_what_an_included_behavior_assigns() {
    let written = sell(
        "last = from.(count')
      low = if { from.(count') < 2 } then low + from else low - from",
    );
    for bound in [
        "let left = from.(count')
      last = left
      low = if { left < 2 } then low + from else low - from",
        // Through another binding.
        "let counts = count'
      let left = from.counts
      last = left
      low = if { left < 2 } then low + from else low - from",
        // The same value as the result of `take`.
        "let left = take.left
      last = left
      low = if { left < 2 } then low + from else low - from",
    ] {
        same(&sell(bound), &written);
    }
    same(
        &sell("let left = from.(count')  if { left < 2 } then { last = left } else { last = 0 }"),
        &sell("if { from.(count') < 2 } then { last = from.(count') } else { last = 0 }"),
    );
    same(
        &sell("let few = bool { from.(count') < 2 }  held = if { few } then from else none"),
        &sell("held = if { bool { from.(count') < 2 } = true } then from else none"),
    );
    // The value before the step and the one after it, in one binding.
    same(
        &sell("let gone = from.count - from.(count')  last = gone + gone"),
        &sell("last = (from.count - from.(count')) + (from.count - from.(count'))"),
    );
}

#[test]
fn a_binding_reads_what_the_steps_of_its_alternative_include() {
    let body = |first: &str, second: &str, shared: &str| {
        format!(
            "behavior sell(from: Place) {{
    when {{ last > 0 }} includes take(from) {{ update {{ {first} }} }}
    or when {{ last > 1 }} includes take(from), hold(from) {{ update {{ {second} }} }}
    update {{ {shared} }}
  }}"
        )
    };
    same(
        &body(
            "let left = from.(count')  low = if { left < 2 } then from else none",
            "let kept = held'  low = kept",
            "let left = from.(count')  last = left + left",
        ),
        &body(
            "low = if { from.(count') < 2 } then from else none",
            "low = held'",
            "last = from.(count') + from.(count')",
        ),
    );
    // The first alternative does not include `hold`.
    let held = "sell: held' reads held after the step, but no included behavior assigns it";
    rejects(
        &body("let kept = held'  low = kept", "low = none", "last = 0"),
        held,
    );
    rejects(
        &body("low = none", "low = none", "let kept = held'  last = #kept"),
        held,
    );
}

#[test]
fn a_binding_reads_only_what_an_included_behavior_assigns() {
    let last = "sell: last' reads last after the step, but no included behavior assigns it";
    rejects(&sell("let next = last'  low = none"), last);
    rejects(&sell("let next = last'  last = next"), last);
    rejects(&sell("let next = last'  last = 0"), last);
    rejects(
        "behavior sell(from: Place) { update { let next = count'  last = 0 } }",
        "sell: count' reads count after the step, but no included behavior assigns it",
    );
    // A value is checked as it is without the prime.
    rejects(
        "behavior sell(from: Place) includes hold(from) { update { let it = held'  last = it.count + 1 } }",
        "one integer",
    );
}

#[test]
fn an_error_points_at_the_binding() {
    let line = |body: &str, part: &str| {
        let text = source(body).replace("CONFIG", "");
        let error = parse_diagnostic(&text).unwrap_err();
        let line = |offset: usize| text[..offset].matches('\n').count();
        assert_eq!(
            line(error.offset.unwrap()),
            line(text.find(part).unwrap()),
            "{}",
            error.error.message
        );
    };
    for value in ["last'", "from'", "nothing'"] {
        // Also where nothing, or the first of several bindings, reads it.
        for rest in ["low = none", "let more = wrong\n      last = more"] {
            line(
                &sell(&format!(
                    "\n      let fine = from.(count')\n      let wrong = {value}\n      {rest}\n    "
                )),
                "let wrong",
            );
        }
        line(
            &format!(
                "behavior sell(from: Place) {{\n    when {{ last > 0 }} includes take(from) {{\n      update {{\n        let wrong = {value}\n        low = none\n      }}\n    }}\n  }}"
            ),
            "let wrong",
        );
        line(
            &format!(
                "behavior sell(from: Place) {{\n    update {{\n      let wrong = {value}\n      low = none\n    }}\n  }}"
            ),
            "let wrong",
        );
    }
}

#[test]
fn a_prime_follows_the_name_of_a_variable() {
    let only = |name: &str| {
        format!("{name}': only a var has a value after the step, and {name} is not one")
    };
    for name in ["from", "rate", "total", "Shelf", "Place"] {
        rejects(&sell(&format!("let next = {name}'  last = 0")), &only(name));
        rejects(&sell(&format!("low = {name}'")), &only(name));
    }
    rejects(
        &sell("let next = from.(count')  last = next'"),
        &only("next"),
    );
    rejects(
        &sell("last = (last + from.count)'"),
        "write ' after the name of each var",
    );
    rejects(&sell("last = nothing'"), "unknown name nothing");
    rejects(
        "behavior sell(from: Place) -> it: Place { return from' }",
        &only("from"),
    );
    rejects(
        &sell("let next = after(count)  last = from.next"),
        "in an update, write count' for the value an included behavior assigns",
    );
}

#[test]
fn an_error_says_where_each_state_is_read() {
    let message = "expected a state expression; x' is read in the update and the return of a behavior, before(x) and after(x) in a transition property, without nesting";
    for body in [
        "behavior sell(from: Place) includes take(from) { guard { last' > 0 } }",
        "behavior sell(from: Place) includes take(from) { guard { let next = count' } update { last = from.next } }",
        "behavior sell(from: Place) { when { last' > 0 } includes take(from) }",
        "behavior sell(from: Place) includes take(held') { }",
        "invariant Some { last' > 0 }",
        "invariant Some { after(last) > 0 }",
        "derive next = last'",
        "transition Some { after(before(last)) > 0 }",
    ] {
        rejects(body, message);
    }
    rejects(
        "transition Some { last' > 0 }",
        "Some: write after(last) for the value after the step; x' is not read in a transition",
    );
}
