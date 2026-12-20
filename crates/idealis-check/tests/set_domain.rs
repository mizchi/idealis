//! A set expression as a behavior parameter's domain (#321). Each fixture
//! under `fixtures/set-domain` has a twin that ranges the parameter over
//! its whole sort and writes the domain as a guard. Every checker answers
//! both with the same verdicts, coverage, depth and unsupported reasons,
//! while the instance list, the generated cases and the TLA+ lowering range
//! over the domain only.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/set-domain")
}

fn fixture(name: &str) -> String {
    fixtures()
        .join(format!("{name}.ideal"))
        .to_str()
        .unwrap()
        .to_owned()
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// `(question, checker, verdict, coverage, depth)` and the unsupported
/// checkers with their reasons.
type Verdicts = (
    Vec<(String, String, String, String, Option<u64>)>,
    Vec<String>,
);

fn verdicts(path: &str) -> Verdicts {
    let (code, stdout, stderr) = run(&[path, "--checker", "all"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            answers.push((
                answer["question"].as_str().unwrap().to_owned(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["coverage"]["kind"].as_str().unwrap_or("").to_owned(),
                answer["depth"].as_u64(),
            ));
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{}: {}: {}",
                entry["question"].as_str().unwrap(),
                skipped["checker"].as_str().unwrap(),
                skipped["reason"].as_str().unwrap()
            ));
        }
    }
    answers.sort();
    unsupported.sort();
    (answers, unsupported)
}

fn verdict<'a>(verdicts: &'a Verdicts, question: &str, checker: &str) -> &'a str {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, _)| {
            assert_eq!(coverage, "complete", "{question}/{checker}");
            verdict.as_str()
        })
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

/// Each fixture and the verdict the reference, explicit and rprob checkers
/// give each property: an integer range and an enum union, sets read in
/// the current state (atoms, and stored integers), and empty sets.
const MODELS: [(&str, &[(&str, &str)]); 4] = [
    (
        "nondet-assign",
        &[
            ("InRange", "holds"),
            ("Top", "reachable"),
            ("Closing", "reachable"),
            ("NeverDraftAgain", "holds"),
        ],
    ),
    (
        "state-set",
        &[
            ("Partition", "holds"),
            ("AllDone", "reachable"),
            ("AtC", "reachable"),
            ("Stuck", "reachable"),
            ("NeverAtA", "violated"),
        ],
    ),
    (
        "state-ints",
        &[
            ("SpentBound", "holds"),
            ("SpentAll", "reachable"),
            ("PaidTwice", "reachable"),
            ("OffersShrink", "holds"),
        ],
    ),
    (
        "empty-set",
        &[
            ("Opened", "reachable"),
            ("Closing", "unreachable"),
            ("NeverClosed", "holds"),
        ],
    ),
];

#[test]
fn every_checker_answers_as_for_the_guard_form() {
    for (name, expected) in MODELS {
        let with_domain = verdicts(&fixture(name));
        let guarded = verdicts(&fixture(&format!("{name}-guard")));
        assert_eq!(with_domain, guarded, "{name}");
        for (question, answer) in expected {
            for checker in ["reference", "explicit", "rprob"] {
                assert_eq!(
                    verdict(&with_domain, question, checker),
                    *answer,
                    "{name}: {question}/{checker}"
                );
            }
        }
    }
}

