use rtlc::{CoreError, SafetyBounds, SafetyProgram, SafetyResult};
use serde_json::{Value, json};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[path = "../examples/counter.rs"]
mod counter;

const STRINGS: &str =
    "Unsupported TLA input: set fold order for strings requires TLC intern IDs absent from the IR";
const RECORDS: &str = "Unsupported TLA input: set fold order for records requires TLC field-name intern IDs absent from the IR";
const MODEL_VALUES: &str =
    "Unsupported TLA input: set fold order for model values is not implemented";
const FUNCTIONS: &str = "Unsupported TLA input: set fold order for strings, records or functions";
const WIDE_KEYS: &str = "Unsupported TLA input: set fold order for integer function domains spanning more than i32::MAX";

fn bounds(max_work: u64) -> SafetyBounds {
    SafetyBounds {
        max_depth: 10,
        max_states: 100,
        max_work,
        max_temporal_nodes: None,
    }
}

fn int(value: i32) -> Value {
    json!({"op":"literal","value":{"type":"int","value":value.to_string()}})
}

fn text(value: &str) -> Value {
    json!({"op":"data","value":{"type":"string","value":value}})
}

fn model_value(name: &str) -> Value {
    json!({"op":"data","value":{"type":"model-value","value":name}})
}

fn record(fields: Vec<(&str, Value)>) -> Value {
    json!({"op":"record","fields":fields.into_iter().map(|(name, value)| json!([name, value])).collect::<Vec<_>>()})
}

fn set(values: Vec<Value>) -> Value {
    json!({"op":"set","values":values})
}

fn tuple(values: Vec<Value>) -> Value {
    json!({"op":"tuple","values":values})
}

fn cup(left: Value, right: Value) -> Value {
    json!({"op":"cup","left":left,"right":right})
}

fn at(target: Value, key: &str) -> Value {
    json!({"op":"at","target":target,"key":text(key)})
}

fn acc() -> Value {
    json!({"op":"@acc"})
}

fn elem() -> Value {
    json!({"op":"@elem"})
}

