use rquint::{Options, translate_entry};
use serde_json::Value;

const IR: &str = include_str!("fixtures/main-export.json");

fn profile(property: &str) -> Options {
    Options {
        invariants: vec![property.into()],
        ..Default::default()
    }
}

#[test]
fn the_main_reexports_its_imported_state_without_changing_the_checked_action() {
    for (property, verdict) in [("good", "complete"), ("broken", "invariant-violation")] {
        let linked = translate_entry(IR, &profile(property)).unwrap();
        let r = idealis_core::compile_tla_with_options(
            &linked.source,
            &linked.config,
            idealis_core::CompileOptions {
                irVersion: idealis_core::IrVersion::V2,
            },
        )
        .unwrap()
        .check(idealis_core::SafetyBounds {
            max_depth: 8,
            max_states: 16,
            max_work: 1000,
            max_temporal_nodes: None,
        })
        .unwrap();
        assert_eq!((r.status.as_str(), r.states), (verdict, 2));
        if property == "broken" {
            assert_eq!(r.violation.unwrap().name, "broken");
        }
    }
}

#[test]
fn export_rows_need_the_declared_reexport_not_an_unrelated_module_or_edge() {
    for field in ["id", "protoName"] {
        let mut ir: Value = serde_json::from_str(IR).unwrap();
        for row in ir["table"].as_object_mut().unwrap().values_mut() {
            if row["importedFrom"]["kind"] == "export" {
                row["importedFrom"][field] = if field == "id" {
                    99999.into()
                } else {
                    "Elsewhere".into()
                };
            }
        }
        let error = translate_entry(&ir.to_string(), &profile("good")).unwrap_err();
        assert!(error.0.contains("inconsistent Quint binding"), "{error}");
    }
}
