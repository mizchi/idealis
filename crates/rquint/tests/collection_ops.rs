use idealis_core::{CompileOptions, CoreError, IrVersion, SafetyBounds, SafetyResult};
use rquint::{Options, Translation, translate, translate_entry};

fn check(property: &str) -> Result<SafetyResult, CoreError> {
    let linked = translate_entry(
        include_str!("fixtures/collection-ops.json"),
        &Options {
            invariants: vec![property.to_owned()],
            ..Default::default()
        },
    )
    .unwrap();
    check_translation(linked)
}

fn check_translation(linked: Translation) -> Result<SafetyResult, CoreError> {
    idealis_core::compile_tla_with_options(
        &linked.source,
        &linked.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
    .check(SafetyBounds {
        max_depth: 8,
        max_states: 10,
        max_work: 100_000,
        max_temporal_nodes: None,
    })
}

#[test]
fn a_local_value_can_be_moved_only_when_independent_of_the_accumulator() {
    use rquint::{FoldOperators, translate_entry_with_folds};
    use serde_json::{Value, json};

    const SETS: &str = include_str!("fixtures/callbacks/FoldShapes.json");
    fn declaration<'a>(ir: &'a mut Value, name: &str) -> &'a mut Value {
        ir["modules"][0]["declarations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|d| d["name"] == name)
            .unwrap()
    }

    let options = Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec!["q::inv".into()],
    };
    for mode in [FoldOperators::Apalache, FoldOperators::Standard] {
        let out = translate_entry_with_folds(SETS, &options, mode).unwrap();
        assert!(out.source.contains("UNION {"), "missing independent union");
        assert!(!out.source.contains("ApaFoldSet("));
        let result = check_translation(out).unwrap();
        assert_eq!(result.status, "complete");
        assert_eq!((result.states, result.generated), (2, 3));
    }
    let mut ir: Value = serde_json::from_str(SETS).unwrap();
    let body = &mut declaration(&mut ir, "nested")["expr"]["args"][2]["expr"];
    let previous = body["expr"]["args"][0].clone();
    let occurrence = previous["id"].to_string();
    let op = &mut body["opdef"];
    let id = op["expr"]["id"].clone();
    let parameter = op["expr"]["args"][0]["id"].clone();
    op["expr"] = json!({"id":id,"kind":"app","opcode":"size","args":[
        {"id":parameter,"kind":"name","name":previous["name"]}
    ]});
    let value = op.clone();
    assert!(
        ir["table"]
            .as_object_mut()
            .unwrap()
            .remove(&id.to_string())
            .is_some()
    );
    ir["table"][parameter.to_string()] = ir["table"][&occurrence].clone();
    let nested = declaration(&mut ir, "nested")["expr"].clone();
    for row in ir["table"].as_object_mut().unwrap().values_mut() {
        if row["kind"] == "def" && row["name"] == "nested" {
            row["expr"] = nested.clone();
        }
        if row["kind"] == "def" && row["id"] == value["id"] {
            row["expr"] = value["expr"].clone();
        }
    }
    let dependent =
        translate_entry_with_folds(&ir.to_string(), &options, FoldOperators::Apalache).unwrap();
    assert!(dependent.source.contains("ApaFoldSet("));
    assert!(!dependent.source.contains("UNION {"));
}

#[test]
fn collection_values_preserve_domains_order_and_boundaries() {
    for property in [
        "product",
        "nested",
        "repeatedKey",
        "interval",
        "positions",
        "segment",
        "update",
        "mapping",
        "mapUpdate",
        "mapInsert",
    ] {
        let result = check(property).unwrap();
        assert_eq!(
            (result.status.as_str(), result.states),
            ("complete", 2),
            "{property}"
        );
    }
    let violation = check("wrong").unwrap();
    assert_eq!(violation.status, "invariant-violation");
    assert_eq!(violation.depth, 1);
}

#[test]
fn setting_an_absent_map_key_is_an_evaluation_error() {
    let error = check("missingMapKey").unwrap_err();
    assert!(error.message.contains("non-existing key"), "{error}");
}