fn resolve(template: &Value, accumulator: Value, element: Value) -> Value {
    match template {
        Value::Object(fields) if fields.get("op") == Some(&json!("@acc")) => accumulator,
        Value::Object(fields) if fields.get("op") == Some(&json!("@elem")) => element,
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        resolve(value, accumulator.clone(), element.clone()),
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|value| resolve(value, accumulator.clone(), element.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn bound(slot: usize) -> Value {
    json!({"op":"bound","slot":slot})
}

fn parameter(slot: usize) -> Value {
    json!({"op":"parameter","slot":slot})
}

fn definition(id: usize, body: Value, captures: usize) -> Value {
    json!({"id":id,"parameterCount":2,"captureCount":captures,"bodyKind":"expression","localScope":2,"body":body})
}

fn wire(version: u8, expected: Value, fold: Value, definitions: Vec<Value>) -> SafetyProgram {
    let mut input = serde_json::to_value(counter::ring()).unwrap();
    input["invariants"][0]["expression"] = json!({"op":"or","left":{"op":"gt","left":{"op":"read","slot":0,"next":false},"right":int(3)},"right":{"op":"eq","left":fold,"right":expected}});
    if version == 2 {
        input["version"] = json!(2);
        input["definitions"] = json!(definitions);
    }
    serde_json::from_value(input).unwrap()
}

fn fold_program(
    version: u8,
    initial: &Value,
    collection: &Value,
    body: &Value,
    expected: &Value,
) -> SafetyProgram {
    let (callback, definitions) = if version == 1 {
        (resolve(body, bound(0), bound(1)), vec![])
    } else {
        (
            json!({"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}),
            vec![definition(0, resolve(body, parameter(0), parameter(1)), 0)],
        )
    };
    let fold = json!({"op":"fold","accumulator":0,"initial":initial,"collection":collection,"order":"set-members","body":callback});
    wire(version, expected.clone(), fold, definitions)
}

fn run(program: &SafetyProgram) -> Result<SafetyResult, CoreError> {
    program.check(bounds(100_000))
}

fn holds(program: &SafetyProgram, label: &str) -> bool {
    let result = run(program).unwrap_or_else(|error| panic!("{label}: {}", error.message));
    assert!(
        result.status == "complete" || result.status == "invariant-violation",
        "{}",
        result.status
    );
    result.violation.is_none()
}

fn refusal(program: &SafetyProgram) -> String {
    let error = run(program).unwrap_err();
    assert_eq!(error.code, "protocol");
    error.message
}

struct Accepted {
    name: &'static str,
    initial: Value,
    collection: Value,
    body: Value,
    expected: Value,
    wrong: Value,
}

fn accepted() -> Vec<Accepted> {
    let strings = || {
        vec![
            text("b"),
            text("a"),
            text("A"),
            text("aa"),
            text("B"),
            text(""),
        ]
    };
    let zeta_alpha = || {
        vec![
            record(vec![("zeta", int(0))]),
            record(vec![("alpha", int(0))]),
        ]
    };
    let numbers = || {
        vec![
            record(vec![("a", int(2))]),
            record(vec![("a", int(1)), ("b", int(0))]),
            record(vec![("a", int(1))]),
        ]
    };
    let plus_one = json!({"op":"add","left":acc(),"right":int(1)});
    vec![
        Accepted {
            name: "count records",
            initial: int(0),
            collection: set(zeta_alpha()),
            body: plus_one.clone(),
            expected: int(2),
            wrong: int(1),
        },
        Accepted {
            name: "count strings",
            initial: int(0),
            collection: set(strings()),
            body: plus_one,
            expected: int(6),
            wrong: int(5),
        },
        Accepted {
            name: "constant in the element",
            initial: int(0),
            collection: set(vec![text("b"), text("a")]),
            body: tuple(vec![acc()]),
            expected: tuple(vec![tuple(vec![int(0)])]),
            wrong: tuple(vec![tuple(vec![int(1)])]),
        },
        Accepted {
            name: "union of records",
            initial: set(vec![]),
            collection: set(zeta_alpha()),
            body: cup(acc(), set(vec![elem()])),
            expected: set(zeta_alpha()),
            wrong: set(vec![record(vec![("zeta", int(0))])]),
        },
        Accepted {
            name: "union of strings",
            initial: set(vec![]),
            collection: set(strings()),
            body: cup(acc(), set(vec![elem()])),
            expected: set(strings()),
            wrong: set(vec![text("a")]),
        },
        Accepted {
            name: "union with the accumulator on the right",
            initial: set(vec![]),
            collection: set(vec![tuple(vec![text("b")]), tuple(vec![text("a")])]),
            body: cup(set(vec![tuple(vec![elem()])]), acc()),
            expected: set(vec![
                tuple(vec![tuple(vec![text("a")])]),
                tuple(vec![tuple(vec![text("b")])]),
            ]),
            wrong: set(vec![tuple(vec![tuple(vec![text("a")])])]),
        },
        Accepted {
            name: "union of projections",
            initial: set(vec![]),
            collection: set(numbers()),
            body: cup(acc(), set(vec![at(elem(), "a")])),
            expected: set(vec![int(1), int(2)]),
            wrong: set(vec![int(1)]),
        },
        Accepted {
            name: "union under a condition on the element",
            initial: set(vec![]),
            collection: set(numbers()),
            body: json!({"op":"if","condition":{"op":"gt","left":at(elem(), "a"),"right":int(1)},"consequent":cup(acc(), set(vec![elem()])),"alternative":acc()}),
            expected: set(vec![record(vec![("a", int(2))])]),
            wrong: set(vec![]),
        },
        Accepted {
            name: "union of variant values",
            initial: set(vec![]),
            collection: set(vec![
                record(vec![("tag", text("B")), ("value", int(1))]),
                record(vec![("tag", text("A")), ("value", int(2))]),
            ]),
            body: cup(acc(), set(vec![at(elem(), "value")])),
            expected: set(vec![int(1), int(2)]),
            wrong: set(vec![int(1)]),
        },
        Accepted {
            name: "singleton string",
            initial: int(0),
            collection: set(vec![text("only")]),
            body: elem(),
            expected: text("only"),
            wrong: text("other"),
        },
        Accepted {
            name: "singleton record",
            initial: int(0),
            collection: set(vec![record(vec![("zeta", int(0))])]),
            body: elem(),
            expected: record(vec![("zeta", int(0))]),
            wrong: record(vec![("alpha", int(0))]),
        },
        Accepted {
            name: "singleton read of the element after an accumulator",
            initial: tuple(vec![]),
            collection: set(vec![text("only")]),
            body: json!({"op":"append","left":acc(),"right":elem()}),
            expected: tuple(vec![text("only")]),
            wrong: tuple(vec![]),
        },
    ]
}

#[test]
fn order_independent_folds_over_records_and_strings_are_accepted_in_both_ir_versions() {
    for version in [1, 2] {
        for case in accepted() {
            let program = fold_program(
                version,
                &case.initial,
                &case.collection,
                &case.body,
                &case.expected,
            );
            assert!(holds(&program, case.name), "v{version} {}", case.name);
            let wrong = fold_program(
                version,
                &case.initial,
                &case.collection,
                &case.body,
                &case.wrong,
            );
            assert!(
                !holds(&wrong, case.name),
                "v{version} {} control",
                case.name
            );
        }
    }
}

#[test]
fn a_set_of_one_element_is_folded_whatever_it_contains() {
    let wide = json!({"op":"data","value":{"type":"map","value":[[{"type":"int","value":"-2147483648"},{"type":"int","value":"0"}],[{"type":"int","value":"0"},{"type":"int","value":"0"}]]}});
    let boolean_key = json!({"op":"data","value":{"type":"map","value":[[{"type":"bool","value":false},{"type":"int","value":"0"}]]}});
    let size =
        |value: Value| json!({"op":"cardinality","argument":{"op":"domain","argument":value}});
    let truth = |value: bool| json!({"op":"literal","value":{"type":"bool","value":value}});
    let wrapped = |value: Value| tuple(vec![tuple(vec![value])]);
    let cases = [
        (wide, size(elem()), int(2), int(3)),
        (boolean_key, size(elem()), int(1), int(2)),
        (
            model_value("m"),
            json!({"op":"eq","left":elem(),"right":elem()}),
            truth(true),
            truth(false),
        ),
        (
            tuple(vec![set(vec![text("a"), text("b")])]),
            tuple(vec![elem()]),
            tuple(vec![tuple(vec![set(vec![text("a"), text("b")])])]),
            wrapped(set(vec![text("a")])),
        ),
        (
            tuple(vec![record(vec![("a", int(0))])]),
            tuple(vec![elem()]),
            wrapped(record(vec![("a", int(0))])),
            wrapped(record(vec![("a", int(1))])),
        ),
    ];
    for version in [1, 2] {
        for (index, (element, body, expected, wrong)) in cases.iter().enumerate() {
            let program = fold_program(
                version,
                &int(0),
                &set(vec![element.clone()]),
                body,
                expected,
            );
            assert!(holds(&program, "single"), "v{version} case {index}");
            let other = fold_program(version, &int(0), &set(vec![element.clone()]), body, wrong);
            assert!(
                !holds(&other, "single control"),
                "v{version} case {index} control"
            );
        }
    }
}

#[test]
fn a_singleton_body_error_is_reported_as_it_is() {
    for version in [1, 2] {
        let body = json!({"op":"head","argument":tuple(vec![])});
        let program = fold_program(version, &int(0), &set(vec![text("only")]), &body, &int(0));
        let error = run(&program).unwrap_err();
        assert_eq!(error.message, "Head of an empty sequence", "v{version}");
    }
}

#[test]
fn the_overflow_of_an_independent_body_is_reported() {
    for version in [1, 2] {
        let body = json!({"op":"add","left":acc(),"right":int(1)});
        let collection = set(vec![
            record(vec![("zeta", int(0))]),
            record(vec![("alpha", int(0))]),
        ]);
        let program = fold_program(version, &int(2_147_483_646), &collection, &body, &int(0));
        let message = refusal(&program);
        assert!(message.contains("overflow"), "{message}");
    }
}

struct Refused {
    name: &'static str,
    initial: Value,
    collection: Value,
    body: Value,
    message: &'static str,
}

fn refused() -> Vec<Refused> {
    let strings = || vec![text("b"), text("a")];
    let records = || {
        vec![
            record(vec![("zeta", int(0))]),
            record(vec![("alpha", int(0))]),
        ]
    };
    let appended = json!({"op":"append","left":acc(),"right":elem()});
    vec![
        Refused {
            name: "append of strings",
            initial: tuple(vec![]),
            collection: set(strings()),
            body: appended.clone(),
            message: STRINGS,
        },
        Refused {
            name: "append of records",
            initial: tuple(vec![]),
            collection: set(records()),
            body: appended,
            message: RECORDS,
        },
        Refused {
            name: "last element",
            initial: int(0),
            collection: set(records()),
            body: elem(),
            message: RECORDS,
        },
        Refused {
            name: "sum of a field",
            initial: int(0),
            collection: set(vec![
                record(vec![("v", int(1))]),
                record(vec![("v", int(2))]),
            ]),
            body: json!({"op":"add","left":acc(),"right":at(elem(), "v")}),
            message: RECORDS,
        },
        Refused {
            name: "union that reads the accumulator in the added set",
            initial: set(vec![]),
            collection: set(strings()),
            body: cup(
                acc(),
                set(vec![tuple(vec![
                    elem(),
                    json!({"op":"cardinality","argument":acc()}),
                ])]),
            ),
            message: STRINGS,
        },
        Refused {
            name: "condition that reads the accumulator",
            initial: set(vec![]),
            collection: set(strings()),
            body: json!({"op":"if","condition":{"op":"eq","left":json!({"op":"cardinality","argument":acc()}),"right":int(0)},"consequent":cup(acc(), set(vec![elem()])),"alternative":acc()}),
            message: STRINGS,
        },
        Refused {
            name: "branch that is not the accumulator",
            initial: set(vec![]),
            collection: set(strings()),
            body: json!({"op":"if","condition":{"op":"eq","left":elem(),"right":text("a")},"consequent":set(vec![elem()]),"alternative":cup(acc(), set(vec![elem()]))}),
            message: STRINGS,
        },
        Refused {
            name: "difference from the accumulator",
            initial: set(vec![]),
            collection: set(strings()),
            body: json!({"op":"difference","left":acc(),"right":set(vec![elem()])}),
            message: STRINGS,
        },
        Refused {
            name: "union error of a missing field",
            initial: set(vec![]),
            collection: set(vec![
                record(vec![("a", int(1))]),
                record(vec![("b", int(2))]),
            ]),
            body: cup(acc(), set(vec![at(elem(), "a")])),
            message: RECORDS,
        },
        Refused {
            name: "union into a value that is not a set",
            initial: int(0),
            collection: set(strings()),
            body: cup(acc(), set(vec![elem()])),
            message: STRINGS,
        },
        Refused {
            name: "model value next to a string",
            initial: int(0),
            collection: set(vec![text("a"), model_value("m")]),
            body: json!({"op":"add","left":acc(),"right":int(1)}),
            message: "",
        },
    ]
}

#[test]
fn folds_that_depend_on_the_order_keep_their_refusal() {
    for version in [1, 2] {
        for case in refused() {
            let program = fold_program(
                version,
                &case.initial,
                &case.collection,
                &case.body,
                &int(0),
            );
            let message = refusal(&program);
            if case.message.is_empty() {
                assert!(
                    message == STRINGS || message == MODEL_VALUES || message == FUNCTIONS,
                    "v{version} {}: {message}",
                    case.name
                );
            } else {
                assert_eq!(message, case.message, "v{version} {}", case.name);
            }
        }
    }
}

#[test]
fn a_reason_that_cannot_be_ignored_wins_over_an_accepted_one_in_scan_order() {
    let wide = json!({"op":"data","value":{"type":"map","value":[[{"type":"int","value":"-2147483648"},{"type":"int","value":"0"}],[{"type":"int","value":"0"},{"type":"int","value":"0"}]]}});
    let body = json!({"op":"add","left":acc(),"right":int(1)});
    let collection = set(vec![
        tuple(vec![text("a"), wide.clone()]),
        tuple(vec![text("b"), wide]),
    ]);
    for version in [1, 2] {
        let program = fold_program(version, &int(0), &collection, &body, &int(2));
        let message = refusal(&program);
        assert!(message == STRINGS || message == WIDE_KEYS, "{message}");
    }
}

#[test]
fn a_union_body_error_that_is_not_an_order_refusal_passes_through() {
    let collection = set(vec![
        record(vec![("a", int(1)), ("b", int(0))]),
        record(vec![("a", int(2))]),
    ]);
    for version in [1, 2] {
        let body = cup(
            acc(),
            set(vec![json!({"op":"variant-tag","argument":elem()})]),
        );
        let program = fold_program(version, &set(vec![]), &collection, &body, &int(0));
        let message = refusal(&program);
        assert!(message.contains("VariantTag"), "{message}");
    }
}

#[test]
fn a_union_fold_exhausts_its_budget_instead_of_turning_into_a_refusal() {
    let strings = (0..20).map(|n| text(&format!("s{n}"))).collect();
    let collection = set(strings);
    for version in [1, 2] {
        let body = cup(acc(), set(vec![elem()]));
        let program = fold_program(version, &set(vec![]), &collection, &body, &collection);
        let complete = program.check(bounds(100_000)).unwrap();
        assert_eq!(complete.status, "complete");
        for budget in 1..complete.work {
            let result = program.check(bounds(budget)).unwrap();
            assert_eq!(result.status, "bounded", "v{version} budget {budget}");
        }
    }
}

#[test]
fn captures_of_the_fold_callback_must_not_read_the_accumulator_or_the_element() {
    let strings = set(vec![text("b"), text("a")]);
    let callee = cup(parameter(0), set(vec![json!({"op":"capture","slot":0})]));
    for (capture, accepted) in [(int(5), true), (bound(0), false), (bound(1), false)] {
        let fold = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":strings,"order":"set-members","body":{"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[capture]}});
        let expected = if accepted {
            set(vec![int(5)])
        } else {
            set(vec![])
        };
        let program = wire(2, expected, fold, vec![definition(0, callee.clone(), 1)]);
        if accepted {
            assert!(holds(&program, "capture"));
        } else {
            assert_eq!(refusal(&program), STRINGS);
        }
    }
}

#[test]
fn callback_calls_must_pass_the_accumulator_then_the_element() {
    let strings = set(vec![text("b"), text("a")]);
    let callee = cup(parameter(0), set(vec![parameter(1)]));
    let wrapped = set(vec![tuple(vec![text("b")]), tuple(vec![text("a")])]);
    let fold_of = |arguments: Vec<Value>| json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":strings,"order":"set-members","body":{"op":"call","definition":0,"arguments":arguments,"captures":[]}});
    let program_of = |arguments: Vec<Value>, expected: Value| {
        wire(
            2,
            expected,
            fold_of(arguments),
            vec![definition(0, callee.clone(), 0)],
        )
    };
    let accepted = program_of(vec![bound(0), bound(1)], strings.clone());
    let result = run(&accepted).unwrap();
    assert!(result.violation.is_none());
    let wrapped_element = program_of(vec![bound(0), tuple(vec![bound(1)])], wrapped);
    assert_eq!(refusal(&wrapped_element), STRINGS);
    for arguments in [
        vec![bound(1), bound(0)],
        vec![bound(0)],
        vec![bound(0), bound(1), bound(1)],
    ] {
        let program = program_of(arguments, strings.clone());
        assert!(run(&program).is_err());
    }
}

fn nested_frame_union_program(argument: Value) -> SafetyProgram {
    let strings = set(vec![text("b"), text("a")]);
    let frame = json!({"op":"frame","arguments":[argument],"captures":[],"parameterCount":1,"captureCount":0,"localScope":0,"body":set(vec![parameter(0)])});
    let callee = cup(parameter(0), frame);
    let fold = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":strings.clone(),"order":"set-members","body":{"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}});
    wire(2, strings, fold, vec![definition(0, callee, 0)])
}

