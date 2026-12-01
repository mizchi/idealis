use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{SafetyBounds, SafetyProgram};

const CONFIG: &str = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";
const WIDE: u64 = 1_000_000;

fn compiled(source: String, config: String) -> Result<SafetyProgram, String> {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let module =
                rtla::parse_module(&source).map_err(|error| format!("parse: {error:?}"))?;
            let config =
                rtla::parse_config(&config).map_err(|error| format!("config: {error:?}"))?;
            compile_with_options(
                &module,
                &config,
                CompileOptions {
                    irVersion: IrVersion::V2,
                },
            )
            .map_err(|error| format!("compile: {error:?}"))
        })
        .unwrap()
        .join()
        .unwrap()
}

fn outcome(source: String, config: &str, max_work: u64) -> String {
    let program = match compiled(source, config.to_string()) {
        Ok(program) => program,
        Err(message) => return message,
    };
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let result = match program.check(SafetyBounds {
                max_depth: 64,
                max_states: 100,
                max_work,
                max_temporal_nodes: None,
            }) {
                Ok(result) => match result.reason {
                    Some(reason) if result.status == "bounded" => {
                        format!("bounded/{reason} work={}", result.work)
                    }
                    _ => format!(
                        "{} states={} generated={} work={}",
                        result.status, result.states, result.generated, result.work
                    ),
                },
                Err(error) => format!("error {}: {}", error.code, error.message),
            };
            std::mem::forget(program);
            result
        })
        .unwrap()
        .join()
        .unwrap()
}

fn layers_v1(levels: usize) -> String {
    let mut lines = vec![
        "---- MODULE V1 ----".to_string(),
        "EXTENDS Integers".to_string(),
        "VARIABLE x".to_string(),
        "L0(a) == a".to_string(),
    ];
    lines.extend((1..=levels).map(|level| format!("L{level}(a) == L{}(a * a)", level - 1)));
    lines.push(format!("Init == x = L{levels}(1)"));
    lines.push("Next == x' = x".to_string());
    lines.push("Inv == x = 1".to_string());
    lines.push("====".to_string());
    lines.join("\n") + "\n"
}

fn layers_v3(levels: usize) -> String {
    let chain: String = (0..=levels)
        .map(|level| {
            if level == 0 {
                "LET v0 == 1 IN ".to_string()
            } else {
                format!("LET v{level} == v{} * v{} IN ", level - 1, level - 1)
            }
        })
        .collect();
    format!(
        "---- MODULE V3 ----\nEXTENDS Integers\nVARIABLE x\nInit == {chain}x = v{levels}\nNext == x' = x\nInv == x = 1\n====\n"
    )
}

fn layers_record(levels: usize, step: &str) -> String {
    let mut lines = vec![
        "---- MODULE Records ----".to_string(),
        "EXTENDS Integers".to_string(),
        "VARIABLE x".to_string(),
        step.to_string(),
        "L0(r) == r".to_string(),
    ];
    lines.extend((1..=levels).map(|level| format!("L{level}(r) == L{}(Step(r))", level - 1)));
    lines.push(format!(
        "Init == x = L{levels}([a |-> 1, b |-> 1, c |-> 1])"
    ));
    lines.push("Next == x' = x".to_string());
    lines.push("Inv == TRUE".to_string());
    lines.push("====".to_string());
    lines.join("\n") + "\n"
}

const STEP_V2: &str = "Step(r) == [a |-> r.a * r.b, b |-> r.b * r.c, c |-> r.a * r.c]";
const STEP_V4: &str = "Step(r) == LET s == [a |-> r.a * r.b, b |-> r.b * r.c, c |-> r.a * r.c] IN [a |-> s.a * s.b, b |-> s.b * s.c, c |-> s.a * s.c]";

fn sharing_work(depth: usize) -> String {
    let mut lines = vec![
        "---- MODULE Differential ----".to_string(),
        "EXTENDS Naturals, Sequences".to_string(),
        "VARIABLE x".to_string(),
        "Init == x = 0".to_string(),
        "Next == UNCHANGED x".to_string(),
        "D0 == TRUE".to_string(),
    ];
    lines.extend((1..=depth).map(|level| format!("D{level} == D{} /\\ D{}", level - 1, level - 1)));
    lines.push(format!("Safe == D{depth}"));
    lines.push("====".to_string());
    lines.join("\n") + "\n"
}

