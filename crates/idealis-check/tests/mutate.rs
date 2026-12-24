//! `mutate`: mutants of a model's behaviors and initial state, and which of
//! them the model's own properties kill. A property kills a mutant when a
//! checker's definite answer differs from what the property expects.
use idealis_check::mutate::{Outcome, Status, mutate};
use idealis_check::{Budget, Selection};

/// A door that may be locked only while closed.
const DOOR: &str = "model Door {
  var open: one Bool
  var locked: one Bool
  init { open = false, locked = false }
  behavior lock() {
    guard { not open }
    update { locked = true }
  }
  behavior unlock() { update { locked = false } }
  behavior push() {
    guard { not locked }
    update { open = true }
  }
  behavior close() { update { open = false } }
  invariant ClosedWhileLocked { not (open and locked) }
  reachable CanLock { locked }
}";

/// A counter bounded by its guard.
const COUNTER: &str = "model Counter {
  var count: one Nat
  init { count = 0 }
  behavior inc() {
    guard { count < 3 }
    update { count = count + 1 }
  }
  invariant AtMostThree { count <= 3 }
  fairness weak inc
  scope Int = 0..4
}";

fn report(source: &str) -> idealis_check::mutate::Report {
    let model = idealis_model::parse(source).unwrap();
    mutate(&model, &Selection::Auto, Budget::default())
}

fn outcome<'a>(report: &'a idealis_check::mutate::Report, id: &str) -> &'a Outcome {
    &report
        .mutants
        .iter()
        .find(|mutant| mutant.id == id)
        .unwrap_or_else(|| panic!("no mutant {id}: {report:?}"))
        .outcome
}

#[test]
fn the_properties_kill_the_mutants_they_constrain() {
    let report = report(DOOR);
    assert_eq!(report.status, Status::Completed, "{report:?}");
    // Locking an open door breaks the invariant.
    assert_eq!(
        outcome(&report, "guard-drop:lock#0"),
        &Outcome::Killed {
            by: "ClosedWhileLocked".into()
        }
    );
    assert!(matches!(
        outcome(&report, "guard-negate:push#0"),
        Outcome::Killed { .. }
    ));
    // A lock that does nothing never locks.
    assert_eq!(
        outcome(&report, "update-drop:lock.locked"),
        &Outcome::Killed {
            by: "CanLock".into()
        }
    );
    assert!(matches!(
        outcome(&report, "action-drop:lock"),
        Outcome::Killed { .. }
    ));
}

#[test]
fn a_mutant_no_property_constrains_survives() {
    let report = report(DOOR);
    // Nothing says the door can be unlocked again.
    assert_eq!(outcome(&report, "action-drop:unlock"), &Outcome::Survived);
    assert_eq!(
        outcome(&report, "update-drop:unlock.locked"),
        &Outcome::Survived
    );
    let totals = &report.totals;
    assert_eq!(
        totals.killed + totals.survived + totals.unknown + totals.invalid,
        report.mutants.len()
    );
    assert!(totals.survived > 0 && totals.killed > 0, "{totals:?}");
    let score = totals.killed as f64 / (totals.killed + totals.survived) as f64;
    assert_eq!(report.score, Some(score));
}

#[test]
fn a_comparison_is_mutated_in_place() {
    let report = report(COUNTER);
    // `count < 3` becomes `count <= 3`: the counter reaches 4.
    assert_eq!(
        outcome(&report, "compare:inc#0.0"),
        &Outcome::Killed {
            by: "AtMostThree".into()
        }
    );
    // Dropping a behavior that fairness names gives a model that does not
    // type-check; it is set aside, not counted.
    assert!(matches!(
        outcome(&report, "action-drop:inc"),
        Outcome::Invalid { .. }
    ));
}

