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
  scope Int = -4..9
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

/// Taking pairs of integers from a relation, or replacing its rows by them,
/// adds no row outside its range (#435).
#[test]
fn a_relation_built_with_pairs_of_integers_keeps_its_range() {
    for relation in [
        "held - 1 -> Tea",
        "held - {1, 2} -> Tea",
        "held - (1..2) -> Tea",
        "held - 4 -> Tea",
        "held - 1 -> Tea - 2 -> Tea",
        "held - n -> Tea",
        "held & 1 -> Tea",
        "1 -> Tea & held",
        "4 -> Tea & held",
        "held + 1 -> Tea",
        "1 -> Tea + held",
        "1 -> Tea + 2 -> Rice + held",
        "held + {1, 3} -> Tea",
        "held ++ 1 -> Tea",
        "held ++ 1 -> Tea ++ 2 -> Rice",
        "(held + 4 -> Tea) & spare",
        // Between `Int` and `Nat`, `&` takes `Nat`.
        "(held + 1 -> Tea) & 3 -> Rice",
        "withoutKeys(held + 1 -> Tea, 1)",
        "Slot -> Tea - 1 -> Tea",
        "if { n = 0 } then held else held - 1 -> Tea",
        "if { n = 0 } then 1 -> Tea else held",
        "(near - 1 -> 2).held",
    ] {
        for formula in [
            format!("4.({relation}) != Tea"),
            format!("{{1, 4}}.({relation}) != {{Tea}}"),
            format!("no withoutKeys({relation}, 4)"),
        ] {
            refused(
                &format!("invariant I {{ {formula} }}"),
                "4 is outside entity Slot = 1..3, so no row has this key",
            );
        }
        accepted(&format!("invariant I {{ no 3.({relation}) or true }}"));
    }
    // A row of both relations has a key in both ranges.
    refused(
        "invariant I { 2.(held & edge) != Tea }",
        "2 is outside entity Edge = -1..1",
    );
    refused(
        "invariant I { 0.(held & edge) != Tea }",
        "0 is outside entity Slot = 1..3",
    );
    accepted("invariant I { 0.(held + edge) = Tea }");
    for rest in [
        "derive rest = held - 1 -> Tea invariant I { 4.rest != Tea }",
        "derive rest(k: Int) = held - k -> Tea invariant I { 4.(rest(1)) != Tea }",
        "behavior b() { guard { let rest = held - 1 -> Tea 4.rest != Tea } update { n = 1 } }",
        "behavior b(k: Nat) { guard { k in Slot, 4.(held + k -> Tea) != Tea } update { n = 1 } }",
        "transition T on b { 4.(after(held) - 1 -> Tea) != Tea } behavior b() { update { n = 1 } }",
        "behavior b() { update { spare[1] = 4.(spare - 1 -> Tea) } }",
        "behavior b() { update { spare = withoutKeys(spare - 1 -> Tea, 4) } }",
    ] {
        refused(rest, "4 is outside entity Slot = 1..3");
    }
}

/// A pair written with a number outside the range, or with a computed key,
/// adds a row that such a key reads.
#[test]
fn a_row_added_outside_the_range_is_read() {
    for relation in [
        "held + 4 -> Tea",
        "4 -> Tea + held",
        "held ++ 4 -> Tea",
        "held + {1, 4} -> Tea",
        "held + (1..4) -> Tea",
        "held + 1 -> Tea + 4 -> Tea",
        "(held + 4 -> Tea) - 1 -> Tea",
        "held + n -> Tea",
        "held ++ (n + 1) -> Tea",
        "if { n = 0 } then held else 4 -> Tea",
        "4 -> Tea - held",
        // No relation with the keys of a range sort is read.
        "1 -> Tea",
        "1 -> Tea + (-1) -> Tea",
    ] {
        accepted(&format!("invariant I {{ 4.({relation}) = Tea or true }}"));
        accepted(&format!(
            "invariant I {{ no withoutKeys({relation}, 4) or true }}"
        ));
    }
    // The ends of the range are not known before a config is chosen.
    parse_with(
        "rel k: one Nat entity Slot = 1..k",
        "invariant I { 4.(held - 1 -> Tea) != Tea } config small { k = 2 } config big { k = 4 }",
    )
    .unwrap();
}

