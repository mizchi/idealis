use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{CoreError, SafetyBounds};

fn check(set: &str, version: IrVersion) -> Result<String, CoreError> {
    let module = rtla::parse_module(&format!(
        "---- MODULE M ----\nEXTENDS Naturals\nFirst == [b |-> 0, a |-> 0]\nVARIABLE x\nInit == x = {set}\nNext == UNCHANGED x\n===="
    )).unwrap();
    let config = rtla::parse_config("INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE").unwrap();
    compile_with_options(&module, &config, CompileOptions { irVersion: version })
        .unwrap()
        .check(SafetyBounds {
            max_depth: 10,
            max_states: 10,
            max_work: 10000,
            max_temporal_nodes: None,
        })
        .map(|result| result.status)
}

#[test]
fn record_sets_check_corresponding_fields_even_when_an_earlier_field_differs() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for set in [
            "{[a |-> 0, b |-> FALSE], [a |-> 1, b |-> 0]}",
            r#"{[a |-> 0, b |-> FALSE]} \cup {[a |-> 1, b |-> 0]}"#,
            r#"{[a |-> i, b |-> IF i = 0 THEN FALSE ELSE 0] : i \in 0..1}"#,
        ] {
            let error = check(set, version).unwrap_err();
            assert!(error.message.contains("Incomparable TLA values"), "{error}");
        }
        assert_eq!(
            check("{[a |-> 0, b |-> FALSE], [a |-> 1, b |-> TRUE]}", version).unwrap(),
            "complete"
        );
    }
}
