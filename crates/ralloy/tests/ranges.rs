//! Field ranges that are expressions (another field of the signature, a
//! union, parentheses, multiplicities on both sides of an arrow) and
//! multiplicity arrows on the right of `in`.
use ralloy::{CheckReason, CheckStatus, ErrorKind, Model, Status};

/// Both backends give `status` for command `index`.
fn both(source: &str, index: usize, status: Status) {
    let model = Model::parse(source).unwrap();
    for use_sat in [false, true] {
        let result = model
            .analyze_backend(index, 20_000_000, use_sat)
            .unwrap()
            .unwrap_or_else(|| panic!("command {index}: no answer from SAT {use_sat}"));
        assert_eq!(result.status, status, "command {index}, SAT {use_sat}");
    }
}

const BOOK: &str = "
abstract sig Target {}
sig Addr extends Target {}
sig Name extends Target {}
sig Book { names: set Name, addr: names -> some Target, alias: lone names }
check { all b: Book | b.addr in b.names -> Target } for 2 but 0 Int
check { all b: Book, n: b.names | some n.(b.addr) } for 2 but 0 Int
check { all b: Book | lone b.alias and b.alias in b.names } for 2 but 0 Int
run { some b: Book | some b.addr and some b.alias } for 2 but 0 Int
check { all b: Book | one b.names } for 2 but 0 Int
";

#[test]
fn a_range_may_name_another_field_of_the_signature() {
    both(BOOK, 0, Status::NoCounterexample);
    both(BOOK, 1, Status::NoCounterexample);
    both(BOOK, 2, Status::NoCounterexample);
    both(BOOK, 3, Status::Instance);
    both(BOOK, 4, Status::Counterexample);
}