#[test]
fn a_model_that_fails_its_own_properties_is_not_mutated() {
    let report = report(&DOOR.replace(
        "reachable CanLock { locked }",
        "invariant NeverLocked { not locked }",
    ));
    assert_eq!(report.status, Status::BaselineFailed, "{report:?}");
    assert!(report.mutants.is_empty());
    assert_eq!(report.score, None);
}

/// #371: a model whose own properties get no definite answer within the
/// budget has not been shown to fail them.
#[test]
fn a_model_without_a_definite_answer_is_not_reported_as_failing() {
    let model = idealis_model::parse(DOOR).unwrap();
    let budget = Budget {
        states: 1,
        ..Budget::default()
    };
    let report = mutate(&model, &Selection::Auto, budget);
    assert_eq!(report.status, Status::BaselineUnknown, "{report:?}");
    assert!(report.mutants.is_empty());
    assert_eq!(report.score, None);
}

/// #371: the CLI exits as a plain run does: 2 for a checker it does not
/// know, 3 when the budget leaves the model without a definite answer.
#[test]
fn the_cli_separates_a_bad_checker_and_an_exhausted_budget_from_a_failing_model() {
    let path =
        std::env::temp_dir().join(format!("idealis-mutate-371-{}.ideal", std::process::id()));
    std::fs::write(&path, DOOR).unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("mutate")
            .arg(&path)
            .args(args)
            .output()
            .unwrap()
    };
    let bogus = run(&["--checker", "bogus"]);
    let stderr = String::from_utf8_lossy(&bogus.stderr);
    assert_eq!(bogus.status.code(), Some(2), "{bogus:?}");
    assert!(stderr.contains("no checker named bogus"), "{stderr}");
    assert!(!stderr.contains("does not meet"), "{stderr}");
    assert!(bogus.stdout.is_empty(), "{bogus:?}");

    let small = run(&["--max-states", "1"]);
    let stderr = String::from_utf8_lossy(&small.stderr);
    assert_eq!(small.status.code(), Some(3), "{small:?}");
    assert!(!stderr.contains("does not meet"), "{stderr}");
    assert!(stderr.contains("no definite answer"), "{stderr}");
    let report: serde_json::Value = serde_json::from_slice(&small.stdout).unwrap();
    assert_eq!(report["status"], "baseline-unknown");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_cli_reports_mutants_and_enforces_a_minimum_score() {
    let path = std::env::temp_dir().join(format!("idealis-mutate-{}.ideal", std::process::id()));
    std::fs::write(&path, DOOR).unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("mutate")
            .arg(&path)
            .args(args)
            .output()
            .unwrap()
    };
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "completed");
    assert!(report["mutants"].as_array().unwrap().iter().any(|mutant| {
        mutant["id"] == "guard-drop:lock#0"
            && mutant["outcome"] == "killed"
            && mutant["killedBy"] == "ClosedWhileLocked"
    }));
    // Survivors leave the score below 1.
    assert_eq!(run(&["--min-score", "1"]).status.code(), Some(1));
    assert_eq!(run(&["--min-score", "0.1"]).status.code(), Some(0));
    std::fs::remove_file(path).unwrap();
}

