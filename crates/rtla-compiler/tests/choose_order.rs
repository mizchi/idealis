use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{CoreError, SafetyBounds};

fn check(choice: &str, expected: &str, version: IrVersion) -> Result<String, CoreError> {
    let module = rtla::parse_module(&format!(
        r#"---- MODULE M ----
EXTENDS Integers
Intern == <<"zeta", "alpha">>
VARIABLE x
Init == x = {choice}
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
fn ambiguous_text_and_record_choices_are_refused() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (choice, expected) in [
            (r#"CHOOSE s \in {"alpha", "zeta"}: TRUE"#, r#""alpha""#),
            (
                r#"CHOOSE r \in {[a |-> 0, b |-> 1], [a |-> 1, b |-> 0]}: TRUE"#,
                "[a |-> 0, b |-> 1]",
            ),
        ] {
            let error = check(choice, expected, version).unwrap_err();
            assert_eq!(error.code, "protocol");
            assert!(error.message.contains("CHOOSE order"), "{}", error.message);
        }
    }
}

#[test]
fn unique_text_and_ordered_integer_choices_still_select_the_witness() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for (choice, expected) in [
            (
                r#"CHOOSE s \in {"alpha", "zeta"}: s = "alpha""#,
                r#""alpha""#,
            ),
            (r#"CHOOSE s \in {"alpha", "zeta"}: s = "zeta""#, r#""zeta""#),
            (
                r#"CHOOSE n \in {1,2}: IF n = 1 THEN TRUE ELSE 1 \div 0 = 1"#,
                "1",
            ),
        ] {
            assert_eq!(check(choice, expected, version).unwrap(), "complete");
        }
    }
}
