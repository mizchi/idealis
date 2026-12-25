//! `fold(x: S, acc = init | e)` where the accumulator is a relation or a set
//! (#440): the type it takes from `init` or as written, and what each step
//! has to keep.

fn model(property: &str) -> String {
    format!(
        "model Battle {{
  enum Unit = A | B | C
  enum Item = Sword | Potion
  entity Slot = 1..3
  data Pos = {{ x: Slot, y: Slot }}
  sequence Order = Unit, max = 3
  derive hit(h: Unit -> one Int, u: Unit) = h ++ u -> max({{0, u.h - 1}})
  derive raw(h: Unit -> one Nat, u: Unit) = u.h
  derive beside(p: Pos, q: Pos) = if {{ p.x = q.x }} then 1 else 0
  var hp: Unit -> one Nat
  var held: Unit -> lone Item
  var bag: Unit -> set Item
  var board: Slot -> one Nat
  var place: Unit -> one Slot
  var next: Unit -> set Unit
  var order: one Order
  init {{ hp = Unit -> 1, no held, no bag, board = Slot -> 0, place = Unit -> 1, no next, order = Order[] }}
  invariant P {{ {property} }}
  scope Int = 0..4
}}\n"
    )
}

fn accepted(property: &str) -> String {
    let parsed = idealis_syntax::parse(&model(property))
        .unwrap_or_else(|error| panic!("{property}: {error}"));
    format!("{:?}", parsed.checks[0].formula)
}

fn error(property: &str) -> String {
    match idealis_syntax::parse(&model(property)) {
        Ok(_) => panic!("accepted {property}"),
        Err(error) => error.message,
    }
}

#[test]
fn a_relation_keeps_the_type_it_starts_with() {
    for (property, shape) in [
        // `u.h` is one value, as `u.hp` is, and an integer is an `Int`.
        (
            "A.(fold(u: order, h = hp | h ++ u -> (u.h - 1))) <= 1",
            "Binary { from: \"Unit\", to: \"Int\", mult: One }",
        ),
        (
            "A.(fold(u: order, h = hp | if { u.h > 0 } then hit(h, u) else h)) <= 1",
            "Binary { from: \"Unit\", to: \"Int\", mult: One }",
        ),
        // Integers may be keys, since no state holds the relation.
        (
            "no fold(i: 1..3, h = map(k: 1..3 | A) | h ++ (3 * i) -> A)",
            "Binary { from: \"Int\", to: \"Unit\", mult: Lone }",
        ),
        (
            "no fold(u: order, h = held | withoutKeys(h, u) + u -> Sword)",
            "Binary { from: \"Unit\", to: \"Item\", mult: Lone }",
        ),
        (
            "no fold(u: order, h = bag | h + u -> Sword)",
            "Binary { from: \"Unit\", to: \"Item\", mult: Set }",
        ),
        // The keys of a range sort stay in it where they are known to be.
        (
            "1.(fold(s: Slot, b = board | b ++ s -> (s.b + 1))) = 0",
            "Binary { from: \"Slot\", to: \"Int\", mult: One }",
        ),
        (
            "1.(fold(i: 1..3, b = board | if { i in Slot } then b ++ i -> i else b ++ 2 -> 0)) = 0",
            "Binary { from: \"Slot\", to: \"Int\", mult: One }",
        ),
    ] {
        let text = accepted(property);
        assert!(text.contains(shape), "{property}: {text}");
    }
}

#[test]
fn a_set_is_carried_where_its_type_is_written() {
    for property in [
        "A in fold(i: 1..2, s: set Unit = {A} | s + s.next)",
        "A in fold(i: 1..2, s: set Unit = none | s + select(u: Unit | u not in s))",
        "all p: Pos | p in fold(i: 1..2, s: set Pos = {p} | s + select(q: Pos | some r: s | beside(r, q) = 1))",
        "3 in fold(i: 1..3, s: set Int = {} | union(s, {i, #s}))",
        "3 in fold(s: Slot, seen: set Slot = {1, 2} | union(seen, s))",
        "sum(n: fold(i: 1..3, s: set Int = {0} | union(s, i)) | n) = 6",
    ] {
        let text = accepted(property);
        assert!(text.contains("mult: Set"), "{property}: {text}");
    }
}

#[test]
fn a_type_can_be_written_for_every_accumulator() {
    for property in [
        "fold(u: order, n: Int = 0 | n - 1) <= 0",
        "fold(u: order, last: Unit = A | u) in Unit",
        // Written as a range sort, one value can be read as a key.
        "fold(u: order, s: Slot = 1 | if { s + 1 in Slot } then s + 1 else s).board = 0",
        "no fold(u: order, h: Unit -> lone Item = none | h ++ u -> Sword)",
        "no fold(u: order, h: Unit -> set Item = held | h + u -> Sword)",
        "A.(fold(u: order, h: Unit -> lone Int = hp | withoutKeys(h, u))) = 1",
        "A.(fold(u: order, h: Unit -> one Nat = hp | h ++ u -> raw(h, A))) = 1",
        "no fold(u: order, h: Unit -> one Slot = place | h ++ u -> A.h)",
    ] {
        accepted(property);
    }
}

