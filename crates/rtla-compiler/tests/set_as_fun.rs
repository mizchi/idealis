use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::SafetyBounds;

const BOUNDS: SafetyBounds = SafetyBounds {
    max_depth: 10,
    max_states: 100,
    max_work: 1000000,
    max_temporal_nodes: None,
};

fn check(source: &str, version: IrVersion) -> Result<String, String> {
    let module = rtla::parse_module(source).unwrap();
    let config =
        rtla::parse_config("INIT Init\nNEXT Next\nINVARIANT Safe\nCHECK_DEADLOCK FALSE").unwrap();
    let program = compile_with_options(&module, &config, CompileOptions { irVersion: version })
        .map_err(|error| error.to_string())?;
    program
        .check(BOUNDS)
        .map(|result| result.status.to_string())
        .map_err(|error| error.message)
}

fn model(extends: &str, init: &str, safe: &str, extra: &str) -> String {
    format!(
        "---- MODULE M ----\nEXTENDS {extends}\nVARIABLE f\n{extra}\nInit == f = {init}\nNext == f' = f\nSafe == {safe}\n===="
    )
}

const VERSIONS: [IrVersion; 2] = [IrVersion::V1, IrVersion::V2];

#[test]
fn empty_set_as_fun_is_the_function_with_an_empty_domain() {
    for version in VERSIONS {
        let source = model(
            "Integers, FiniteSets, Apalache",
            "SetAsFun({})",
            "DOMAIN f = {} /\\ Cardinality(DOMAIN f) = 0",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn literal_pairs_become_a_function_with_the_first_components_as_domain() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<1, 10>>, <<2, 20>>})",
            "DOMAIN f = {1, 2} /\\ f[1] = 10 /\\ f[2] = 20",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn computed_pair_sets_and_string_keys_are_accepted() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<x, x + 1>> : x \\in 1..3})",
            "DOMAIN f = 1..3 /\\ f[3] = 4",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
        let source = model(
            "Apalache",
            "SetAsFun({<<\"a\", TRUE>>, <<\"b\", FALSE>>})",
            "DOMAIN f = {\"a\", \"b\"} /\\ f[\"a\"] /\\ ~f[\"b\"]",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn nested_set_as_fun_keeps_inner_bindings_apart() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<k, SetAsFun({<<j, k + j>> : j \\in 1..2})>> : k \\in 1..2})",
            "f[2][1] = 3 /\\ f[1][2] = 3",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn the_same_pair_listed_twice_is_one_entry() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<1, 10>>, <<1, 10>>})",
            "DOMAIN f = {1} /\\ f[1] = 10",
            "",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn a_key_with_two_values_is_refused_instead_of_picking_one() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<1, 10>>, <<1, 20>>})",
            "TRUE",
            "",
        );
        let error = check(&source, version).unwrap_err();
        assert!(
            error.contains("SetAsFun: a key has more than one value"),
            "{version:?}: {error}"
        );
    }
}

#[test]
fn set_as_fun_inside_an_operator_with_an_operator_parameter_is_accepted() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "SetAsFun({<<1, Update(LAMBDA n: n + 9, 1)>>})",
            "f[1] = 10",
            "Update(G(_), x) == G(x)",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

#[test]
fn set_as_fun_requires_extends_apalache() {
    for version in VERSIONS {
        let source = model("Integers", "SetAsFun({})", "TRUE", "");
        assert!(check(&source, version).is_err(), "{version:?}");
    }
}

#[test]
fn caller_names_that_look_like_generated_binders_are_not_captured() {
    for version in VERSIONS {
        for name in [
            "__SetAsFun_left",
            "__SetAsFun_right",
            "__SetAsFun_key",
            "__SetAsFun_entry",
            "__SetAsFun_match",
        ] {
            let source = model(
                "Integers, Apalache",
                "Make({<<1, 10>>, <<2, 20>>})",
                "DOMAIN f = {1, 2} /\\ f[1] = 10 /\\ f[2] = 20",
                &format!("Make({name}) == SetAsFun({name})"),
            );
            assert_eq!(
                check(&source, version),
                Ok("complete".into()),
                "{version:?} {name}"
            );
        }
    }
}

#[test]
fn set_as_fun_can_be_passed_as_an_operator_argument() {
    for version in VERSIONS {
        let source = model(
            "Integers, Apalache",
            "Use(SetAsFun, {<<1, 10>>})",
            "DOMAIN f = {1} /\\ f[1] = 10",
            "Use(F(_), s) == F(s)",
        );
        assert_eq!(
            check(&source, version),
            Ok("complete".into()),
            "{version:?}"
        );
    }
}