/// The `n`th comparison of a condition, counted left to right through
/// `and` and `or`, is the one flipped.
#[test]
fn each_comparison_of_a_condition_has_its_own_mutant() {
    let source = "model Gate {
  var count: one Nat
  init { count = 0 }
  behavior inc() {
    guard { count < 3 and count != 4 }
    update { count = count + 1 }
  }
  behavior reset() {
    guard { count = 3 or count = 2 }
    update { count = 0 }
  }
  invariant AtMostThree { count <= 3 }
  scope Int = 0..4
}";
    let model = idealis_model::parse(source).unwrap();
    let guards = |id: &str| -> Vec<idealis_model::Formula> {
        let (_, mutant) = idealis_check::mutate::mutants(&model)
            .into_iter()
            .find(|(mutant, _)| mutant == id)
            .unwrap_or_else(|| panic!("no mutant {id}"));
        mutant
            .actions
            .into_iter()
            .flat_map(|action| action.guards)
            .collect()
    };
    let flipped = |from: &str, to: &str| -> Vec<idealis_model::Formula> {
        let model = idealis_model::parse(&source.replace(from, to)).unwrap();
        model
            .actions
            .into_iter()
            .flat_map(|action| action.guards)
            .collect()
    };
    assert_eq!(
        guards("compare:inc#0.0"),
        flipped("count < 3 and", "count <= 3 and")
    );
    assert_eq!(
        guards("compare:inc#0.1"),
        flipped("count != 4", "count = 4")
    );
    assert_eq!(
        guards("compare:reset#0.1"),
        flipped("or count = 2", "or count != 2")
    );
    let ids: Vec<String> = idealis_check::mutate::mutants(&model)
        .into_iter()
        .map(|(id, _)| id)
        .filter(|id| id.starts_with("compare:"))
        .collect();
    assert_eq!(
        ids,
        [
            "compare:inc#0.0",
            "compare:inc#0.1",
            "compare:reset#0.0",
            "compare:reset#0.1",
            "compare:init#0.0",
        ]
    );
}

#[test]
fn the_totals_count_each_outcome() {
    for source in [DOOR, COUNTER] {
        let report = report(source);
        let count = |wanted: fn(&Outcome) -> bool| {
            report
                .mutants
                .iter()
                .filter(|mutant| wanted(&mutant.outcome))
                .count()
        };
        let totals = &report.totals;
        assert_eq!(
            totals.killed,
            count(|o| matches!(o, Outcome::Killed { .. }))
        );
        assert_eq!(totals.survived, count(|o| matches!(o, Outcome::Survived)));
        assert_eq!(
            totals.unknown,
            count(|o| matches!(o, Outcome::Unknown { .. }))
        );
        assert_eq!(
            totals.invalid,
            count(|o| matches!(o, Outcome::Invalid { .. }))
        );
    }
    assert!(report(COUNTER).totals.invalid > 0);
    // Without its guard the counter leaves the scope, and the invariant has
    // no definite answer.
    let report = report(
        "model Open {
  var count: one Nat
  init { count = 0 }
  behavior inc() {
    guard { count < 4 }
    update { count = count + 1 }
  }
  invariant NonNegative { count >= 0 }
  scope Int = 0..4
}",
    );
    assert!(
        matches!(
            outcome(&report, "guard-drop:inc#0"),
            Outcome::Unknown { .. }
        ),
        "{report:?}"
    );
    // `count <= 4` leaves it as well.
    assert_eq!(report.totals.unknown, 2, "{report:?}");
}

#[test]
fn a_model_with_nothing_to_mutate_has_no_score() {
    let report = report(
        "model Still {
  var on: lone Bool
  invariant Anything { no on or some on }
}",
    );
    assert_eq!(report.status, Status::Completed);
    assert!(report.mutants.is_empty());
    assert_eq!(report.score, None);
}