/// The keys of such a relation are values of the range sort, which a
/// comparison of integers needs (#387).
#[test]
fn a_key_of_a_relation_built_with_pairs_has_a_row() {
    for relation in [
        "spare - 1 -> Tea",
        "spare & 1 -> Tea",
        "spare + 1 -> Tea",
        "spare ++ {1, 2} -> Tea",
        "withoutKeys(spare + 1 -> Tea, 2)",
    ] {
        accepted(&format!(
            "invariant I {{ all s: keys({relation}) | s.r < 9 }}"
        ));
        accepted(&format!(
            "invariant I {{ sum(s: keys({relation}) | s.r) < 9 }}"
        ));
    }
    for relation in ["spare + 4 -> Tea", "spare + n -> Tea", "4 -> Tea - spare"] {
        refused(
            &format!("invariant I {{ all s: keys({relation}) | s.r < 9 }}"),
            "the key may be outside Slot",
        );
    }
}

/// `Slot` and two more ranges: one that holds it, and one that meets it
/// nowhere (#437).
const RANGES: &str = "entity Slot = 1..3
  entity Wide = 1..5
  entity Far = 6..7
  var wide: Wide -> one Item
  var tally: Wide -> one Nat
  var far: Far -> lone Item";

#[test]
fn a_number_in_no_range_of_a_union_is_refused() {
    let both = "is outside entity Slot = 1..3 and entity Wide = 1..5, so no row has this key";
    for (formula, expected) in [
        ("6.(held + wide) != Tea", format!("6 {both}")),
        ("6.(held ++ wide) != Tea", format!("6 {both}")),
        ("no 0.(spare + held + wide)", format!("0 {both}")),
        ("{4, 6}.(held + wide) = {Tea}", format!("6 {both}")),
        ("(1..6).(held + wide) = {Tea}", format!("6 {both}")),
        ("no withoutKeys(held + wide, 6)", format!("6 {both}")),
        (
            "6.(if { n = 0 } then held else wide) != Tea",
            format!("6 {both}"),
        ),
        ("6.(held + wide - 1 -> Tea) != Tea", format!("6 {both}")),
        ("6.(held + wide + 1 -> Tea) != Tea", format!("6 {both}")),
        (
            "4.(held + far) != Tea",
            "4 is outside entity Slot = 1..3 and entity Far = 6..7".into(),
        ),
        // Only the ranges without the number say why.
        (
            "4.(held & wide) != Tea",
            "4 is outside entity Slot = 1..3, so".into(),
        ),
        (
            "4.((held + far) & wide) != Tea",
            "4 is outside entity Slot = 1..3 and entity Far = 6..7, so".into(),
        ),
    ] {
        let rest = format!("invariant I {{ {formula} }}");
        let message = parse_with(RANGES, &rest).expect_err(formula);
        assert!(message.contains(&expected), "{formula}: {message}");
    }
    for formula in [
        "4.(held + wide) = Tea",
        "{1, 5}.(held ++ wide) = {Tea}",
        "no 6.(held + far)",
        "6.(held + wide + 6 -> Tea) = Tea",
        "6.(held + wide + n -> Tea) != Tea",
        "4.(wide - held) = Tea",
    ] {
        parse_with(RANGES, &format!("invariant I {{ {formula} }}"))
            .unwrap_or_else(|message| panic!("{formula}: {message}"));
    }
}

/// Each key of a range within another has a row there (#437), which a
/// comparison of integers needs.
#[test]
fn a_range_within_another_reads_its_rows() {
    let within = [
        "invariant I { all s: Slot | s.tally < 9 }",
        "invariant I { all s: keys(spare) | s.tally < 9 }",
        "invariant I { all s: keys(spare + wide) | s.tally < 9 }",
        "invariant I { all s: keys(spare + 5 -> Tea) | s.tally < 9 }",
        "invariant I { all s: 1.near | s.tally < 9 }",
        // `f` is of `Far` by its type, and in `Wide` by its set.
        "invariant I { all f: keys(far & (held + wide)) | f.tally < 9 }",
        "invariant I { sum(s: Slot | s.tally) < 9 }",
        "behavior b(s: Slot) { update { n = s.tally } }",
        // Both branches have a value for 3, and one side has one for 5.
        "invariant I { 3.(if { n = 0 } then r else tally) < 9 }",
        "invariant I { 5.(r ++ tally) < 9 and 5.(tally ++ r) < 9 }",
    ];
    for rest in within {
        parse_with(RANGES, rest).unwrap_or_else(|message| panic!("{rest}: {message}"));
    }
    for (rest, sort) in [
        ("invariant I { all w: Wide | w.r < 9 }", "Slot"),
        ("invariant I { all f: Far | f.tally < 9 }", "Wide"),
        (
            "invariant I { all s: keys(far + wide) | s.tally < 9 }",
            "Wide",
        ),
        ("invariant I { all s: Slot | (s + 1).tally < 9 }", "Wide"),
        (
            "invariant I { 5.(if { n = 0 } then r else tally) < 9 }",
            "Slot",
        ),
    ] {
        let message = parse_with(RANGES, rest).expect_err(rest);
        assert!(
            message.contains(&format!("the key may be outside {sort}")),
            "{rest}: {message}"
        );
    }
    // The ends are not known before a config is chosen, whatever it pins.
    let pinned = RANGES
        .replace("1..5", "1..k")
        .replacen("entity", "rel k: one Nat entity", 1);
    let configs = "config five { k = 5 } config six { k = 6 }";
    let message = parse_with(&pinned, &format!("{} {configs}", within[0])).unwrap_err();
    assert!(message.contains("the key may be outside Wide"), "{message}");
    parse_with(
        &pinned,
        &format!("invariant I {{ no 8.(held + wide) }} {configs}"),
    )
    .unwrap();
}

