//! `m.phase'` in an including behavior's update reads the value that the
//! included update gives `m.phase` in the same step (issue #312). The model
//! is compared with the same model that repeats the component's condition.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/includes/primed")
        .join(name)
}

fn run(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "{stderr}\n{stdout}"
    );
    (output.status.code(), stdout)
}

/// `question checker verdict coverage depth`, and the unsupported checkers.
fn verdicts(path: &Path) -> (Vec<String>, Vec<String>) {
    let (code, stdout) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap();
        for answer in entry["answers"].as_array().unwrap() {
            answers.push(format!(
                "{question} {} {} {} {}",
                answer["checker"], answer["verdict"], answer["coverage"]["kind"], answer["depth"]
            ));
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{question} {} {}",
                skipped["checker"], skipped["reason"]
            ));
        }
    }
    answers.sort();
    unsupported.sort();
    (answers, unsupported)
}

#[test]
fn a_primed_name_records_the_included_change_in_the_same_step() {
    let primed = verdicts(&fixture("root.ideal"));
    assert_eq!(primed, verdicts(&fixture("by-hand.ideal")));
    for checker in ["reference", "explicit", "rprob"] {
        // The record and the phase change in the same step.
        assert!(
            primed
                .0
                .contains(&format!(r#"Reached "{checker}" "reachable" "complete" 2"#)),
            "{primed:?}"
        );
        assert!(
            primed.0.contains(&format!(
                r#"RecordsPhaseTwo "{checker}" "holds" "complete" null"#
            )),
            "{primed:?}"
        );
    }
}

#[test]
fn coverage_reports_each_branch_once_with_the_primed_value_in_place() {
    let (_, stdout) = run(&["coverage", fixture("root.ideal").to_str().unwrap()]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut sources: Vec<&str> = report["actions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|action| action["branches"].as_array().unwrap())
        .map(|branch| branch["source"].as_str().unwrap())
        .map(|source| source.rsplit_once("primed/").unwrap().1)
        .collect();
    sources.sort();
    assert_eq!(
        sources,
        ["root.ideal:12:9", "root.ideal:23:24", "root.ideal:9:7"]
    );
}

/// A `let` of the update stands for its value, `x'` included (#417).
#[test]
fn a_binding_reads_the_included_change_as_an_assignment_does() {
    let dir = std::env::temp_dir().join(format!("idealis-primed-let-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::write(&path, text).unwrap();
        path
    };
    let left = std::fs::read_to_string(fixture("left.ideal")).unwrap();
    let written = left
        .replace("      let left = from.(count')\n", "")
        .replace("last = left", "last = from.(count')")
        .replace("if { left < 2 }", "if { from.(count') < 2 }");
    let bound = verdicts(&fixture("left.ideal"));
    assert_eq!(bound, verdicts(&write("written.ideal", &written)));
    // Four questions and the declarations, by four checkers.
    assert_eq!((bound.0.len(), bound.1.len()), (20, 0), "{bound:?}");

    // The state of a component, and a conditional in the binding.
    let root = std::fs::read_to_string(fixture("root.ideal")).unwrap();
    let value = "if { m.phase' = 2 } then true else reached";
    let path = write(
        "root.ideal",
        &root.replace(
            &format!("reached = {value}"),
            &format!("let done = {value}\n      reached = done"),
        ),
    );
    assert_eq!(verdicts(&path), verdicts(&fixture("by-hand.ideal")));
    let (_, stdout) = run(&["coverage", path.to_str().unwrap()]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let mut branches: Vec<_> = (report["actions"].as_array().unwrap().iter())
        .flat_map(|action| action["branches"].as_array().unwrap())
        .map(|branch| {
            let source = branch["source"].as_str().unwrap();
            let place = source.rsplit_once("root.ideal:").unwrap().1;
            (place, branch["binding"].as_str())
        })
        .collect();
    branches.sort_unstable();
    assert_eq!(
        branches,
        [("12:9", None), ("23:25", Some("done")), ("9:7", None)]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `top'` is `one Nat` as `top` is declared, though the `max` it is assigned
/// may be empty for all the checker can tell; and `owned'` is a set of
/// `Item`, though `none` has no sort (#410).
const DECLARED: &str = "model Bids {
  enum Item = Bow | Sword
  var top: one Nat
  var next: one Nat
  var owned: set Item
  var count: one Nat
  init { top = 0, next = 0, owned = {Bow}, count = 1 }
  behavior raise(limit: Nat) {
    update { top = max(select(x: Nat | x in LOW..3 and x <= limit)), owned = none }
  }
  behavior plan(limit: Nat) includes raise(limit) {
    update { next = if { top' < 3 } then top' + 1 else 3, count = sum(x: owned' | 1) }
  }
  invariant Above { next <= 3 }
  reachable Planned { next = 2 }
  reachable Cleared { count = 0 }
  transition Next on plan { after(next) = after(top) + 1 or after(top) = 3 }
  CONFIG
  scope Int = 0..3
}";

/// The answers of every checker for the source, for a config that changes
/// nothing, and for the IR of either.
fn answers(source: &str, name: &str) -> Vec<Vec<String>> {
    let dir = std::env::temp_dir().join(format!("idealis-primed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut answers = Vec::new();
    let mut read = |file: &str, args: &[&str]| {
        let path = dir.join(file);
        let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg(&path)
            .args(["--checker", "all"])
            .args(args)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let report: Value = serde_json::from_str(&stdout)
            .unwrap_or_else(|_| panic!("{file}: {}", String::from_utf8_lossy(&output.stderr)));
        let entries = report.as_array().unwrap().iter();
        answers.push(
            entries
                .flat_map(|entry| entry["answers"].as_array().unwrap())
                .map(|answer| {
                    let depth = &answer["depth"];
                    format!(
                        "{} {} {} {depth}",
                        answer["question"], answer["checker"], answer["verdict"]
                    )
                })
                .collect(),
        );
    };
    for (file, config) in [("plain", ""), ("config", "config small { }")] {
        let source = source.replace("CONFIG", config);
        std::fs::write(dir.join(format!("{file}.ideal")), &source).unwrap();
        read(&format!("{file}.ideal"), &[]);
        let model = idealis_model::parse(&source).unwrap();
        let model = model.configured("small").unwrap_or(model);
        let ir = idealis_check::ir::to_ir(&model).unwrap();
        let json = serde_json::to_string(&ir).unwrap();
        let (back, _) = idealis_check::ir::parse(&json).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
        std::fs::write(dir.join(format!("{file}.json")), json).unwrap();
        read(&format!("{file}.json"), &[]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
    answers
}

#[test]
fn a_config_and_the_ir_read_an_included_value_by_its_declaration() {
    let same = |low: &str| {
        let all = answers(&DECLARED.replace("LOW", low), &format!("low{low}"));
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|answers| *answers == all[0]), "{all:#?}");
        all[0].clone()
    };
    let answers = same("0");
    for checker in ["reference", "explicit", "rprob"] {
        for expected in [
            format!(r#""Planned" "{checker}" "reachable" 1"#),
            format!(r#""Cleared" "{checker}" "reachable" 1"#),
            format!(r#""Next" "{checker}" "holds" null"#),
            format!(r#""Declarations" "{checker}" "holds" null"#),
        ] {
            assert!(answers.contains(&expected), "{expected}\n{answers:#?}");
        }
    }
    // Where the value is empty, the step breaks the declaration of `top`:
    // the answer is a violation or an error, never that the model holds.
    let answers = same("1");
    let declarations: Vec<_> = (answers.iter())
        .filter(|answer| answer.contains("Declarations"))
        .collect();
    assert_eq!(declarations.len(), 3, "{answers:#?}");
    for answer in declarations {
        assert!(!answer.contains("holds"), "{answer}");
    }
}

/// A reader of the IR runs a step with `value`; checking it again reads
/// `named`. The two agree, and an IR written before `named` reads as it did.
#[test]
fn an_ir_whose_assigned_value_disagrees_with_its_name_is_refused() {
    let source = DECLARED
        .replace("LOW", "0")
        .replace("CONFIG", "")
        .replace("max(select(x: Nat | x in 0..3 and x <= limit))", "limit")
        .replace("owned = none", "owned = owned - Item");
    let model = idealis_model::parse(&source).unwrap();
    let written = serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap();
    let assignments = written["actions"][0]["assignments"].as_array().unwrap();
    let named: Vec<_> = (assignments.iter())
        .map(|one| (one["var"].as_str().unwrap(), one.get("named").is_some()))
        .collect();
    assert_eq!(
        named,
        [
            ("top", false),
            ("owned", false),
            ("next", true),
            ("count", true)
        ]
    );
    let read = |change: &dyn Fn(&mut Value)| {
        let mut ir = written.clone();
        change(&mut ir["actions"][0]["assignments"]);
        idealis_check::ir::parse(&ir.to_string()).map(|(model, _)| {
            serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap()
        })
    };
    assert_eq!(read(&|_| ()).unwrap(), written);
    let top = &assignments[0]["value"];
    let error = read(&|to| to[2]["value"] = top.clone()).unwrap_err();
    assert_eq!(
        error,
        "plan: the value of next is not named with the values that the step assigns"
    );
    // Changing what the step assigns to `top` changes `top'` as well.
    let error = read(&|to| to[0]["value"] = serde_json::json!({"op": "literal", "value": 0}));
    assert!(error.unwrap_err().contains("the value of next"));
    let old = read(&|to| {
        for one in to.as_array_mut().unwrap() {
            one.as_object_mut().unwrap().remove("named");
        }
    })
    .unwrap();
    assert_eq!(
        old["actions"][0]["assignments"][2]["value"],
        assignments[2]["value"]
    );
}

/// `mutate` checks each mutant again, so it reads `x'` as a config does.
#[test]
fn a_mutant_reads_an_included_value_by_its_declaration() {
    use idealis_check::mutate::{Outcome, mutate};
    let outcomes = |source: &str| {
        let model = idealis_model::parse(&source.replace("CONFIG", "")).unwrap();
        let selection = idealis_check::Selection::Auto;
        let report = mutate(&model, &selection, idealis_check::Budget::default());
        let action = |id: &str| !id.contains("init");
        (report.mutants.into_iter())
            .filter(|mutant| action(&mutant.id))
            .map(|mutant| (mutant.id, mutant.outcome))
            .collect::<Vec<_>>()
    };
    let guarded = |source: &str| {
        source.replace(
            "behavior plan(limit: Nat) includes raise(limit) {",
            "behavior plan(limit: Nat) includes raise(limit) { guard { next < 3 }",
        )
    };
    let judged = |outcome: &Outcome| matches!(outcome, Outcome::Killed { .. } | Outcome::Survived);
    let declared = outcomes(&guarded(&DECLARED.replace("LOW", "0")));
    let shown = outcomes(&guarded(
        &DECLARED
            .replace("max(select(x: Nat | x in LOW..3 and x <= limit))", "limit")
            .replace("owned = none", "owned = owned - Item"),
    ));
    assert_eq!(declared.len(), shown.len());
    for ((id, declared), (_, shown)) in declared.iter().zip(&shown) {
        // `Next` is on `plan`, so a model without it is refused.
        assert_eq!(judged(shown), !id.starts_with("action"), "{id}: {shown:?}");
        // Without its update, `top` gives no value to `top'`, and the value
        // that `next` keeps is no longer read as `top` is declared.
        if ["update-drop:plan.top", "update-drop:plan.owned"].contains(&id.as_str()) {
            assert!(matches!(declared, Outcome::Invalid { .. }), "{id}");
        } else {
            assert_eq!(declared, shown, "{id}");
        }
    }
}