fn exact_work_cells(
    label: &str,
    config: &str,
    cells: &[(usize, u64)],
    source: &dyn Fn(usize) -> String,
) -> Vec<String> {
    let mut found = vec![];
    for &(size, work) in cells {
        let at_work = outcome(source(size), config, work);
        let expected = format!("complete states=1 generated=2 work={work}");
        if at_work != expected {
            found.push(format!(
                "{label} {size} at maxWork {work}: expected `{expected}`, observed `{at_work}`"
            ));
        }
        let below = outcome(source(size), config, work - 1);
        let expected = format!("bounded/work work={}", work - 1);
        if below != expected {
            found.push(format!(
                "{label} {size} at maxWork {}: expected `{expected}`, observed `{below}`",
                work - 1
            ));
        }
    }
    found
}

fn assert_clean(found: Vec<String>) {
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

#[test]
fn v1_layers_cost_three_work_per_level() {
    assert_clean(exact_work_cells(
        "V1",
        CONFIG,
        &[
            (1, 10),
            (2, 13),
            (6, 25),
            (10, 37),
            (14, 49),
            (18, 61),
            (22, 73),
            (26, 85),
            (30, 97),
            (31, 100),
        ],
        &layers_v1,
    ));
}

#[test]
fn v3_let_chains_add_two_work_per_level() {
    assert_clean(exact_work_cells(
        "V3",
        CONFIG,
        &[
            (1, 8),
            (2, 10),
            (6, 18),
            (10, 26),
            (14, 34),
            (18, 42),
            (22, 50),
        ],
        &layers_v3,
    ));
}

#[test]
fn v2_record_layers_cost_seventeen_work_per_level() {
    assert_clean(exact_work_cells(
        "V2",
        CONFIG,
        &[
            (1, 32),
            (2, 49),
            (4, 83),
            (6, 117),
            (8, 151),
            (10, 185),
            (11, 202),
            (12, 219),
        ],
        &|levels| layers_record(levels, STEP_V2),
    ));
}

#[test]
fn v4_let_record_layers_cost_one_hundred_thirty_seven_work_per_level() {
    assert_clean(exact_work_cells(
        "V4",
        CONFIG,
        &[(1, 152), (2, 289), (3, 426), (4, 563), (5, 700), (6, 837)],
        &|levels| layers_record(levels, STEP_V4),
    ));
}

#[test]
fn sharing_work_chains_add_two_work_per_level() {
    let config = "INIT Init\nNEXT Next\nINVARIANT Safe\nCHECK_DEADLOCK FALSE\n";
    assert_clean(exact_work_cells(
        "sharing-work",
        config,
        &[(0, 8), (1, 10), (2, 12), (3, 14), (8, 24), (60, 128)],
        &sharing_work,
    ));
}

#[test]
fn layers_next_to_the_nesting_limit_keep_their_work_formulas() {
    let mut found = vec![];
    for (label, source, expected) in [
        (
            "V1 83",
            layers_v1(83),
            "complete states=1 generated=2 work=256",
        ),
        (
            "V1 84",
            layers_v1(84),
            "complete states=1 generated=2 work=259",
        ),
        (
            "V3 35",
            layers_v3(35),
            "complete states=1 generated=2 work=76",
        ),
        (
            "V3 36",
            layers_v3(36),
            "complete states=1 generated=2 work=78",
        ),
        (
            "V2 41",
            layers_record(41, STEP_V2),
            "complete states=1 generated=2 work=712",
        ),
        (
            "V4 25",
            layers_record(25, STEP_V4),
            "complete states=1 generated=2 work=3440",
        ),
    ] {
        let observed = outcome(source, CONFIG, WIDE);
        if observed != expected {
            found.push(format!(
                "{label}: expected `{expected}`, observed `{observed}`"
            ));
        }
    }
    assert_clean(found);
}

#[test]
fn layers_past_the_nesting_limit_keep_their_refusal() {
    let refusal = "error protocol: Safety evaluation nesting exceeds 256";
    let mut found = vec![];
    for (label, source) in [
        ("V1 85", layers_v1(85)),
        ("V2 42", layers_record(42, STEP_V2)),
        ("V4 26", layers_record(26, STEP_V4)),
    ] {
        let observed = outcome(source, CONFIG, WIDE);
        if observed != refusal {
            found.push(format!(
                "{label}: expected `{refusal}`, observed `{observed}`"
            ));
        }
    }
    assert_clean(found);
}

#[test]
fn shared_value_exclusions_keep_the_meaning_of_the_specification() {
    let cases: Vec<(&str, String, &str, &str)> = vec![
        (
            "x-prime",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nSucc(v) == IF v < 3 THEN v + 1 ELSE 0\nCheck(v) == Succ(v) = v'\nInit == x = 0\nNext == x' = Succ(x) /\\ Check(x)\n====\n".to_string(),
            "INIT Init\nNEXT Next\nCHECK_DEADLOCK TRUE\n",
            "complete states=4 generated=5",
        ),
        (
            "x-enabled-arg",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nA(v) == \\/ (x' = 1 /\\ v) \\/ (x' = 2 /\\ v)\nInit == x = 0\nNext == A((ENABLED (x = 1 /\\ x' = x))')\nInv == TRUE\n====\n".to_string(),
            CONFIG,
            "complete states=2 generated=3",
        ),
        (
            "x-next-init",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLES x, y\nF(v) == (x = 0 \\/ x = 1) /\\ y = v\nInit == F(x)\nNext == UNCHANGED <<x, y>>\nInv == x = y\n====\n".to_string(),
            CONFIG,
            "complete states=2 generated=4",
        ),
        (
            "x-next-next",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLES x, y\nA(v) == \\/ (x' = 1 /\\ y' = v) \\/ (x' = 2 /\\ y' = v)\nInit == x = 0 /\\ y = 0\nNext == A(x')\nInv == x = y\n====\n".to_string(),
            CONFIG,
            "complete states=3 generated=7",
        ),
        (
            "x-next-nested",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLES x, y\nId(p) == p\nA(v) == \\/ (x' = 1 /\\ y' = v) \\/ (x' = 2 /\\ y' = v)\nInit == x = 0 /\\ y = 0\nNext == A(Id(x'))\nInv == x = y\n====\n".to_string(),
            CONFIG,
            "complete states=3 generated=7",
        ),
        (
            "x-flat",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nA(f) == \\/ (x' = 1 /\\ f[1] = 1) \\/ (x' = 2 /\\ f[1] = 2)\nInit == x = 0\nNext == A([k \\in {1} |-> x'])\nInv == TRUE\n====\n".to_string(),
            CONFIG,
            "complete states=3 generated=7",
        ),
        (
            "x-flat-nested",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nA(f) == \\/ (x' = 1 /\\ f.g[1] = 1) \\/ (x' = 2 /\\ f.g[1] = 2)\nInit == x = 0\nNext == A([g |-> [k \\in {1} |-> x']])\nInv == TRUE\n====\n".to_string(),
            CONFIG,
            "complete states=3 generated=7",
        ),
        (
            "x-locals",
            "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOk(s) == \\A i \\in s : LET v == i * 10 IN v + v = 20 * i\nInit == x = 0\nNext == UNCHANGED x\nInv == Ok({x + 1, x + 2})\n====\n".to_string(),
            CONFIG,
            "complete states=1 generated=2",
        ),
        (
            "x-lazy",
            "---- MODULE M ----\nEXTENDS Integers, Sequences\nVARIABLE x\nF(a, b) == a + a\nInit == x = 0\nNext == UNCHANGED x\nInv == F(x, Head(<<>>)) = 2 * x\n====\n".to_string(),
            CONFIG,
            "complete states=1 generated=2",
        ),
    ];
    let mut found = vec![];
    for (label, source, config, expected) in cases {
        let observed = outcome(source, config, WIDE);
        let observed = observed
            .rsplit_once(" work=")
            .map_or(observed.clone(), |(head, _)| head.to_string());
        if observed != expected {
            found.push(format!(
                "{label}: expected `{expected}`, observed `{observed}`"
            ));
        }
    }
    assert_clean(found);
}

#[test]
fn chains_of_closed_nullary_lets_fit_a_linear_work_budget() {
    for depth in [14, 35] {
        let result = outcome(layers_v3(depth), CONFIG, 1000);
        assert!(
            result.starts_with("complete states=1 generated=2 work="),
            "{result}"
        );
    }
}
