//! A `derive` read on a relation as it would be after a step, and a `let`
//! that keeps the multiplicity of the relation it names (#387). Each model
//! is compared with one that writes the changed rows out as conditions.
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("what-if-{name}-{}.ideal", std::process::id()));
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
fn a_rule_is_read_on_the_counts_as_they_would_be() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/what-if/shop.ideal");
    for checker in CHECKERS {
        assert_eq!(
            answers(&path, checker),
            [
                "Capped holds null",
                "TotalIsTheScore holds null",
                "Full reachable 2",
                "TwoSwords reachable 2",
                "ThreeSwords unreachable null",
                "ABowCostsOne holds null",
                "Declarations holds null",
            ],
            "{checker}"
        );
    }
}

fn model(read: &str, update: &str) -> String {
    format!(
        "model Counts {{
  enum Kind = Sword | Bow
  var owned: Kind -> one Nat
  var spare: Kind -> lone Nat
  var seen: one Nat
  init {{ owned = Kind -> 1, no spare, seen = 0 }}
  derive read(items: Kind -> one Int, k: Kind) = k.items + 5 * Sword.items
  derive any(items: Kind -> lone Int, k: Kind) = if {{ some k.items }} then k.items else 7
  behavior step(kind: Kind, other: Kind) {{
    guard {{ seen < 3, kind.owned < 2 }}
    update {{ {update} seen = {read} }}
  }}
  behavior keep(kind: Kind) {{ update {{ spare = spare ++ kind -> kind.owned }} }}
  invariant Small {{ seen < 11 }}
  invariant Owned {{ all k: Kind | k.owned <= 2 }}
  scope Int = 0..25
}}\n"
    )
}

/// Every checker gives the model the answers of the one written by hand.
fn same(name: &str, (read, update): (&str, &str), (by_hand, updated): (&str, &str)) {
    let built = write(name, &model(read, update));
    let expanded = write(&format!("{name}-by-hand"), &model(by_hand, updated));
    let expected = answers(&expanded, "reference");
    assert_eq!(expected.len(), 3, "{name}: {expected:?}");
    for checker in CHECKERS {
        assert_eq!(answers(&built, checker), expected, "{name}: {checker}");
    }
    std::fs::remove_file(built).unwrap();
    std::fs::remove_file(expanded).unwrap();
}

#[test]
fn each_form_of_a_changed_relation_reads_as_written_by_hand() {
    let added = "(if { other = kind } then kind.owned + 1 else other.owned)
      + 5 * (if { Sword = kind } then kind.owned + 1 else Sword.owned)";
    for (name, relation) in [
        ("override", "owned ++ kind -> (kind.owned + 1)"),
        (
            "replaced",
            "withoutKeys(owned, kind) + kind -> (kind.owned + 1)",
        ),
        (
            "map",
            "map(k: Kind | if { k = kind } then k.owned + 1 else k.owned)",
        ),
        (
            "chosen",
            "if { kind = Bow } then owned ++ Bow -> (Bow.owned + 1) else owned ++ Sword -> (Sword.owned + 1)",
        ),
    ] {
        same(name, (&format!("read({relation}, other)"), ""), (added, ""));
        same(
            &format!("{name}-let"),
            (
                "other.next + 5 * Sword.next",
                &format!("let next = {relation}"),
            ),
            (added, ""),
        );
        same(
            &format!("{name}-stored"),
            ("0", &format!("owned = {relation}")),
            ("0", "owned[kind] = kind.owned + 1"),
        );
    }
}

#[test]
fn a_row_that_may_be_missing_is_read_as_missing() {
    for (name, relation, by_hand) in [
        (
            "removed",
            "withoutKeys(owned, kind)",
            "if { other = kind } then 7 else other.owned",
        ),
        (
            "some-keys",
            "Sword -> kind.owned",
            "if { other = Sword } then kind.owned else 7",
        ),
        (
            "lone",
            "spare ++ Bow -> 2",
            "if { other = Bow } then 2 else (if { some other.spare } then other.spare else 7)",
        ),
    ] {
        same(
            name,
            (&format!("any({relation}, other)"), ""),
            (by_hand, ""),
        );
    }
}

/// Only the last value of a row is stored, so one it replaces may leave
/// the scope.
#[test]
fn a_row_that_is_overridden_is_not_stored() {
    same(
        "overridden",
        (
            "0",
            "owned = (owned ++ kind -> (kind.owned + 30)) ++ kind -> 2",
        ),
        ("0", "owned[kind] = 2"),
    );
}
