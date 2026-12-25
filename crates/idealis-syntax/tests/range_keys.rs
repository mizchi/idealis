//! A key written as a number outside its range sort is a type error (#433):
//! `4.held` with `entity Slot = 1..3` would read a row that is never there.

const BASE: &str = "model Shelf {
  SLOT
  entity Edge = -1..1
  enum Item = Tea | Rice
  data Cell = { x: Slot, y: Slot }
  data Pin = { at: Cell, item: Item }
  data Spot = { n: Int, on: Slot }
  rel price: Slot -> one Nat
  var held: Slot -> one Item
  var spare: Slot -> lone Item
  var kinds: Slot -> set Item
  var on: Slot -> one Bool
  var r: Slot -> one Nat
  var near: Slot -> set Slot
  var edge: Edge -> one Item
  var board: Cell -> one Item
  var pins: Pin -> lone Item
  var spots: Spot -> lone Item
  var n: one Nat
  init {
    held = Slot -> Tea, no spare, no kinds, on = Slot -> false, r = Slot -> 0, no near
    edge = Edge -> Tea, board = Cell -> Tea, no pins, no spots, n = 0
  }
  REST
  scope Int = -4..4
}\n";

fn parse_with(slot: &str, rest: &str) -> Result<(), String> {
    let source = BASE.replace("SLOT", slot).replace("REST", rest);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => Ok(()),
        Err(diagnostic) => Err(diagnostic.error.message),
    }
}

fn parse(rest: &str) -> Result<(), String> {
    parse_with("entity Slot = 1..3", rest)
}

fn refused(rest: &str, expected: &str) {
    let message = parse(rest).expect_err(rest);
    assert!(message.contains(expected), "{rest}: {message}");
}

fn accepted(rest: &str) {
    if let Err(message) = parse(rest) {
        panic!("{rest}: {message}");
    }
}

#[test]
fn a_read_by_a_number_outside_the_range_is_refused() {
    let four = "4 is outside entity Slot = 1..3, so no row has this key";
    for (formula, expected) in [
        ("4.held != Tea", four),
        ("Tea != 4.held", four),
        ("(4).held != Tea", four),
        ("4.held = none", four),
        ("no 4.spare", four),
        ("some 4.spare or true", four),
        ("#4.kinds = 0", four),
        ("4.on", four),
        ("not 4.on", four),
        ("4.near.held != Tea", four),
        ("no 4.(held + spare)", four),
        ("4.closure(near) = none", four),
        ("4.price = 2", four),
        // It is not only the presence that needs a check.
        ("4.r != 0", four),
        ("some 4.r implies 4.r = 0", four),
        ("all s: Slot | s.held = 4.held", four),
        ("0.held != Tea", "0 is outside entity Slot = 1..3"),
        ("(-1).held != Tea", "-1 is outside entity Slot = 1..3"),
        ("2.edge != Tea", "2 is outside entity Edge = -1..1"),
        ("(-2).edge != Tea", "-2 is outside entity Edge = -1..1"),
    ] {
        refused(&format!("invariant I {{ {formula} }}"), expected);
    }
}

#[test]
fn each_number_of_a_set_of_keys_is_looked_at() {
    for (formula, number) in [
        ("{1, 4}.held = {Tea}", 4),
        ("{0, 1}.held = {Tea}", 0),
        ("{4}.held = {Tea}", 4),
        ("(1..4).held = {Tea}", 4),
        ("(0..2).held = {Tea}", 0),
        ("((1..2) + 5).held = {Tea}", 5),
        ("withoutKeys(held, 4) = held", 4),
        ("withoutKeys(held, {1, 4}) = held", 4),
    ] {
        refused(
            &format!("invariant I {{ {formula} }}"),
            &format!("{number} is outside entity Slot = 1..3"),
        );
    }
    for formula in [
        "{1, 3}.held = {Tea}",
        "(1..3).held = {Tea}",
        "no withoutKeys(held, {1, 2, 3})",
        // No integer lies between these ends.
        "no (4..1).held",
    ] {
        accepted(&format!("invariant I {{ {formula} }}"));
    }
}

#[test]
fn a_record_key_names_the_field_with_the_number() {
    for (formula, expected) in [
        (
            "Cell { x: 4, y: 1 }.board != Tea",
            "x: 4 is outside entity Slot = 1..3",
        ),
        (
            "Cell { x: 1, y: 0 }.board != Tea",
            "y: 0 is outside entity Slot = 1..3",
        ),
        (
            "{Cell { x: 1, y: 1 }, Cell { x: 1, y: 5 }}.board = {Tea}",
            "y: 5 is outside entity Slot = 1..3",
        ),
        (
            "no Pin { at: Cell { x: 1, y: 9 }, item: Tea }.pins",
            "y: 9 is outside entity Slot = 1..3",
        ),
        (
            "no Spot { n: 9, on: 4 }.spots",
            "on: 4 is outside entity Slot = 1..3",
        ),
    ] {
        refused(&format!("invariant I {{ {formula} }}"), expected);
    }
    for formula in [
        "Cell { x: 1, y: 3 }.board = Tea",
        // `n` is any integer.
        "no Spot { n: 9, on: 1 }.spots",
    ] {
        accepted(&format!("invariant I {{ {formula} }}"));
    }
}

