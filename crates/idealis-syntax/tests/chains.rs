//! A chain of order comparisons in one direction (#323), in a condition or
//! in `data … where`, parses to the model of the comparisons joined by
//! `and`.

const BASE: &str = "model Chains {
  data Level = Int where { WHERE }
  var n: one Nat
  var m: one Nat
  var level: one Level
  init { n = 0, m = 0, level = Level(0) }
  DECLARATIONS
  scope Int = 0..3
}\n";

fn model(where_: &str, declarations: &str) -> String {
    BASE.replace("WHERE", where_)
        .replace("DECLARATIONS", declarations)
}

fn same(new: (&str, &str), old: (&str, &str)) {
    let (new, old) = (model(new.0, new.1), model(old.0, old.1));
    assert_ne!(new, old, "the two spellings are the same text");
    let parsed = idealis_syntax::parse(&new).unwrap_or_else(|error| panic!("{error}\n{new}"));
    let expected = idealis_syntax::parse(&old).unwrap_or_else(|error| panic!("{error}\n{old}"));
    assert_eq!(format!("{parsed:?}"), format!("{expected:?}"));
}

fn error(where_: &str, declarations: &str) -> String {
    let source = model(where_, declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => diagnostic.error.message,
    }
}

const WHERE: &str = "value >= 0, value <= 2";

#[test]
fn an_ascending_chain_is_the_conjunction_of_its_comparisons() {
    for (chain, expanded) in [
        ("0 <= n < 2", "0 <= n and n < 2"),
        ("0 < n <= m < 3", "0 < n and n <= m and m < 3"),
        ("n + 1 < m + 1 <= 3", "n + 1 < m + 1 and m + 1 <= 3"),
    ] {
        same(
            (WHERE, &format!("invariant I {{ {chain} }}")),
            (WHERE, &format!("invariant I {{ {expanded} }}")),
        );
    }
}

#[test]
fn a_descending_chain_is_the_conjunction_of_its_comparisons() {
    same(
        (
            WHERE,
            "behavior t() { guard { 3 > m >= n } update { n = n + 1 } }",
        ),
        (
            WHERE,
            "behavior t() { guard { 3 > m and m >= n } update { n = n + 1 } }",
        ),
    );
}

#[test]
fn a_chain_in_where_is_one_clause_per_comparison() {
    same(("0 <= value <= 2", ""), ("0 <= value, value <= 2", ""));
    same(("2 >= value > -1", ""), ("2 >= value, value > -1", ""));
}

#[test]
fn mixed_directions_and_equality_or_membership_chains_are_errors() {
    for chain in ["0 < n > m", "0 <= n >= 1"] {
        let message = error(WHERE, &format!("invariant I {{ {chain} }}"));
        assert!(message.contains("one direction"), "{chain}: {message}");
    }
    for chain in ["n < m = 1", "n < m != 1", "0 < n in 0..2"] {
        let message = error(WHERE, &format!("invariant I {{ {chain} }}"));
        assert!(
            !message.contains("direction") && message.contains("parentheses"),
            "{chain}: {message}"
        );
    }
    assert!(error("0 <= value >= 1", "").contains("one direction"));
    for chain in ["0 <= value = 1", "0 < value != 1"] {
        let message = error(chain, "");
        assert!(
            !message.contains("direction") && message.contains("commas"),
            "{chain}: {message}"
        );
    }
}