/// The theorems of `formal/mutate/Mutate/Mutants.lean`, on every example
/// model: unique ids, the properties and the rest of the model kept, and
/// every mutant different from the model.
/// #372: the ids of an initial condition's mutants start with `init`, so
/// a model read from JSON IR may not name an action `init` either, as the
/// source cannot.
#[test]
fn json_ir_does_not_name_a_declaration_init() {
    let dir = std::env::temp_dir().join(format!("idealis-mutate-372-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("c.ideal");
    std::fs::write(
        &source,
        "model C {\n  var n: one Int\n  init { n = 0 }\n  behavior go() { guard { n < 2 } update { n = n + 1 } }\n  invariant Small { n <= 2 }\n  scope Int = 0..3\n}\n",
    )
    .unwrap();
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .args(args)
            .output()
            .unwrap()
    };
    let ir = cli(&["generate", source.to_str().unwrap(), "ir"]);
    assert!(ir.status.success(), "{ir:?}");
    let mut document: serde_json::Value = serde_json::from_slice(&ir.stdout).unwrap();
    let text = serde_json::to_string(&document).unwrap();
    assert!(text.contains("\"go\""), "{text}");
    document = serde_json::from_str(&text.replace("\"go\"", "\"init\"")).unwrap();
    let json = dir.join("c.json");
    std::fs::write(&json, serde_json::to_vec(&document).unwrap()).unwrap();
    let run = cli(&["mutate", json.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{run:?}");
    assert!(stderr.contains("init"), "{stderr}");
    assert!(run.stdout.is_empty(), "{run:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_mutants_of_the_examples_meet_the_proved_properties() {
    use std::collections::BTreeSet;
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut pending = vec![root];
    let mut models = 0;
    let mut unloaded = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "ideal") {
                continue;
            }
            // #372: load as the CLI does, and account for every file that
            // does not load instead of skipping it.
            let model = match idealis_check::project::load_configurable_model_source(
                path.to_str().unwrap(),
            ) {
                Ok((model, _)) => model.into_model(),
                Err(error) => {
                    if !is_not_a_model(&path) {
                        unloaded.push(error);
                    }
                    continue;
                }
            };
            models += 1;
            let mut ids = BTreeSet::new();
            for (id, mutant) in idealis_check::mutate::mutants(&model) {
                assert!(ids.insert(id.clone()), "{}: {id} twice", path.display());
                assert_ne!(
                    format!("{:?}{:?}", mutant.actions, mutant.init),
                    format!("{:?}{:?}", model.actions, model.init),
                    "{}: {id} changes nothing",
                    path.display()
                );
                let mut rest = mutant;
                rest.actions = model.actions.clone();
                rest.init = model.init.clone();
                assert_eq!(
                    format!("{rest:?}"),
                    format!("{model:?}"),
                    "{}: {id} changes more than the actions and init",
                    path.display()
                );
            }
        }
    }
    assert!(
        unloaded.is_empty(),
        "examples that do not load:\n{}",
        unloaded.join("\n")
    );
    assert!(models >= 150, "only {models} example models");
}

/// A specification, a component, or a fragment that a composition in the
/// same directory imports: a file that is not a model on its own.
fn is_not_a_model(path: &std::path::Path) -> bool {
    let name = path.file_name().unwrap().to_str().unwrap();
    if name.ends_with(".spec.ideal") || name.ends_with(".component.ideal") {
        return true;
    }
    std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|other| {
            other
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".project.ideal"))
        })
        .any(|project| {
            let text = std::fs::read_to_string(project).unwrap();
            text.contains(&format!("\"{name}\"")) || text.contains(&format!("/{name}\""))
        })
}

fn ids(source: &str) -> Vec<String> {
    let model = idealis_model::parse(source).unwrap();
    idealis_check::mutate::mutants(&model)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// #370: `d: -1..1` is checked as the guard `d in -1..1`, which the user
/// did not write and every checker enumerates anyway. It has no mutants,
/// and the user's own guard keeps its number.
#[test]
fn a_parameter_domain_is_not_a_guard_to_mutate() {
    let pick = "model Pick {
  var last: one Int
  init { last = 0 }
  behavior step(d: -1..1) { update { last = d } }
  invariant Small { last >= -1 and last <= 1 }
  reachable Neg { last = -1 }
  scope Int = -4..4
}";
    let step: Vec<_> = ids(pick)
        .into_iter()
        .filter(|id| id.contains(":step"))
        .collect();
    assert_eq!(step, ["update-drop:step.last", "action-drop:step"]);
    let model = idealis_model::parse(pick).unwrap();
    let report = mutate(&model, &Selection::All, Budget::default());
    assert_eq!(report.score, Some(1.0), "{report:?}");

    let guarded = pick.replace(
        "behavior step(d: -1..1) { update",
        "behavior step(d: -1..1) { guard { last < 1 } update",
    );
    let step: Vec<_> = ids(&guarded)
        .into_iter()
        .filter(|id| id.contains(":step#"))
        .collect();
    assert_eq!(
        step,
        [
            "guard-drop:step#0",
            "guard-negate:step#0",
            "compare:step#0.0"
        ]
    );
}