#[test]
fn a_nested_frame_numbers_its_own_parameters_apart_from_the_callback() {
    let program = nested_frame_union_program(parameter(1));
    assert!(holds(&program, "frame passing the element"));
}

#[test]
fn a_nested_frame_that_passes_the_accumulator_is_not_a_union() {
    let program = nested_frame_union_program(parameter(0));
    assert_eq!(refusal(&program), "Incomparable TLA values");
}

fn frame_callback_program(arguments: Vec<Value>, expected: Value) -> SafetyProgram {
    let strings = set(vec![text("p"), text("q")]);
    let frame = json!({"op":"frame","arguments":arguments,"captures":[],"parameterCount":2,"captureCount":0,"localScope":2,"body":parameter(1)});
    let fold = json!({"op":"fold","accumulator":0,"initial":int(0),"collection":strings,"order":"set-members","body":{"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}});
    wire(2, expected, fold, vec![definition(0, frame, 0)])
}

#[test]
fn a_frame_body_reading_its_own_parameters_is_not_a_mention_of_the_fold_element() {
    let program = frame_callback_program(vec![int(10), int(20)], int(20));
    assert!(holds(&program, "frame over literal arguments"));
    let wrong = frame_callback_program(vec![int(10), int(20)], int(10));
    assert!(!holds(&wrong, "frame over literal arguments control"));
}

#[test]
fn a_frame_argument_that_passes_the_fold_element_is_refused() {
    let program = frame_callback_program(vec![parameter(0), parameter(1)], text("p"));
    assert_eq!(refusal(&program), STRINGS);
}

#[test]
fn a_fold_over_integers_keeps_its_result_and_work() {
    for version in [1, 2] {
        let body = json!({"op":"add","left":acc(),"right":elem()});
        let program = fold_program(
            version,
            &int(0),
            &set(vec![int(3), int(1), int(2)]),
            &body,
            &int(6),
        );
        let result = run(&program).unwrap();
        assert_eq!(result.status, "complete");
        assert!(result.violation.is_none());
        assert_eq!(
            result.work,
            if version == 1 { 35 } else { 71 },
            "v{version}"
        );
    }
}

fn nested(version: u8) -> SafetyProgram {
    let outer = set(vec![
        record(vec![("w", int(2))]),
        record(vec![("w", int(3))]),
    ]);
    let expected = set(vec![int(1), int(2), int(3)]);
    let inner_set = |element: Value| {
        set(vec![
            record(vec![("v", int(1))]),
            record(vec![("v", at(element, "w"))]),
        ])
    };
    if version == 1 {
        let inner = json!({"op":"fold","accumulator":2,"initial":set(vec![]),"collection":inner_set(bound(1)),"order":"set-members","body":cup(bound(2), set(vec![at(bound(3), "v")]))});
        let fold = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":outer,"order":"set-members","body":cup(bound(0), inner)});
        wire(1, expected, fold, vec![])
    } else {
        let inner_callback = definition(0, cup(parameter(0), set(vec![at(parameter(1), "v")])), 0);
        let inner = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":inner_set(parameter(1)),"order":"set-members","body":{"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}});
        let outer_callback = definition(1, cup(parameter(0), inner), 0);
        let fold = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":outer,"order":"set-members","body":{"op":"call","definition":1,"arguments":[bound(0),bound(1)],"captures":[]}});
        wire(2, expected, fold, vec![inner_callback, outer_callback])
    }
}

#[test]
fn a_union_fold_nested_in_a_union_fold_is_accepted() {
    for version in [1, 2] {
        let program = nested(version);
        assert!(holds(&program, "nested"), "v{version}");
        let mut wrong = serde_json::to_value(&program).unwrap();
        wrong["invariants"][0]["expression"]["right"]["right"] = set(vec![int(1), int(2)]);
        let wrong: SafetyProgram = serde_json::from_value(wrong).unwrap();
        assert!(!holds(&wrong, "nested"), "v{version} control");
    }
}

fn branching_union_body(first: &str, then: Vec<Value>, otherwise: Vec<Value>) -> Value {
    cup(
        acc(),
        json!({"op":"if","condition":{"op":"eq","left":elem(),"right":text(first)},
            "consequent":set(then),"alternative":set(otherwise)}),
    )
}

#[test]
fn a_union_that_mixes_integers_with_typed_model_values_is_refused_in_either_element_order() {
    let collection = set(vec![text("a"), text("b")]);
    for version in [1, 2] {
        for first in ["a", "b"] {
            let body = branching_union_body(
                first,
                vec![model_value("m_1")],
                vec![model_value("m_1"), int(1)],
            );
            let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
            assert_eq!(refusal(&program), STRINGS, "v{version} first={first}");
        }
    }
}

#[test]
fn a_union_of_comparable_typed_model_values_is_accepted_in_either_element_order() {
    let collection = set(vec![text("a"), text("b")]);
    let expected = set(vec![model_value("m_1"), model_value("m_2")]);
    for version in [1, 2] {
        for first in ["a", "b"] {
            let body = branching_union_body(
                first,
                vec![model_value("m_1")],
                vec![model_value("m_1"), model_value("m_2")],
            );
            let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
            assert!(holds(&program, "typed"), "v{version} first={first}");
        }
    }
}

#[test]
fn a_union_fold_that_exceeds_the_evaluation_nesting_reports_the_bound() {
    let looping = json!({"id":1,"recursive":true,"parameterCount":1,"captureCount":0,"bodyKind":"expression","localScope":0,
        "body":{"op":"call","definition":1,"arguments":[parameter(0)],"captures":[]}});
    let callback = cup(
        parameter(0),
        json!({"op":"call","definition":1,"arguments":[parameter(1)],"captures":[]}),
    );
    let fold = json!({"op":"fold","accumulator":0,"initial":set(vec![]),"collection":set(vec![text("a"), text("b")]),"order":"set-members",
        "body":{"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}});
    let program = wire(
        2,
        set(vec![]),
        fold,
        vec![definition(0, callback, 0), looping],
    );
    let result = run(&program).unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("evaluation"));
}

type Fields = Vec<(&'static str, Value)>;

fn truth() -> Value {
    json!({"op":"literal","value":{"type":"bool","value":true}})
}

fn selected_record_body(first: Fields, second: Fields) -> Value {
    branching_union_body("p", vec![record(first)], vec![record(second)])
}

#[test]
fn a_fold_whose_result_is_not_a_set_skips_the_comparability_check() {
    let collection = set(vec![text("x"), text("y")]);
    let body = json!({"op":"if","condition":{"op":"eq","left":elem(),"right":text("z")},
        "consequent":cup(acc(), set(vec![elem()])),"alternative":acc()});
    for version in [1, 2] {
        let program = fold_program(version, &int(0), &collection, &body, &int(0));
        assert!(holds(&program, "non-set result"), "v{version}");
    }
}

#[test]
fn records_that_differ_in_the_kind_of_any_field_are_refused_whatever_the_field_order() {
    let collection = set(vec![text("p"), text("q")]);
    let shapes: Vec<(Fields, Fields)> = vec![
        (
            vec![("a", int(1)), ("b", int(1))],
            vec![("a", int(1)), ("b", truth())],
        ),
        (
            vec![("a", int(1)), ("b", int(1))],
            vec![("a", int(2)), ("b", truth())],
        ),
        (
            vec![("a", int(1)), ("b", truth())],
            vec![("a", int(2)), ("b", int(1))],
        ),
        (
            vec![
                ("a", int(1)),
                ("b", record(vec![("c", int(1)), ("d", int(1))])),
            ],
            vec![
                ("a", int(2)),
                ("b", record(vec![("c", int(2)), ("d", truth())])),
            ],
        ),
    ];
    for version in [1, 2] {
        for (index, (first, second)) in shapes.iter().enumerate() {
            let body = selected_record_body(first.clone(), second.clone());
            let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
            assert_eq!(refusal(&program), STRINGS, "v{version} shape {index}");
        }
    }
}

#[test]
fn records_whose_fields_agree_in_kind_are_accepted_when_only_values_differ() {
    let collection = set(vec![text("p"), text("q")]);
    let first = vec![
        ("a", int(1)),
        ("b", record(vec![("c", int(1)), ("d", truth())])),
    ];
    let second = vec![
        ("a", int(2)),
        ("b", record(vec![("c", int(2)), ("d", truth())])),
    ];
    let expected = set(vec![record(first.clone()), record(second.clone())]);
    for version in [1, 2] {
        let body = selected_record_body(first.clone(), second.clone());
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        assert!(holds(&program, "homogeneous records"), "v{version}");
    }
}

#[test]
fn a_record_result_exhausts_its_budget_while_comparing_kinds_instead_of_turning_into_a_refusal() {
    let collection = set(vec![text("p"), text("q")]);
    let first = vec![
        ("a", int(1)),
        ("b", record(vec![("c", int(1)), ("d", truth())])),
    ];
    let second = vec![
        ("a", int(2)),
        ("b", record(vec![("c", int(2)), ("d", truth())])),
    ];
    let expected = set(vec![record(first.clone()), record(second.clone())]);
    for version in [1, 2] {
        let body = selected_record_body(first.clone(), second.clone());
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        let complete = program.check(bounds(100_000)).unwrap();
        assert_eq!(complete.status, "complete");
        for budget in 1..complete.work {
            let result = program.check(bounds(budget)).unwrap();
            assert_eq!(result.status, "bounded", "v{version} budget {budget}");
        }
    }
}

fn kinds_record(first: Value, second: Value) -> Value {
    record(vec![("a", first), ("b", second)])
}

#[test]
fn sets_of_different_sizes_are_checked_for_mixed_kinds_inside_each_set() {
    let collection = set(vec![text("p"), text("q")]);
    let mixed = set(vec![
        kinds_record(int(0), truth()),
        kinds_record(int(1), int(0)),
    ]);
    let uniform = set(vec![
        kinds_record(int(0), truth()),
        kinds_record(int(1), truth()),
    ]);
    for version in [1, 2] {
        let body = branching_union_body("p", vec![set(vec![])], vec![mixed.clone()]);
        let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version} mixed");
        let body = branching_union_body("p", vec![set(vec![])], vec![uniform.clone()]);
        let expected = set(vec![set(vec![]), uniform.clone()]);
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        assert!(holds(&program, "uniform nested set"), "v{version} uniform");
    }
}

#[test]
fn record_fields_are_paired_by_name_not_by_position() {
    let collection = set(vec![text("p"), text("q")]);
    let first = vec![("a", int(1)), ("b", int(1))];
    let second = vec![("a", int(2)), ("c", truth())];
    let expected = set(vec![record(first.clone()), record(second.clone())]);
    for version in [1, 2] {
        let body = selected_record_body(first.clone(), second.clone());
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        assert!(holds(&program, "differently named fields"), "v{version}");
    }
}

#[test]
fn nested_sets_are_compared_across_each_other_whatever_the_field_name_order() {
    let collection = set(vec![text("p"), text("q")]);
    let first = set(vec![
        record(vec![("a", int(0))]),
        record(vec![("b", truth())]),
    ]);
    let second = set(vec![
        record(vec![("b", int(0))]),
        record(vec![("c", truth())]),
    ]);
    let compatible = set(vec![
        record(vec![("b", int(0))]),
        record(vec![("c", truth())]),
    ]);
    let first_compatible = set(vec![
        record(vec![("a", int(0))]),
        record(vec![("b", int(1))]),
    ]);
    for version in [1, 2] {
        let body = branching_union_body("p", vec![first.clone()], vec![second.clone()]);
        let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version} cross");
        let body = branching_union_body(
            "p",
            vec![first_compatible.clone()],
            vec![compatible.clone()],
        );
        let expected = set(vec![first_compatible.clone(), compatible.clone()]);
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        assert!(holds(&program, "compatible nested sets"), "v{version}");
    }
}

#[test]
fn nested_sets_of_different_sizes_are_not_compared_across_each_other() {
    let collection = set(vec![text("p"), text("q")]);
    let small = set(vec![int(1)]);
    let large = set(vec![
        truth(),
        json!({"op":"literal","value":{"type":"bool","value":false}}),
    ]);
    let expected = set(vec![small.clone(), large.clone()]);
    for version in [1, 2] {
        for first in ["p", "q"] {
            let body = branching_union_body(first, vec![small.clone()], vec![large.clone()]);
            let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
            assert!(holds(&program, "unequal sizes"), "v{version} first={first}");
        }
    }
}

#[test]
fn nested_sets_of_equal_size_with_incomparable_members_stay_refused() {
    let collection = set(vec![text("p"), text("q")]);
    for version in [1, 2] {
        let body = branching_union_body("p", vec![set(vec![int(1)])], vec![set(vec![truth()])]);
        let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version}");
    }
}

