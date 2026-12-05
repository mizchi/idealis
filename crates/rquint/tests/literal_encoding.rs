use idealis_core::{CompileOptions, IrVersion, SafetyBounds, Value as StateValue};
use rquint::{Options, Translation, translate, translate_entry};
use serde_json::{Value, json};

const ACCEPTED: &[&str] = &[
    "",
    "\u{c}\t\"\\\n\r",
    r#"\f\t\"\\\n\r"#,
    "café ¡¬®ÿ ' (* *)",
];
const REFUSED: &[char] = &[
    '\0', '\u{8}', '\u{b}', '\u{1f}', '\u{7f}', '\u{85}', '\u{9f}', '\u{a0}', '\u{ad}', '`', 'Ā',
    '\u{301}', '\u{200b}', '€', 'あ', '🙂',
];

fn options() -> Options {
    Options {
        invariants: vec!["never".into()],
        ..Options::default()
    }
}

fn plain_ir(value: &str) -> String {
    let slot = json!({"kind": "name", "name": "slot"});
    json!({
        "main": "PlainLiteral",
        "modules": [{
            "name": "PlainLiteral",
            "declarations": [
                {"kind": "var", "name": "slot"},
                {"kind": "def", "name": "init", "qualifier": "action", "expr": {
                    "kind": "app", "opcode": "assign",
                    "args": [slot, {"kind": "str", "value": value}]
                }},
                {"kind": "def", "name": "step", "qualifier": "action", "expr": {
                    "kind": "app", "opcode": "assign", "args": [slot, slot]
                }},
                {"kind": "def", "name": "never", "qualifier": "val", "expr": {
                    "kind": "app", "opcode": "neq", "args": [slot, slot]
                }}
            ]
        }]
    })
    .to_string()
}

fn instance_ir(value: &str) -> String {
    let mut bundle: Value =
        serde_json::from_str(include_str!("fixtures/literal-encoding-instance.json")).unwrap();
    let instance = &mut bundle["modules"][1]["declarations"][0];
    instance["overrides"][0][1]["value"] = json!(value);
    let instance = instance.clone();
    for row in bundle["table"].as_object_mut().unwrap().values_mut() {
        if row["importedFrom"]["id"] == instance["id"] {
            row["importedFrom"] = instance.clone();
        }
    }
    bundle.to_string()
}

fn check_initial_value(out: Translation, expected: &str) {
    let result = idealis_core::compile_tla_with_options(
        &out.source,
        &out.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
    .check(SafetyBounds {
        max_depth: 2,
        max_states: 2,
        max_work: 10_000,
        max_temporal_nodes: None,
    })
    .unwrap();
    assert_eq!(result.status, "invariant-violation");
    let violation = result.violation.unwrap();
    assert_eq!(violation.name, "never");
    assert_eq!(violation.trace.len(), 1);
    assert_eq!(
        violation.trace[0].values,
        [StateValue::String(expected.into())]
    );
}

#[test]
fn plain_expression_preserves_the_initial_string() {
    for value in ACCEPTED {
        check_initial_value(translate(&plain_ir(value), &options()).unwrap(), value);
    }
}

#[test]
fn instance_override_preserves_the_initial_string() {
    for value in ACCEPTED {
        check_initial_value(
            translate_entry(&instance_ir(value), &options()).unwrap(),
            value,
        );
    }
}

#[test]
fn plain_expression_refuses_unsupported_characters() {
    for &ch in REFUSED {
        let error = translate(&plain_ir(&format!("a{ch}b")), &options()).unwrap_err();
        assert!(
            error.0.starts_with("unsupported Quint construct: "),
            "{error}"
        );
        assert!(
            error.0.contains(&format!("U+{:04X}", u32::from(ch))),
            "{error}"
        );
    }
}

#[test]
fn instance_override_refuses_unsupported_characters() {
    for &ch in REFUSED {
        let error = translate_entry(&instance_ir(&format!("a{ch}b")), &options()).unwrap_err();
        assert!(
            error.0.starts_with(
                "unsupported Quint construct: instance string override cannot be emitted as a TLA+ literal"
            ),
            "{error}"
        );
        assert!(
            error.0.contains(&format!("U+{:04X}", u32::from(ch))),
            "{error}"
        );
    }
}
