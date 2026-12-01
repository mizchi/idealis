use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{CoreError, SafetyBounds};

fn check(
    source: &str,
    version: IrVersion,
    work: u64,
    constants: &str,
) -> Result<rtlc::SafetyResult, CoreError> {
    let module = rtla::parse_module(source).unwrap();
    let config = rtla::parse_config(&format!(
        "{constants}\nINIT Init\nNEXT Next\nINVARIANT Safe\nCHECK_DEADLOCK FALSE"
    ))
    .unwrap();
    compile_with_options(&module, &config, CompileOptions { irVersion: version })
        .unwrap()
        .check(SafetyBounds {
            max_depth: 100,
            max_states: 100,
            max_work: work,
            max_temporal_nodes: None,
        })
}

#[test]
fn union_membership_keeps_large_record_sets_symbolic() {
    let source = r#"---- MODULE M ----
EXTENDS Naturals
VARIABLE n
Init == n = 0
Next == n < 32 /\ n' = n + 1
RecSet == [a: 0..19, b: 0..19, c: 0..19]
Safe == [a |-> n % 4, b |-> 0, c |-> 0] \in RecSet \cup {[a |-> 99, b |-> 0, c |-> 0]}
===="#;
    for version in [IrVersion::V1, IrVersion::V2] {
        let result = check(source, version, 12_000, "").unwrap();
        assert_eq!(result.states, 33);
        assert_eq!(result.status, "complete");
    }
}

#[test]
fn membership_handles_naturals_in_differences_and_nested_unions() {
    for version in [IrVersion::V1, IrVersion::V2] {
        let source = r#"---- MODULE M ----
EXTENDS Naturals
CONSTANT BAD
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % 3
ASSUME 2 \in Nat \ {0}
Types(S) == [seq: Nat, ok: BOOLEAN] \cup S
Safe == /\ 0 \notin (Nat \ {0})
        /\ 1 \in ({1} \cup [a: Nat])
        /\ 1 \notin ({} \ [a: Nat])
        /\ (x \in Nat \ {0} \/ x = 0)
        /\ [i \in {0, 1} |-> IF i = 0 THEN BAD ELSE [seq |-> x, ok |-> TRUE]] \in [{0, 1} -> Types({BAD})]
===="#;
        let result = check(source, version, 12_000, "CONSTANT BAD = BAD").unwrap();
        assert_eq!(result.states, 3);
        assert_eq!(result.status, "complete");
    }
}

#[test]
fn invalid_candidate_is_refused_when_membership_visits_the_other_operand() {
    let source = r#"---- MODULE M ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % 3
Safe == x \in (Nat \cup {1}) \ {1}
===="#;
    for version in [IrVersion::V1, IrVersion::V2] {
        let result = check(source, version, 12_000, "").unwrap();
        assert_eq!(result.status, "invariant-violation");
        assert_eq!(
            result.violation.unwrap().trace.last().unwrap().values[0],
            rtlc::Value::Int("1".into())
        );
    }
}

fn membership_model(predicate: &str) -> String {
    format!(
        "---- MODULE M ----\nEXTENDS Naturals\nRange == 0..2\nVARIABLE x\nInit == x = 0\nNext == x < 1 /\\ x' = x + 1\nSafe == {predicate}\n===="
    )
}

#[test]
fn symbolic_membership_checks_reducible_operands_like_tlc() {
    for version in [IrVersion::V1, IrVersion::V2] {
        for predicate in [
            r#"x \in (Nat \cup {TRUE})"#,
            r#"x \in (0..2 \cup {TRUE})"#,
            r#"x \in (Range \cup {TRUE})"#,
            r#"x \notin ({TRUE} \ [a: Nat])"#,
        ] {
            let error =
                check(&membership_model(predicate), version, 12_000, "").expect_err(predicate);
            assert_eq!(error.code, "protocol", "{version:?} {predicate}: {error}");
        }

        for predicate in [
            r#"x \in ([a: Nat] \cup {0, 1})"#,
            r#"x \in ({0, 1} \cup [a: Nat])"#,
            r#"TRUE \notin ({x} \ Nat)"#,
            r#"TRUE \notin ((0..x) \ Nat)"#,
        ] {
            let result = check(&membership_model(predicate), version, 12_000, "")
                .unwrap_or_else(|error| panic!("{version:?} {predicate}: {error}"));
            assert_eq!(result.states, 2, "{version:?} {predicate}");
            assert_eq!(result.status, "complete", "{version:?} {predicate}");
        }
    }
}

#[test]
fn eager_interval_reduction_obeys_the_work_budget() {
    let source = membership_model(r#"x \in ({0} \cup (0..1000000))"#);
    for version in [IrVersion::V1, IrVersion::V2] {
        let result = check(&source, version, 64, "").unwrap();
        assert_eq!(result.status, "bounded", "{version:?}");
        assert_eq!(result.reason.as_deref(), Some("work"), "{version:?}");
    }
}