#[test]
fn sequences_are_compared_only_up_to_their_first_difference() {
    let collection = set(vec![text("p"), text("q")]);
    let stops = vec![tuple(vec![int(1), int(1)]), tuple(vec![int(2), truth()])];
    let reaches = [tuple(vec![int(1), int(1)]), tuple(vec![int(1), truth()])];
    for version in [1, 2] {
        let body = selected_tuple_body(stops[0].clone(), stops[1].clone());
        let expected = set(stops.clone());
        let program = fold_program(version, &set(vec![]), &collection, &body, &expected);
        assert!(holds(&program, "stops at first difference"), "v{version}");
        let body = selected_tuple_body(reaches[0].clone(), reaches[1].clone());
        let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version} reaches");
    }
}

fn selected_tuple_body(first: Value, second: Value) -> Value {
    branching_union_body("p", vec![first], vec![second])
}

#[test]
fn a_record_and_a_sequence_of_different_lengths_are_refused() {
    let collection = set(vec![text("p"), text("q")]);
    for version in [1, 2] {
        let body = selected_tuple_body(record(vec![("a", int(1))]), tuple(vec![int(1), int(2)]));
        let program = fold_program(version, &set(vec![]), &collection, &body, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version}");
    }
}

#[test]
fn matching_record_fields_by_name_charges_the_budget_in_proportion_to_the_fields() {
    let collection = set(vec![text("p"), text("q")]);
    let width = |count: usize, shift: i32| -> Value {
        record(
            (0..count)
                .map(|index| (format!("f{index:05}"), int(index as i32 + shift)))
                .collect::<Vec<_>>()
                .iter()
                .map(|(name, value)| (name.as_str(), value.clone()))
                .collect(),
        )
    };
    let work = |count: usize| -> u64 {
        let (first, second) = (width(count, 0), width(count, 1));
        let expected = set(vec![first.clone(), second.clone()]);
        let body = selected_tuple_body(first, second);
        let program = fold_program(1, &set(vec![]), &collection, &body, &expected);
        run(&program).unwrap().work
    };
    let (narrow, wide) = (work(100), work(200));
    assert_eq!((narrow, wide), (4603, 9103));
}

#[test]
fn a_set_nested_in_a_shared_or_lone_member_is_checked_for_mixed_kinds() {
    let collection = set(vec![text("p"), text("q")]);
    let mixed = set(vec![
        kinds_record(int(0), truth()),
        kinds_record(int(1), int(0)),
    ]);
    let shared = branching_union_body(
        "p",
        vec![tuple(vec![mixed.clone(), text("p")])],
        vec![tuple(vec![mixed.clone(), text("q")])],
    );
    let lone = branching_union_body("p", vec![mixed.clone()], vec![mixed.clone()]);
    for version in [1, 2] {
        for (label, body) in [("shared", &shared), ("lone", &lone)] {
            let program = fold_program(version, &set(vec![]), &collection, body, &set(vec![]));
            assert_eq!(refusal(&program), STRINGS, "v{version} {label}");
        }
    }
}

#[test]
fn a_function_domain_is_checked_for_mixed_kinds_whatever_the_other_member() {
    let collection = set(vec![text("p"), text("q")]);
    let first = kinds_record(int(0), truth());
    let second = kinds_record(int(1), int(0));
    let function = |slot: usize, members: Vec<Value>| json!({"op":"function","bounds":[{"slot":slot,"domain":{"kind":"value","value":set(members)}}],"body":int(0)});
    for version in [1, 2] {
        let inner = if version == 1 { 2 } else { 0 };
        let third = kinds_record(int(1), truth());
        let mixed = branching_union_body(
            "p",
            vec![function(inner, vec![first.clone(), second.clone()])],
            vec![tuple(vec![])],
        );
        let uniform = branching_union_body(
            "p",
            vec![function(inner, vec![first.clone(), third.clone()])],
            vec![tuple(vec![])],
        );
        let program = fold_program(version, &set(vec![]), &collection, &mixed, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version} mixed");
        let expected = set(vec![
            function(0, vec![first.clone(), third.clone()]),
            tuple(vec![]),
        ]);
        let program = fold_program(version, &set(vec![]), &collection, &uniform, &expected);
        assert!(holds(&program, "uniform domain"), "v{version} uniform");
    }
}

#[test]
fn a_source_set_with_mixed_field_kinds_is_refused_before_the_fold_is_admitted() {
    let body = json!({"op":"add","left":acc(),"right":int(1)});
    let mixed = set(vec![
        kinds_record(int(0), truth()),
        kinds_record(int(1), int(0)),
    ]);
    let compatible = set(vec![
        kinds_record(int(0), truth()),
        kinds_record(int(1), truth()),
    ]);
    for version in [1, 2] {
        let program = fold_program(version, &int(0), &mixed, &body, &int(2));
        assert_eq!(
            refusal(&program),
            "Incomparable TLA values in record fields",
            "v{version} mixed"
        );
        let program = fold_program(version, &int(0), &compatible, &body, &int(2));
        assert!(
            holds(&program, "compatible source"),
            "v{version} compatible"
        );
    }
}

fn truth_literal(value: bool) -> Value {
    json!({"op":"literal","value":{"type":"bool","value":value}})
}

#[test]
fn a_singleton_source_holding_a_set_of_incomparable_records_is_refused() {
    let mixed = set(vec![
        record(vec![("a", int(0)), ("b", truth_literal(false))]),
        record(vec![("a", int(1)), ("b", int(0))]),
    ]);
    let body = json!({"op":"add","left":acc(),"right":int(1)});
    for version in [1, 2] {
        let program = fold_program(version, &int(0), &set(vec![mixed.clone()]), &body, &int(1));
        let message = refusal(&program);
        assert_eq!(
            message, "Incomparable TLA values in record fields",
            "v{version}"
        );
    }
}

#[test]
fn a_singleton_source_holding_a_set_of_comparable_records_is_accepted() {
    let comparable = set(vec![
        record(vec![("a", int(0)), ("b", truth_literal(false))]),
        record(vec![("a", int(1)), ("b", truth_literal(true))]),
    ]);
    let body = json!({"op":"add","left":acc(),"right":int(1)});
    for version in [1, 2] {
        let source = set(vec![comparable.clone()]);
        let program = fold_program(version, &int(0), &source, &body, &int(1));
        assert!(holds(&program, "comparable singleton"), "v{version}");
        let wrong = fold_program(version, &int(0), &source, &body, &int(2));
        assert!(!holds(&wrong, "comparable singleton control"), "v{version}");
    }
}