/// #370: flipping the one `=` or `in` a guard consists of, under any
/// `not`, is the guard negated, which `guard-negate` already counts. An
/// ordering flip (`<` to `<=`) is a different change and stays.
#[test]
fn a_flip_that_negates_the_whole_guard_is_not_counted_twice() {
    let door = ids(DOOR);
    assert!(door.contains(&"guard-negate:lock#0".to_owned()));
    assert!(
        !door.iter().any(|id| id.starts_with("compare:lock#")),
        "{door:?}"
    );
    assert!(
        !door.iter().any(|id| id.starts_with("compare:push#")),
        "{door:?}"
    );
    // The initial state has no negation, so its comparisons are flipped.
    assert!(
        door.iter().any(|id| id.starts_with("compare:init#")),
        "{door:?}"
    );
    assert!(ids(COUNTER).contains(&"compare:inc#0.0".to_owned()));
}

/// #370: comparisons inside an expression (`select`, `if`, a quantifier's
/// domain) are flipped too, numbered in preorder after the comparison
/// that holds them.
#[test]
fn comparisons_inside_expressions_are_flipped() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/model-patterns/semaphore/weighted-first-fit.ideal"
    );
    let (model, _) = idealis_check::project::load_configurable_model_source(path).unwrap();
    let model = model.into_model();
    let grant: Vec<_> = idealis_check::mutate::mutants(&model)
        .into_iter()
        .filter(|(id, _)| id.starts_with("compare:grant#0."))
        .collect();
    let numbers: Vec<_> = grant.iter().map(|(id, _)| id.as_str()).collect();
    // The outer `client in …` is the guard negated (#0.0, not made); the
    // `select` holds three more.
    assert!(numbers.len() >= 3, "{numbers:?}");
    assert!(!numbers.contains(&"compare:grant#0.0"), "{numbers:?}");
    for (id, mutant) in &grant {
        assert_ne!(
            format!("{:?}", mutant.actions),
            format!("{:?}", model.actions),
            "{id}"
        );
    }
}

/// A shop whose behaviors return something (#395), and properties that read
/// what `buy` and `swap` return (#400).
const SHOP: &str = "model Shop {
  enum Item = Bow | Sword
  var gold: one Nat
  var held: lone Item
  init { gold = 2, no held }
  behavior buy(item: Item) -> bought: Bool {
    guard { no held }
    update { if { gold >= 2 } then { gold = gold - 2  held = item } }
    return gold >= 2
  }
  behavior swap(item: Item) -> before: lone Item { update { held = item } return held }
  behavior sell() -> now: Nat { guard { some held } update { held = none, gold = 2 } return gold' }
  behavior look() -> seen: set Item { return Item - held }
  behavior greet(item: Item) -> same: Item { return item }
  transition Bought on buy { bought iff after(held) = item }
  transition Before on swap { before = held }
  transition Seen on look { all i: seen | i != held }
  scope Int = 0..2
}";

fn return_ids(source: &str) -> Vec<String> {
    let ids = ids(source).into_iter();
    ids.filter(|id| id.contains("return")).collect()
}

