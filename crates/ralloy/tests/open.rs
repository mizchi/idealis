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

const PAIR: &str = "module lib/pair[A]\nsig Box { item: one A }\npred full[b: Box] { some b.item }";

#[test]
fn a_parameterized_module_is_instantiated_with_its_arguments() {
    let source = "open lib/pair[S] as p\nsig S {}\nrun { some b: p/Box | p/full[b] and b.(p/item) in S } for 2 but 0 Int";
    let model = Model::parse_with_modules(source, &modules(&[("lib/pair", PAIR)])).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::Instance
    );
    // An unqualified name that one instance declares resolves to it.
    let source = "open lib/pair[S]\nsig S {}\nrun { some b: Box | full[b] } for 2 but 0 Int";
    let model = Model::parse_with_modules(source, &modules(&[("lib/pair", PAIR)])).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn two_instances_of_one_module_keep_apart_by_alias() {
    let source = "open lib/pair[S] as ps
open lib/pair[T] as pt
sig S {}
sig T {}
check { all b: ps/Box | b.(ps/item) in S } for 2 but 0 Int
check { all b: pt/Box | b.(pt/item) in T } for 2 but 0 Int";
    let model = Model::parse_with_modules(source, &modules(&[("lib/pair", PAIR)])).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::NoCounterexample
    );
    // Alloy picks among same-named declarations by type; ralloy refuses.
    let ambiguous =
        "open lib/pair[S] as ps\nopen lib/pair[T] as pt\nsig S {}\nsig T {}\nrun { some Box }";
    let error = Model::parse_with_modules(ambiguous, &modules(&[("lib/pair", PAIR)]))
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported, "{}", error.message);
}

#[test]
fn an_exactly_parameter_makes_the_argument_scope_exact() {
    let library = "module lib/exact[exactly E]\nfun elements: set E { E }";
    let source = "open lib/exact[S]\nsig S {}\ncheck { #elements = 3 } for 3 but 3 Int\nrun { #S = 2 } for 3 but 3 Int";
    let model = Model::parse_with_modules(source, &modules(&[("lib/exact", library)])).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::NoInstance
    );
}

#[test]
fn alloys_own_util_ordering_orders_its_argument_totally() {
    let ordering = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/alloy/upstream/util/ordering.als"
    ))
    .unwrap();
    let source = "open util/ordering[State] as so
sig State {}
check { all s: State - so/last | one s.(so/next) } for 3 but 0 Int
check { State = so/first.*(so/next) and no so/first.(so/prev) } for 4 but 0 Int
check { all disj a, b: State | so/lt[a, b] or so/lt[b, a] } for 3 but 0 Int
run { some so/first and so/first != so/last } for 3 but 0 Int
check { #State = 3 } for 3";
    let model =
        Model::parse_with_modules(source, &modules(&[("util/ordering", &ordering)])).unwrap();
    for (index, expected) in [
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::Instance,
        Status::NoCounterexample,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            model.analyze(index, 50_000_000).unwrap().status,
            expected,
            "{index}"
        );
    }
}

#[test]
fn opening_a_parameterized_module_without_arguments_is_an_error() {
    let error = Model::parse_with_modules("open lib/pair\nrun {}", &modules(&[("lib/pair", PAIR)]))
        .err()
        .unwrap();
    assert!(error.message.contains("lib/pair"), "{}", error.message);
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

#[test]
fn the_parameters_of_the_model_itself_are_new_signatures() {
    // Alloy runs a parameterized module as the model by declaring each
    // parameter as a top-level signature; `exactly` makes its scope exact.
    let model = Model::parse(
        "module lib/x[exactly E, F]
         sig S { f: set E }
         run { some S.f and #E = 2 } for 3
         run { some F } for 3",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::NoInstance
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn a_fun_called_with_more_arguments_than_parameters_box_joins_the_rest() {
    let ordering = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/alloy/upstream/util/ordering.als"
    ))
    .unwrap();
    let source = "open util/ordering[State] as so
sig State {}
check { all s: State | so/next[s] = s.(so/next) } for 3 but 0 Int";
    let model =
        Model::parse_with_modules(source, &modules(&[("util/ordering", &ordering)])).unwrap();
    assert_eq!(
        model.analyze(0, 50_000_000).unwrap().status,
        Status::NoCounterexample
    );
}

const STORE: &str = "module lib/store[K, V]\nsig Store { cell: K -> lone V }";
const HISTORY: &str = "module lib/history[K, V]
open lib/store[K, V] as store
sig Tracked extends store/Store { touched: set K }";
const TABLE: &str = "module lib/table[K, V]\nsig Table { cell: K -> lone V }";

#[test]
fn a_field_of_a_module_an_instance_opens_is_visible_and_picked_by_type() {
    let libraries = modules(&[
        ("lib/store", STORE),
        ("lib/history", HISTORY),
        ("lib/table", TABLE),
    ]);
    // `cell` is declared two opens away, by lib/store, which lib/history opens.
    let source = "open lib/history[K, V] as h\nsig K {}\nsig V {}
run { some t: h/Tracked | some t.cell } for 2 but 0 Int";
    let model = Model::parse_with_modules(source, &libraries).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::Instance
    );
    // lib/table declares a `cell` too: Alloy picks the one whose owner the
    // left side of the join can be, so `t.cell` is still lib/store's.
    let source = "open lib/history[K, V] as h\nopen lib/table[K, V] as tb\nsig K {}\nsig V {}
run { some t: h/Tracked | some t.cell and no tb/Table } for 2 but 0 Int
check { all t: h/Tracked, b: tb/Table | b.cell = t.cell implies no t.cell } for 2 but 0 Int";
    let model = Model::parse_with_modules(source, &libraries).unwrap();
    assert_eq!(
        model.analyze(0, 5_000_000).unwrap().status,
        Status::Instance
    );
    assert_eq!(
        model.analyze(1, 5_000_000).unwrap().status,
        Status::Counterexample
    );
}