#[test]
fn a_set_or_none_asks_for_a_type() {
    for (property, expected) in [
        (
            "some fold(i: 1..2, s = {A, B} | s)",
            "fold starts from one Unit, and this value may be empty or hold several; write s: set Unit = … to carry a set",
        ),
        // `{A}` is the one value `A`.
        (
            "some fold(i: 1..2, s = {A} | s + s.next)",
            "This value may be empty or hold several values; write s: set Unit = … to carry a set",
        ),
        (
            "some fold(u: order, s = none | s)",
            "fold starts from one value, and this one is none; write its type, as in s: set S = none or s: K -> lone V = none",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn each_step_keeps_the_type() {
    for (property, expected) in [
        (
            "no fold(u: order, h = hp | u)",
            "each step of fold gives the next h: Unit -> one Int. This value is Set[Unit]",
        ),
        (
            "no fold(u: order, h = hp | u.h -> u)",
            "the next h: Unit -> one Int. This value is Int -> Unit",
        ),
        (
            "no fold(u: order, h = hp | withoutKeys(h, u))",
            "This value is not known to hold a value for every Unit; write h: Unit -> lone Int = … to carry it",
        ),
        (
            "no fold(u: order, h = hp | h + u -> 0)",
            "This value is not known to hold at most one value for each Unit; write h: Unit -> set Int = … to carry it",
        ),
        (
            "no fold(u: order, h = held | h + u -> Sword)",
            "write h: Unit -> set Item = … to carry it",
        ),
        (
            "no fold(i: 1..3, b = board | b ++ (i + 1) -> 0)",
            "This value has keys that may be outside Slot; check that a key is in Slot before a row is added",
        ),
        (
            "no fold(i: 1..3, b = board | b ++ 9 -> 0)",
            "This value has keys that may be outside Slot",
        ),
        (
            "no fold(u: order, h: Unit -> one Nat = hp | h ++ u -> (u.h - 1))",
            "the next h: Unit -> one Nat. This value is Unit -> Int; write h: Unit -> one Int = … to carry it",
        ),
        (
            "no fold(i: 1..3, s: set Unit = {A} | i)",
            "the next s: set Unit. This value is Set[Nat]",
        ),
        (
            "fold(u: order, s: Slot = 1 | s + 1) = 1",
            "the next s: Slot. This value is Set[Int]; write s: Int = … to carry it",
        ),
        (
            "fold(u: order, last: Unit = A | A.next) = A",
            "the next last: Unit. This value may be empty or hold several values; write last: set Unit = … to carry a set",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn the_first_value_fits_the_written_type() {
    for (property, expected) in [
        (
            "no fold(u: order, h: Unit -> one Item = held | h)",
            "fold starts h: Unit -> one Item from a value of that type, and this one is not known to hold a value for every Unit",
        ),
        (
            "no fold(u: order, s: set Item = {A} | s)",
            "fold starts s: set Item from a value of that type, and this one is Set[Unit]",
        ),
        (
            "fold(u: order, s: Slot = 4 | s) = 1",
            "fold starts s: Slot from a value of that type, and this one has 4, which is outside entity Slot = 1..3",
        ),
        (
            "no fold(u: order, h: Order -> lone Int = none | h)",
            "fold: h: a relation starts at atoms",
        ),
        (
            "no fold(u: order, h: Unot -> one Int = hp | h)",
            "unknown sort Unot",
        ),
        (
            "no fold(u: order, h: Unit -> Int = hp | h)",
            "needs a multiplicity",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn a_name_of_a_relation_is_no_accumulator() {
    for (property, expected) in [
        ("no fold(u: order, hp = hp | hp)", "hp shadows another name"),
        ("no fold(u: order, u = hp | u)", "u shadows another name"),
        ("no fold(u: h, h = hp | h)", "unknown name h"),
        (
            "no fold(u: order, h = hp | fold(v: order, h = hp | h))",
            "h shadows another name",
        ),
    ] {
        let message = error(property);
        assert!(message.contains(expected), "{property}: {message}");
    }
}

#[test]
fn the_integers_and_the_rows_a_fold_carries_are_bounded() {
    accepted("A.(fold(i: 1..3, h = hp | h ++ A -> (A.h * 100000))) > 0");
    accepted("#fold(i: 1..32, s: set Unit = {A} | s + s.next) <= 3");
    accepted("#fold(i: 1..32, h: Int -> lone Unit = none | h ++ (i * 1000000000) -> A) > 0");
    accepted("sum(n: fold(i: 1..30, s: set Int = {0} | union(s, i)) | n) > 0");
    for property in [
        "A.(fold(i: 1..32, h = hp | h ++ A -> (A.h * 1000))) > 0",
        "A.(fold(i: 1..32, h = hp | map(u: Unit | u.h * 1000))) > 0",
        "A.(fold(i: 1..32, h = hp | h ++ A -> A.(h ++ A -> (A.h * 1000)))) > 0",
        "sum(n: fold(i: 1..32, s: set Int = {1} | if { some s } then union(s, max(s) * 1000) else s) | n) > 0",
        "sum(k: keys(fold(i: 1..32, h: Int -> lone Unit = none | h ++ (i * 1000000000) -> A)) | k * 1000000000) > 0",
    ] {
        let message = error(property);
        assert!(
            message.contains("may exceed the supported integer range"),
            "{property}: {message}"
        );
    }
}
