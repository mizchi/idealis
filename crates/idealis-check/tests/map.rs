// `map(k: K | e)` (#318): the relation with a row `k -> v` for every key
// `k` of `K` and every value `v` of `e`. Each model is checked against the
// same model with the map expanded by hand; every checker must give the
// same verdicts.
use std::path::PathBuf;
use std::process::Command;

/// A board whose `finish` takes a task off every worker. `map` writes the
/// new relation case by case; the expansion writes the same rows with the
/// operators the language already has. `counts` adds an invariant over an
/// integer-valued relation; rprob declines the expanded one.
fn board(expand: bool, with_counts: bool) -> String {
    let (finish, counts, mine) = if expand {
        (
            "assigned - Worker -> t",
            "W1 -> #W1.assigned + W2 -> #W2.assigned",
            "W1 -> W1.assigned",
        )
    } else {
        (
            "map(w: Worker | w.assigned - t)",
            "map(v: Worker | #v.assigned)",
            "map(w: W1 | w.assigned)",
        )
    };
    let counts = if with_counts {
        format!("  invariant Counts {{ all w: Worker | w.({counts}) = #w.assigned }}\n")
    } else {
        String::new()
    };
    format!(
        "model Board {{
  enum Worker = W1 | W2
  enum Task = T1 | T2
  var assigned: Worker -> set Task
  var done: set Task
  init {{ no assigned, no done }}
  behavior assign(w: Worker, t: Task) {{
    guard {{ t not in done }}
    update {{ assigned[w] = w.assigned + t }}
  }}
  behavior finish(t: Task) {{
    guard {{ t not in done }}
    update {{
      done = done + t
      assigned = {finish}
    }}
  }}
  invariant NoDoneAssigned {{ no assigned.done }}
{counts}  invariant OnlyMine {{ {mine} = W1 -> W1.assigned }}
  transition FinishKeepsOthers on finish {{
    all w: Worker | after(w.assigned) = before(w.assigned) - t
  }}
  reachable BothOnW1 {{ #W1.assigned = 2 }}
  reachable SharedTask {{ some W1.assigned & W2.assigned }}
  reachable AllDone expect unreachable {{ done = Task, some assigned }}
  scope Int = 0..2, steps = 4
}}
"
    )
}

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("map-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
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

/// `(question, checker, verdict or "unsupported: reason")`, sorted.
fn verdicts(stdout: &str) -> Vec<(String, String, String)> {
    let report: serde_json::Value =
        serde_json::from_str(stdout).unwrap_or_else(|error| panic!("{error}: {stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
            ));
        }
        for answer in entry["unsupported"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                format!("unsupported: {}", answer["reason"].as_str().unwrap()),
            ));
        }
    }
    out.sort();
    out
}

fn check_all(name: &str, source: &str) -> Vec<(String, String, String)> {
    let path = write(name, source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{name}: {stderr}\n{stdout}");
    verdicts(&stdout)
}

fn verdict(all: &[(String, String, String)], question: &str, checker: &str) -> String {
    all.iter()
        .find(|(q, c, _)| q == question && c == checker)
        .map(|(_, _, v)| v.clone())
        .unwrap_or_else(|| panic!("no {checker} answer for {question}: {all:?}"))
}

#[test]
fn map_matches_the_hand_expanded_board() {
    let mapped = check_all("board", &board(false, false));
    let expanded = check_all("board-expanded", &board(true, false));
    for checker in ["reference", "explicit", "rprob"] {
        for (question, expected) in [
            ("NoDoneAssigned", "holds"),
            ("OnlyMine", "holds"),
            ("FinishKeepsOthers", "holds"),
            ("BothOnW1", "reachable"),
            ("SharedTask", "reachable"),
            ("AllDone", "unreachable"),
        ] {
            assert_eq!(
                verdict(&mapped, question, checker),
                expected,
                "{checker} {question}: {mapped:?}"
            );
            assert_eq!(
                verdict(&expanded, question, checker),
                expected,
                "{checker} {question} (expanded): {expanded:?}"
            );
        }
    }
    // Every checker that answers the expanded board answers `map` the same
    // way, or declines it with a reason instead of passing it.
    for (question, checker, expected) in &expanded {
        if expected.starts_with("unsupported") {
            continue;
        }
        let got = verdict(&mapped, question, checker);
        assert!(
            got == *expected || got.starts_with("unsupported: "),
            "{checker} {question}: {got} != {expected}"
        );
    }
}

/// A map to integers counts each worker's tasks. rprob reads the row of
/// one key from `map` (#387), and declines the union of the expansion.
#[test]
fn a_map_to_integers_matches_the_hand_expanded_counts() {
    let mapped = check_all("counts", &board(false, true));
    let expanded = check_all("counts-expanded", &board(true, true));
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&mapped, "Counts", checker), "holds", "{mapped:?}");
        assert_eq!(
            verdict(&expanded, "Counts", checker),
            "holds",
            "{expanded:?}"
        );
    }
    let reason = verdict(&expanded, "Counts", "rprob");
    assert!(reason.starts_with("unsupported: "), "{reason}");
    assert_eq!(verdict(&mapped, "Counts", "rprob"), "holds", "{mapped:?}");
}

/// A key whose value is empty gets no row, and keys outside the domain
/// get none either, so `map` over a subset is not the whole relation.
#[test]
fn an_empty_value_and_a_key_outside_the_domain_give_no_row() {
    let source = "model Rows {
  enum Key = A | B | C
  var held: set Key
  init { no held }
  behavior take(k: Key) { guard { k not in held } update { held = held + k } }
  invariant EmptyValuesGiveNoRow { keys(map(k: Key | k & held)) = held }
  invariant OutsideTheDomain { no (B + C) & keys(map(k: A | k & held)) }
  invariant Pairs { map(k: held | k) = map(k: Key | k & held) }
  reachable SomeRow { some map(k: Key | k & held) }
  reachable NoRow { no map(k: Key | k & held) }
  scope steps = 3
}
";
    let all = check_all("rows", source);
    for checker in ["reference", "explicit", "rprob"] {
        for (question, expected) in [
            ("EmptyValuesGiveNoRow", "holds"),
            ("OutsideTheDomain", "holds"),
            ("Pairs", "holds"),
            ("SomeRow", "reachable"),
            ("NoRow", "reachable"),
        ] {
            assert_eq!(
                verdict(&all, question, checker),
                expected,
                "{checker} {question}: {all:?}"
            );
        }
    }
}

#[test]
fn map_survives_the_ir_with_the_same_verdicts() {
    let path = write("ir", &board(false, false));
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(ir.contains("\"map\""), "{ir}");
    let json = path.with_extension("json");
    std::fs::write(&json, &ir).unwrap();
    let from_source = verdicts(&run(&[path.to_str().unwrap()]).1);
    let (_, stdout, stderr) = run(&[json.to_str().unwrap()]);
    assert!(!stdout.is_empty(), "{stderr}");
    assert_eq!(from_source, verdicts(&stdout));
    // The IR read back and written again is the same IR.
    let (model, _) = idealis_check::ir::parse(&ir).unwrap();
    let again = idealis_check::ir::to_ir(&model).unwrap();
    assert_eq!(
        serde_json::to_value(again).unwrap(),
        serde_json::from_str::<serde_json::Value>(&ir).unwrap()
    );
}