/// A pair written with a number adds the row of that number only (#436).
#[test]
fn a_number_other_than_an_added_one_is_refused() {
    let not_five = "4 is outside entity Slot = 1..3 and is not 5, so no row has this key";
    for (formula, expected) in [
        ("4.(held + 5 -> Tea) != Tea", not_five),
        ("no 4.(held + 5 -> Tea)", not_five),
        ("4.(held ++ 5 -> Tea) != Tea", not_five),
        ("4.(5 -> Tea + held) != Tea", not_five),
        ("4.(held + 5 -> Tea - 1 -> Tea) != Tea", not_five),
        ("4.(if { n = 0 } then held else 5 -> Tea) != Tea", not_five),
        ("no withoutKeys(held + 5 -> Tea, 4)", not_five),
        ("{4, 5}.(held + 5 -> Tea) = {Tea}", not_five),
        // A number between the ends of a range of keys.
        ("(1..5).(held + 5 -> Tea) = {Tea}", not_five),
        ("(2..5).(held + 5 -> Tea) = {Tea}", not_five),
        // One within the range says nothing.
        (
            "4.(held + 1 -> Tea) != Tea",
            "4 is outside entity Slot = 1..3, so no row has this key",
        ),
        (
            "4.(held + {5, 1, 7} -> Tea + 6 -> Rice) != Tea",
            "4 is outside entity Slot = 1..3 and is not 5, 6 or 7, so",
        ),
        (
            "4.(held + (5..7) -> Tea) != Tea",
            "4 is outside entity Slot = 1..3 and is not in 5..7, so",
        ),
        (
            "4.(held + (5..7) -> Tea + 9 -> Tea) != Tea",
            "4 is outside entity Slot = 1..3 and is not 9 or in 5..7, so",
        ),
        (
            "8.(held + (5..7) -> Tea + 9 -> Tea) != Tea",
            "8 is outside entity Slot = 1..3 and is not 9 or in 5..7, so",
        ),
        (
            "(5..9).(held + (5..7) -> Tea + 9 -> Tea) = {Tea}",
            "8 is outside entity Slot = 1..3 and is not 9 or in 5..7, so",
        ),
        ("4.(held & 5 -> Tea) != Tea", not_five),
        (
            "4.((held + 5 -> Tea) & (held + 4 -> Tea)) != Tea",
            "4 is outside entity Slot = 1..3",
        ),
    ] {
        refused(&format!("invariant I {{ {formula} }}"), expected);
    }
    for rest in [
        "derive more = held + 5 -> Tea invariant I { 4.more != Tea }",
        "behavior b(s: Slot) { guard { no 4.(s -> Tea + 5 -> Tea) } update { n = 1 } }",
        "behavior b() { update { spare[1] = 4.(spare + 5 -> Tea) } }",
    ] {
        refused(rest, not_five);
    }
    for formula in [
        "5.(held + 5 -> Tea) = Tea",
        "(1..4).(held + 4 -> Tea) = {Tea}",
        "(1..5).(held + {4, 5} -> Tea) = {Tea}",
        "6.(held + (5..7) -> Tea) = Tea",
        // Another value may be this number.
        "no 4.(held + n -> Tea)",
        "no 4.(held + {n, 5} -> Tea)",
        "no 4.(held + (n..5) -> Tea)",
        // No relation with the keys of a range sort gives a row.
        "4.(5 -> Tea) != Tea",
        "4.(5 -> Tea - held) != Tea",
        "no (4..1).(held + 5 -> Tea)",
    ] {
        accepted(&format!("invariant I {{ {formula} }}"));
    }
    let message = parse_with(RANGES, "invariant I { no 8.(held + wide + 9 -> Tea) }").unwrap_err();
    assert!(
        message.contains("8 is outside entity Slot = 1..3 and entity Wide = 1..5 and is not 9, so"),
        "{message}"
    );
}

/// Arithmetic on numbers, derives and rels that a fact pins is its value
/// (#439).
const FIXED: &str = "derive last = 3
  rel k: one Nat
  fact { k = 2 }
  entity Slot = 1..last";