#[test]
fn a_wide_source_member_is_not_copied_for_each_singleton_it_is_compared_with() {
    let work = |width: usize| -> u64 {
        let wide = set((0..width)
            .map(|index| text(&format!("w{index:04}")))
            .collect());
        let mut members = vec![wide];
        members.extend((0..40).map(|index| set(vec![text(&format!("s{index:02}"))])));
        let body = json!({"op":"add","left":acc(),"right":int(1)});
        let program = fold_program(1, &int(0), &set(members), &body, &int(41));
        let result = run(&program).unwrap();
        assert!(result.violation.is_none());
        result.work
    };
    let (narrow, wide) = (work(100), work(200));
    assert_eq!((narrow, wide), (15728, 17428));
}

fn enabled(guard: Value) -> Value {
    json!({"op":"enabled","branches":[{"name":"Enabled","steps":[{"kind":"guard","expression":guard}]}]})
}

fn enabled_fold(version: u8, guard: Value, expected: Value) -> SafetyProgram {
    let collection = set(vec![text("p"), text("q")]);
    let body = enabled(guard);
    let (callback, definitions) = if version == 1 {
        (body, vec![])
    } else {
        (
            json!({"op":"call","definition":0,"arguments":[bound(0),bound(1)],"captures":[]}),
            vec![definition(0, body, 0)],
        )
    };
    let fold = json!({"op":"fold","accumulator":0,"initial":truth_literal(false),"collection":collection,"order":"set-members","body":callback});
    wire(version, expected, fold, definitions)
}

#[test]
fn an_enabled_guard_that_does_not_read_the_fold_slots_is_not_a_mention_of_the_element() {
    let reads_state = json!({"op":"eq","left":{"op":"read","slot":0,"next":false},"right":{"op":"read","slot":0,"next":false}});
    for version in [1, 2] {
        for guard in [reads_state.clone(), truth_literal(true)] {
            let program = enabled_fold(version, guard, truth_literal(true));
            assert!(holds(&program, "enabled over constants"), "v{version}");
        }
    }
}

#[test]
fn an_enabled_guard_that_reads_the_fold_element_is_refused() {
    for version in [1, 2] {
        let element = if version == 1 { bound(1) } else { parameter(1) };
        let guard = json!({"op":"eq","left":element,"right":text("p")});
        let program = enabled_fold(version, guard, truth_literal(true));
        assert_eq!(refusal(&program), STRINGS, "v{version}");
    }
}

#[test]
fn a_callback_call_that_passes_neither_fold_slot_reads_no_element() {
    let strings = set(vec![text("p"), text("q")]);
    let constant = json!({"id":0,"parameterCount":0,"captureCount":0,"bodyKind":"expression","localScope":0,"body":int(20)});
    let fold = |body: Value| json!({"op":"fold","accumulator":0,"initial":int(0),"collection":strings,"order":"set-members","body":body});
    let call = |captures: Vec<Value>| json!({"op":"call","definition":0,"arguments":[],"captures":captures});
    let program = wire(2, int(20), fold(call(vec![])), vec![constant.clone()]);
    assert!(holds(&program, "constant definition"));
    let wrong = wire(2, int(0), fold(call(vec![])), vec![constant.clone()]);
    assert!(!holds(&wrong, "constant definition control"));
    let passing = json!({"id":0,"parameterCount":0,"captureCount":1,"bodyKind":"expression","localScope":0,"body":int(20)});
    let program = wire(2, int(20), fold(call(vec![bound(1)])), vec![passing]);
    assert_eq!(refusal(&program), STRINGS);
}

#[test]
fn integer_function_keys_that_could_overflow_in_tlc_are_refused_in_a_result() {
    let collection = set(vec![text("p"), text("q")]);
    let far = |key: i32| json!({"op":"data","value":{"type":"map","value":[[{"type":"int","value":key.to_string()},{"type":"int","value":"0"}]]}});
    for version in [1, 2] {
        let wide = selected_tuple_body(tuple(vec![int(0)]), far(-2147483647));
        let program = fold_program(version, &set(vec![]), &collection, &wide, &set(vec![]));
        assert_eq!(refusal(&program), STRINGS, "v{version} wide");
        let near = selected_tuple_body(tuple(vec![int(0)]), far(5));
        let expected = set(vec![tuple(vec![int(0)]), far(5)]);
        let program = fold_program(version, &set(vec![]), &collection, &near, &expected);
        assert!(holds(&program, "near keys"), "v{version} near");
    }
}

fn variant(tag: &str, value: Value) -> Value {
    record(vec![(tag, value)])
}

fn compare(op: &str, left: Value, right: Value) -> Value {
    json!({"op":op,"left":left,"right":right})
}

fn when(condition: Value, consequent: Value, alternative: Value) -> Value {
    json!({"op":"if","condition":condition,"consequent":consequent,"alternative":alternative})
}

fn tag_is(tag: &str, element: Value) -> Value {
    compare(
        "eq",
        json!({"op":"variant-tag","argument":element}),
        text(tag),
    )
}

fn unmatched() -> Value {
    json!({"op":"unmatched-case","location":"line 3, column 13"})
}

fn at_index(target: Value, index: i32) -> Value {
    json!({"op":"at","target":target,"key":int(index)})
}

fn call(definition: usize, arguments: Vec<Value>, captures: Vec<Value>) -> Value {
    json!({"op":"call","definition":definition,"arguments":arguments,"captures":captures})
}

fn capture(slot: usize) -> Value {
    json!({"op":"capture","slot":slot})
}

fn callee(id: usize, parameters: usize, captures: usize, body: Value) -> Value {
    json!({"id":id,"parameterCount":parameters,"captureCount":captures,"bodyKind":"expression","localScope":0,"body":body})
}

fn pick(tag: &str) -> Value {
    when(tag_is(tag, elem()), at(elem(), tag), acc())
}

fn add_one(value: Value) -> Value {
    json!({"op":"add","left":value,"right":int(1)})
}

#[derive(Clone)]
struct Versioned {
    initial: Value,
    collection: Value,
    expanded: Value,
    callback: Value,
    callees: Vec<Value>,
    expected: Value,
}

impl Versioned {
    fn program(&self, version: u8) -> SafetyProgram {
        let (body, definitions) = if version == 1 {
            (self.expanded.clone(), vec![])
        } else {
            let mut definitions = vec![callee(0, 2, 0, self.callback.clone())];
            definitions.extend(self.callees.iter().cloned());
            (call(0, vec![bound(0), bound(1)], vec![]), definitions)
        };
        let fold = json!({"op":"fold","accumulator":0,"initial":self.initial,"collection":self.collection,"order":"set-members","body":body});
        wire(version, self.expected.clone(), fold, definitions)
    }

    fn expecting(&self, expected: Value) -> Self {
        Self {
            expected,
            ..self.clone()
        }
    }
}

fn effs() -> Value {
    set(vec![
        variant("ClearX", int(7)),
        variant("StoreX", int(3)),
        variant("ClearX", int(9)),
    ])
}

fn rs() -> Value {
    set(vec![
        record(vec![("s", int(1)), ("p", int(3))]),
        record(vec![("s", int(2)), ("p", int(7))]),
    ])
}

fn rm() -> Value {
    set(vec![
        record(vec![("tag", text("ClearX")), ("value", int(7))]),
        record(vec![("tag", text("StoreX")), ("value", int(3))]),
        record(vec![("tag", text("ClearX")), ("value", int(9))]),
    ])
}

fn s_is(element: Value, value: i32) -> Value {
    compare("eq", at(element, "s"), int(value))
}

#[test]
fn a_selector_with_at_most_one_selected_element_is_accepted() {
    let unmatched_at_the_end = when(
        tag_is("ClearX", elem()),
        at(elem(), "ClearX"),
        when(tag_is("StoreX", elem()), acc(), unmatched()),
    );
    let cases = [
        (
            "one selected",
            set(vec![variant("ClearX", int(7)), variant("StoreX", int(3))]),
            pick("ClearX"),
            int(7),
            int(8),
        ),
        (
            "none selected",
            set(vec![variant("StoreX", int(7)), variant("StoreY", int(3))]),
            pick("ClearX"),
            int(-1),
            int(7),
        ),
        (
            "unmatched case that no element reaches",
            set(vec![variant("ClearX", int(7)), variant("StoreX", int(3))]),
            unmatched_at_the_end,
            int(7),
            int(-1),
        ),
    ];
    for version in [1, 2] {
        for (name, collection, body, expected, wrong) in &cases {
            let program = fold_program(version, &int(-1), collection, body, expected);
            assert!(holds(&program, name), "v{version} {name}");
            let other = fold_program(version, &int(-1), collection, body, wrong);
            assert!(!holds(&other, name), "v{version} {name} control");
        }
    }
}

#[test]
fn selected_elements_that_differ_in_one_entry_are_accepted() {
    let by_record_field = when(
        compare("eq", at(elem(), "tag"), text("ClearX")),
        at(elem(), "value"),
        acc(),
    );
    let same_tag_pair = set(vec![
        record(vec![("tag", text("ClearX")), ("value", int(7))]),
        record(vec![("tag", text("ClearX")), ("value", int(9))]),
    ]);
    let cases = [
        (
            "variants of one tag",
            effs(),
            pick("ClearX"),
            int(9),
            int(7),
        ),
        (
            "records with a tag field",
            rm(),
            by_record_field.clone(),
            int(9),
            int(7),
        ),
        (
            "records that differ only in value",
            same_tag_pair,
            by_record_field,
            int(9),
            int(7),
        ),
    ];
    for version in [1, 2] {
        for (name, collection, body, expected, wrong) in &cases {
            let program = fold_program(version, &int(-1), collection, body, expected);
            assert!(holds(&program, name), "v{version} {name}");
            let other = fold_program(version, &int(-1), collection, body, wrong);
            assert!(!holds(&other, name), "v{version} {name} control");
        }
    }
}

