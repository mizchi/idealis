use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const BUNDLE: &str = include_str!("fixtures/entry.json");

fn options(invariant: &str) -> Options {
    Options {
        invariants: vec![invariant.into()],
        ..Options::default()
    }
}

fn outcome(property: &str) -> (String, usize) {
    let out = translate_entry(BUNDLE, &options(property)).unwrap();
    check(out)
}

fn check(out: rquint::Translation) -> (String, usize) {
    let r = check_result(out).unwrap();
    (r.status, r.states)
}

fn check_result(
    out: rquint::Translation,
) -> Result<idealis_core::SafetyResult, idealis_core::CoreError> {
    idealis_core::compile_tla_with_options(
        &out.source,
        &out.config,
        idealis_core::CompileOptions {
            irVersion: idealis_core::IrVersion::V2,
        },
    )
    .unwrap()
    .check(idealis_core::SafetyBounds {
        max_depth: 8,
        max_states: 32,
        max_work: 100_000,
        max_temporal_nodes: None,
    })
}

#[test]
fn reachable_imports_shared_definitions_and_shadowed_parameter() {
    let linked = translate_entry(BUNDLE, &options("safe")).unwrap();
    assert!(!linked.source.contains("ignored"));
    assert!(!linked.source.contains("broken"));
    assert_eq!(outcome("safe"), ("complete".into(), 2));
    assert_eq!(outcome("broken").0, "invariant-violation");
}

#[test]
fn invalid_reached_bindings_are_not_resolved_by_short_name() {
    let mut bundle: Value = serde_json::from_str(BUNDLE).unwrap();
    bundle["table"]["36"]["id"] = json!(27);
    assert!(translate_entry(&bundle.to_string(), &options("safe")).is_err());
}

#[test]
fn reaching_an_unsupported_declaration_cannot_turn_into_success() {
    let mut bundle: Value = serde_json::from_str(BUNDLE).unwrap();
    let entry = bundle["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["name"] == "Entry")
        .unwrap();
    entry["declarations"].as_array_mut().unwrap().push(json!({"id":99999,"kind":"assume","name":"premise","assumption":{"kind":"bool","value":false,"id":99998}}));
    assert!(translate_entry(&bundle.to_string(), &options("safe")).is_err());
}

#[test]
fn shared_stateful_actions_keep_separate_initial_and_transition_forms() {
    let input = include_str!("fixtures/stateful.json");
    let out = translate_entry(input, &options("safe")).unwrap();
    assert!(out.source.contains("Left_setTo("));
    assert_eq!(
        out.source
            .lines()
            .filter(|line| line.starts_with("q_entryInit") && line.contains(" == "))
            .count(),
        4
    );
    assert_eq!(check(out), ("complete".into(), 2));
    assert_eq!(
        check(translate_entry(input, &options("broken")).unwrap()).0,
        "invariant-violation"
    );
    let compiled = Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec!["q::inv".into()],
    };
    let out = translate_entry(input, &compiled).unwrap();
    assert!(out.config.contains("INVARIANT q_inv\n"));
    assert_eq!(check(out), ("invariant-violation".into(), 1));
}

#[test]
fn parameterized_definitions_cannot_be_selected_as_command_roots() {
    let root = "Left::setTo";
    let input = include_str!("fixtures/stateful.json");
    for selected in [
        Options {
            init: root.into(),
            ..options("safe")
        },
        Options {
            step: root.into(),
            ..options("safe")
        },
        options(root),
    ] {
        let error = translate_entry(input, &selected).unwrap_err();
        assert_eq!(
            error.0,
            "unsupported Quint construct: command root Left::setTo requires arguments"
        );
    }
}

#[test]
fn initializing_one_alias_does_not_initialize_the_other() {
    let input = include_str!("fixtures/aliased-state.json");
    for (init, missing) in [("init", "Right_x"), ("other", "Left_x")] {
        let selected = Options {
            init: init.into(),
            ..options("safe")
        };
        let linked = translate_entry(input, &selected).unwrap();
        let error = check_result(linked).unwrap_err();
        assert_eq!(
            error.message,
            format!("Incomplete safety state in action q_entryInit0; unassigned: {missing}")
        );
    }
}

#[test]
fn unary_named_set_operator_checks_both_verdicts() {
    let input = include_str!("fixtures/operators.json");
    assert_eq!(
        check(translate_entry(input, &options("safe")).unwrap()),
        ("complete".into(), 1)
    );
    assert_eq!(
        check(translate_entry(input, &options("broken")).unwrap()),
        ("invariant-violation".into(), 1)
    );
}

