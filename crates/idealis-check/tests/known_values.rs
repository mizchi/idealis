//! A value that a guard before it shows to be there (#412): wherever the
//! condition stands, the steps are those of a behavior that writes it in
//! its own `guard`.
use serde_json::Value;
use std::collections::BTreeMap;
use std::process::Command;

const HEAD: &str = "enum Item = Bow | Sword
  var held: lone Item
  var spare: lone Item
  var gold: one Nat
  init { held = Bow, spare = Sword, gold = 0 }
  behavior swap() { update { held = spare, spare = held } }
  behavior lose() { guard { gold > 0 } update { held = none } }";

/// The conditions of `sell` in its includes and alternatives.
const SPREAD: &str = "behavior has() { guard { some held } }
  behavior earn() { update { gold = 1 } }
  behavior clear() { update { gold = 0 } }
  behavior sell() -> sold: Item {
    guard { gold < 2 }
    when { gold = 0, some held } includes earn()
    or when { gold = 1 } includes has(), clear()
    update { spare = held, held = none }
    return held
  }
  transition Kept on sell { sold = after(spare) }
  transition First on sell { sold = Bow }";

/// One behavior for each alternative, with every condition in its guard.
const WRITTEN: &str = "behavior sell_earn() -> sold: Item {
    guard { gold < 2, gold = 0, some held }
    update { gold = 1, spare = held, held = none }
    return held
  }
  behavior sell_has_clear() -> sold: Item {
    guard { gold < 2, gold = 1, some held }
    update { gold = 0, spare = held, held = none }
    return held
  }
  transition Kept on sell_earn { sold = after(spare) }
  transition Kept2 on sell_has_clear { sold = after(spare) }
  transition First on sell_earn { sold = Bow }
  transition First2 on sell_has_clear { sold = Bow }";

const TAIL: &str = "invariant Either { some held or some spare }
  reachable Poor { no held, gold = 0 }
  scope Int = 0..2";

fn text(config: &str, steps: &str) -> String {
    format!("model M {{\n  {HEAD}\n  {steps}\n  {config}\n  {TAIL}\n}}\n")
}

fn run(file: &str, text: &str, more: &[&str]) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("idealis-known-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_idealis-check"));
    match more {
        ["generate", target] => command.arg("generate").arg(&path).arg(target),
        _ => command.arg(&path).args(["--checker", "all"]).args(more),
    };
    let output = command.output().unwrap();
    std::fs::remove_file(&path).unwrap();
    output
}

/// The verdict and depth of each question under each checker. SAT finds any
/// path within its bound, not the shortest.
type Answers = BTreeMap<(String, String), (String, Option<u64>)>;

fn answers(file: &str, text: &str, more: &[&str]) -> Answers {
    let output = run(file, text, more);
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{file}: {}", String::from_utf8_lossy(&output.stderr)));
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    (report.as_array().unwrap().iter())
        .flat_map(|entry| {
            let question = text(&entry["question"]);
            let answers = entry["answers"].as_array().unwrap().iter();
            answers.map(move |answer| {
                let key = (question.clone(), text(&answer["checker"]));
                let depth = answer["depth"].as_u64().filter(|_| key.1 != "sat");
                (key, (text(&answer["verdict"]), depth))
            })
        })
        .collect()
}

#[test]
fn every_checker_reads_the_conditions_as_one_guard() {
    let spread = answers("spread.ideal", &text("", SPREAD), &[]);
    let written = answers("written.ideal", &text("", WRITTEN), &[]);
    for checker in ["reference", "explicit", "sat", "rprob"] {
        let one = |answers: &Answers, question: &str| {
            answers[&(question.to_owned(), checker.to_owned())].clone()
        };
        for question in ["Either", "Poor", "Declarations"] {
            let expected = one(&written, question);
            assert_eq!(one(&spread, question), expected, "{checker} {question}");
        }
        for question in ["Kept", "First"] {
            let parts = [question.to_owned(), format!("{question}2")];
            let parts = parts.map(|name| one(&written, &name));
            let violated = parts.iter().filter(|part| part.0 == "violated");
            let expected = violated.min_by_key(|part| part.1).unwrap_or(&parts[0]);
            assert_eq!(one(&spread, question), *expected, "{checker} {question}");
        }
        assert_eq!(one(&spread, "Kept").0, "holds", "{checker}");
        assert_eq!(one(&spread, "First").0, "violated", "{checker}");
    }
    // A config and the IR check the expanded model again.
    let config = text("config small { }", SPREAD);
    let configured = answers("config.ideal", &config, &["--config", "small"]);
    assert_eq!(configured, spread);
    let ir = run("ir.ideal", &text("", SPREAD), &["generate", "ir"]).stdout;
    let read = answers("model.json", &String::from_utf8(ir).unwrap(), &[]);
    assert_eq!(read, spread);
}

/// The guard of a component's behavior shows its state to the root.
#[test]
fn a_guard_of_a_component_shows_its_value() {
    let dir = std::env::temp_dir().join(format!("idealis-known-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shop = |guard: &str| {
        format!(
            "export enum Item = Bow | Sword
export model Shop {{
  var held: lone Item
  init {{ held = Bow }}
  export behavior sell() {{ {guard} update {{ held = none }} }}
}}"
        )
    };
    let root = "model Root {
  import { Shop, Item } from \"./shop.ideal\"
  instance east = Shop
  var last: lone Item
  init { no last }
  behavior sell() includes east.sell() -> sold: Item {
    update { last = east.held }
    return east.held
  }
  transition Kept on sell { sold = after(last) }
}";
    std::fs::write(dir.join("root.ideal"), root).unwrap();
    let check = |guard: &str| {
        std::fs::write(dir.join("shop.ideal"), shop(guard)).unwrap();
        Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg(dir.join("root.ideal"))
            .args(["--checker", "all"])
            .output()
            .unwrap()
    };
    let shown = check("guard { some held }");
    let stderr = String::from_utf8_lossy(&shown.stderr);
    let report: Value =
        serde_json::from_slice(&shown.stdout).unwrap_or_else(|_| panic!("{stderr}"));
    let kept = (report.as_array().unwrap().iter()).find(|entry| entry["question"] == "Kept");
    let kept = kept.unwrap()["answers"].as_array().unwrap();
    assert!(!kept.is_empty() && kept.iter().all(|answer| answer["verdict"] == "holds"));
    let hidden = check("");
    let stderr = String::from_utf8_lossy(&hidden.stderr);
    assert!(stderr.contains("needs one value"), "{stderr}");
    std::fs::remove_dir_all(&dir).unwrap();
}