fn tuples_with_a_string() -> Value {
    set(vec![
        tuple(vec![int(1), int(5)]),
        tuple(vec![int(2), int(6)]),
        tuple(vec![int(3), text("x")]),
    ])
}

fn first_below_three() -> Value {
    when(
        compare("lt", at_index(elem(), 1), int(3)),
        at_index(elem(), 2),
        acc(),
    )
}

#[test]
fn selected_elements_without_strings_or_records_are_accepted() {
    for version in [1, 2] {
        let collection = tuples_with_a_string();
        let body = first_below_three();
        let program = fold_program(version, &int(-1), &collection, &body, &int(6));
        assert!(holds(&program, "tuples"), "v{version}");
        let other = fold_program(version, &int(-1), &collection, &body, &int(5));
        assert!(!holds(&other, "tuples control"), "v{version} control");
    }
}

fn call_cases() -> Vec<(&'static str, Versioned, Value)> {
    let (a, e) = (bound(0), bound(1));
    let (p0, p1) = (parameter(0), parameter(1));
    let arm_if = set(vec![
        variant("ClearX", int(7)),
        variant("StoreX", int(3)),
        variant("ClearX", int(-9)),
    ]);
    vec![
        (
            "exhaustive match with a kept arm that captures the accumulator",
            Versioned {
                initial: int(-1),
                collection: effs(),
                expanded: when(
                    tag_is("ClearX", e.clone()),
                    at(e.clone(), "ClearX"),
                    when(tag_is("StoreX", e.clone()), a.clone(), unmatched()),
                ),
                callback: when(
                    tag_is("ClearX", p1.clone()),
                    call(1, vec![at(p1.clone(), "ClearX")], vec![]),
                    when(
                        tag_is("StoreX", p1.clone()),
                        call(2, vec![at(p1.clone(), "StoreX")], vec![p0.clone()]),
                        unmatched(),
                    ),
                ),
                callees: vec![callee(1, 1, 0, parameter(0)), callee(2, 1, 1, capture(0))],
                expected: int(9),
            },
            int(-1),
        ),
        (
            "default arm that applies a lambda to an empty set",
            Versioned {
                initial: int(-1),
                collection: effs(),
                expanded: when(
                    tag_is("ClearX", e.clone()),
                    at(e.clone(), "ClearX"),
                    a.clone(),
                ),
                callback: when(
                    tag_is("ClearX", p1.clone()),
                    call(1, vec![at(p1.clone(), "ClearX")], vec![]),
                    call(2, vec![set(vec![])], vec![p0.clone()]),
                ),
                callees: vec![callee(1, 1, 0, parameter(0)), callee(2, 1, 1, capture(0))],
                expected: int(9),
            },
            int(-1),
        ),
        (
            "arm with a condition",
            Versioned {
                initial: int(-1),
                collection: arm_if,
                expanded: when(
                    tag_is("ClearX", e.clone()),
                    when(
                        compare("gt", at(e.clone(), "ClearX"), int(0)),
                        at(e.clone(), "ClearX"),
                        a.clone(),
                    ),
                    a.clone(),
                ),
                callback: when(
                    tag_is("ClearX", p1.clone()),
                    call(1, vec![at(p1.clone(), "ClearX")], vec![p0.clone()]),
                    call(2, vec![set(vec![])], vec![p0.clone()]),
                ),
                callees: vec![
                    callee(
                        1,
                        1,
                        1,
                        when(
                            compare("gt", parameter(0), int(0)),
                            parameter(0),
                            capture(0),
                        ),
                    ),
                    callee(2, 1, 1, capture(0)),
                ],
                expected: int(7),
            },
            int(-1),
        ),
        (
            "call that receives and discards the accumulator",
            Versioned {
                initial: int(-1),
                collection: rs(),
                expanded: when(s_is(e.clone(), 1), at(e.clone(), "p"), a.clone()),
                callback: when(
                    s_is(p1.clone(), 1),
                    call(1, vec![p0.clone(), at(p1.clone(), "p")], vec![]),
                    p0.clone(),
                ),
                callees: vec![callee(1, 2, 0, parameter(1))],
                expected: int(3),
            },
            int(-1),
        ),
        (
            "callback that forwards the accumulator and the element",
            Versioned {
                initial: int(-1),
                collection: rm(),
                expanded: when(
                    compare("eq", at(e.clone(), "tag"), text("ClearX")),
                    at(e.clone(), "value"),
                    a.clone(),
                ),
                callback: call(1, vec![p0.clone(), p1.clone()], vec![]),
                callees: vec![callee(
                    1,
                    2,
                    0,
                    when(
                        compare("eq", at(parameter(1), "tag"), text("ClearX")),
                        at(parameter(1), "value"),
                        parameter(0),
                    ),
                )],
                expected: int(9),
            },
            int(-1),
        ),
        (
            "accumulator bound to a name",
            Versioned {
                initial: int(-1),
                collection: rs(),
                expanded: when(s_is(e.clone(), 1), at(e.clone(), "p"), a.clone()),
                callback: when(
                    s_is(p1.clone(), 1),
                    at(p1.clone(), "p"),
                    call(1, vec![], vec![p0.clone()]),
                ),
                callees: vec![callee(1, 0, 1, capture(0))],
                expected: int(3),
            },
            int(-1),
        ),
    ]
}

#[test]
fn calls_in_the_step_are_walked_with_their_operands() {
    for (name, case, wrong) in call_cases() {
        for version in [1, 2] {
            assert!(holds(&case.program(version), name), "v{version} {name}");
            let other = case.expecting(wrong.clone()).program(version);
            assert!(!holds(&other, name), "v{version} {name} control");
        }
    }
}

fn balanced(low: usize, high: usize, key: &Value, leaf: &dyn Fn(usize) -> Value) -> Value {
    if high - low == 1 {
        return leaf(low);
    }
    let middle = low + (high - low) / 2;
    when(
        compare("lt", at(key.clone(), "n"), int(middle as i32)),
        balanced(low, middle, key, leaf),
        balanced(middle, high, key, leaf),
    )
}

#[test]
fn a_wide_match_with_many_kept_arms_is_accepted() {
    let arms = 70;
    let numbered =
        |number: usize, value: i32| record(vec![("n", int(number as i32)), ("v", int(value))]);
    let collection = set(vec![numbered(arms, 5), numbered(3, 1), numbered(69, 2)]);
    let expanded = balanced(0, arms + 1, &bound(1), &|index| {
        if index == arms {
            at(bound(1), "v")
        } else {
            bound(0)
        }
    });
    let callback = balanced(0, arms + 1, &parameter(1), &|index| {
        if index == arms {
            call(arms + 1, vec![at(parameter(1), "v")], vec![])
        } else {
            call(index + 1, vec![set(vec![])], vec![parameter(0)])
        }
    });
    let mut callees: Vec<Value> = (0..arms)
        .map(|index| callee(index + 1, 1, 1, capture(0)))
        .collect();
    callees.push(callee(arms + 1, 1, 0, parameter(0)));
    let case = Versioned {
        initial: int(-1),
        collection,
        expanded,
        callback,
        callees,
        expected: int(5),
    };
    for version in [1, 2] {
        assert!(holds(&case.program(version), "wide match"), "v{version}");
        let wrong = case.expecting(int(-1));
        assert!(
            !holds(&wrong.program(version), "wide match"),
            "v{version} control"
        );
    }
}

fn shared_callee_chain(stages: usize) -> Versioned {
    let stage_body = |next: usize, index: i32| {
        when(
            s_is(parameter(1), index),
            call(next, vec![parameter(0), parameter(1)], vec![]),
            call(next, vec![parameter(0), parameter(1)], vec![]),
        )
    };
    let mut callees: Vec<Value> = (1..stages)
        .map(|index| callee(index, 2, 0, stage_body(index + 1, index as i32)))
        .collect();
    callees.push(callee(
        stages,
        2,
        0,
        when(s_is(parameter(1), 1), at(parameter(1), "p"), parameter(0)),
    ));
    Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: Value::Null,
        callback: stage_body(1, 0),
        callees,
        expected: int(3),
    }
}

#[test]
fn a_shared_callee_is_classified_once_per_context() {
    let case = shared_callee_chain(60);
    assert!(holds(&case.program(2), "shared callee chain"));
    assert!(!holds(
        &case.expecting(int(-1)).program(2),
        "shared callee chain control"
    ));
}

#[test]
fn a_long_case_chain_is_walked_in_a_loop() {
    let arms = 40;
    let tag = |index: usize| format!("T{index}");
    let collection = set(vec![
        variant("T0", int(5)),
        variant("T39", int(1)),
        variant("Zq", int(3)),
    ]);
    let mut body = acc();
    for index in (0..arms).rev() {
        let leaf = if index == 0 { at(elem(), "T0") } else { acc() };
        body = when(tag_is(&tag(index), elem()), leaf, body);
    }
    for version in [1, 2] {
        let program = fold_program(version, &int(-1), &collection, &body, &int(5));
        assert!(holds(&program, "long chain"), "v{version}");
        let wrong = fold_program(version, &int(-1), &collection, &body, &int(-1));
        assert!(!holds(&wrong, "long chain"), "v{version} control");
    }
}

fn two_variants() -> Value {
    set(vec![variant("ClearX", int(1)), variant("StoreX", int(2))])
}

