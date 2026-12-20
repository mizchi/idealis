//! The JSON Schema of a model with sorts named like its own definitions
//! `Config`, `State` and `Command` (#345). Each sort has a definition of
//! its own, `__idealis_{name}`, and the references to the sort reach it, so
//! `validate` and the conformance check read valid input of such a model.
//! The values keep the model's names.
use idealis_check::conform::Validator;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{Value, json};

/// A model with one sig `name`, a set of it and an action that adds one.
fn one(name: &str) -> String {
    format!(
        "model One {{
  entity {name}
  var held: set {name}
  init {{ no held }}
  behavior hold(a: {name}) {{
    update {{ held = held + a }}
  }}
  scope {name} = 2, steps = 2
}}
"
    )
}

fn schema(source: &str) -> String {
    idealis_model::bindings::json_schema(&idealis_model::parse(source).unwrap())
}

/// The keys of the schema text's `$defs`, in order, a repeated key as
/// often as the text writes it.
fn definition_keys(schema: &str) -> Vec<String> {
    struct Keys(Vec<String>);
    impl<'de> Deserialize<'de> for Keys {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Each;
            impl<'de> Visitor<'de> for Each {
                type Value = Keys;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("an object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                    let mut keys = Vec::new();
                    while let Some(key) = map.next_key::<String>()? {
                        map.next_value::<IgnoredAny>()?;
                        keys.push(key);
                    }
                    Ok(Keys(keys))
                }
            }
            deserializer.deserialize_map(Each)
        }
    }
    #[derive(serde::Deserialize)]
    struct Root {
        #[serde(rename = "$defs")]
        defs: Keys,
    }
    serde_json::from_str::<Root>(schema).unwrap().defs.0
}

fn state_names() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/bindings/state-names.ideal"
    );
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn each_definition_is_written_once() {
    for source in [state_names(), one("State"), one("Config"), one("Command")] {
        let text = schema(&source);
        let mut keys = definition_keys(&text);
        let written = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), written, "{text}");
        for envelope in ["Config", "State", "Command"] {
            assert!(keys.iter().any(|key| key == envelope), "{text}");
        }
    }
}

/// The sorts of `state-names` keep their definitions, and the config, the
/// state and the command refer to them.
#[test]
fn references_to_a_sort_reach_its_definition() {
    let schema: Value = serde_json::from_str(&schema(&state_names())).unwrap();
    let defs = &schema["$defs"];
    let reference = |key: &str| json!({ "$ref": format!("#/$defs/{key}") });
    assert_eq!(
        defs["__idealis_State"],
        json!({"enum": ["State0", "State1"]})
    );
    assert_eq!(
        defs["__idealis_Config"],
        json!({"enum": ["Small", "Large"]})
    );
    assert_eq!(
        defs["__idealis_Command"]["properties"]["size"],
        reference("__idealis_Config")
    );
    assert_eq!(
        defs["Config"]["properties"]["size"],
        reference("__idealis_Config")
    );
    assert_eq!(
        defs["State"]["properties"]["held"]["items"],
        reference("__idealis_State")
    );
    assert_eq!(
        defs["State"]["properties"]["last"]["anyOf"][0],
        reference("__idealis_Command")
    );
    let commands = defs["Command"]["oneOf"].as_array().unwrap();
    assert_eq!(commands[0]["properties"]["s"], reference("__idealis_State"));
    assert_eq!(
        commands[1]["properties"]["c"],
        reference("__idealis_Config")
    );
}

/// `validate` reads valid input of a model whose entity is named like a
/// definition and still refuses an atom outside the sig.
#[test]
fn validate_reads_a_sort_named_like_a_definition() {
    for name in ["State", "Config", "Command", "Plain"] {
        let model = idealis_model::parse(&one(name)).unwrap();
        let validator = Validator::new(&model).unwrap();
        let session = validator
            .start(&json!({}), &json!({"held": []}))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let next = session
            .validate(&json!({"kind": "hold", "a": format!("{name}1")}))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(next, json!({"held": [format!("{name}1")]}), "{name}");
        let outside = session.validate(&json!({"kind": "hold", "a": format!("{name}2")}));
        assert!(outside.is_err(), "{name}: {outside:?}");
    }
    let model = idealis_model::parse(&state_names()).unwrap();
    let validator = Validator::new(&model).unwrap();
    let session = validator
        .start(
            &json!({"size": "Large"}),
            &json!({"held": [], "last": null}),
        )
        .unwrap();
    assert_eq!(
        session
            .validate(&json!({"kind": "order", "c": "Small"}))
            .unwrap(),
        json!({"held": [], "last": {"size": "Small"}})
    );
}

/// A sort whose name already has the prefix gets it again, as its Rust
/// type does, so it never shares a definition with a renamed sort.
#[test]
fn a_sort_named_with_the_prefix_keeps_a_definition_of_its_own() {
    let source = "model P {
  entity State
  entity __idealis_State
  var held: set State
  var other: set __idealis_State
  init { no held, no other }
  behavior hold(a: State, b: __idealis_State) {
    update { held = held + a  other = other + b }
  }
  scope State = 2, __idealis_State = 1, steps = 2
}
";
    let text = schema(source);
    let keys = definition_keys(&text);
    assert!(keys.contains(&"__idealis_State".to_owned()), "{text}");
    assert!(
        keys.contains(&"__idealis___idealis_State".to_owned()),
        "{text}"
    );
    let model = idealis_model::parse(source).unwrap();
    let validator = Validator::new(&model).unwrap();
    let session = validator
        .start(&json!({}), &json!({"held": [], "other": []}))
        .unwrap();
    assert_eq!(
        session
            .validate(&json!({"kind": "hold", "a": "State1", "b": "__idealis_State0"}))
            .unwrap(),
        json!({"held": ["State1"], "other": ["__idealis_State0"]})
    );
}

/// Sorts with other names keep their definitions under their names.
#[test]
fn other_sorts_keep_their_keys() {
    let keys = definition_keys(&schema(&one("Plain")));
    assert_eq!(keys, ["Plain", "Config", "State", "Command"]);
}

/// The schema and the reachable states of `state-names` that
/// `tests/idealis-check/schema.test.ts` reads with ajv, as generated.
#[test]
fn the_schema_ajv_reads_is_fresh() {
    let model = idealis_model::parse(&state_names()).unwrap();
    let schema: Value =
        serde_json::from_str(&idealis_model::bindings::json_schema(&model)).unwrap();
    let states = idealis_check::conform::reachable_states(&model).unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/bindings/");
    for (file, value) in [
        ("state-names.schema.json", schema),
        (
            "state-names.states.json",
            serde_json::to_value(states).unwrap(),
        ),
    ] {
        let expected = format!("{}\n", serde_json::to_string_pretty(&value).unwrap());
        let written = std::fs::read_to_string(format!("{root}{file}")).unwrap_or_default();
        assert_eq!(written, expected, "regenerate fixtures/bindings/{file}");
    }
}
