//! Every exhaustive checker answers a model with a table of more than 64
//! pairs, or of more numbers than one word holds (#455), and follows it as a
//! relation (#458).
use serde_json::Value;

fn answers(name: &str, source: &str) -> Vec<Value> {
    let directory = std::env::temp_dir().join(format!("wide-tables-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.ideal"));
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", "all"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    std::fs::remove_file(path).unwrap();
    report.as_array().unwrap().clone()
}

fn agree(name: &str, source: &str, expected: &[(&str, &str, Option<u64>)]) {
    let report = answers(name, source);
    for &(question, verdict, depth) in expected {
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

#[test]
fn every_checker_puts_pieces_on_a_board() {
    agree(
        "board",
        "model Board {
  enum Piece = P1 | P2 | P3 | P4 | P5 | P6 | P7 | P8
  enum Cell = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  var at: Piece -> lone Cell
  init { no at }
  behavior put(p: Piece, c: Cell) { guard { no p.at, no at.c, #at < 2 } update { at[p] = c } }
  behavior move(p: Piece) { guard { p.at = C1, no at.C9 } update { at[p] = C9 } }
  invariant Apart { all c: Cell | lone at.c }
  invariant Corner { no at.C9 or no at.C1 }
  reachable Last { P8.at = C9, P1.at = C8 }
}\n",
        &[
            ("Apart", "holds", None),
            ("Corner", "violated", Some(2)),
            ("Last", "reachable", Some(2)),
        ],
    );
}

#[test]
fn every_checker_lowers_the_prices_of_a_shop() {
    agree(
        "shop",
        "model Shop {
  entity Slot = 1..12
  var price: Slot -> one Nat
  var sales: one Nat
  init { all s: Slot | s.price = 100, sales = 0 }
  behavior sale(s: Slot) { guard { s.price >= 50, sales < 3 } update { price[s] = s.price / 2, sales = sales + 1 } }
  invariant Fair { all s: Slot | s.price >= 25 }
  invariant Dear { sum(s: Slot | s.price) > 1050 }
  reachable Ends { 1.price = 50, 12.price = 25 }
  scope Int = 0..100
}\n",
        &[
            ("Fair", "holds", None),
            ("Dear", "violated", Some(3)),
            ("Ends", "reachable", Some(3)),
        ],
    );
}

#[test]
fn every_checker_follows_a_tree() {
    agree(
        "tree",
        "model Tree {
  enum Node = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  var parent: Node -> lone Node
  init { no parent }
  behavior hang(child: Node, under: Node) {
    guard { child != under, no child.parent, child not in under.closure(parent), #parent < 2 }
    update { parent[child] = under }
  }
  invariant NoCycle { all n: Node | n not in n.closure(parent) }
  invariant Flat { no parent.parent }
  invariant Short { #closure(parent) < 3 }
  reachable Deep { some C1.parent.parent, C3 in reachableFrom(C1, parent) }
}\n",
        &[
            ("NoCycle", "holds", None),
            ("Flat", "violated", Some(2)),
            ("Short", "violated", Some(2)),
            ("Deep", "reachable", Some(2)),
        ],
    );
}

#[test]
fn every_checker_fights_with_records_of_two_integers() {
    agree(
        "party",
        "model Party {
  enum Unit = Knight | Mage | Archer | Healer | Bard | Thief
  data Stats = { hp: Nat, attack: Nat }
  var stats: Unit -> one Stats
  init { all u: Unit | u.stats = Stats { hp: 40, attack: 15 } }
  behavior hit(by: Unit, to: Unit) {
    guard { by in {Knight, Thief}, to in {Mage, Bard}, to.stats.hp > 0 }
    update { stats[to] = to.stats with { hp: max({0, to.stats.hp - by.stats.attack}) } }
  }
  invariant Same { all u: Unit | u.stats.attack = 15 }
  reachable Down { Bard.stats.hp = 0 }
  scope Int = 0..40
}\n",
        &[("Same", "holds", None), ("Down", "reachable", Some(3))],
    );
}

/// Relations of sets: two that exceed 64 pairs together, and one alone.
#[test]
fn every_checker_plays_with_hands_and_roads() {
    agree(
        "table",
        "model Table {
  enum Player = Ann | Ben | Cat
  enum Pile = Blue | Green | Red
  entity Card = 1..12
  var hand: Player -> set Card
  var pile: Pile -> set Card
  init { no hand, no pile }
  behavior draw(p: Player, c: Card) {
    guard { no hand.c, no pile.c, #hand < 1, #pile < 2 }
    update { hand = union(hand, {p -> c}) }
  }
  behavior play(p: Player, to: Pile, c: Card) {
    guard { c in p.hand }
    update { hand = difference(hand, {p -> c}), pile = union(pile, {to -> c}) }
  }
  invariant Once { all c: Card | lone hand.c and (no hand.c or no pile.c) }
  invariant Small { all c: Red.pile | c < 12 }
  reachable Two { #Red.pile = 2 }
  scope Int = 0..12
}\n",
        &[
            ("Once", "holds", None),
            ("Small", "violated", Some(2)),
            ("Two", "reachable", Some(4)),
        ],
    );
    agree(
        "roads",
        "model Roads {
  enum City = C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 | C9
  var road: City -> set City
  init { no road }
  behavior build(a: City, b: City) {
    guard { a != b, b not in a.road, #road < 2 }
    update { road = union(road, {a -> b}) }
  }
  invariant NoLoop { all c: City | c not in c.road }
  invariant Short { no road.road }
  reachable Hub { #C1.road = 2 }
}\n",
        &[
            ("NoLoop", "holds", None),
            ("Short", "violated", Some(2)),
            ("Hub", "reachable", Some(2)),
        ],
    );
}