/// #402: a result's comparisons are flipped, one that may be empty becomes
/// `none`, and one that reads a variable the behavior assigns reads it in
/// the other state.
#[test]
fn what_a_behavior_returns_is_mutated() {
    assert_eq!(
        return_ids(SHOP),
        [
            "compare:buy.return.0",
            "return-state:buy.gold",
            "return-drop:swap",
            "return-state:swap.held",
            "return-state:sell.gold",
            "return-drop:look",
        ]
    );
    // `none` is no change of itself, and a variable the behavior leaves
    // alone has one value.
    let source = "model M { enum E = A | B  var e: one E  init { e = A }
  behavior b() -> r: lone E { return none }
  behavior c() -> r: E { return e' } }";
    assert_eq!(return_ids(source), [""; 0]);
}

/// A transition judges the value the mutant returns, and a result no
/// property reads is a change no property notices.
#[test]
fn a_property_that_reads_a_result_kills_its_mutants() {
    let killed = |by: &str| Outcome::Killed { by: by.to_owned() };
    let expected = [
        ("compare:buy.return.0", killed("Bought")),
        ("return-state:buy.gold", killed("Bought")),
        ("return-drop:swap", killed("Before")),
        ("return-state:swap.held", killed("Before")),
        ("return-state:sell.gold", Outcome::Survived),
        ("return-drop:look", Outcome::Survived),
    ];
    let model = idealis_model::parse(SHOP).unwrap();
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let json = serde_json::to_string(&ir).unwrap();
    let (read, _) = idealis_check::ir::parse(&json).unwrap();
    for model in [&model, &read] {
        for checker in ["reference", "explicit", "rprob"] {
            let selection = Selection::Named(checker.to_owned());
            let report = mutate(model, &selection, Budget::default());
            assert_eq!(report.status, Status::Completed, "{report:?}");
            for (id, wanted) in &expected {
                assert_eq!(outcome(&report, id), wanted, "{checker}: {id}");
            }
        }
    }
    // The same condition written out reads no result, so its value stays.
    let copied = SHOP.replace("{ bought iff", "{ gold >= 2 iff");
    assert_eq!(
        outcome(&report(&copied), "compare:buy.return.0"),
        &Outcome::Survived
    );
}

/// The alternatives of a behavior (#275) return one value, so it changes in
/// all of them at once.
#[test]
fn alternatives_share_the_mutants_of_their_result() {
    let source = "model M {
  var gold: one Nat
  init { gold = 1 }
  behavior spend() { guard { gold > 0 } update { gold = gold - 1 } }
  behavior keep() { guard { gold < 9 } }
  behavior act(up: Bool) -> left: Nat {
    when { up } includes keep()
    or when { not up } includes spend()
    return gold'
  }
  transition Left on act { left = after(gold) }
  scope Int = 0..1
}";
    assert_eq!(return_ids(source), ["return-state:act.gold"]);
    assert_eq!(
        outcome(&report(source), "return-state:act.gold"),
        &Outcome::Killed { by: "Left".into() }
    );
}

/// Where the result's name cannot stand for its value, the changed value is
/// not judged, rather than reported as one no property notices.
#[test]
fn a_result_that_cannot_be_exchanged_is_unknown() {
    let source = "model M {
  var n: one Nat
  init { n = 1 }
  behavior b() -> r: set Int { update { n = 1 } return 1..n }
  transition Sum on b { fold(x: r, acc = 0 | acc + x) = 1 }
  scope Int = 0..2
}";
    let report = report(source);
    assert_eq!(report.status, Status::Completed, "{report:?}");
    assert_eq!(
        outcome(&report, "return-drop:b"),
        &Outcome::Unknown {
            reason: "Sum: cannot put another value in place of r".into()
        }
    );
}

/// Two behaviors that change a row each, and one that includes both (#416).
const STORE: &str = "model Store {
  enum Place = Shelf | Cart | Bin | Box
  var count: Place -> one Nat
  var last: one Nat
  var seen: one Bool
  init { count = Place -> 1, last = 0, seen = false }
  behavior take(from: Place) { guard { from.count > 0 } update { count[from] = from.count - 1 } }
  behavior put(to: Place) { guard { to.count < 2 } update { count[to] = to.count + 1 } }
  behavior look() { update { seen = true } }
  behavior move(from: Place, to: Place) MOVE
  not step take, put, look
  invariant Few { all p: Place | p.count <= 2 }
  reachable Emptied { Shelf.count = 0 }
  transition Takes on move { from.after(count) < from.count }
  scope Int = 0..2
}";

