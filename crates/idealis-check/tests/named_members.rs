//! Named members of a scoped sig (#276): `entity Handler { H1, H2 }` names two
//! atoms of `Handler`, and `scope Handler = 3` adds one unnamed atom. The
//! model gives the same answers as the workaround that fixes an enum at the
//! largest size and pins the members in use per config.
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/named-members")
        .join(name)
        .to_string_lossy()
        .into_owned()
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

/// A model written to a temporary file.
fn source(name: &str, text: &str) -> String {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "idealis-named-members-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

type Answer = (String, String, Option<u64>);
/// `(config, question, checker) -> (verdict, coverage, depth)`.
type Answers = BTreeMap<(String, String, String), Answer>;

/// `(config, question, checker) -> (verdict, coverage, depth)`, and the
/// checkers that did not answer, with their reasons.
fn answers(path: &str) -> (Answers, Vec<String>) {
    let (code, stdout, stderr) = run(&[path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = BTreeMap::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        let config = entry["config"].as_str().unwrap_or("").to_owned();
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().unwrap() {
            answers.insert(
                (
                    config.clone(),
                    question.clone(),
                    answer["checker"].as_str().unwrap().to_owned(),
                ),
                (
                    answer["verdict"].as_str().unwrap().to_owned(),
                    answer["coverage"]["kind"].as_str().unwrap().to_owned(),
                    answer["depth"].as_u64(),
                ),
            );
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{config}/{question}/{}: {}",
                skipped["checker"].as_str().unwrap(),
                skipped["reason"].as_str().unwrap()
            ));
        }
    }
    (answers, unsupported)
}

fn verdict<'a>(answers: &'a Answers, key: [&str; 3]) -> &'a str {
    let [config, question, checker] = key;
    &answers
        .get(&(config.into(), question.into(), checker.into()))
        .unwrap_or_else(|| panic!("no {key:?} in {answers:?}"))
        .0
}

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