fn looping_selector() -> Versioned {
    let looping = json!({"id":1,"recursive":true,"parameterCount":1,"captureCount":0,"bodyKind":"expression","localScope":0,
        "body":call(1, vec![parameter(0)], vec![])});
    Versioned {
        initial: int(-1),
        collection: two_variants(),
        expanded: Value::Null,
        callback: when(
            tag_is("ClearX", parameter(1)),
            call(1, vec![at(parameter(1), "ClearX")], vec![]),
            parameter(0),
        ),
        callees: vec![looping],
        expected: int(1),
    }
}

fn deep_selector() -> Versioned {
    let chain = 300;
    let mut callees = vec![callee(1, 1, 0, parameter(0))];
    for index in 2..=chain {
        callees.push(callee(
            index,
            1,
            0,
            add_one(call(index - 1, vec![parameter(0)], vec![])),
        ));
    }
    Versioned {
        initial: int(-1),
        collection: two_variants(),
        expanded: Value::Null,
        callback: when(
            tag_is("ClearX", parameter(1)),
            call(chain, vec![at(parameter(1), "ClearX")], vec![]),
            parameter(0),
        ),
        callees,
        expected: int(1),
    }
}

#[test]
fn a_selector_fold_reports_its_budget_instead_of_a_refusal() {
    for version in [1, 2] {
        let program = fold_program(version, &int(-1), &effs(), &pick("ClearX"), &int(9));
        let complete = program.check(bounds(100_000)).unwrap();
        assert_eq!(complete.status, "complete", "v{version}");
        for budget in 1..complete.work {
            let result = program.check(bounds(budget)).unwrap();
            assert_eq!(result.status, "bounded", "v{version} budget {budget}");
        }
    }
    let result = run(&looping_selector().program(2)).unwrap();
    assert_eq!(result.status, "bounded");
    assert_eq!(result.reason.as_deref(), Some("evaluation"));
    let error = run(&deep_selector().program(2)).unwrap_err();
    assert_eq!(error.code, "protocol");
    assert_eq!(error.message, "Safety evaluation nesting exceeds 256");
}

#[test]
fn selector_shape_checks_report_their_budget() {
    let (tuples, tuple_body) = (tuples_with_a_string(), first_below_three());
    let cases = [
        ("shared domain", effs(), pick("ClearX"), int(9)),
        ("without strings or records", tuples, tuple_body, int(6)),
    ];
    for version in [1, 2] {
        for (name, collection, body, expected) in &cases {
            let program = fold_program(version, &int(-1), collection, body, expected);
            let complete = program
                .check(bounds(100_000))
                .unwrap_or_else(|error| panic!("v{version} {name}: {}", error.message));
            assert_eq!(complete.status, "complete", "v{version} {name}");
            for budget in 1..complete.work {
                let result = program.check(bounds(budget)).unwrap();
                assert_eq!(
                    result.status, "bounded",
                    "v{version} {name} budget {budget}"
                );
            }
        }
    }
}

fn forwarding_chain(depth: usize) -> Versioned {
    let leaf = when(s_is(parameter(1), 1), at(parameter(1), "p"), parameter(0));
    let forward = || call(1, vec![parameter(0), parameter(1)], vec![]);
    let mut callees = Vec::new();
    for index in 1..depth {
        callees.push(callee(
            index,
            2,
            0,
            call(index + 1, vec![parameter(0), parameter(1)], vec![]),
        ));
    }
    callees.push(callee(depth, 2, 0, leaf));
    Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(s_is(bound(1), 1), at(bound(1), "p"), bound(0)),
        callback: forward(),
        callees,
        expected: int(3),
    }
}

#[test]
fn the_known_ir_version_differences_are_pinned() {
    for depth in [64, 65] {
        let case = forwarding_chain(depth);
        assert!(
            holds(&case.program(1), "forwarding chain"),
            "v1 depth {depth}"
        );
        if depth == 64 {
            assert!(
                holds(&case.program(2), "forwarding chain"),
                "v2 depth {depth}"
            );
        } else {
            assert_eq!(refusal(&case.program(2)), RECORDS, "v2 depth {depth}");
        }
    }

    let by_identity = Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(s_is(bound(1), 1), at(bound(1), "p"), bound(0)),
        callback: call(
            1,
            vec![call(2, vec![parameter(0)], vec![]), parameter(1)],
            vec![],
        ),
        callees: vec![
            callee(
                1,
                2,
                0,
                when(s_is(parameter(1), 1), at(parameter(1), "p"), parameter(0)),
            ),
            callee(2, 1, 0, parameter(0)),
        ],
        expected: int(3),
    };
    assert!(holds(&by_identity.program(1), "identity operand"), "v1");
    assert_eq!(refusal(&by_identity.program(2)), RECORDS, "v2");

    let unread_condition = |condition: Value| Versioned {
        initial: int(0),
        collection: rs(),
        expanded: when(condition.clone(), int(5), bound(0)),
        callback: when(
            condition,
            call(1, vec![parameter(0), parameter(1)], vec![]),
            parameter(0),
        ),
        callees: vec![callee(1, 2, 0, int(5))],
        expected: int(0),
    };
    let never = unread_condition(compare("eq", int(1), int(2)));
    assert!(holds(&never.program(1), "element discarded"), "v1");
    assert!(holds(&never.program(2), "element discarded"), "v2");
    let failing = unread_condition(compare(
        "eq",
        json!({"op":"head","argument":tuple(vec![])}),
        int(1),
    ));
    assert_eq!(
        run(&failing.program(1)).unwrap_err().message,
        "Head of an empty sequence"
    );
    assert_eq!(refusal(&failing.program(2)), RECORDS);

    let discarded_in_condition = Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(s_is(bound(1), 1), at(bound(1), "p"), bound(0)),
        callback: when(
            compare(
                "eq",
                at(call(1, vec![parameter(0), parameter(1)], vec![]), "s"),
                int(1),
            ),
            at(parameter(1), "p"),
            parameter(0),
        ),
        callees: vec![callee(1, 2, 0, parameter(1))],
        expected: int(3),
    };
    assert!(holds(&discarded_in_condition.program(1), "condition"), "v1");
    assert_eq!(refusal(&discarded_in_condition.program(2)), RECORDS, "v2");

    let discarded_in_leaf = Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(s_is(bound(1), 1), add_one(at(bound(1), "p")), bound(0)),
        callback: when(
            s_is(parameter(1), 1),
            add_one(call(1, vec![parameter(0), at(parameter(1), "p")], vec![])),
            parameter(0),
        ),
        callees: vec![callee(1, 2, 0, parameter(1))],
        expected: int(4),
    };
    assert!(holds(&discarded_in_leaf.program(1), "leaf"), "v1");
    assert_eq!(refusal(&discarded_in_leaf.program(2)), RECORDS, "v2");
}

#[test]
fn selected_elements_whose_order_needs_intern_ids_are_refused() {
    let tagged_leaves = when(
        tag_is("ClearX", elem()),
        int(7),
        when(tag_is("StoreX", elem()), int(9), acc()),
    );
    let two_keys = |first: Fields, second: Fields, third: Fields| {
        set(vec![record(first), record(second), record(third)])
    };
    let by_s = when(s_is(elem(), 1), at(elem(), "p"), acc());
    let cases = [
        (
            "selected elements with different tags",
            int(7),
            set(vec![variant("ClearX", int(0)), variant("StoreX", int(0))]),
            tagged_leaves,
        ),
        (
            "string values",
            text("none"),
            set(vec![
                variant("Write", text("Alpha")),
                variant("Write", text("Beta")),
                variant("Other", text("Alpha")),
            ]),
            pick("Write"),
        ),
        (
            "record values",
            variant("Alpha", int(0)),
            set(vec![
                variant("Write", variant("Alpha", int(1))),
                variant("Write", variant("Beta", int(1))),
                variant("Other", variant("Alpha", int(5))),
            ]),
            pick("Write"),
        ),
        (
            "two keys that differ in opposite directions",
            int(-1),
            two_keys(
                vec![("s", int(1)), ("p", int(1)), ("q", int(2))],
                vec![("s", int(1)), ("p", int(2)), ("q", int(1))],
                vec![("s", int(0)), ("p", int(0)), ("q", int(0))],
            ),
            by_s.clone(),
        ),
        (
            "two keys that differ in opposite directions with the fields reordered",
            int(-1),
            two_keys(
                vec![("s", int(1)), ("q", int(2)), ("p", int(1))],
                vec![("s", int(1)), ("q", int(1)), ("p", int(2))],
                vec![("s", int(0)), ("q", int(0)), ("p", int(0))],
            ),
            by_s,
        ),
    ];
    for version in [1, 2] {
        for (name, initial, collection, body) in &cases {
            let program = fold_program(version, initial, collection, body, &int(0));
            assert_eq!(refusal(&program), RECORDS, "v{version} {name}");
        }
    }
}

#[test]
fn a_selector_branch_or_condition_that_reads_the_accumulator_is_refused() {
    let letters = set(vec![
        variant("A", int(1)),
        variant("B", int(2)),
        variant("A", int(3)),
    ]);
    let clear_store = set(vec![variant("ClearX", int(7)), variant("StoreX", int(3))]);
    let negative = compare("lt", acc(), int(0));
    let and = |left: Value, right: Value| json!({"op":"and","left":left,"right":right});
    let cases = [
        (
            "count",
            int(0),
            letters.clone(),
            when(tag_is("A", elem()), add_one(acc()), acc()),
        ),
        (
            "maximum",
            int(-1),
            letters,
            when(
                and(tag_is("A", elem()), compare("gt", at(elem(), "A"), acc())),
                at(elem(), "A"),
                acc(),
            ),
        ),
        (
            "first wins",
            int(-1),
            clear_store,
            when(
                and(negative.clone(), tag_is("ClearX", elem())),
                at(elem(), "ClearX"),
                when(
                    and(negative, tag_is("StoreX", elem())),
                    at(elem(), "StoreX"),
                    acc(),
                ),
            ),
        ),
    ];
    for version in [1, 2] {
        for (name, initial, collection, body) in &cases {
            let program = fold_program(version, initial, collection, body, &int(0));
            assert_eq!(refusal(&program), RECORDS, "v{version} {name}");
        }
    }
}