#[test]
fn range_end_reads_the_namespaced_state_variable() {
    let linked = translate(
        include_str!("fixtures/range-capture-flat.json"),
        &Options {
            invariants: vec!["aSafe".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let r = check_translation(linked).unwrap();
    assert_eq!(
        (r.status.as_str(), r.states, r.depth),
        ("invariant-violation", 1, 0)
    );
    assert_eq!(r.violation.unwrap().name, "aSafe");
}

#[test]
fn invalid_collection_bounds_do_not_succeed_as_empty_or_unchanged_values() {
    for (property, op) in [
        ("invalidSlice", "slice"),
        ("invalidUpdate", "replaceAt"),
        ("invalidRange", "range"),
    ] {
        let error = check(property).unwrap_err();
        assert!(
            error
                .message
                .contains(&format!("invalid Quint {op} bounds")),
            "{property}: {error:?}"
        );
    }
}

#[test]
fn products_with_fewer_than_two_factors_are_not_silently_coerced() {
    for property in ["oneFactor", "noFactors"] {
        let error = translate_entry(
            include_str!("fixtures/collection-ops.json"),
            &Options {
                invariants: vec![property.to_owned()],
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(
            error.0,
            "unsupported Quint construct: tuples requires at least two factors"
        );
    }
}

const LIST_SELECT: &str = include_str!("fixtures/list-select.json");

fn selection(invariant: &str) -> Options {
    Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec![invariant.into()],
    }
}

fn revise_definition(input: &str, name: &str, edit: impl Fn(&mut serde_json::Value)) -> String {
    let mut ir: serde_json::Value = serde_json::from_str(input).unwrap();
    let declaration = ir["modules"][0]["declarations"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["name"] == name)
        .unwrap();
    edit(&mut declaration["expr"]["args"][1]["args"]);
    let expression = declaration["expr"].clone();
    for row in ir["table"].as_object_mut().unwrap().values_mut() {
        if row["kind"] == "def" && row["name"] == name {
            row["expr"] = expression.clone();
        }
    }
    ir.to_string()
}

#[test]
fn select_reaches_a_fixed_point_with_both_fold_modes() {
    for folds in [
        rquint::FoldOperators::Standard,
        rquint::FoldOperators::Apalache,
    ] {
        let module =
            rquint::translate_entry_with_folds(LIST_SELECT, &selection("q::inv"), folds).unwrap();
        let result = check_translation(module).unwrap();
        assert_eq!(result.status, "complete");
        assert_eq!((result.states, result.generated), (2, 3));
    }
}

#[test]
fn select_keeps_input_order_and_duplicate_elements() {
    use idealis_core::Value::{Int, List};
    let list = |values: &[i32]| List(values.iter().map(|x| Int(x.to_string())).collect());
    for (first, last) in [(1, 3), (3, 1), (3, 3)] {
        let input = revise_definition(LIST_SELECT, "init", |items| {
            items[0]["value"] = first.into();
            items[2]["value"] = last.into();
        });
        let module = translate_entry(&input, &selection("broken")).unwrap();
        let result = check_translation(module).unwrap();
        assert_eq!(result.status, "invariant-violation");
        let violation = result.violation.unwrap();
        assert_eq!(violation.name, "broken");
        assert_eq!(violation.trace.len(), 2);
        assert_eq!(violation.trace[0].values, [list(&[first, 2, last])]);
        assert_eq!(violation.trace[1].values, [list(&[first, last])]);
    }
}

#[test]
fn select_accepts_a_named_predicate_in_a_flat_module() {
    use idealis_core::Value::{Int, List};
    use serde_json::json;

    let mut ir: serde_json::Value = serde_json::from_str(LIST_SELECT).unwrap();
    ir.as_object_mut().unwrap().remove("table");
    let declarations = ir["modules"][0]["declarations"].as_array_mut().unwrap();
    let step = declarations
        .iter_mut()
        .find(|d| d["name"] == "step")
        .unwrap();
    let predicate = &mut step["expr"]["args"][1]["args"][1];
    let body = predicate.take();
    *predicate = json!({"kind":"name", "name":"keep"});
    declarations.push(json!({"kind":"def", "qualifier":"def", "name":"keep", "expr":body}));
    let options = Options {
        invariants: vec!["broken".into()],
        ..Default::default()
    };
    let module = translate(&ir.to_string(), &options).unwrap();
    let result = check_translation(module).unwrap();
    assert_eq!(result.status, "invariant-violation");
    let violation = result.violation.unwrap();
    assert_eq!(violation.name, "broken");
    assert_eq!(violation.trace.len(), 2);
    assert_eq!(
        violation.trace[1].values,
        [List(vec![Int("1".into()), Int("3".into())])]
    );
}

#[test]
fn select_refuses_a_missing_predicate_or_an_extra_argument() {
    for missing in [true, false] {
        let input = revise_definition(LIST_SELECT, "step", |items| {
            let args = items.as_array_mut().unwrap();
            if missing {
                args.pop();
            } else {
                args.push(serde_json::json!({"kind":"int","value":0,"id":41}));
            }
        });
        for error in [
            translate_entry(&input, &selection("safe")).unwrap_err(),
            translate(&input, &Options::default()).unwrap_err(),
        ] {
            assert_eq!(error.0, "malformed arguments to select");
        }
    }
}

#[test]
fn select_stops_at_the_first_predicate_error_and_skips_empty_input() {
    use serde_json::json;
    let with_errors = revise_definition(LIST_SELECT, "step", |args| {
        let body = &mut args[1]["expr"];
        let condition = body.take();
        *body = json!({"id":41, "kind":"app", "opcode":"eq","args":[
            {"id":42,"kind":"app","opcode":"ite","args":[
                condition,
                {"id":43,"kind":"app","opcode":"head","args":[
                    {"id":44,"kind":"app","opcode":"List","args":[]}
                ]},
                {"id":45,"kind":"app","opcode":"length","args":[
                    {"id":46,"kind":"app","opcode":"tail","args":[
                        {"id":47,"kind":"app","opcode":"List","args":[]}
                    ]}
                ]}
            ]},
            {"id":48,"kind":"int","value":0}
        ]});
    });
    for (first, error) in [
        (1, "Head of an empty sequence"),
        (2, "Tail of an empty sequence"),
    ] {
        let input = revise_definition(&with_errors, "init", |items| {
            items[0]["value"] = first.into();
            items[1]["value"] = (3 - first).into();
            items.as_array_mut().unwrap().truncate(2);
        });
        let module = translate_entry(&input, &selection("safe")).unwrap();
        let failure = check_translation(module).unwrap_err();
        assert!(failure.message.contains(error), "{failure}");
    }
    let empty = revise_definition(&with_errors, "init", |items| *items = json!([]));
    let module = translate_entry(
        &empty,
        &Options {
            init: "q::init".into(),
            step: "q::step".into(),
            invariants: vec![],
        },
    )
    .unwrap();
    let result = check_translation(module).unwrap();
    assert_eq!(result.status, "complete");
    assert_eq!((result.states, result.generated), (1, 2));
}