const HOTEL: &str = "
sig Key {}
sig Time {}
sig Room { keys: set Key, current: keys one -> Time }
one sig Desk { last: (Room -> lone Key) -> Time }
fact { Room <: keys in Room lone -> Key }
check { all r: Room, t: Time | one r.current.t } for 2 but 0 Int
check { all r: Room, t: Time | r.current.t in r.keys } for 2 but 0 Int
check { all r: Room, t: Time | lone r.(Desk.last.t) } for 2 but 0 Int
check { all k: Key | lone keys.k } for 2 but 0 Int
run { some t: Time | #Desk.last.t > 1 } for 2 but 3 Int
check { all t: Time | lone Desk.last.t } for 2 but 3 Int
";

#[test]
fn arrows_carry_multiplicities_in_ranges_and_on_the_right_of_in() {
    both(HOTEL, 0, Status::NoCounterexample);
    both(HOTEL, 1, Status::NoCounterexample);
    both(HOTEL, 2, Status::NoCounterexample);
    both(HOTEL, 3, Status::NoCounterexample);
    both(HOTEL, 4, Status::Instance);
    both(HOTEL, 5, Status::Counterexample);
}

#[test]
fn a_range_may_be_a_union_in_parentheses() {
    let source = "
sig Name {}
sig Addr {}
// Unrelated signatures: the columns are `univ`, which the enumerator
// spans whole, so one Book keeps it small.
sig Book { addr: Name -> (Name + Addr), main: Name + Addr }
check { all b: Book | b.addr in Name -> (Name + Addr) } for 2 but 1 Book, 0 Int
check { all b: Book | one b.main } for 2 but 1 Book, 0 Int
run { some b: Book | some b.addr.Addr and some b.addr.Name } for 2 but 1 Book, 0 Int
";
    both(source, 0, Status::NoCounterexample);
    both(source, 1, Status::NoCounterexample);
    both(source, 2, Status::Instance);
}

#[test]
fn multiplicity_arrows_elsewhere_are_refused() {
    for source in [
        "sig A {} sig B { r: set A } run { r = B lone -> A }",
        "sig A {} pred p[r: A -> lone A] { some r } run p",
    ] {
        let error = Model::parse(source).err().unwrap();
        assert_eq!(
            error.kind,
            ErrorKind::Unsupported,
            "{source}: {}",
            error.message
        );
    }
}

/// A field whose tuples per owner atom exceed the enumerator's 64-bit masks
/// is solved by SAT alone (hotel3 of the upstream models); without SAT
/// (`div`) it stays refused.
#[test]
fn a_field_wider_than_the_enumerator_is_solved_by_sat() {
    let model = |body: &str| {
        format!("sig A {{}} sig B {{}} sig C {{ r: A -> B -> A }} {body} for 5 but 4 B, 0 Int")
    };
    let status = |body: &str| {
        ralloy::Model::parse(&model(body))
            .unwrap()
            .analyze(0, 2_000_000)
            .unwrap()
            .status
    };
    assert_eq!(status("run { some C.r }"), ralloy::Status::Instance);
    assert_eq!(
        status("check { all c: C | c.r in A -> B -> A }"),
        ralloy::Status::NoCounterexample
    );
    assert_eq!(status("check { no r }"), ralloy::Status::Counterexample);
    let refused = ralloy::Model::parse(
        "sig A {} sig B {} sig C { r: A -> B -> A } run { #A = div[4, 2] } for 5 but 4 B, 3 Int",
    )
    .and_then(|model| model.analyze(0, 2_000_000));
    assert!(
        matches!(&refused, Err(error) if error.to_string().contains("64 tuples")),
        "{:?}",
        refused.map(|analysis| analysis.status)
    );
}

/// The instance check reads a field whose column product exceeds 64 tuples
/// per owner atom, as SAT returns it, instead of refusing it: hotel3's
/// counterexamples hold three rooms of `lastKey` (3 Room x 5 Key x 5 Time).
#[test]
fn the_instance_check_reads_fields_wider_than_64_tuples() {
    let source = "sig A {} sig B {} one sig C { r: A -> B -> A }
run { #A = 5 and #B = 4 and #r = 3 } for 5 but 4 B
check { no r } for 5 but 4 B
run { #A = 5 and #B = 4 and some r } for 5 but 4 B";
    let model = Model::parse(source).unwrap();
    for (index, expected) in [
        (0, (CheckStatus::Matched, None)),
        (1, (CheckStatus::Mismatch, Some(CheckReason::Property))),
        (2, (CheckStatus::Matched, None)),
    ] {
        let analysis = model.analyze(index, 20_000_000).unwrap();
        let instance = analysis
            .instance
            .unwrap_or_else(|| panic!("command {index}: {:?}", analysis.status));
        let check = model.check_instance(index, &instance, 20_000_000).unwrap();
        assert_eq!((check.status, check.reason), expected, "command {index}");
    }
    // A hand-made instance over the same atoms: a tuple outside the columns
    // breaks the declaration, a repeated one is a protocol error, and the
    // facts and body are evaluated over the tuples given.
    let atoms = |prefix: &str, count: usize| -> Vec<String> {
        (0..count).map(|index| format!("{prefix}{index}")).collect()
    };
    let instance = |tuples: &[[&str; 4]]| ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            ("A".into(), atoms("A$", 5)),
            ("B".into(), atoms("B$", 4)),
            ("C".into(), vec!["C$0".into()]),
        ]),
        fields: std::collections::BTreeMap::from([(
            "r".into(),
            tuples
                .iter()
                .map(|tuple| tuple.iter().map(|atom| atom.to_string()).collect())
                .collect(),
        )]),
        ..ralloy::Instance::default()
    };
    let three = instance(&[
        ["C$0", "A$0", "B$0", "A$4"],
        ["C$0", "A$4", "B$3", "A$0"],
        ["C$0", "A$2", "B$1", "A$2"],
    ]);
    let two = instance(&[["C$0", "A$0", "B$0", "A$4"], ["C$0", "A$4", "B$3", "A$0"]]);
    let check = |index: usize, instance: &ralloy::Instance| {
        let check = model.check_instance(index, instance, 20_000_000).unwrap();
        (check.status, check.reason)
    };
    assert_eq!(check(0, &three), (CheckStatus::Matched, None));
    assert_eq!(
        check(0, &two),
        (CheckStatus::Mismatch, Some(CheckReason::Property))
    );
    assert_eq!(
        check(1, &three),
        (CheckStatus::Mismatch, Some(CheckReason::Property))
    );
    let outside = instance(&[["C$0", "B$0", "B$0", "A$4"]]);
    assert_eq!(
        check(0, &outside),
        (CheckStatus::Invalid, Some(CheckReason::Declaration))
    );
    let repeated = instance(&[["C$0", "A$0", "B$0", "A$4"], ["C$0", "A$0", "B$0", "A$4"]]);
    let error = model.check_instance(0, &repeated, 20_000_000).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol, "{}", error.message);
}

