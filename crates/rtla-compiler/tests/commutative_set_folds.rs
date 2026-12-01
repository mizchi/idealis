use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{CoreError, SafetyBounds};

fn check(
    definition: &str,
    initial: &str,
    expected: &str,
    version: IrVersion,
) -> Result<String, CoreError> {
    let module = rtla::parse_module(&format!(
        r#"---- MODULE M ----
EXTENDS Integers, Apalache, Variants
{definition}
VARIABLE x
Init == x = ApaFoldSet(Op, {initial}, {{Variant("A", 1), Variant("A", 3), Variant("B", 2)}})
Next == UNCHANGED x
Safe == x = {expected}
===="#
    ))
    .unwrap();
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
fn count_boolean_and_integer_extrema_have_order_independent_results() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (definition, initial, expected) in [
            (
                r#"Op(a,e) == IF VariantTag(e) = "A" THEN a + 1 ELSE a"#,
                "0",
                "2",
            ),
            (r#"Op(a,e) == a /\ VariantTag(e) = "A""#, "TRUE", "FALSE"),
            (r#"Op(a,e) == a \/ VariantTag(e) = "B""#, "FALSE", "TRUE"),
            (
                r#"Op(a,e) == IF VariantTag(e) = "A" /\ VariantGetUnsafe("A",e) > a THEN VariantGetUnsafe("A",e) ELSE a"#,
                "0",
                "3",
            ),
            (
                r#"Op(a,e) == IF VariantTag(e) = "A" /\ VariantGetUnsafe("A",e) < a THEN VariantGetUnsafe("A",e) ELSE a"#,
                "5",
                "1",
            ),
        ] {
            assert_eq!(
                check(definition, initial, expected, version)
                    .unwrap_or_else(|error| panic!("{version:?} {definition}: {error}")),
                "complete",
                "{definition}"
            );
        }
    }
}

#[test]
fn order_dependent_arithmetic_and_ill_typed_contributions_are_refused() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (definition, initial) in [
            (
                r#"Op(a,e) == IF VariantTag(e) = "A" THEN 2 * a ELSE a + 1"#,
                "0",
            ),
            (
                r#"Op(a,e) == a /\ IF VariantTag(e) = "A" THEN FALSE ELSE VariantGetUnsafe("A",e) = 0"#,
                "TRUE",
            ),
        ] {
            let error = check(definition, initial, "0", version).unwrap_err();
            assert!(
                error.message.contains("set fold order"),
                "{definition}: {error}"
            );
        }
    }
}

#[test]
fn boolean_identities_do_not_bypass_operand_types_in_integer_folds() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (definition, integer_result) in [
            (
                r#"Op(a,e) == TRUE /\ (IF VariantTag(e) = "A" THEN a + 1 ELSE a)"#,
                "2",
            ),
            (
                r#"Op(a,e) == FALSE \/ (IF VariantTag(e) = "A" THEN a + 1 ELSE a)"#,
                "2",
            ),
            (
                r#"Op(a,e) == TRUE /\ (IF VariantTag(e) = "A" /\ VariantGetUnsafe("A",e) > a THEN VariantGetUnsafe("A",e) ELSE a)"#,
                "3",
            ),
        ] {
            let error = check(definition, "0", integer_result, version)
                .expect_err("logical operands must be Boolean");
            assert!(
                error.message.contains("set fold order"),
                "{version:?} {definition}: {error}"
            );
        }
    }
}
