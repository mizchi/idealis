use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::SafetyBounds;

/// Every level has a new value of `y`, and each worker pays for its first
/// lookup in the set. Which path evaluates the invariant shows in the work.
const LEVELS: &str = r"---- MODULE Levels ----
EXTENDS Integers
VARIABLES x, y
Init == x \in 0..63 /\ y = 0
Next == y < 4 /\ y' = y + 1 /\ x' = x
Inv == (\A q \in 0..3 : q >= 0) /\ [a |-> y] \in [a : 0..9]
====";
const CONFIG: &str = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE";

#[test]
fn invariants_within_the_budget_are_not_repeated_because_another_worker_borrowed_the_rest() {
    let program = compile_with_options(
        &rtla::parse_module(LEVELS).unwrap(),
        &rtla::parse_config(CONFIG).unwrap(),
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap();
    let bounds = |max_work| SafetyBounds {
        max_depth: 100,
        max_states: 1000,
        max_work,
        max_temporal_nodes: None,
    };
    let single = program.check(bounds(1_000_000)).unwrap();
    for workers in [2, 4] {
        let check = |max_work| program.check_parallel(bounds(max_work), workers).unwrap();
        let roomy = check(1_000_000);
        assert_eq!(roomy.status, "complete");
        assert!(roomy.work > single.work);
        for spare in [100, 500, 2000] {
            assert_eq!(check(roomy.work + spare), roomy);
        }
    }
}
