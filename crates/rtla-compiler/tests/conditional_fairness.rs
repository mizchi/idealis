use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::SafetyBounds;

#[test]
fn constant_guards_enable_and_disable_specification_fairness() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for fairness in ["Flag => SF_x(Inc)", "IF Flag THEN WF_x(Inc) ELSE TRUE"] {
            for (flag, expected) in [("TRUE", "complete"), ("FALSE", "liveness-violation")] {
                let module = rtla::parse_module(&format!(
                    "---- MODULE M ----\nEXTENDS Naturals\nCONSTANT Flag\nVARIABLE x\nInit == x = 0\nInc == x' = (x + 1) % 3\nSpec == Init /\\ [][Inc]_x /\\ ({fairness})\nReachesOne == <>(x = 1)\n===="
                )).unwrap();
                let config = rtla::parse_config(&format!(
                    "CONSTANT Flag = {flag}\nSPECIFICATION Spec\nPROPERTY ReachesOne\nCHECK_DEADLOCK FALSE"
                )).unwrap();
                let program =
                    compile_with_options(&module, &config, CompileOptions { irVersion: version })
                        .unwrap();
                let result = program
                    .check(SafetyBounds {
                        max_depth: 10,
                        max_states: 10,
                        max_work: 10000,
                        max_temporal_nodes: Some(100),
                    })
                    .unwrap();
                assert_eq!(result.status, expected, "{fairness}, Flag={flag}");
            }
        }
    }
}

#[test]
fn state_dependent_guards_are_refused() {
    let module = rtla::parse_module(
        "---- MODULE M ----\nVARIABLE x\nInit == x = 0\nInc == x' = 1\nSpec == Init /\\ [][Inc]_x /\\ (x = 0 => SF_x(Inc))\n====",
    ).unwrap();
    let config = rtla::parse_config("SPECIFICATION Spec\nCHECK_DEADLOCK FALSE").unwrap();
    for version in [IrVersion::V1, IrVersion::V2] {
        assert!(
            compile_with_options(&module, &config, CompileOptions { irVersion: version }).is_err()
        );
    }
}