#[test]
fn a_key_computed_from_fixed_numbers_is_its_value() {
    for rest in [
        "invariant I { (last - 1).r < 9 }",
        "invariant I { (1 + 1).r < 9 and (last - 1).r + 1 < 9 }",
        "invariant I { (last * 2 - 4).r < 9 and (7 / 2).r < 9 and (7 % 4).r < 9 }",
        "invariant I { k.r < 9 and (k + 1).r < 9 }",
        "derive before = last - 1 invariant I { before.r < 9 }",
        "derive before = last - 1 invariant I { (before - 1).r < 9 }",
        "invariant I { all s: {1, last - 1} | s.r < 9 }",
        "invariant I { sum(s: {1, last - 1} | s.r) < 9 }",
        "invariant I { all s: keys(spare + (last - 1) -> Tea) | s.r < 9 }",
        "invariant I { 1.(r ++ (last - 1) -> 2) < 9 }",
        "behavior b() { update { n = (last - 1).r } }",
        "behavior b() { guard { let p = last - 1 p.r < 9 } update { n = 1 } }",
        // What a call puts in its place is known, too.
        "derive after_it(s: Int) = (s + 1).r invariant I { after_it(1) < 9 }",
        "invariant I { 5.(held + (last + 2) -> Tea) = Tea }",
    ] {
        parse_with(FIXED, rest).unwrap_or_else(|message| panic!("{rest}: {message}"));
    }
    let four = "4 is outside entity Slot = 1..3, so no row has this key";
    let not_five = "4 is outside entity Slot = 1..3 and is not 5, so no row has this key";
    for (rest, expected) in [
        ("invariant I { (last + 1).held != Tea }", four),
        ("invariant I { (3 + 1).held != Tea }", four),
        ("invariant I { (k * 2).held != Tea }", four),
        ("invariant I { (last + 1).r < 9 }", four),
        (
            "invariant I { (last - k - 1).held != Tea }",
            "0 is outside entity Slot = 1..3",
        ),
        (
            "derive next = last + 1 invariant I { next.held != Tea }",
            four,
        ),
        ("invariant I { {1, last + 1}.held = {Tea} }", four),
        ("invariant I { (1..last + 1).held = {Tea} }", four),
        ("invariant I { no withoutKeys(held, last + 1) }", four),
        (
            "invariant I { Cell { x: 1, y: last + 1 }.board != Tea }",
            "y: 4 is outside entity Slot = 1..3",
        ),
        ("behavior b() { update { held[last + 1] = Rice } }", four),
        (
            "behavior b() { guard { let p = last + 1 no p.spare } update { n = 1 } }",
            four,
        ),
        ("invariant I { 4.(held + (last - 1) -> Tea) != Tea }", four),
        (
            "invariant I { 4.(held + (last + 2) -> Tea) != Tea }",
            not_five,
        ),
        (
            "invariant I { (last + 1).(held + 5 -> Tea) != Tea }",
            not_five,
        ),
        ("derive at(q: Int) = {q, last + 1}.held", four),
    ] {
        let message = parse_with(FIXED, rest).expect_err(rest);
        assert!(message.contains(expected), "{rest}: {message}");
    }
}

#[test]
fn a_key_computed_from_what_varies_is_not_looked_at() {
    for rest in [
        "invariant I { all s: Slot | no (s + last).spare }",
        "invariant I { (n + 1).held != Tea or true }",
        "invariant I { no (max({3, 4})).spare }",
        "invariant I { no 4.(held + (n + 1) -> Tea) or true }",
        "behavior b(q: Nat) { guard { no (q + 1).spare } update { n = 1 } }",
        // The number is the caller's.
        "derive right(s: Int) = (s + 1).near invariant I { no right(3) }",
        "derive right(s: Int) = (s + 1).near invariant I { no right(last) }",
    ] {
        parse_with(FIXED, rest).unwrap_or_else(|message| panic!("{rest}: {message}"));
    }
    for rest in [
        "invariant I { all s: Slot | (s + 1).r < 9 }",
        "derive after_it(s: Int) = (s + 1).r invariant I { after_it(3) < 9 }",
    ] {
        let message = parse_with(FIXED, rest).expect_err(rest);
        assert!(
            message.contains("the key may be outside Slot"),
            "{rest}: {message}"
        );
    }
    // Only a config pins `last`, or the value.
    for slot in [
        "rel last: one Nat entity Slot = 1..last",
        "rel last: one Nat entity Slot = 1..3",
    ] {
        parse_with(
            slot,
            "invariant I { no (last + 1).spare } config two { last = 2 } config three { last = 3 }",
        )
        .unwrap_or_else(|message| panic!("{slot}: {message}"));
    }
}
