//! `=` and `!=` with a left side that starts with a number, `-` or `#`
//! compare integers only where both sides are (#431): `1.held = Tea` is
//! `(1.held) = Tea`.

const BASE: &str = "model Shelf {
  entity Slot = 1..3
  enum Item = Tea | Rice
  enum Drink = Tea | Milk
  ordered enum Rank = Low | High
  data Box = { item: Item, full: Bool, size: Nat }
  data Price = Nat
  sequence Log = Item, max = 2
  variant Mark = Left(Nat) | Gone
  var held: Slot -> one Item
  var spare: Slot -> lone Item
  var kinds: Slot -> set Item
  var box: Slot -> one Box
  var log: Slot -> one Log
  var mark: Slot -> one Mark
  var on: Slot -> one Bool
  var rank: Slot -> one Rank
  var next: Slot -> one Slot
  var price: Slot -> one Price
  var r: Slot -> one Nat
  var some_r: Slot -> lone Nat
  var near: Slot -> set Slot
  var ns: set Nat
  var n: one Nat
  init {
    held = Slot -> Rice, no spare, no kinds, box = Slot -> Box { item: Rice, full: false, size: 0 }
    log = Slot -> Log[], mark = Slot -> Gone(), on = Slot -> false, rank = Slot -> Low
    next = Slot -> 1, price = Slot -> Price(0), r = Slot -> 0, no some_r, no near, no ns, n = 0
  }
  invariant I { FORMULA }
  scope Int = -4..4
}\n";

fn parse(formula: &str) -> Result<String, String> {
    match idealis_syntax::parse_diagnostic(&BASE.replace("FORMULA", formula)) {
        Ok(model) => Ok(format!("{:?}", model.checks)),
        Err(diagnostic) => Err(diagnostic.error.message),
    }
}

fn same(new: &str, old: &str) {
    let expected = parse(old).unwrap_or_else(|error| panic!("{old}: {error}"));
    let parsed = parse(new).unwrap_or_else(|error| panic!("{new}: {error}"));
    assert_eq!(parsed, expected, "{new}");
}

#[test]
fn a_value_read_by_a_number_is_compared_as_any_other() {
    for (new, old) in [
        ("1.held = Rice", "(1.held) = Rice"),
        ("1.held != Rice", "(1.held) != Rice"),
        ("1.held = 2.held", "(1.held) = 2.held"),
        // A member of two enums takes its enum from the left side.
        ("1.held = Tea", "(1.held) = Tea"),
        ("1.next.held = Tea", "(1.next).held = Tea"),
        ("1.box = 2.box", "(1.box) = 2.box"),
        ("1.box.item = Tea", "(1.box).item = Tea"),
        (
            "1.box = Box { item: Tea, full: true, size: 1 }",
            "(1.box) = Box { item: Tea, full: true, size: 1 }",
        ),
        ("1.log = Log[]", "(1.log) = Log[]"),
        ("1.mark = Left(2)", "(1.mark) = Left(2)"),
        ("1.rank = High", "(1.rank) = High"),
        ("1.price = 2", "(1.price) = 2"),
        ("1.spare = none", "(1.spare) = none"),
        ("1.kinds = {Tea, Rice}", "(1.kinds) = {Tea, Rice}"),
        ("1.kinds + Rice = Rice", "(1.kinds) + Rice = Rice"),
        (
            "all s: Slot | 1.held = s.held",
            "all s: Slot | (1.held) = s.held",
        ),
    ] {
        same(new, old);
    }
    let whole = "held = 1 -> Tea + 2 -> Rice + 3 -> Tea";
    let swapped = "1 -> Tea + 2 -> Rice + 3 -> Tea = held";
    assert_eq!(
        parse(swapped).is_ok(),
        parse(whole).is_ok(),
        "{:?}",
        parse(swapped)
    );
}

