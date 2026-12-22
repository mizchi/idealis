//! `ordered enum` in every checker, against a model that numbers the members
//! by hand (#388).
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ordered-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
}

/// The verdict and depth of each question, or why the checker has none.
fn answers(path: &Path, checker: &str) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", checker])
        .output()
        .unwrap();
    let Ok(report) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return vec![String::from_utf8_lossy(&output.stderr).trim().to_owned()];
    };
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let answer = &entry["answers"][0];
            format!(
                "{} {} {}",
                entry["question"].as_str().unwrap(),
                answer["verdict"].as_str().unwrap(),
                answer["depth"]
            )
        })
        .collect()
}

#[test]
fn every_checker_agrees_on_promotions() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ordered-enum/promotion.ideal");
    for checker in CHECKERS {
        assert_eq!(
            answers(&path, checker),
            [
                "SentIsAble holds null",
                "NeededIsHeld holds null",
                "SomeoneLeads holds null",
                "AllBelowGold violated 3",
                "GoldNeeded reachable 5",
                "Apart reachable 3",
                "RanksRise holds null",
                "Declarations holds null",
            ],
            "{checker}"
        );
    }
}

/// One model with the order written by `ordered` or by a numbering.
fn climb(ordered: bool) -> String {
    let compare = |left: &str, operator: &str, right: &str| {
        if ordered {
            format!("{left} {operator} {right}")
        } else {
            format!("({left}).level {operator} ({right}).level")
        }
    };
    let (word, numbers) = if ordered {
        ("ordered enum", "")
    } else {
        (
            "enum",
            "rel level: Rank -> one Nat fact { level = Low -> 0 + Mid -> 1 + High -> 2 }",
        )
    };
    let extreme = |name: &str, set: &str, beats: &str| {
        if ordered {
            format!("{name}({set})")
        } else {
            format!("choose(r: {set} | no (select(q: {set} | q.level {beats} r.level)))")
        }
    };
    format!(
        "{word} Rank = Low | Mid | High
model Climb {{
  {numbers}
  var here: one Rank
  var seen: set Rank
  init {{ here = Mid, seen = Mid }}
  behavior go(next: Rank) {{
    guard {{ {} }}
    update {{ here = next, seen = union(seen, next) }}
  }}
  behavior fall() {{ guard {{ {} }} update {{ here = {} }} }}
  invariant InRange {{ {}, {} }}
  invariant NeverFalls {{ {} }}
  reachable Wide {{ {} = Low, {} = High }}
  scope Int = 0..2
}}
",
        compare("next", ">", "here"),
        compare("here", ">=", "High"),
        extreme("min", "seen + Low", "<"),
        compare("here", "<=", "High"),
        compare("Low", "<=", "here"),
        compare("here", ">=", "Mid"),
        extreme("min", "seen + here", "<"),
        extreme("max", "seen + here", ">"),
    )
}

#[test]
fn the_order_is_the_one_a_numbering_gives() {
    let numbered = write("numbered", &climb(false));
    let ordered = write("ordered", &climb(true));
    let expected = answers(&numbered, "reference");
    assert_eq!(
        expected,
        [
            "InRange holds null",
            "NeverFalls violated 2",
            "Wide reachable 2",
            "Declarations holds null",
        ]
    );
    for checker in CHECKERS {
        assert_eq!(answers(&ordered, checker), expected, "{checker}");
    }
    std::fs::remove_file(numbered).unwrap();
    std::fs::remove_file(ordered).unwrap();
}

#[test]
fn an_ordered_enum_is_exported_and_kept_by_the_ir() {
    let directory = std::env::temp_dir().join(format!("ordered-project-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("types.ideal"),
        "export ordered enum Rank = Low | High\n",
    )
    .unwrap();
    let model = directory.join("model.ideal");
    std::fs::write(
        &model,
        "import { Rank } from \"./types.ideal\"
model Import {
  var rank: one Rank
  init { rank = Low }
  behavior rise(next: Rank) { guard { next > rank } update { rank = next } }
  invariant Below { rank < High }
}
",
    )
    .unwrap();
    let expected = ["Below violated 1", "Declarations holds null"];
    assert_eq!(answers(&model, "reference"), expected);
    let ir = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["generate", model.to_str().unwrap(), "ir"])
        .output()
        .unwrap();
    assert!(ir.status.success());
    let lowered = directory.join("model.json");
    std::fs::write(&lowered, ir.stdout).unwrap();
    assert_eq!(answers(&lowered, "explicit"), expected);
    std::fs::remove_dir_all(directory).unwrap();
}
