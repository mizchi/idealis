use rtla_compiler::{CompileOptions, IrVersion, compile_with_options};
use rtlc::{SafetyBounds, SafetyProgram};

const CONFIG: &str = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";
const WIDE: u64 = 1_000_000;

fn compiled(source: String, config: String) -> Result<SafetyProgram, String> {
    compiled_with(source, config, IrVersion::V2)
}

fn compiled_with(
    source: String,
    config: String,
    version: IrVersion,
) -> Result<SafetyProgram, String> {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let module =
                rtla::parse_module(&source).map_err(|error| format!("parse: {error:?}"))?;
            let config =
                rtla::parse_config(&config).map_err(|error| format!("config: {error:?}"))?;
            compile_with_options(&module, &config, CompileOptions { irVersion: version })
                .map_err(|error| format!("compile: {error:?}"))
        })
        .unwrap()
        .join()
        .unwrap()
}

fn outcome(source: String, config: &str, max_work: u64) -> String {
    outcome_with(source, config, max_work, IrVersion::V2)
}

fn outcome_with(source: String, config: &str, max_work: u64, version: IrVersion) -> String {
    let program = match compiled_with(source, config.to_string(), version) {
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
fn v4_let_record_layers_cost_thirty_two_work_per_level() {
    assert_clean(exact_work_cells(
        "V4",
        CONFIG,
        &[(1, 47), (2, 79), (3, 111), (4, 143), (5, 175), (6, 207)],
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
            "complete states=1 generated=2 work=815",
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

#[derive(Clone, Copy)]
enum Reach {
    Previous,
    TwoLevels,
}

fn let_level(level: usize, reach: Reach) -> String {
    match (level, reach) {
        (0, _) => "Base(n)".to_string(),
        (1, _) | (_, Reach::Previous) => {
            let from = level - 1;
            format!("[a |-> r{from}.a + r{from}.b, b |-> r{from}.b + r{from}.a]")
        }
        (_, Reach::TwoLevels) => {
            let (near, far) = (level - 1, level - 2);
            format!("[a |-> r{near}.a + r{far}.b, b |-> r{near}.b + r{far}.a]")
        }
    }
}

fn let_chain_body(levels: usize, reach: Reach) -> String {
    (0..=levels)
        .map(|level| format!("LET r{level} == {} IN ", let_level(level, reach)))
        .collect()
}

fn let_chain(levels: usize, reach: Reach, references: usize) -> String {
    let last = vec![format!("r{levels}.a"); references].join(" + ");
    format!(
        "---- MODULE Chain ----\nEXTENDS Integers\nVARIABLE x\nBase(n) == [a |-> n, b |-> n + 1]\nStep(n) == {}{last}\nInit == x = Step(1)\nNext == x' = x\nInv == TRUE\n====\n",
        let_chain_body(levels, reach)
    )
}

fn let_chain_in_action(levels: usize) -> String {
    format!(
        "---- MODULE Chain ----\nEXTENDS Integers\nVARIABLE x\nBase(n) == [a |-> n, b |-> n + 1]\nInit == x = 0\nNext == \\E n \\in 0..0 : {}x' = r{levels}.a % 2\nInv == TRUE\n====\n",
        let_chain_body(levels, Reach::Previous)
    )
}

fn let_chain_under_binder(levels: usize) -> String {
    let chain: String = (0..=levels)
        .map(|level| {
            if level == 0 {
                "LET v0 == i + n IN ".to_string()
            } else {
                format!("LET v{level} == v{} + v{} IN ", level - 1, level - 1)
            }
        })
        .collect();
    format!(
        "---- MODULE Chain ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == \\A i \\in 1..3 : {chain}v{levels} > 0\nInit == x = 0\nNext == x' = x\nInv == Op(x)\n====\n"
    )
}

fn complete_work(source: String) -> u64 {
    let result = outcome(source, CONFIG, WIDE);
    let (head, work) = result
        .rsplit_once(" work=")
        .unwrap_or_else(|| panic!("no work in `{result}`"));
    assert!(head.starts_with("complete "), "{result}");
    work.parse().unwrap()
}

fn work_steps(
    source: &dyn Fn(usize) -> String,
    levels: std::ops::RangeInclusive<usize>,
) -> Vec<u64> {
    let works: Vec<u64> = levels.map(|level| complete_work(source(level))).collect();
    works.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

#[test]
fn let_chains_that_read_a_parameter_cost_eight_work_per_level() {
    let cells: Vec<(usize, u64)> = [1, 2, 4, 6, 8]
        .into_iter()
        .map(|levels| (levels, 19 + 8 * levels as u64))
        .collect();
    assert_clean(exact_work_cells("let-chain", CONFIG, &cells, &|levels| {
        let_chain(levels, Reach::Previous, 1)
    }));
}

#[test]
fn let_chains_that_read_two_earlier_levels_are_evaluated_once_per_declaration() {
    let cells: Vec<(usize, u64)> = [2, 4, 6, 10]
        .into_iter()
        .map(|levels| (levels, 19 + 8 * levels as u64))
        .collect();
    assert_clean(exact_work_cells(
        "let-two-back",
        CONFIG,
        &cells,
        &|levels| let_chain(levels, Reach::TwoLevels, 1),
    ));
}

#[test]
fn let_chain_references_cost_one_work_each() {
    for levels in [2, 6] {
        let once = complete_work(let_chain(levels, Reach::Previous, 1));
        let three_times = complete_work(let_chain(levels, Reach::Previous, 3));
        assert_eq!(three_times - once, 2, "{levels} levels");
    }
}

#[test]
fn let_chains_in_an_action_body_stay_linear() {
    let steps = work_steps(&let_chain_in_action, 2..=7);
    assert!(steps.windows(2).all(|pair| pair[0] == pair[1]), "{steps:?}");
}

#[test]
fn let_chains_under_a_binder_stay_linear() {
    let steps = work_steps(&let_chain_under_binder, 2..=7);
    assert!(steps.windows(2).all(|pair| pair[0] == pair[1]), "{steps:?}");
}

#[test]
fn let_controls_keep_their_work_and_responses() {
    let cases: Vec<(&str, String, &str)> = vec![
        ("next-read", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET r == x' + n IN \\/ (x' = 1 /\\ r = 1 + n) \\/ (x' = 2 /\\ r = 2 + n)\nInit == x = 0\nNext == x = 0 /\\ Op(0)\nInv == TRUE\n====\n".to_string(), "complete states=3 generated=3 work=27"),
        ("enabled", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == ENABLED (LET r == x + n IN LET s == r + r IN x' = s + s)\nInit == x = 0\nNext == x < 3 /\\ Op(1) /\\ x' = x + 1\nInv == TRUE\n====\n".to_string(), "complete states=4 generated=4 work=83"),
        ("unread-error", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET bad == CHOOSE y \\in {} : TRUE IN LET ok == n + 1 IN ok\nInit == x = 0\nNext == x' = x\nInv == Op(x) >= 0\n====\n".to_string(), "complete states=1 generated=2 work=9"),
        ("read-choose-error", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET bad == CHOOSE y \\in {} : TRUE IN bad + n\nInit == x = 0\nNext == x' = x\nInv == Op(x) >= 0\n====\n".to_string(), "error protocol: CHOOSE: no element of the domain satisfied the predicate"),
        ("read-assert-error", "---- MODULE M ----\nEXTENDS Integers, TLC\nVARIABLE x\nOp(n) == LET bad == Assert(n > 100, \"boom\") IN LET ok == bad /\\ bad IN ok\nInit == x = 0\nNext == x' = x\nInv == Op(x)\n====\n".to_string(), "error protocol: TLC assertion failed: String(\"boom\")"),
        ("lazy-function", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET f == [i \\in 0..n |-> IF i = 1 THEN CHOOSE y \\in {} : TRUE ELSE i] IN f[0] + f[n]\nInit == x = 0\nNext == x' = x\nInv == Op(2) = 2\n====\n".to_string(), "complete states=1 generated=2 work=26"),
        ("257-nodes", "---- MODULE M ----\nEXTENDS Integers, FiniteSets\nVARIABLE x\nOp(n) == LET s == {i + n : i \\in 1..256} IN Cardinality(s) + Cardinality(s)\nInit == x = 0\nNext == x' = x\nInv == Op(x) = 512\n====\n".to_string(), "complete states=1 generated=2 work=1545"),
        ("membership", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET S == {n, n + 1} IN n \\in S /\\ (n + 1) \\in S\nInit == x = 0\nNext == x' = x\nInv == Op(x)\n====\n".to_string(), "complete states=1 generated=2 work=23"),
        ("capture-less", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nCl == 1 + 2
St == x + 1
Op(n) == Cl + Cl + St + St + n
Z == Cl + Cl + St + St\nInit == x = 0\nNext == x' = x\nInv == Op(x) >= 0 /\\ Z > 0\n====\n".to_string(), "complete states=1 generated=2 work=16"),
        ("selector-fold", "---- MODULE M ----\nEXTENDS Integers, Apalache\nVARIABLE x\nPick(n, acc, e) == IF e.tag = \"ClearX\" THEN (LET r == e.value + n IN r + 1) ELSE acc\nInit == x = 0\nNext == x' = x\nInv == LET n == 1 IN ApaFoldSet(LAMBDA acc, e: Pick(n, acc, e), 0, {[tag |-> \"ClearX\", value |-> 7], [tag |-> \"StoreX\", value |-> 3]}) = 9\n====\n".to_string(), "complete states=1 generated=2 work=107"),
    ];
    let mut found = vec![];
    for (label, source, expected) in cases {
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
fn let_controls_keep_their_states_and_generated_counts() {
    let cases: Vec<(&str, String, &str)> = vec![
        ("prime-inside-and-outside", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET r == x + n IN r = x + n /\\ x' = x + 1 /\\ r' = x + 1 + n\nInit == x = 0\nNext == x < 3 /\\ Op(1)\nInv == TRUE\n====\n".to_string(), "complete states=4 generated=4"),
        ("state-read", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == LET r == x + n IN LET s == r + r IN s + s\nInit == x = 0\nNext == x' = (x + 1) % 3\nInv == Op(1) = 4 * (x + 1)\n====\n".to_string(), "complete states=3 generated=4"),
        ("recursive-operator", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nRECURSIVE F(_)
F(n) == LET r == n + 1 IN IF n = 0 THEN r ELSE F(n - 1) + r + r\nInit == x = 0\nNext == x' = x\nInv == F(3) = 19\n====\n".to_string(), "complete states=1 generated=2"),
        ("bound-capture", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == \\A i \\in 1..3 : LET v == i + n IN v = i + n\nInit == x = 0\nNext == x' = x\nInv == Op(x)\n====\n".to_string(), "complete states=1 generated=2"),
        ("two-origins-one-place", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(a, b) == LET G(p) == LET q == p + 1 IN q + q IN G(a) + G(b)\nInit == x = 0\nNext == x' = x\nInv == Op(x + 1, x + 2) = 4 * x + 10\n====\n".to_string(), "complete states=1 generated=2"),
        ("old-capture", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n, f) == \\A k \\in 1..2 : [f EXCEPT ![k] = LET r == @ + n IN r + r][k] = 2 * (f[k] + n)\nInit == x = 0\nNext == x' = x\nInv == Op(x, [j \\in 1..2 |-> j * 10])\n====\n".to_string(), "complete states=1 generated=2"),
        ("two-uses", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nOp(n) == \\A i \\in 1..2 : LET r == [a |-> i + n] IN r.a = i + n /\\ r = [a |-> i + n]\nInit == x = 0\nNext == x' = x\nInv == Op(x)\n====\n".to_string(), "complete states=1 generated=2"),
        ("primed-enabled", "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nA(n) == LET r == x + n IN r = x + n /\\ x' = (x + 1) % 3 /\\ (ENABLED (r = x + n /\\ x' = x))'\nInit == x = 0\nNext == A(1)\nInv == TRUE\n====\n".to_string(), "complete states=3 generated=4"),
    ];
    let mut found = vec![];
    for (label, source, expected) in cases {
        let observed = outcome(source, CONFIG, WIDE);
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
fn a_let_in_a_temporal_atom_keeps_its_states_and_generated_counts() {
    let source = "---- MODULE M ----\nEXTENDS Integers\nVARIABLE x\nInit == x = 0\nNext == x' = (x + 1) % 4\nSpec == Init /\\ [][Next]_x /\\ WF_x(Next)\nP(c) == []<>(LET r == x + c IN r = c + 3)\nProp == P(1)\n====\n";
    let observed = outcome(
        source.to_string(),
        "SPECIFICATION Spec\nPROPERTY Prop\nCHECK_DEADLOCK FALSE\n",
        WIDE,
    );
    assert_eq!(observed, "complete states=4 generated=5 work=266");
}

#[test]
fn let_chains_in_v1_keep_their_work() {
    let observed: Vec<String> = [
        (1, Reach::Previous),
        (4, Reach::Previous),
        (4, Reach::TwoLevels),
    ]
    .into_iter()
    .map(|(levels, reach)| outcome_with(let_chain(levels, reach, 1), CONFIG, WIDE, IrVersion::V1))
    .collect();
    assert_eq!(
        observed,
        [
            "complete states=1 generated=2 work=18",
            "complete states=1 generated=2 work=693",
            "complete states=1 generated=2 work=213",
        ]
    );
}

#[test]
fn let_values_of_two_hundred_fifty_six_nodes_are_memoized() {
    let source = "---- MODULE M ----\nEXTENDS Integers, FiniteSets\nVARIABLE x\nOp(n) == LET s == {i + n : i \\in 1..255} IN Cardinality(s) + Cardinality(s)\nInit == x = 0\nNext == x' = x\nInv == Op(x) = 510\n====\n";
    let work = complete_work(source.to_string());
    assert!(work < 1539, "work {work}");
}
