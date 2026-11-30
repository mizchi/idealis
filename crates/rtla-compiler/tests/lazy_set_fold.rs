use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{CoreError, SafetyBounds};

fn check(
    step: &str,
    initial: &str,
    set: &str,
    expected: i32,
    version: IrVersion,
) -> Result<String, CoreError> {
    let source = format!(
        "---- MODULE LazyStep ----\nEXTENDS Integers, Sequences, Apalache, Variants\n{step}\nVARIABLE x\nInit == x = ApaFoldSet(Op, {initial}, {set})\nNext == UNCHANGED x\nSafe == x = {expected}\n===="
    );
    let module = rtla::parse_module(&source).unwrap();
    let config =
        rtla::parse_config("INIT Init\nNEXT Next\nINVARIANT Safe\nCHECK_DEADLOCK FALSE").unwrap();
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
fn an_unused_initial_value_or_overwritten_step_is_not_evaluated() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (step, initial, set, expected) in [
            (
                "Op(g, e) == IF e = 2 THEN 5 ELSE Head(<<>>)",
                "0",
                "{1, 2}",
                5,
            ),
            (
                "Op(g, e) == IF e = 2 THEN 5 ELSE g",
                "Head(<<>>)",
                "{1, 2}",
                5,
            ),
            (
                r#"Op(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] OTHER -> g"#,
                "Head(<<>>)",
                r#"{Variant("ClearX", 7), Variant("StoreX", 3)}"#,
                7,
            ),
        ] {
            assert_eq!(
                check(step, initial, set, expected, version).unwrap(),
                "complete"
            );
        }
    }
}

#[test]
fn the_initial_value_is_evaluated_when_every_step_keeps_it() {
    for version in [IrVersion::V1, IrVersion::V2] {
        let error = check(
            "Op(g, e) == IF e = 2 THEN 5 ELSE g",
            "Head(<<>>)",
            "{1, 3}",
            5,
            version,
        )
        .unwrap_err();
        assert!(error.message.contains("Head of an empty sequence"));
    }
}