/// The mutants of the update of `count` in `move`, by the id after `count`.
fn row_mutants(model: &idealis_model::Model) -> Vec<(String, idealis_model::Model)> {
    idealis_check::mutate::mutants(model)
        .into_iter()
        .filter_map(|(id, mutant)| {
            let row = id.strip_prefix("update-drop:move.count")?.to_owned();
            let checked = idealis_model::validate_checked(mutant).unwrap();
            Some((row, checked.into_model()))
        })
        .collect()
}

/// The verdict on each question, and the depth of what it found.
fn answers(model: &idealis_model::Model) -> Vec<String> {
    let checker = Selection::Named("reference".into());
    (idealis_check::questions(model).iter())
        .map(|question| {
            let report =
                idealis_check::check(model, &question.name, &checker, Budget::default()).unwrap();
            let answer = &report.answers[0];
            format!("{} {:?} {:?}", question.name, answer.verdict, answer.depth)
        })
        .collect()
}

/// #422: a row that no property looks at is a survivor of its own.
#[test]
fn each_row_that_a_step_changes_has_a_mutant() {
    let store = STORE.replace(
        "MOVE",
        "includes take(from), put(to) { guard { from != to } }",
    );
    let report = report(&store);
    let killed = |by: &str| Outcome::Killed { by: by.into() };
    let all = outcome(&report, "update-drop:move.count");
    assert_eq!(all, &killed("Emptied"));
    let taken = outcome(&report, "update-drop:move.count#0");
    assert_eq!(taken, &killed("Emptied"));
    // Nothing says that `move` puts what it takes.
    let put = outcome(&report, "update-drop:move.count#1");
    assert_eq!(put, &Outcome::Survived);
}