/// The multiplicities of a two-column field hold over its tuples when the
/// columns relate an owner atom to more than 64 pairs: P grows to the ten
/// atoms of its exact children.
#[test]
fn the_instance_check_reads_arrows_of_wide_fields() {
    let model = Model::parse(
        "sig P {} sig X, Y extends P {} one sig C { r: P -> lone P }
run { some r } for 5 but exactly 5 X, exactly 5 Y, 0 Int",
    )
    .unwrap();
    let instance = |tuples: &[[&str; 3]]| ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            (
                "P".into(),
                (0..10).map(|index| format!("P${index}")).collect(),
            ),
            (
                "X".into(),
                (0..5).map(|index| format!("P${index}")).collect(),
            ),
            (
                "Y".into(),
                (5..10).map(|index| format!("P${index}")).collect(),
            ),
            ("C".into(), vec!["C$0".into()]),
        ]),
        fields: std::collections::BTreeMap::from([(
            "r".into(),
            tuples
                .iter()
                .map(|tuple| tuple.iter().map(|atom| atom.to_string()).collect())
                .collect(),
        )]),
        ..ralloy::Instance::default()
    };
    let check = |tuples: &[[&str; 3]]| {
        let check = model
            .check_instance(0, &instance(tuples), 20_000_000)
            .unwrap();
        (check.status, check.reason)
    };
    assert_eq!(
        check(&[["C$0", "P$0", "P$9"], ["C$0", "P$8", "P$9"]]),
        (CheckStatus::Matched, None)
    );
    assert_eq!(
        check(&[["C$0", "P$0", "P$9"], ["C$0", "P$0", "P$1"]]),
        (CheckStatus::Invalid, Some(CheckReason::Declaration))
    );
    let analysis = model.analyze(0, 20_000_000).unwrap();
    let found = analysis.instance.expect("an instance");
    let check = model.check_instance(0, &found, 20_000_000).unwrap();
    assert_eq!((check.status, check.reason), (CheckStatus::Matched, None));
}

/// Each reference to a wide field copies its tuple set, so the check
/// charges one work per tuple for it: 25 references to 100 tuples cost at
/// least 2,500 work, and a smaller budget leaves the check unknown.
#[test]
fn references_to_wide_fields_are_charged_per_tuple() {
    let model = Model::parse(
        "sig A {} sig B {} one sig C { r: A -> B -> A }
run { all x, y: A | some r } for 5 but 4 B",
    )
    .unwrap();
    let a: Vec<String> = (0..5).map(|index| format!("A${index}")).collect();
    let b: Vec<String> = (0..4).map(|index| format!("B${index}")).collect();
    let mut tuples = Vec::new();
    for first in &a {
        for middle in &b {
            for last in &a {
                tuples.push(vec![
                    "C$0".to_string(),
                    first.clone(),
                    middle.clone(),
                    last.clone(),
                ]);
            }
        }
    }
    let instance = ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            ("A".into(), a.clone()),
            ("B".into(), b),
            ("C".into(), vec!["C$0".into()]),
        ]),
        fields: std::collections::BTreeMap::from([("r".into(), tuples)]),
        ..ralloy::Instance::default()
    };
    let check = model.check_instance(0, &instance, 20_000_000).unwrap();
    assert_eq!((check.status, check.reason), (CheckStatus::Matched, None));
    assert!(check.stats.work >= 2_500, "{}", check.stats.work);
    let short = model.check_instance(0, &instance, 2_000).unwrap();
    assert_eq!(
        (short.status, short.reason),
        (CheckStatus::Unknown, Some(CheckReason::Work))
    );
}
