//! Field ranges that are expressions (another field of the signature, a
//! union, parentheses, multiplicities on both sides of an arrow) and
//! multiplicity arrows on the right of `in`.
use ralloy::{ErrorKind, Model, Status};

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