/// #422: the mutant is the model without the row in its source.
#[test]
fn a_row_mutant_is_the_model_without_the_row() {
    // Which values each place may have after a step from `Bin` and from
    // another place.
    let mut probes = String::new();
    for (place, value) in ["Shelf", "Cart", "Bin", "Box"]
        .iter()
        .flat_map(|place| (0..3).map(move |value| (place, value)))
    {
        for (name, from) in [("Bin", "from != Bin"), ("Other", "from = Bin")] {
            probes += &format!(
                "transition {place}{value}{name} on move {{ {place}.after(count) != {value} or {from} }}\n"
            );
        }
        if *place == "Bin" {
            probes += &format!("transition Last{value} on move {{ after(last) != {value} }}\n");
        }
    }
    let store = STORE.replace("scope Int", &format!("{probes}  scope Int"));
    let parse = |rows: &str| idealis_model::parse(&store.replace("MOVE", rows)).unwrap();
    let guard = "guard { from.count > 0, to.count < 2, from != to, Box not in from + to }";
    // The parts of each step, with the number of the row that a part is.
    const ALL: usize = usize::MAX;
    let steps: [&[(usize, &str)]; 8] = [
        // One block, and rows of included behaviors.
        &[
            (ALL, "{ GUARD update {"),
            (0, "count[from] = 0"),
            (1, "count[to] = 2"),
            (2, "count[Box] = 2"),
            (ALL, "} }"),
        ],
        &[
            (ALL, "includes look()"),
            (0, ", take(from)"),
            (1, ", put(to)"),
            (ALL, "{ GUARD }"),
        ],
        &[
            (ALL, "includes look()"),
            (0, ", take(from)"),
            (ALL, "{ GUARD update {"),
            (1, "count[to] = 2"),
            (2, "count[Box] = from.count"),
            (ALL, "} }"),
        ],
        // Another assignment reads the rows that are left.
        &[
            (ALL, "includes put(Box)"),
            (1, ", take(from)"),
            (ALL, "{ GUARD update {"),
            (2, "count[to] = 2"),
            (ALL, "last = to.(count') } }"),
        ],
        // The block of a conditional, alone and beside other rows. The rows
        // of two arms with one number do not change in the same step.
        &[
            (ALL, "{ GUARD update { if { from = Bin } then { last = 1"),
            (0, "count[from] = 0"),
            (1, "count[to] = 2"),
            (ALL, "} } }"),
        ],
        &[
            (ALL, "{ GUARD update { if { from = Bin } then {"),
            (0, "count[from] = 0"),
            (1, "count[to] = 2"),
            (ALL, "} else {"),
            (0, "count[to] = 2"),
            (1, "count[from] = 0"),
            (2, "count[Box] = 2"),
            (ALL, "} } }"),
        ],
        &[
            (ALL, "{ GUARD update {"),
            (0, "count[from] = 0"),
            (ALL, "if { from = Bin } then { last = 1"),
            (1, "count[to] = 2"),
            (ALL, "} else {"),
            (1, "count[Box] = 2"),
            (ALL, "} } }"),
        ],
        &[
            (ALL, "{ GUARD update {"),
            (0, "count[Box] = 0"),
            (ALL, "match from { Shelf => {"),
            (1, "count[to] = 2"),
            (2, "count[Shelf] = 0"),
            (ALL, "} Cart => {"),
            (1, "count[to] = 2"),
            (ALL, "} Bin | Box => { } } } }"),
        ],
    ];
    for step in steps {
        // The step without the rows of one number.
        let without = |number: Option<usize>| {
            let parts = step.iter().filter(|(row, _)| Some(*row) != number);
            let parts: Vec<&str> = parts.map(|(_, part)| *part).collect();
            parts.join(" ").replace("GUARD", guard)
        };
        let model = parse(&without(None));
        let mutants = row_mutants(&model);
        let written = answers(&model);
        for row in (0..3).filter(|row| step.iter().any(|(other, _)| other == row)) {
            let id = format!("#{row}");
            let mutant = (mutants.iter())
                .find(|(other, _)| *other == id)
                .unwrap_or_else(|| panic!("no {id} in {step:?}"));
            // An included behavior that is gone has no guard either, so the
            // guards of the step stay in it.
            let expected = answers(&parse(&without(Some(row))));
            assert_eq!(answers(&mutant.1), expected, "{id} of {step:?}");
            assert_ne!(written, expected, "{id} of {step:?} is not seen");
        }
        // The mutants are the same for the IR.
        let ir = serde_json::to_string(&idealis_check::ir::to_ir(&model).unwrap()).unwrap();
        let (back, _) = idealis_check::ir::parse(&ir).unwrap();
        let ids = |mutants: Vec<(String, idealis_model::Model)>| -> Vec<String> {
            mutants.into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(ids(row_mutants(&back)), ids(mutants), "{step:?}");
    }
}

/// #422: one row is the whole update, and another form is no row.
#[test]
fn an_update_of_one_row_has_one_mutant() {
    for update in [
        "count[from] = 0",
        "if { from = Bin } then { count[from] = 0 } else { count[to] = 0 }",
        "count = Place -> 0",
        "count = count ++ from -> 0 ++ to -> 1",
        "count = withoutKeys(count, from + to) + from -> 1",
    ] {
        let guard = "guard { from.count > 0, to.count < 2, from != to }";
        let store = STORE.replace("MOVE", &format!("{{ {guard} update {{ {update} }} }}"));
        let mutants = row_mutants(&idealis_model::parse(&store).unwrap());
        assert_eq!(mutants.len(), 1, "{update}: {}", mutants[1].0);
        assert_eq!(mutants[0].0, "");
    }
    // The form that rows are read as, written by hand.
    let by_hand = STORE.replace(
        "MOVE",
        "{ guard { from != to } update { count = withoutKeys(count, from + to) + from -> 1 + to -> 0 } }",
    );
    let mutants = row_mutants(&idealis_model::parse(&by_hand).unwrap());
    let ids: Vec<&str> = mutants.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["", "#0", "#1"]);
}