struct Measured {
    status: String,
    reason: Option<String>,
    states: usize,
    generated: u64,
    work: u64,
}

fn measured(source: String, max_work: u64) -> Measured {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let module = rtla::parse_module(&source).unwrap();
            let config =
                rtla::parse_config("INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE")
                    .unwrap();
            let program = compile_with_options(
                &module,
                &config,
                CompileOptions {
                    irVersion: IrVersion::V2,
                },
            )
            .unwrap();
            let result = program
                .check(SafetyBounds {
                    max_depth: 1000,
                    max_states: 10_000,
                    max_work,
                    max_temporal_nodes: None,
                })
                .unwrap();
            std::mem::forget(program);
            Measured {
                status: result.status,
                reason: result.reason,
                states: result.states,
                generated: result.generated,
                work: result.work,
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn a_nullary_set_as_fun_in_function_position_is_built_once() {
    let source = "---- MODULE M ----\nEXTENDS Integers, Apalache\nN == 400\nT == SetAsFun({ <<i, i + 1>> : i \\in 0..N })\nVARIABLE x\nInit == x = 0\nNext == \\E d \\in 1..3 : x < N /\\ x' = T[x] + d - 1\nInv == x \\in 0..N + 3\n====";
    let result = measured(source.into(), 10_000_000);
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 403, 1_201),
        "{:?} work={}",
        result.reason,
        result.work
    );
}

fn closed_head(size: usize, references: usize) -> String {
    let reads = (0..references)
        .map(|index| format!("T[{}]", index % 3))
        .collect::<Vec<_>>()
        .join(" + ");
    format!(
        "---- MODULE M ----\nEXTENDS Integers\nT == IF \\A i \\in 1..{size} : \\A j \\in 1..{size} : i + j > 0 THEN [k \\in 0..2 |-> k] ELSE [k \\in 0..2 |-> 0]\nVARIABLE x\nInit == x = {reads}\nNext == x' = x\nInv == x \\in 0..9\n===="
    )
}

fn complete_work(source: &str) -> u64 {
    let result = measured(source.into(), u64::MAX >> 11);
    assert_eq!(result.status, "complete");
    result.work
}

#[test]
fn the_head_of_a_closed_function_is_charged_once() {
    let growth = |references| {
        complete_work(&closed_head(20, references)) - complete_work(&closed_head(10, references))
    };
    assert_eq!(growth(3), growth(1));
}

#[test]
fn the_work_of_a_closed_function_head_is_exact_at_the_budget() {
    let source = closed_head(20, 3);
    let work = complete_work(&source);
    let at = measured(source.clone(), work);
    assert_eq!((at.status.as_str(), at.work), ("complete", work));
    let below = measured(source, work - 1);
    assert_eq!(
        (below.status.as_str(), below.reason.as_deref()),
        ("bounded", Some("work"))
    );
}