#[test]
fn long_ordered_choices_under_lexical_bindings_fit_the_native_parser() {
    let mut ir: Value = serde_json::from_str(BUNDLE).unwrap();
    let mut id = 20000;
    let mut next_id = || {
        id += 1;
        id
    };
    let mut tail = json!({"id":next_id(),"kind":"bool","value":false});
    for position in 0..40 {
        tail = json!({"id":next_id(),"kind":"app","opcode":"ite","args":[
            {"id":next_id(),"kind":"bool","value":position == 2 || position == 8},
            {"id":next_id(),"kind":"bool","value":position == 8},tail
        ]});
    }
    for n in 0..8 {
        tail = json!({"id":next_id(),"kind":"let","opdef":{"id":next_id(),"kind":"def","name":format!("unused{n}"),"qualifier":"val","expr":{"id":next_id(),"kind":"int","value":n}},"expr":tail});
    }
    let entry = ir["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["name"] == "Entry")
        .unwrap();
    let safe = entry["declarations"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["name"] == "safe")
        .unwrap();
    safe["expr"] = tail;
    assert_eq!(
        check(translate_entry(&ir.to_string(), &options("safe")).unwrap()),
        ("complete".into(), 2)
    );
}

#[test]
fn skipped_definitions_cannot_hide_an_uninitialized_imported_state_variable() {
    let bundles: Value =
        serde_json::from_str(include_str!("fixtures/import-boundaries.json")).unwrap();
    assert!(translate_entry(&bundles["Unused"].to_string(), &options("safe")).is_err());
    let foreign = &bundles["ForeignMask"];
    let mut no_witness = foreign.clone();
    let module = no_witness["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["name"] == "ForeignMask")
        .unwrap();
    let declarations = module["declarations"].as_array_mut().unwrap();
    let dead = declarations
        .iter()
        .position(|d| d["name"] == "dead")
        .unwrap();
    let reference = declarations.remove(dead)["expr"]["id"].to_string();
    no_witness["table"]
        .as_object_mut()
        .unwrap()
        .remove(&reference)
        .unwrap();
    for input in [foreign, &no_witness] {
        let refusal = translate_entry(&input.to_string(), &options("safe")).unwrap_err();
        assert_eq!(
            refusal.0,
            "unsupported Quint construct: module X may be masked by a foreign import"
        );
    }
}

#[test]
fn import_aliases_follow_the_source_binding_and_retain_prefixed_declarations() {
    let bundles: Value =
        serde_json::from_str(include_str!("fixtures/import-boundaries.json")).unwrap();
    for main in ["Masked", "Prefix"] {
        let input = &bundles[main];
        assert_eq!(
            check(translate_entry(&input.to_string(), &options("safe")).unwrap()),
            ("complete".into(), 1),
            "{main}"
        );
    }
}

#[test]
fn imported_command_roots_can_be_named_directly() {
    let bundles: Value =
        serde_json::from_str(include_str!("fixtures/import-boundaries.json")).unwrap();
    let options = Options {
        init: "C::init".into(),
        step: "C::step".into(),
        invariants: vec!["C::safe".into()],
    };
    assert_eq!(
        check(translate_entry(&bundles["ImportedRoots"].to_string(), &options).unwrap()),
        ("complete".into(), 1)
    );
}

#[test]
fn an_omitted_transitive_import_must_be_stateless_too() {
    let bundles: Value =
        serde_json::from_str(include_str!("fixtures/import-boundaries.json")).unwrap();
    let mut input = bundles["Unused"].clone();
    input["modules"][1]["declarations"]
        .as_array_mut()
        .unwrap()
        .retain(|d| d["kind"] != "import" && d["name"] != "dead");
    input["modules"][1]["declarations"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":9001,"kind":"import","protoName":"Outer","qualifiedName":"O"}));
    input["modules"].as_array_mut().unwrap().push(json!({"id":9000,"name":"Outer","declarations":[{"id":9002,"kind":"import","protoName":"Base","qualifiedName":"B"}]}));
    let refusal = translate_entry(&input.to_string(), &options("safe")).unwrap_err();
    assert!(refusal.0.contains("omitted import of stateful module"));
    input["modules"][0]["declarations"] = json!([]);
    assert_eq!(
        check(translate_entry(&input.to_string(), &options("safe")).unwrap()),
        ("complete".into(), 1)
    );
}

#[test]
fn import_sources_are_bound_in_compiler_order_not_id_order() {
    let bundles: Value =
        serde_json::from_str(include_str!("fixtures/import-boundaries.json")).unwrap();
    let input = bundles["EdgeOrder"].to_string();
    assert!(translate_entry(&input, &options("safe")).is_err());
    let linked = translate_entry(&input, &options("Skipped::check")).unwrap();
    assert!(
        linked
            .source
            .lines()
            .any(|line| line == "VARIABLES y, Skipped_x")
    );
    assert!(
        linked
            .source
            .lines()
            .any(|line| line == "Skipped_check == Skipped_x")
    );
    let error = check_result(linked).unwrap_err();
    assert_eq!(
        error.message,
        "Incomplete safety state in action q_init; unassigned: Skipped_x"
    );
}