#[test]
fn an_unselected_branch_that_changes_the_accumulator_is_refused() {
    let collection = set(vec![variant("ClearX", int(7)), variant("StoreX", int(3))]);
    let body = when(
        tag_is("ClearX", elem()),
        at(elem(), "ClearX"),
        add_one(acc()),
    );
    for version in [1, 2] {
        let program = fold_program(version, &int(-1), &collection, &body, &int(0));
        assert_eq!(refusal(&program), RECORDS, "v{version}");
    }
}

#[test]
fn near_misses_of_a_kept_call_are_refused() {
    let alias_plus = Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(s_is(bound(1), 1), at(bound(1), "p"), add_one(bound(0))),
        callback: when(
            s_is(parameter(1), 1),
            at(parameter(1), "p"),
            call(1, vec![], vec![parameter(0)]),
        ),
        callees: vec![callee(1, 0, 1, add_one(capture(0)))],
        expected: int(4),
    };
    let index_mismatch = Versioned {
        initial: int(-1),
        collection: rs(),
        expanded: when(
            s_is(bound(1), 1),
            at(bound(1), "p"),
            json!({"op":"add","left":at(bound(1), "p"),"right":int(100)}),
        ),
        callback: when(
            s_is(parameter(1), 1),
            at(parameter(1), "p"),
            call(
                1,
                vec![
                    parameter(0),
                    json!({"op":"add","left":at(parameter(1), "p"),"right":int(100)}),
                ],
                vec![],
            ),
        ),
        callees: vec![callee(1, 2, 0, parameter(1))],
        expected: int(107),
    };
    for (name, case) in [
        ("alias plus", alias_plus),
        ("index mismatch", index_mismatch),
    ] {
        for version in [1, 2] {
            assert_eq!(
                refusal(&case.program(version)),
                RECORDS,
                "v{version} {name}"
            );
        }
    }
}

#[test]
fn a_body_without_an_unselected_branch_is_not_a_selector() {
    let collection = set(vec![variant("ClearX", int(7)), variant("ClearX", int(9))]);
    for version in [1, 2] {
        let program = fold_program(version, &int(0), &collection, &elem(), &int(0));
        assert_eq!(refusal(&program), RECORDS, "v{version}");
    }
}

#[test]
fn a_selector_body_error_turns_into_the_order_refusal() {
    let collection = set(vec![
        variant("ClearX", int(7)),
        variant("StoreX", int(3)),
        variant("Zed", int(1)),
    ]);
    let body = when(
        tag_is("ClearX", elem()),
        at(elem(), "ClearX"),
        when(tag_is("StoreX", elem()), acc(), unmatched()),
    );
    for version in [1, 2] {
        let program = fold_program(version, &int(-1), &collection, &body, &int(0));
        assert_eq!(refusal(&program), RECORDS, "v{version}");
    }
}

#[test]
fn a_selector_over_a_source_with_mixed_field_kinds_is_refused() {
    let mixed_kinds = set(vec![
        record(vec![("tag", text("A")), ("v", int(1))]),
        record(vec![("tag", text("B")), ("v", truth())]),
    ]);
    let by_tag = when(
        compare("eq", at(elem(), "tag"), text("A")),
        at(elem(), "v"),
        acc(),
    );
    let unselected_model_value = set(vec![
        variant("ClearX", int(7)),
        variant("StoreX", model_value("m")),
    ]);
    for version in [1, 2] {
        let program = fold_program(version, &int(-1), &mixed_kinds, &by_tag, &int(0));
        assert_eq!(
            refusal(&program),
            "Incomparable TLA values in record fields",
            "v{version} mixed kinds"
        );
        let program = fold_program(
            version,
            &int(-1),
            &unselected_model_value,
            &pick("ClearX"),
            &int(0),
        );
        let message = refusal(&program);
        assert!(
            message == RECORDS || message == MODEL_VALUES,
            "v{version} model value: {message}"
        );
    }
}

fn wide_pair(width: i32) -> SafetyProgram {
    let sequence = |shift: i32| tuple((0..width).map(|index| int(index + shift)).collect());
    let collection = set(vec![
        record(vec![("tag", text("A")), ("w", sequence(0))]),
        record(vec![("tag", text("A")), ("w", sequence(1))]),
    ]);
    let body = when(
        compare("eq", at(elem(), "tag"), text("A")),
        at(elem(), "w"),
        acc(),
    );
    fold_program(1, &int(-1), &collection, &body, &tuple(vec![]))
}

#[test]
fn the_selected_shape_check_charges_every_entry_of_a_wide_value() {
    let work = |width: i32| run(&wide_pair(width)).unwrap().work;
    assert_eq!(work(110) - work(10), 1000);
    assert_eq!(work(1110) - work(110), 10000);
}

fn rooted(root: Value, definitions: Vec<Value>, expected: &Value) -> SafetyProgram {
    let fold = json!({"op":"fold","accumulator":0,"initial":int(-1),"collection":rs(),"order":"set-members","body":root});
    wire(2, expected.clone(), fold, definitions)
}

#[test]
fn a_root_call_that_does_not_pass_the_fold_slots_in_order_is_still_walked() {
    let element_kept =
        |accumulator: Value| when(s_is(parameter(0), 1), at(parameter(0), "p"), accumulator);
    let swapped = |expected: &Value| {
        rooted(
            call(0, vec![bound(1), bound(0)], vec![]),
            vec![callee(0, 2, 0, element_kept(parameter(1)))],
            expected,
        )
    };
    let captured = |expected: &Value| {
        rooted(
            call(0, vec![bound(1)], vec![bound(0)]),
            vec![callee(0, 1, 1, element_kept(capture(0)))],
            expected,
        )
    };
    for (name, build) in [
        ("swapped", &swapped as &dyn Fn(&Value) -> SafetyProgram),
        ("captured accumulator", &captured),
    ] {
        assert!(holds(&build(&int(3)), name), "{name}");
        assert!(!holds(&build(&int(7)), name), "{name} control");
    }
    let reads_accumulator = rooted(
        call(0, vec![bound(1), bound(0)], vec![]),
        vec![callee(
            0,
            2,
            0,
            when(s_is(parameter(0), 1), add_one(parameter(1)), parameter(1)),
        )],
        &int(0),
    );
    assert_eq!(refusal(&reads_accumulator), RECORDS);
}

thread_local! {
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATED.try_with(|total| total.set(total.get() + layout.size()));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATED.try_with(|total| total.set(total.get() + new_size));
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn allocated_by_check(program: &SafetyProgram, budget: u64) -> (usize, String) {
    let before = ALLOCATED.with(Cell::get);
    let result = program.check(bounds(budget)).unwrap();
    (ALLOCATED.with(Cell::get) - before, result.status)
}

#[test]
fn a_shape_check_with_too_little_budget_does_not_allocate_for_the_width() {
    let width = 20_000;
    let program = wide_pair(width);
    let work = program.check(bounds(100_000_000)).unwrap().work;
    let (before, before_status) = allocated_by_check(&program, work * 6 / 10);
    let (inside, inside_status) = allocated_by_check(&program, work * 7 / 10);
    assert_eq!(
        (before_status.as_str(), inside_status.as_str()),
        ("bounded", "bounded")
    );
    assert!(inside - before < 24 * width as usize, "{before} {inside}");
}

fn reordered_chain(calls_below_root: usize) -> SafetyProgram {
    let mut definitions = Vec::new();
    for index in 0..calls_below_root {
        definitions.push(callee(
            index,
            2,
            0,
            call(index + 1, vec![parameter(0), parameter(1)], vec![]),
        ));
    }
    definitions.push(callee(
        calls_below_root,
        2,
        0,
        when(s_is(parameter(0), 1), at(parameter(0), "p"), parameter(1)),
    ));
    rooted(
        call(0, vec![bound(1), bound(0)], vec![]),
        definitions,
        &int(3),
    )
}

#[test]
fn the_call_limit_below_a_reordered_root_call_is_the_same_as_below_a_canonical_one() {
    assert!(holds(&reordered_chain(64), "64 calls"));
    assert_eq!(refusal(&reordered_chain(65)), RECORDS);
}

fn branching_chain(levels: usize) -> SafetyProgram {
    let parameters = levels + 3;
    let arguments = |level: usize, toggled: Option<usize>| -> Vec<Value> {
        (0..parameters)
            .map(|slot| match toggled {
                Some(target) if slot == target => parameter(0),
                _ if level == 0 && slot > 1 => parameter(1),
                _ => parameter(slot),
            })
            .collect()
    };
    let forwarding = |level: usize| {
        let toggled = level + 2;
        let wide = |arguments: Vec<Value>| call(level + 1, arguments, vec![]);
        callee(
            level,
            if level == 0 { 2 } else { parameters },
            0,
            when(
                s_is(parameter(1), 1),
                wide(arguments(level, None)),
                wide(arguments(level, Some(toggled))),
            ),
        )
    };
    let mut definitions: Vec<Value> = (0..levels).map(forwarding).collect();
    definitions.push(callee(
        levels,
        parameters,
        0,
        when(s_is(parameter(1), 1), at(parameter(1), "p"), parameter(0)),
    ));
    rooted(
        call(0, vec![bound(0), bound(1)], vec![]),
        definitions,
        &int(3),
    )
}

#[test]
fn a_selector_walk_over_many_reference_layouts_is_bounded() {
    assert!(holds(&branching_chain(3), "3 levels"));
    assert_eq!(refusal(&branching_chain(16)), RECORDS);
}