fn controlled(extra: &str, next: &str, inv: &str) -> String {
    let source = format!(
        "---- MODULE M ----\nEXTENDS Integers, Apalache\n{extra}\nVARIABLE x\nInit == x = 0\nNext == {next}\nInv == {inv}\n===="
    );
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let module = rtla::parse_module(&source).unwrap();
            let config =
                rtla::parse_config("INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE")
                    .unwrap();
            let program = compile_with_options(
                &module,
                &config,
                CompileOptions {
                    irVersion: IrVersion::V2,
                },
            )
            .unwrap();
            let outcome = match program.check(SafetyBounds {
                max_depth: 1000,
                max_states: 10_000,
                max_work: 1 << 40,
                max_temporal_nodes: None,
            }) {
                Ok(result) => format!(
                    "{} states={} generated={} work={}",
                    result.status, result.states, result.generated, result.work
                ),
                Err(error) => format!("error {}: {}", error.code, error.message),
            };
            std::mem::forget(program);
            outcome
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn closed_function_controls_keep_their_responses_and_work() {
    let cases: [(&str, &str, &str, &str, &str); 10] = [
        (
            "keys that are never selected are never evaluated",
            "T == [k \\in 0..3 |-> IF k = 2 THEN CHOOSE y \\in {} : TRUE ELSE k + 1]",
            "x' = T[x] - x",
            "x \\in 0..1",
            "complete states=2 generated=3 work=12",
        ),
        (
            "an unreferenced failing definition is never evaluated",
            "Bad == CHOOSE y \\in {} : TRUE\nT == [k \\in 0..3 |-> k + 1]",
            "x' = IF x > 5 THEN Bad ELSE T[x] - x",
            "x \\in 0..1",
            "complete states=2 generated=3 work=12",
        ),
        (
            "a duplicate key is refused at every reference",
            "T == SetAsFun({ <<1, 2>>, <<1, 3>>, <<2, 4>> })",
            "x' = IF x = 0 THEN 2 ELSE T[x]",
            "x \\in 0..9",
            "error protocol: TLC assertion failed: String(\"SetAsFun: a key has more than one value\")",
        ),
        (
            "a definition that reads state follows the state",
            "T == [i \\in 0..x + 1 |-> i]",
            "x < 2 /\\ x' = T[x + 1]",
            "x \\in 0..2",
            "complete states=3 generated=3 work=16",
        ),
        (
            "a definition with an argument is rebuilt per call",
            "F(a) == [i \\in 0..a |-> i]",
            "x < 3 /\\ x' = F(3)[x] + 1",
            "x \\in 0..3",
            "complete states=4 generated=4 work=25",
        ),
        (
            "a function that holds an argument frame is not shared",
            "G(a) == [k \\in 0..a |-> k + a]\nT == G(5)",
            "x < 4 /\\ x' = x + T[0] - 4",
            "x \\in 0..4",
            "complete states=5 generated=5 work=40",
        ),
        (
            "ENABLED evaluates the reference afresh",
            "T == [k \\in 0..2 |-> k]",
            "x < 2 /\\ x' = x + 1",
            "ENABLED (x' = x + T[1])",
            "complete states=3 generated=3 work=24",
        ),
        (
            "a function whose key body calls a recursive operator",
            "RECURSIVE Fact(_)\nFact(n) == IF n = 0 THEN 1 ELSE n * Fact(n - 1)\nT == [k \\in 0..4 |-> Fact(k)]",
            "x < 4 /\\ x' = x + 1 /\\ T[x + 1] >= 1",
            "x \\in 0..4",
            "complete states=5 generated=5 work=85",
        ),
        (
            "an ambiguous string choice is refused at every reference",
            "T == IF (CHOOSE s \\in {\"alpha\", \"zeta\"} : TRUE) = \"alpha\" THEN [k \\in 0..2 |-> k] ELSE [k \\in 0..2 |-> 0]",
            "x' = T[1]",
            "x \\in 0..2",
            "error protocol: Unsupported TLA input: CHOOSE order for strings or records requires TLC intern IDs absent from the IR",
        ),
        (
            "a record that holds a function is composite",
            "T == [a |-> [i \\in 0..2 |-> i]]",
            "x < 2 /\\ x' = T.a[x] + 1",
            "x \\in 0..2",
            "complete states=3 generated=3 work=19",
        ),
    ];
    for (name, extra, next, inv, expected) in cases {
        assert_eq!(controlled(extra, next, inv), expected, "{name}");
    }
}

#[test]
fn a_nullary_set_as_fun_in_function_position_is_built_once_per_parallel_worker() {
    let source = "---- MODULE M ----\nEXTENDS Integers, Apalache\nN == 100\nT == SetAsFun({ <<i, i + 1>> : i \\in 0..N })\nVARIABLE x\nInit == x = 0\nNext == \\E d \\in 1..3 : x < N /\\ x' = T[x] + d - 1\nInv == x \\in 0..N + 3\n====";
    for workers in [2, 4] {
        let outcome = std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(move || {
                let module = rtla::parse_module(source).unwrap();
                let config =
                    rtla::parse_config("INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE")
                        .unwrap();
                let program = compile_with_options(
                    &module,
                    &config,
                    CompileOptions {
                        irVersion: IrVersion::V2,
                    },
                )
                .unwrap();
                let result = program
                    .check_parallel(
                        SafetyBounds {
                            max_depth: 1000,
                            max_states: 10_000,
                            max_work: 10_000_000,
                            max_temporal_nodes: None,
                        },
                        workers,
                    )
                    .unwrap();
                std::mem::forget(program);
                (result.status, result.states, result.generated)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(outcome, ("complete".to_string(), 103, 301), "{workers}");
    }
}
