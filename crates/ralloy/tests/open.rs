use std::collections::BTreeMap;

use ralloy::{ErrorKind, Model, Status};

fn modules(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, source)| ((*path).to_owned(), (*source).to_owned()))
        .collect()
}

const SHAPES: &str = "
module lib/shapes
abstract sig Shape { corners: set Corner }
sig Corner {}
one sig Square, Triangle extends Shape {}
pred pointed[s: Shape] { some s.corners }
fact { #Square.corners = 4 and #Triangle.corners = 3 }
run { some Shape } for 8
";

#[test]
fn open_merges_the_declarations_of_a_host_supplied_module() {
    let source = "
open lib/shapes
check { all s: Shape | pointed[s] } for 8 but 4 Int
";
    let model = Model::parse_with_modules(source, &modules(&[("lib/shapes", SHAPES)])).unwrap();
    // The opened module's commands are not the model's commands.
    assert_eq!(model.commands().len(), 1);
    let analysis = model.analyze(0, 50_000_000).unwrap();
    assert_eq!(analysis.status, Status::NoCounterexample);
}

#[test]
fn names_can_be_qualified_by_the_alias_or_the_path() {
    let source = "
open lib/shapes as sh
run { some sh/Square.(lib/shapes/corners) and sh/pointed[sh/Triangle] } for 8 but 4 Int
";
    let model = Model::parse_with_modules(source, &modules(&[("lib/shapes", SHAPES)])).unwrap();
    assert_eq!(
        model.analyze(0, 50_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn util_boolean_is_built_in() {
    let source = "
open util/boolean
sig Light { on: one Bool }
assert Flip { all l: Light | isTrue[Not[l.on]] iff isFalse[l.on] }
check Flip for 3 but 0 Int expect 0
run { some l: Light | isTrue[And[l.on, Or[l.on, False]]] } for 2 but 0 Int expect 1
";
    let model = Model::parse_with_modules(source, &BTreeMap::new()).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::Instance
    );
    // `parse` alone also knows the built-in modules.
    assert!(Model::parse(source).is_ok());
}

#[test]
fn a_module_opened_twice_is_merged_once() {
    let a = "module a\nopen lib/shapes\npred square_ish[s: Shape] { #s.corners = 4 }";
    let source = "open lib/shapes\nopen a\nrun { some s: Shape | square_ish[s] } for 8 but 4 Int";
    let model =
        Model::parse_with_modules(source, &modules(&[("lib/shapes", SHAPES), ("a", a)])).unwrap();
    assert_eq!(
        model.analyze(0, 50_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn a_missing_module_is_reported_with_its_path() {
    let error = Model::parse("open lib/missing\nrun {}").err().unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert!(error.message.contains("lib/missing"), "{}", error.message);
}

#[test]
fn a_name_declared_by_two_modules_is_an_error() {
    let source = "open lib/shapes\nsig Corner {}\nrun {}";
    let error = Model::parse_with_modules(source, &modules(&[("lib/shapes", SHAPES)]))
        .err()
        .unwrap();
    assert!(error.message.contains("Corner"), "{}", error.message);
}

#[test]
fn parameterized_modules_are_unsupported() {
    let source = "sig S {}\nopen util/ordering[S]\nrun {}";
    assert_eq!(
        Model::parse(source).err().unwrap().kind,
        ErrorKind::Unsupported
    );
    let library = "module lib/list[E]\nsig Cell { item: E }";
    let error =
        Model::parse_with_modules("open lib/list\nrun {}", &modules(&[("lib/list", library)]))
            .err()
            .unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}

#[test]
fn opened_declarations_carry_their_module_in_the_outline_and_are_not_linted_as_unused() {
    let source = "open lib/shapes\nrun { some Square } for 8 but 4 Int";
    let model = Model::parse_with_modules(source, &modules(&[("lib/shapes", SHAPES)])).unwrap();
    let outline = model.outline();
    let corner = outline
        .signatures
        .iter()
        .find(|s| s.name == "Corner")
        .unwrap();
    assert_eq!(corner.module.as_deref(), Some("lib/shapes"));
    let lint = model.lint(1_000_000).unwrap();
    assert!(lint.findings.is_empty(), "{:?}", lint.findings);
}

#[test]
fn modules_travel_over_the_json_protocol() {
    let mut engine = ralloy::Engine;
    let request = serde_json::json!({
        "version": 1,
        "request": {
            "kind": "analyze",
            "source": "open lib/shapes\nrun { some Square } for 8 but 4 Int",
            "modules": { "lib/shapes": SHAPES },
            "command": 0,
            "maxWork": 50_000_000u64,
        }
    });
    let response = engine.dispatch(request.to_string().as_bytes());
    assert_eq!(response["kind"], "analysis", "{response}");
    assert_eq!(response["result"]["status"], "instance");
}