#[test]
fn an_update_names_its_keys_too() {
    for update in [
        "held[4] = Rice",
        "held[1] = Rice held[4] = Rice",
        "spare = withoutKeys(spare, 4)",
        "spare[1] = 4.held",
        "n = 4.r",
    ] {
        refused(
            &format!("behavior b() {{ update {{ {update} }} }}"),
            "4 is outside entity Slot = 1..3",
        );
    }
    refused(
        "behavior b() { update { board[Cell { x: 4, y: 1 }] = Rice } }",
        "x: 4 is outside entity Slot = 1..3",
    );
    refused(
        "behavior b() { guard { 4.held = Tea } update { n = 1 } }",
        "4 is outside entity Slot = 1..3",
    );
    // A derive is checked where it is declared, called or not.
    refused("derive last = 4.held", "4 is outside entity Slot = 1..3");
    refused(
        "derive at(k: Int) = {4, k}.held",
        "4 is outside entity Slot = 1..3",
    );
}

/// A name for one number is that number.
#[test]
fn a_named_number_is_a_number() {
    for rest in [
        "derive top = 4 invariant I { top.held != Tea }",
        "derive top = 4 invariant I { {1, top}.held = {Tea} }",
        "behavior b() { guard { let k = 4 no k.spare } update { n = 1 } }",
        "behavior b() { update { let k = 4 n = #k.kinds } }",
    ] {
        refused(rest, "4 is outside entity Slot = 1..3");
    }
    accepted("derive top = 3 invariant I { top.held = Tea }");
}

/// Storage keeps its own rule (#271), and a key that is not written as a
/// number may fall off the end of the range.
#[test]
fn values_and_computed_keys_are_not_looked_at() {
    for rest in [
        "invariant I { 4 in Slot or true }",
        "invariant I { 4 in 1.near or n = 4 or 4 in keys(spare) or true }",
        "invariant I { no near.(4) }",
        "invariant I { (4 -> Tea) in held or true }",
        "invariant I { n.held != Tea or true }",
        "invariant I { (3 + 1).held != Tea }",
        "invariant I { all s: Slot | no (s + 1).spare }",
        "invariant I { all k: {1, 4} | no k.spare }",
        "behavior b() { update { near[1] = 4 } }",
        "behavior b() { update { spare = spare + 4 -> Tea } }",
        "behavior b() { update { spare = spare ++ 4 -> Tea } }",
        // The number is the caller's, and the derive reads any integer.
        "derive at(k: Int) = k.held invariant I { at(4) != Tea }",
        "derive at(k: Int) = {1, k}.held invariant I { at(4) = {Tea} }",
        "derive at(k: Int) = withoutKeys(spare, k) invariant I { no at(4) }",
        "behavior b(k: Nat) { update { held[k] = Rice } } behavior c() includes b(4) { }",
        "behavior b(k: Nat) { guard { no k.spare } update { n = 1 } } behavior c() includes b(4) { }",
    ] {
        accepted(rest);
    }
}

/// The ends are known before a config is chosen: numbers, derives and facts.
#[test]
fn ends_that_a_config_pins_are_left_to_the_config() {
    let over = "invariant I { 4.held != Tea }";
    for slot in [
        "derive last = 3 entity Slot = 1..last",
        "derive last = 4 entity Slot = 1..last - 1",
        "rel k: one Nat fact { k = 3 } entity Slot = 1..k",
        "rel k: one Nat fact { k = 2 } entity Slot = 1..k + 1",
    ] {
        let message = parse_with(slot, over).expect_err(slot);
        assert!(
            message.contains("4 is outside entity Slot = 1..3"),
            "{slot}: {message}"
        );
        // A number within the ends has a row, which `=` needs (#387).
        parse_with(slot, "invariant I { 3.held = Tea and 3.r = 0 }").unwrap();
    }
    // `some` is how the smaller config is written (#387).
    parse_with(
        "rel k: one Nat entity Slot = 1..k",
        "invariant I { some 3.r implies 3.r = 0 }
         invariant J { 3.held != Rice }
         config small { k = 2 }
         config big { k = 3 }",
    )
    .unwrap();
}