/// The argument tuples `dead-code --instances` lists, with their status.
fn instances(name: &str, action: &str) -> Vec<(Value, String)> {
    let (code, stdout, stderr) = run(&[
        "dead-code",
        &fixture(name),
        "--config",
        "small",
        "--instances",
        action,
    ]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    report["instances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|instance| {
            (
                instance["args"].clone(),
                instance["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn instances_list_only_the_values_of_the_domain() {
    let reachable = |args: Value| (args, "reachable".to_owned());
    assert_eq!(
        instances("nondet-assign", "step"),
        [-1, 0, 1].map(|d| reachable(serde_json::json!({ "d": d })))
    );
    // The guard form lists every integer of the scope.
    assert_eq!(instances("nondet-assign-guard", "step").len(), 6);
    assert_eq!(
        instances("nondet-assign", "create"),
        ["Open", "Closed"].map(|s| reachable(serde_json::json!({ "s": s })))
    );
    assert_eq!(instances("state-set", "take").len(), 2);
    assert_eq!(
        instances("state-set", "hop"),
        [("A", "B"), ("B", "C")]
            .map(|(from, to)| reachable(serde_json::json!({ "from": from, "to": to })))
    );
    // A guard that rejects some values of the domain still lists them.
    assert_eq!(
        instances("state-ints", "pay"),
        [1, 2].map(|n| reachable(serde_json::json!({ "n": n })))
    );
    assert_eq!(instances("empty-set", "unblock"), []);
    assert_eq!(instances("empty-set", "close"), []);
    // A guard that never holds before the arguments are bound leaves the
    // tuples of the domain unreachable instances.
    assert_eq!(
        instances("empty-set", "reopen"),
        ["Open", "Closed"].map(|s| (serde_json::json!({ "s": s }), "unreachable".to_owned()))
    );
}

#[test]
fn a_domain_outside_the_integer_scope_is_unsupported() {
    let (code, stdout, stderr) = run(&[&fixture("outside-scope"), "--checker", "all"]);
    assert_eq!(code, Some(2), "{stdout}");
    assert!(stderr.starts_with("no checker answers InRange"), "{stderr}");
    for checker in ["reference", "explicit", "sat", "rprob"] {
        assert!(
            stderr.contains(&format!(
                "{checker}: step: the domain of d may hold integers outside the scope Int;"
            )),
            "{checker}: {stderr}"
        );
    }
    // Within the scope, the same model is answered.
    let source = std::fs::read_to_string(fixture("outside-scope"))
        .unwrap()
        .replace("scope Int = 0..4", "scope Int = -1..4");
    let path = std::env::temp_dir().join(format!("set-domain-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let inside = verdicts(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(verdict(&inside, "InRange", checker), "holds");
    }
}

/// The exit code and the standard error of `--checker all` for a model
/// written to a temporary file.
fn run_source(name: &str, source: &str) -> (Option<i32>, String, String) {
    let path = std::env::temp_dir().join(format!("set-domain-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let result = run(&[path.to_str().unwrap(), "--checker", "all"]);
    std::fs::remove_file(&path).unwrap();
    result
}

#[test]
fn a_domain_read_from_an_earlier_parameter_or_a_computed_value_is_estimated() {
    // `a` ranges over R, so `a..a` holds -1; `Nums[3]` holds 3.
    for (name, param, source) in [
        (
            "earlier",
            "f: the domain of b",
            "model Earlier {
  entity R = -1..1
  var u: one Int
  init { u = 0 }
  behavior f(a: R, b: a..a) { guard { a = -1 } update { u = 1 } }
  reachable One { u = 1 }
  scope Int = 0..2
}\n",
        ),
        (
            "selector",
            "pick: the domain of d",
            "model Selector {
  sequence Nums = Int, max = 1
  var u: one Int
  init { u = 0 }
  behavior pick(d: elements(Nums[3])) { guard { d = 3 } update { u = 1 } }
  reachable One { u = 1 }
  scope Int = 0..2
}\n",
        ),
    ] {
        let (code, stdout, stderr) = run_source(name, source);
        assert_eq!(code, Some(2), "{name}: {stdout}");
        for checker in ["reference", "explicit"] {
            assert!(
                stderr.contains(&format!(
                    "{checker}: {param} may hold integers outside the scope Int"
                )),
                "{name}: {checker}: {stderr}"
            );
        }
    }
    // The same domains within the scope are answered.
    let (code, stdout, _) = run_source(
        "selector-inside",
        "model Selector {
  sequence Nums = Int, max = 1
  var u: one Int
  init { u = 0 }
  behavior pick(d: elements(Nums[2])) { guard { d = 2 } update { u = 1 } }
  reachable One { u = 1 }
  scope Int = 0..2
}\n",
    );
    assert_eq!(code, Some(0), "{stdout}");
}

#[test]
fn no_command_answers_completely_past_a_member_outside_the_scope() {
    // step(-1) is the only step that reaches One; -1 is outside the scope.
    let path =
        std::env::temp_dir().join(format!("set-domain-commands-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        "model Dead {
  var u: one Int
  init { u = 0 }
  behavior step(n: -1..0) { guard { n = -1 } update { u = 1 } }
  reachable One { u = 1 }
  scope Int = 0..1
}\n",
    )
    .unwrap();
    let path = path.to_str().unwrap();
    let report = |args: &[&str]| -> Value {
        let (_, stdout, stderr) = run(args);
        serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{args:?}: {stderr}\n{stdout}"))
    };
    let dead = report(&["dead-code", path]);
    assert_ne!(dead["coverage"], "complete", "{dead}");
    let listed = report(&["dead-code", path, "--instances", "step"]);
    assert_ne!(listed["coverage"], "complete", "{listed}");
    let coverage = report(&["coverage", path]);
    assert_ne!(coverage["coverage"], "complete", "{coverage}");
    for args in [
        &["witness", path, "One"][..],
        &["witness-step", path, "step", "after(u) = 1"][..],
        &["deadlock", path][..],
    ] {
        let found = report(args);
        assert!(
            found["verdict"] == "reachable" || found["complete"] == false,
            "{args:?}: {found}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn domain_members_are_tried_in_the_order_of_their_sort() {
    // Pet puts Rex before Tom. pick(Tom) chooses from an empty set and
    // stops the search, so only pick(Rex) tried first reaches GotRex.
    let source = "model Order {
  entity Cat { Tom }
  entity Dog { Rex }
  type Pet = Dog + Cat
  var idle: set Cat
  var got: lone Pet
  init { no idle, no got }
  behavior pick(p: Cat + Dog) {
    guard { no got }
    update { got = if { p = Rex } then Rex else choose(x: Cat | x in idle) }
  }
  reachable GotRex { got = Rex }
}\n";
    let guarded = source
        .replace("pick(p: Cat + Dog)", "pick(p: Pet)")
        .replace("guard { no got }", "guard { no got, p in Cat + Dog }");
    let at = |name: &str, source: &str| {
        let path =
            std::env::temp_dir().join(format!("set-domain-{name}-{}.ideal", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let (_, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
        std::fs::remove_file(&path).unwrap();
        let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}"));
        // The declarations fail on Tom's choose in both forms.
        report
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|entry| entry["answers"].as_array().unwrap().clone())
            .map(|answer| {
                format!(
                    "{} {} {}",
                    answer["question"].as_str().unwrap(),
                    answer["checker"].as_str().unwrap(),
                    answer["verdict"].as_str().unwrap()
                )
            })
            .collect::<Vec<_>>()
    };
    let with_domain = at("order", source);
    assert!(
        with_domain.contains(&"GotRex reference reachable".to_owned()),
        "{with_domain:?}"
    );
    assert_eq!(with_domain, at("order-guard", &guarded));
}

/// The verdicts of every checker for a model written to a temporary file.
fn verdicts_of(name: &str, source: &str) -> Verdicts {
    let path = std::env::temp_dir().join(format!("set-domain-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let found = verdicts(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    found
}

#[test]
fn the_tla_lowering_binds_only_members_of_the_refined_sort() {
    // Amount(2) breaks the refinement, so no submit step exists.
    let found = verdicts_of(
        "refined",
        "model Refine {
  data Amount = Nat where { 0 <= value and value <= 1 }
  var hit: one Bool
  init { hit = false }
  behavior submit(input: {Amount(2)}) { update { hit = true } }
  invariant Never { hit = false }
  scope Int = 0..2
}\n",
    );
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&found, "Never", checker), "holds", "{found:?}");
    }
}

#[test]
fn the_tla_lowering_reads_a_domain_only_where_the_guard_before_it_holds() {
    // choose over an empty queue has no value, and the guard disables pick
    // in the initial state, as the reference checker reads it.
    let found = verdicts_of(
        "guarded-choose",
        "model ChooseDomain {
  entity Job { J1, J2 }
  var queue: set Job
  init { no queue }
  behavior add(j: Job) {
    guard { j not in queue }
    update { queue = queue + j }
  }
  behavior pick(x: {choose(y: Job | y in queue)}) {
    guard { some queue }
    update { queue = queue - x }
  }
  reachable Full { queue = Job }
  deadlock Stuck
}\n",
    );
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&found, "Full", checker), "reachable", "{found:?}");
        assert_eq!(verdict(&found, "Stuck", checker), "holds", "{found:?}");
    }
}

fn configured(name: &str) -> idealis_model::Model {
    let source = std::fs::read_to_string(fixture(name)).unwrap();
    idealis_model::parse(&source)
        .unwrap()
        .configured("small")
        .unwrap()
}

#[test]
fn the_ir_carries_the_domain_and_the_guard() {
    let ir = |name: &str| {
        let (code, stdout, stderr) = run(&["generate", &fixture(name), "ir", "--config", "small"]);
        assert_eq!(code, Some(0), "{stderr}");
        serde_json::from_str::<Value>(&stdout).unwrap()
    };
    let mut with_domain = ir("nondet-assign");
    let step = &with_domain["actions"][0];
    assert_eq!(step["params"][0]["name"], "d");
    assert_eq!(step["params"][0]["sort"], "Int");
    assert_eq!(step["params"][0]["domain"]["op"], "range");
    // Without the domains, the IR is the guard form's.
    for action in with_domain["actions"].as_array_mut().unwrap() {
        for param in action["params"].as_array_mut().unwrap() {
            param.as_object_mut().unwrap().remove("domain");
        }
    }
    assert_eq!(with_domain, ir("nondet-assign-guard"));

    // The IR reads back to the same model and the same verdicts.
    for name in ["nondet-assign", "state-set", "state-ints", "empty-set"] {
        let model = configured(name);
        let ir = idealis_check::ir::to_ir(&model).unwrap();
        let json = serde_json::to_string(&ir).unwrap();
        let (back, _) = idealis_check::ir::parse(&json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir, "{name}");
        assert_eq!(
            format!("{:?}", back.actions),
            format!("{:?}", model.actions),
            "{name}"
        );
    }
}

#[test]
fn an_ir_without_the_guard_gets_it_back() {
    let model = configured("nondet-assign");
    let mut ir = serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap();
    ir["actions"][0]["guards"] = Value::Array(Vec::new());
    let (back, _) = idealis_check::ir::parse(&ir.to_string()).unwrap();
    assert_eq!(
        format!("{:?}", back.actions),
        format!("{:?}", model.actions)
    );
}

#[test]
fn the_tla_lowering_quantifies_over_the_domain() {
    let model = configured("nondet-assign");
    let (tla, _) = idealis_model::to_tla(&model, "InRange").unwrap();
    assert!(!tla.contains("\\E p_d \\in s_Int"), "{tla}");
    assert!(!tla.contains("\\E p_s \\in s_Status"), "{tla}");
    assert!(tla.contains("\\E p_d \\in ("), "{tla}");
    let model = configured("state-set");
    let (tla, _) = idealis_model::to_tla(&model, "AtC").unwrap();
    assert!(tla.contains("\\E p_from \\in ("), "{tla}");
    assert!(!tla.contains("\\E p_to \\in s_Node"), "{tla}");
}

/// Every command in the generated property-based cases.
fn commands(name: &str) -> Vec<String> {
    let (code, stdout, stderr) =
        run(&["generate", &fixture(name), "pbt-cases", "--config", "small"]);
    assert_eq!(code, Some(0), "{stderr}");
    fn walk(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                if let Some(command) = map.get("command") {
                    found.push(command.to_string());
                }
                if let Some(prefix) = map.get("prefix").and_then(Value::as_array) {
                    found.extend(prefix.iter().map(Value::to_string));
                }
                map.values().for_each(|value| walk(value, found));
            }
            Value::Array(items) => items.iter().for_each(|value| walk(value, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(&serde_json::from_str(&stdout).unwrap(), &mut found);
    found.sort();
    found.dedup();
    found
}

#[test]
fn generated_cases_use_only_arguments_of_the_domain() {
    let guarded = commands("nondet-assign-guard");
    assert!(
        guarded.iter().any(|command| command.contains("\"d\":2")),
        "{guarded:?}"
    );
    let with_domain = commands("nondet-assign");
    assert!(!with_domain.is_empty());
    for command in &with_domain {
        assert!(
            !command.contains("\"d\":2")
                && !command.contains("\"d\":3")
                && !command.contains("\"d\":4"),
            "{command}"
        );
        assert!(!command.contains("Draft"), "{command}");
    }
}

#[test]
fn generated_bindings_document_the_domain() {
    for (target, needle) in [
        ("rust", "d ranges over -k..k"),
        ("typescript", "d ranges over -k..k"),
        ("go", "d ranges over -k..k"),
        ("moonbit", "d ranges over -k..k"),
    ] {
        let (code, stdout, stderr) = run(&[
            "generate",
            &fixture("nondet-assign"),
            target,
            "--config",
            "small",
        ]);
        assert_eq!(code, Some(0), "{target}: {stderr}");
        assert!(stdout.contains(needle), "{target}:\n{stdout}");
        assert!(
            stdout.contains("s ranges over Open + Closed"),
            "{target}:\n{stdout}"
        );
    }
}
