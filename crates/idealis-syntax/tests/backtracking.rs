//! A parenthesis is read as a condition and read again as a value when a
//! comparison follows it (#323). Nested parenthesized comparisons parse in
//! time linear in their depth, and each level builds the same tree as at
//! shallow depth.

use std::sync::mpsc;
use std::time::Duration;

/// `E(0) = flag`, `E(k + 1) = (E(k)) = true`, in parentheses.
fn nested(levels: usize) -> String {
    let mut expression = "flag".to_owned();
    for _ in 0..levels {
        expression = format!("({expression}) = true");
    }
    format!("({expression})")
}

#[derive(Clone, Copy, Debug)]
enum Position {
    Derive,
    Property,
    Update,
}

fn source(position: Position, levels: usize) -> String {
    let value = nested(levels);
    let declaration = match position {
        Position::Derive => format!("derive d = {value}"),
        Position::Property => format!("invariant I {{ {value} }}"),
        Position::Update => format!("behavior t() {{ update {{ flag = {value} }} }}"),
    };
    format!(
        "model Nested {{\n  var flag: one Bool\n  init {{ flag = false }}\n  {declaration}\n  scope steps = 1\n}}\n"
    )
}

/// The parsed tree of the nested value, within `limit`.
fn tree(position: Position, levels: usize, limit: Duration) -> String {
    let text = source(position, levels);
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let tree = idealis_syntax::parse(&text).map(|model| match position {
            Position::Derive => format!("{:?}", model.derivations[0].1),
            Position::Property => format!("{:?}", model.checks[0].formula),
            Position::Update => format!("{:?}", model.actions[0].assignments[0].1),
        });
        let _ = sender.send(tree.map_err(|error| format!("{error}\n{text}")));
    });
    receiver
        .recv_timeout(limit)
        .unwrap_or_else(|_| {
            panic!("{position:?} at depth {levels}: parsing took longer than {limit:?}")
        })
        .unwrap_or_else(|error| panic!("{position:?} at depth {levels}: {error}"))
}

/// Deep enough to take minutes when every level is read again, and below
/// the nesting limit in every position (a `derive` body is also bounded
/// after expansion).
const DEPTH: usize = 20;

#[test]
fn nested_parenthesized_comparisons_parse_in_linear_time() {
    for position in [Position::Derive, Position::Property, Position::Update] {
        let started = std::time::Instant::now();
        tree(position, DEPTH, Duration::from_secs(5));
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(100),
            "{position:?} at depth {DEPTH}: {elapsed:?}"
        );
    }
}

#[test]
fn each_level_wraps_the_tree_of_the_level_below() {
    for position in [Position::Derive, Position::Property, Position::Update] {
        let limit = Duration::from_secs(5);
        // The tree at depth 3 is the tree at depth 2 between a prefix and
        // a suffix; every deeper level must wrap the level below the same way.
        let (one, two) = (tree(position, 2, limit), tree(position, 3, limit));
        let at = two.find(&one).expect("depth 3 contains depth 2");
        let (prefix, suffix) = (two[..at].to_owned(), two[at + one.len()..].to_owned());
        let mut below = two;
        for levels in 4..=DEPTH {
            let current = tree(position, levels, limit);
            assert_eq!(
                current,
                format!("{prefix}{below}{suffix}"),
                "{position:?} at depth {levels}"
            );
            below = current;
        }
    }
}