#[test]
fn named_members_answer_as_the_enum_workaround() {
    let (named, _) = answers(&fixture("named.ideal"));
    let (workaround, _) = answers(&fixture("workaround.ideal"));
    let pick = |answers: &Answers| {
        answers
            .iter()
            .filter(|((_, _, checker), _)| CHECKERS.contains(&checker.as_str()))
            .map(|(key, answer)| (key.clone(), answer.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(pick(&named), pick(&workaround));
    // Every checker answers every question in both configs.
    assert_eq!(pick(&named).len(), 2 * 8 * CHECKERS.len(), "{named:?}");
    for checker in CHECKERS {
        assert_eq!(
            verdict(&named, ["two", "UnnamedFirst", checker]),
            "unreachable"
        );
        assert_eq!(
            verdict(&named, ["three", "UnnamedFirst", checker]),
            "reachable"
        );
        assert_eq!(verdict(&named, ["two", "NamedFirst", checker]), "holds");
        assert_eq!(
            verdict(&named, ["three", "NamedFirst", checker]),
            "violated"
        );
        assert_eq!(
            named[&("three".into(), "AllRead".into(), checker.into())],
            ("reachable".into(), "complete".into(), Some(3))
        );
    }
}

#[test]
fn sat_tells_named_members_from_the_unnamed_atom() {
    let (answers, unsupported) = answers(&fixture("named-sat.ideal"));
    assert!(
        !unsupported.iter().any(|reason| reason.contains("/sat:")),
        "{unsupported:?}"
    );
    for config in ["two", "three"] {
        for question in [
            "H1First",
            "H2First",
            "UnnamedFirst",
            "AllRead",
            "NamedFirst",
            "AtMostTwo",
        ] {
            assert_eq!(
                verdict(&answers, [config, question, "sat"]),
                verdict(&answers, [config, question, "reference"]),
                "{config}/{question}"
            );
        }
    }
    // A symmetry that swapped H1 with the unnamed atom would keep only one
    // of these first reads.
    for question in ["H1First", "H2First", "UnnamedFirst"] {
        assert_eq!(verdict(&answers, ["three", question, "sat"]), "reachable");
    }
}

#[test]
fn sat_answers_named_members_where_it_answers_a_scoped_sig() {
    let text = std::fs::read_to_string(fixture("named-sat.ideal")).unwrap();
    let plain = text
        .replace("entity Handler { H1, H2 }", "entity Handler")
        .replace("first = H1", "some first")
        .replace("first = H2", "some first")
        .replace("first - (H1 + H2)", "first")
        .replace("first in H1 + H2", "lone first")
        .replace(" expect { UnnamedFirst unreachable }", "")
        .replace("NamedFirst violated, ", "");
    let (answers, unsupported) = answers(&source("plain", &plain));
    assert!(
        !unsupported.iter().any(|reason| reason.contains("/sat:")),
        "{unsupported:?}"
    );
    assert_eq!(verdict(&answers, ["three", "AllRead", "sat"]), "reachable");
}

#[test]
fn a_sig_without_a_scope_has_exactly_its_named_members() {
    let path = source(
        "unscoped",
        "model Unscoped {
  entity Handler { H1, H2 }
  var read: set Handler
  init { no read }
  behavior readOne(h: Handler) {
    guard { h not in read }
    update { read = read + h }
  }
  invariant TwoHandlers { #Handler = 2, Handler = H1 + H2 }
  reachable BothRead { read = H1 + H2 }
}\n",
    );
    let (answers, unsupported) = answers(&path);
    for checker in CHECKERS.into_iter().chain(["sat"]) {
        assert_eq!(verdict(&answers, ["", "TwoHandlers", checker]), "holds");
        assert_eq!(verdict(&answers, ["", "BothRead", checker]), "reachable");
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn a_scope_below_the_named_members_is_an_error() {
    let text = std::fs::read_to_string(fixture("named.ideal")).unwrap();
    let path = source(
        "below",
        &text.replace(
            "config two { scope Handler = 2 }",
            "config two { scope Handler = 1 }",
        ),
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config two: scope Handler = 1 is below its 2 named members H1, H2"),
        "{stderr}"
    );
}

#[test]
fn a_named_member_is_a_name_of_its_own() {
    for (label, text) in [
        (
            "enum",
            "model Clash {\n  enum Mode = H1 | Off\n  entity Handler { H1, H2 }\n  var m: one Mode\n  init { m = Off }\n  invariant I { m = Off }\n}\n",
        ),
        (
            "twice",
            "model Clash {\n  entity Handler { H1, H1 }\n  var m: lone Handler\n  init { no m }\n  invariant I { no m }\n}\n",
        ),
        (
            "sig",
            "model Clash {\n  entity Handler { Handler, H2 }\n  var m: lone Handler\n  init { no m }\n  invariant I { no m }\n}\n",
        ),
    ] {
        let (code, _, stderr) = run(&[&source(label, text)]);
        assert_eq!(code, Some(2), "{label}: {stderr}");
        assert!(stderr.contains("duplicate name"), "{label}: {stderr}");
    }
}

#[test]
fn an_included_behavior_takes_a_named_member_as_its_argument() {
    let path = source(
        "includes",
        "model Includes {
  entity Handler { H1, H2 }
  var read: set Handler
  init { no read }
  behavior readOne(h: Handler) {
    guard { h not in read }
    update { read = read + h }
  }
  behavior readH1() includes readOne(H1) {}
  reachable H1Read { H1 in read }
  reachable H2Read expect unreachable { H2 in read }
  config two { scope Handler = 2 }
  config three { scope Handler = 3 }
}\n",
    );
    let (answers, _) = answers(&path);
    for config in ["two", "three"] {
        for checker in CHECKERS {
            assert_eq!(verdict(&answers, [config, "H1Read", checker]), "reachable");
            assert_eq!(
                verdict(&answers, [config, "H2Read", checker]),
                "unreachable"
            );
        }
    }
}

#[test]
fn the_ir_keeps_named_members() {
    let model = idealis_model::parse(&std::fs::read_to_string(fixture("named.ideal")).unwrap())
        .unwrap()
        .configured("three")
        .unwrap();
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let json = serde_json::to_value(&ir).unwrap();
    assert_eq!(
        json["sig_members"],
        serde_json::json!([{ "name": "Handler", "members": ["H1", "H2"] }])
    );
    let (back, omitted) = idealis_check::ir::parse(&json.to_string()).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    let report = |model: &idealis_model::Model| {
        format!(
            "{:?}",
            idealis_model::reference::analyze(model, 100_000).verdicts
        )
    };
    assert_eq!(report(&back), report(&model));
}

#[test]
fn a_component_and_its_root_use_the_named_members_of_an_imported_sig() {
    let (answers, unsupported) = answers(&fixture("composed/system.ideal"));
    assert!(unsupported.is_empty(), "{unsupported:?}");
    for checker in CHECKERS.into_iter().chain(["sat"]) {
        assert_eq!(
            verdict(&answers, ["two", "WatchedRead", checker]),
            "reachable"
        );
        assert_eq!(verdict(&answers, ["two", "AtMostTwo", checker]), "holds");
        assert_eq!(verdict(&answers, ["two", "left_H1Leads", checker]), "holds");
        assert_eq!(
            verdict(&answers, ["three", "AtMostTwo", checker]),
            "violated"
        );
    }
    for checker in CHECKERS {
        assert_eq!(
            answers[&("three".into(), "AllRead".into(), checker.into())],
            ("reachable".into(), "complete".into(), Some(3))
        );
    }
}

/// `entity H { H1 }` in scope 3: the positional names of the unnamed atoms
/// would include `H1`, which the model's `H1` does not mean (review of #279).
const CLASH: &str = "model Clash {
  entity H { H1 }
  var cur: lone H
  init { no cur }
  behavior pick(h: H) {
    guard { no cur, h != H1 }
    update { cur = h }
  }
  behavior pickNamed() {
    guard { no cur }
    update { cur = H1 }
  }
  reachable Unnamed { some cur - H1 }
  reachable Named { cur = H1 }
  scope H = 3
}\n";

fn run_with_input(args: &[&str], input: &str) -> (Option<i32>, String, String) {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn a_named_member_is_its_atom_name_and_unnamed_atoms_skip_it() {
    let path = source("clash", CLASH);
    let model = idealis_model::parse(CLASH).unwrap();
    assert_eq!(model.sig_atom_names("H"), ["H1", "H0", "H2"]);
    for checker in [None, Some("rprob")] {
        let current = |question: &str| {
            let mut args = vec!["witness", path.as_str(), question];
            args.extend(
                checker
                    .map(|checker| ["--checker", checker])
                    .into_iter()
                    .flatten(),
            );
            let (code, stdout, stderr) = run(&args);
            assert_eq!(code, Some(0), "{stderr}");
            let witness: Value = serde_json::from_str(&stdout).unwrap();
            witness["trace"]["finalState"]["cur"].clone()
        };
        assert_eq!(current("Named"), "H1", "{checker:?}");
        let unnamed = current("Unnamed");
        assert!(unnamed == "H0" || unnamed == "H2", "{checker:?}: {unnamed}");
    }
    // validate reads `H1` as the named member, which the guard refuses.
    let request = |h: &str| {
        format!(
            r#"{{"config":{{}},"initial":{{"cur":null}},"prefix":[],"command":{{"kind":"pick","h":"{h}"}}}}"#
        )
    };
    let (code, _, stderr) = run_with_input(&["validate", &path, "-"], &request("H1"));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("guard is false: pick"), "{stderr}");
    let (code, stdout, stderr) = run_with_input(&["validate", &path, "-"], &request("H2"));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout.trim(), r#"{"state":{"cur":"H2"}}"#);
}

#[test]
fn generated_code_and_lowerings_use_the_atom_names() {
    let path = source("clash-generate", CLASH);
    let generate = |target: &str| {
        let (code, stdout, stderr) = run(&["generate", &path, target]);
        assert_eq!(code, Some(0), "{target}: {stderr}");
        stdout
    };
    let schema: Value = serde_json::from_str(&generate("schema")).unwrap();
    assert_eq!(
        schema["$defs"]["H"],
        serde_json::json!({ "enum": ["H1", "H0", "H2"] })
    );
    assert!(
        generate("typescript").contains(r#"["H1", "H0", "H2"]"#),
        "typescript"
    );
    for target in ["rust", "go", "moonbit"] {
        let text = generate(target);
        assert!(
            text.contains(r#""H1", "H0", "H2""#),
            "{target}: no atom name table\n{text}"
        );
    }
    let model = idealis_model::parse(CLASH).unwrap();
    let (tla, _) = idealis_model::to_tla(&model, "Named").unwrap();
    assert!(tla.contains(r#"s_H == {"H1", "H0", "H2"}"#), "{tla}");
    assert!(tla.contains(r#"{"H1"}"#), "{tla}");
    // SAT's instance names the named atom by its own signature.
    let alloy = ralloy::Model::parse(&idealis_model::to_alloy(&model)).unwrap();
    let label = idealis_model::alloy_label("Named");
    let index = alloy
        .commands()
        .iter()
        .position(|command| command.label == label)
        .unwrap();
    let analysis = alloy.analyze(index, 1_000_000).unwrap();
    let instance = analysis.instance.expect("an instance");
    let last = instance.trace.last().expect("a trace");
    assert!(
        last["r_cur"]
            .iter()
            .any(|tuple| tuple[1].starts_with("e_H1")),
        "{last:?}"
    );
}

#[test]
fn named_members_beyond_the_scope_cap_are_an_error() {
    let members: Vec<String> = (1..=8).map(|n| format!("A{n}")).collect();
    let path = source(
        "cap",
        &format!(
            "model Cap {{\n  entity A {{ {} }}\n  var cur: lone A\n  init {{ no cur }}\n  invariant I {{ lone cur }}\n}}\n",
            members.join(", ")
        ),
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("size 8 outside 1..=7"), "{stderr}");
}

#[test]
fn a_type_inside_a_component_is_an_error_that_points_at_export_entity() {
    let directory = std::env::temp_dir().join(format!(
        "idealis-named-members-{}-component",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("worker.ideal"),
        "export model Worker {
  entity Job { J1 }
  var done: set Job
  init { no done }
  export behavior run(j: Job) {
    guard { j not in done }
    update { done = done + j }
  }
}\n",
    )
    .unwrap();
    let system = directory.join("system.ideal");
    std::fs::write(
        &system,
        "model System {\n  import { Worker } from \"./worker.ideal\"\n  instance a = Worker\n  reachable Any { some a.done }\n}\n",
    )
    .unwrap();
    let (code, _, stderr) = run(&[system.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("worker.ideal:2:3: entity is not allowed inside export model; declare it at the top level with export entity"),
        "{stderr}"
    );
}

#[test]
fn a_per_member_pin_takes_an_enum_member_only() {
    let path = source(
        "pin",
        "model Pin {
  entity H { H1 }
  enum G = Ga | Gb
  rel grp: H -> one G
  var cur: lone H
  init { no cur }
  invariant I { lone cur }
  config whole { grp = H1 -> Ga, scope H = 1 }
  config member { H1.grp = Ga, scope H = 1 }
}\n",
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config member: H1.grp: a per-member pin needs a member of H"),
        "{stderr}"
    );
}

#[test]
fn a_range_sort_and_a_sig_with_named_members_live_side_by_side() {
    let text = "model Both {
  entity Month = 1..3
  entity H { H1 }
  var seen: H -> lone Month
  init { no seen }
  behavior see(h: H, m: Month) {
    guard { no h.seen }
    update { seen = seen ++ h -> m }
  }
  reachable NamedInLastMonth { H1.seen = 3 }
  reachable UnnamedSeen { some (H - H1).seen }
  invariant MonthsInRange { all h: H | h.seen in Month }
  scope H = 2, Int = 0..3
}\n";
    let model = idealis_model::parse(text).unwrap();
    assert_eq!(model.sig_atom_names("H"), ["H1", "H0"]);
    assert!(!model.sigs.iter().any(|sig| sig == "Month"));
    let (answers, _) = answers(&source("both", text));
    for checker in CHECKERS {
        assert_eq!(
            verdict(&answers, ["", "NamedInLastMonth", checker]),
            "reachable",
            "{checker}"
        );
        assert_eq!(
            verdict(&answers, ["", "UnnamedSeen", checker]),
            "reachable",
            "{checker}"
        );
        assert_eq!(
            verdict(&answers, ["", "MonthsInRange", checker]),
            "holds",
            "{checker}"
        );
    }
}

#[test]
fn a_sig_is_a_range_or_has_named_members_not_both() {
    for (label, declaration, message) in [
        (
            "range-then-members",
            "entity M = 1..3 { M1 }",
            "entity M = lo..hi: a range sort has no named members",
        ),
        (
            "members-then-range",
            "entity M { M1 } = 1..3",
            "entity M: an entity with named members is not a range sort",
        ),
    ] {
        let path = source(
            label,
            &format!(
                "model Mixed {{\n  {declaration}\n  var cur: lone M\n  init {{ no cur }}\n  invariant I {{ lone cur }}\n}}\n"
            ),
        );
        let (code, _, stderr) = run(&[&path]);
        assert_eq!(code, Some(2), "{label}: {stderr}");
        assert!(stderr.contains(message), "{label}: {stderr}");
    }
}
