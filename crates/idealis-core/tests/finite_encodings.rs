//! Shared fixtures (fixtures/finite-model, written by
//! scripts/finite-model-fixtures.ts): the expanded v1 and compact v2
//! encodings of a graph must load to the same model and the same verdicts.
use idealis_core::{Engine, FiniteModel, Message, Trace};
use serde_json::{Value as Json, json};

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../../fixtures/finite-model/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn cases() -> Vec<Json> {
    let cases: Json = serde_json::from_str(&fixture("cases.json")).unwrap();
    cases["models"].as_array().unwrap().clone()
}

fn load(name: &str) -> FiniteModel {
    serde_json::from_str::<FiniteModel>(&fixture(name))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .normalize()
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

#[test]
fn expanded_and_compact_fixtures_denote_the_same_model() {
    let cases = cases();
    assert!(cases.len() >= 2);
    for case in cases {
        let expanded = load(case["expanded"].as_str().unwrap());
        let compact = load(case["compact"].as_str().unwrap());
        assert_eq!(
            serde_json::to_value(&compact).unwrap(),
            serde_json::to_value(&expanded).unwrap(),
            "{}",
            case["name"]
        );
        assert_eq!(expanded.states.len() as u64, case["states"]);
        let edges: usize = expanded.states.iter().map(|s| s.transitions.len()).sum();
        assert_eq!(edges as u64, case["edges"]);
        let left = expanded.prepare().unwrap();
        let right = compact.prepare().unwrap();
        for history in case["histories"].as_array().unwrap() {
            let trace: Trace = serde_json::from_value(history["trace"].clone()).unwrap();
            let a = serde_json::to_value(left.check_history(trace.clone()).unwrap()).unwrap();
            let b = serde_json::to_value(right.check_history(trace).unwrap()).unwrap();
            assert_eq!(a, b);
            assert_eq!(a["status"], history["status"]);
        }
    }
}

#[test]
fn the_engine_loads_compact_models_like_expanded_ones() {
    for case in cases() {
        let traces = case["histories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|history| history["trace"].clone())
            .collect::<Vec<_>>();
        let mut results = vec![];
        for file in ["expanded", "compact"] {
            let model: Json = serde_json::from_str(&fixture(case[file].as_str().unwrap())).unwrap();
            let mut engine = Engine::default();
            let load = json!({"version":1,"request":{"kind":"load-model","model":model}});
            assert!(matches!(
                engine.dispatch(load.to_string().as_bytes()),
                Message::Loaded { handle: 1 }
            ));
            let check =
                json!({"version":1,"request":{"kind":"check-loaded","handle":1,"traces":traces}});
            let checked = engine.dispatch(check.to_string().as_bytes());
            assert!(matches!(checked, Message::Results { .. }), "{file}");
            let direct = json!({"version":1,"request":{"kind":"check-finite","model":model,"traces":traces}});
            let direct = engine.dispatch(direct.to_string().as_bytes());
            let checked = serde_json::to_value(checked).unwrap();
            assert_eq!(serde_json::to_value(direct).unwrap(), checked);
            results.push(checked);
        }
        assert_eq!(results[0], results[1], "{}", case["name"]);
    }
}

// `json!` objects iterate their keys in sorted order, so `version` arrives
// after `initial` / `states` and the deferred path is taken; the fixture
// files put `version` first and take the direct path.
#[test]
fn compact_models_reject_bad_references_and_fields() {
    let valid = json!({"format":"modelt.finite-model","version":2,"name":"one",
        "values":[{"type":"int","value":"0"}],"labels":["bad"],
        "initial":[[0,0]],"states":[["0",[0],[[0,0,0]]]]});
    let model: FiniteModel = serde_json::from_value(valid.clone()).unwrap();
    let model = model.normalize().unwrap();
    assert_eq!(model.version, 1, "loaded compact models are expanded");
    assert_eq!(model.states[0].violations, vec!["bad".to_string()]);
    let bad = |path: &[&str], value: Json| {
        let mut broken = valid.clone();
        let mut slot = &mut broken;
        for key in path {
            slot = match key.parse::<usize>() {
                Ok(index) => &mut slot[index],
                Err(_) => &mut slot[*key],
            };
        }
        *slot = value;
        broken
    };
    for broken in [
        bad(&["version"], json!(3)),
        bad(&["extra"], json!(true)),
        bad(&["initial"], json!([[1, 0]])),
        bad(&["initial"], json!([[0, 1]])),
        bad(&["initial"], json!([[0]])),
        bad(&["initial"], json!([[0, 0, 0]])),
        bad(&["initial"], json!([[-1, 0]])),
        bad(&["initial"], json!([[0.5, 0]])),
        bad(&["states", "0", "1"], json!([1])),
        bad(&["states", "0", "2"], json!([[0, 1, 0]])),
        bad(&["states", "0", "2"], json!([[1, 0, 0]])),
        bad(&["states", "0", "2"], json!([[0, 0]])),
        bad(&["states"], json!([["0", [0]]])),
        bad(&["states"], json!([[0, [0], []]])),
        bad(&["states"], json!([["0", [], []], ["0", [], []]])),
        bad(&["values"], json!([{"type":"int","value":"x"}])),
        bad(&["labels"], json!([1])),
        json!({"format":"modelt.finite-model","version":2,"name":"one",
            "initial":[{"key":"0","observation":{"type":"int","value":"0"}}],
            "states":[{"key":"0","violations":[],"transitions":[]}]}),
    ] {
        let loaded = serde_json::from_value::<FiniteModel>(broken.clone())
            .map_err(|e| e.to_string())
            .and_then(|model| model.normalize().map_err(|e| format!("{e:?}")));
        assert!(loaded.is_err(), "{broken}");
    }
}