#[test]
fn a_bool_read_by_a_number_is_a_condition() {
    for (new, old) in [
        ("1.on", "(1.on)"),
        ("not 1.on", "not (1.on)"),
        ("1.on and n = 0", "(1.on) and n = 0"),
        ("n = 0 or 1.box.full", "n = 0 or (1.box).full"),
        ("1.on = true", "(1.on) = true"),
        ("1.on = (n > 0)", "(1.on) = (n > 0)"),
        ("1.on = n > 0", "(1.on) = n > 0"),
        ("1.on = not 2.on", "(1.on) = not 2.on"),
    ] {
        same(new, old);
    }
    for formula in ["1.on = true and n = 0", "n = 0 or 1.on = true"] {
        let message = parse(formula).unwrap_err();
        assert!(message.contains("reads two ways"), "{formula}: {message}");
    }
    for formula in ["1", "1 + n", "#kinds", "1.r"] {
        let message = parse(formula).unwrap_err();
        assert!(
            message.contains("expected an integer comparison")
                || message.contains("an expression of Bool"),
            "{formula}: {message}"
        );
    }
}

#[test]
fn several_integers_are_compared_as_a_set() {
    for (new, old) in [
        ("1.some_r = none", "(1.some_r) = none"),
        ("1.near = {2, 3}", "(1.near) = {2, 3}"),
        ("1.near != 2", "(1.near) != 2"),
        ("1.r = 2.near", "(1.r) = 2.near"),
        ("1 + n = ns", "(1 + n) = ns"),
    ] {
        same(new, old);
    }
    // The left side has no parentheses to compare with.
    for formula in ["0 = ns", "2 != 1.near", "#kinds = ns"] {
        let parsed = parse(formula).unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert!(!parsed.contains("Ints("), "{formula}: {parsed}");
    }
}

/// `4.r != 0` would hold of a key that is not there.
#[test]
fn an_integer_that_may_be_missing_needs_a_check() {
    for (formula, expected) in [
        ("1.some_r = 2", "This value may be empty. Check presence"),
        ("1.r = 2.some_r", "This value may be empty. Check presence"),
        (
            "#kinds = 1.some_r",
            "This value may be empty. Check presence",
        ),
        ("4.r != 0", "4 is outside entity Slot = 1..3"),
        ("0 = 4.r", "4 is outside entity Slot = 1..3"),
        ("0 != n.r", "the key may be outside Slot"),
        ("0 = n.box.size", "This value may be empty"),
    ] {
        let message = parse(formula).unwrap_err();
        assert!(message.contains(expected), "{formula}: {message}");
    }
    for formula in ["some 1.some_r and 1.some_r = 2", "some n.r and 0 != n.r"] {
        let parsed = parse(formula).unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert!(parsed.contains("Ints("), "{formula}: {parsed}");
    }
}

#[test]
fn one_integer_on_each_side_is_still_an_integer_comparison() {
    for formula in [
        "1.r = 0",
        "1.r != 2.r",
        "1.next = 1",
        "1.r + 1 = 2",
        "1 + n = 2",
        "2 = n",
        "-1 = n",
        "#kinds = 0",
        "1.r = {0}",
        "n = 0 and 1.r = 0 or 2.r = 1",
    ] {
        let parsed = parse(formula).unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert!(parsed.contains("Ints("), "{formula}: {parsed}");
    }
}

#[test]
fn different_sorts_are_named() {
    for (formula, expected) in [
        ("1.held = 1", "different sorts: Set[Item] and Set[Nat]"),
        ("1.held = Low", "different sorts: Set[Item] and Set[Rank]"),
        ("1 = Rice", "different sorts: Set[Nat] and Set[Item]"),
        ("#kinds = Rice", "different sorts: Set[Int] and Set[Item]"),
        ("1.r = Rice", "different sorts: Set[Nat] and Set[Item]"),
        ("1 + n = High", "different sorts: Set[Int] and Set[Rank]"),
        ("2 = 1.price", "Price wraps Nat"),
        // An order still needs an ordered enum or integers.
        ("1.held < Rice", "the members of Item have no order"),
        ("1.on < 2", "an integer comparison needs integers"),
        ("1.some_r < 2", "exactly one integer on each side"),
    ] {
        let message = parse(formula).unwrap_err();
        assert!(message.contains(expected), "{formula}: {message}");
    }
}
