//! Every exhaustive checker answers a model with a set of more than 20
//! elements, when `init` gives the set its first value (#453).
use serde_json::Value;

fn answers(name: &str, source: &str) -> Vec<Value> {
    let directory = std::env::temp_dir().join(format!("large-sets-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.ideal"));
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", "all"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    std::fs::remove_dir_all(directory).unwrap();
    report.as_array().unwrap().clone()
}

#[test]
fn every_checker_draws_a_hand_from_a_deck() {
    let report = answers(
        "draft",
        "model Draft {
  entity Card = 1..24
  enum Player = Ann | Ben
  var hand: set Card
  var played: Player -> set Card
  init { no hand, all p: Player | p.played = {} }
  behavior draw(c: Card) { guard { c not in hand, #hand < 2, no played } update { hand = union(hand, {c}) } }
  behavior play(p: Player, c: Card) { guard { c in hand, c > 22 } update { hand = difference(hand, {c}), played = union(played, {p -> c}) } }
  invariant Small { #hand <= 2 }
  invariant Once { all c: Card | lone played.c }
  reachable Both { played = {Ann -> 24, Ben -> 23} }
  scope Int = 0..24
}\n",
    );
    for (question, verdict, depth) in [
        ("Small", "holds", None),
        ("Once", "holds", None),
        ("Both", "reachable", Some(4)),
    ] {
        let asked = (report.iter()).find(|entry| entry["question"] == question);
        let found = asked.unwrap()["answers"].as_array().unwrap();
        for checker in ["reference", "explicit", "rprob"] {
            let answer = found.iter().find(|answer| answer["checker"] == checker);
            let answer = answer.unwrap_or_else(|| panic!("{checker} has no answer to {question}"));
            assert_eq!(answer["verdict"], verdict, "{checker}, {question}");
            assert_eq!(answer["depth"].as_u64(), depth, "{checker}, {question}");
        }
    }
}
