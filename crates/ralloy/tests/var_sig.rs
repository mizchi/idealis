//! `var sig`: a signature whose atoms change from state to state. The atoms
//! are fixed by the scope; each state picks the members, within the
//! parent's members of that state. `univ` and `iden` hold the atoms present
//! in the state.
use ralloy::{CheckStatus, ErrorKind, Model, Status};

/// SAT gives `status` for command `index`; a trace it finds is checked
/// again by the evaluator.
fn solve(source: &str, index: usize, status: Status) {
    let model = Model::parse(source).unwrap();
    let result = model
        .analyze_backend(index, 50_000_000, true)
        .unwrap()
        .unwrap_or_else(|| panic!("command {index}: no answer from SAT"));
    assert_eq!(result.status, status, "command {index}");
    if let Some(instance) = result.instance {
        let expected = if status == Status::Instance {
            CheckStatus::Matched
        } else {
            CheckStatus::Mismatch
        };
        let check = model.check_instance(index, &instance, 50_000_000).unwrap();
        assert_eq!(
            check.status, expected,
            "command {index}: {:?}",
            check.reason
        );
    }
}

const TRASH: &str = "
var sig File {}
var sig Trash in File {}
pred delete [f: File] { f not in Trash  Trash' = Trash + f  File' = File }
pred restore [f: File] { f in Trash  Trash' = Trash - f  File' = File }
pred empty { some Trash  no Trash'  File' = File - Trash }
pred do_nothing { File' = File  Trash' = Trash }
fact { no Trash  always ((some f: File | delete[f] or restore[f]) or empty or do_nothing) }
run { eventually empty } for 3 but 4 steps
check { always (all f: File | restore[f] implies once delete[f]) } for 3 but 5 steps
check { always (File' in File) } for 3 but 5 steps
check { always (File' != File implies empty) } for 3 but 5 steps
check { (always all f: File | not delete[f]) implies always not empty } for 3 but 5 steps
check { always ((File in Trash and empty) implies after always no File) } for 3 but 5 steps
check { always some File } for 3 but 5 steps
check { always Trash in File } for 3 but 5 steps
";

#[test]
fn members_of_a_var_sig_change_with_the_trace() {
    solve(TRASH, 0, Status::Instance);
    for index in 1..=5 {
        solve(TRASH, index, Status::NoCounterexample);
    }
    solve(TRASH, 6, Status::Counterexample);
    solve(TRASH, 7, Status::NoCounterexample);
}

const POINTER: &str = "
sig B { succ: one B }
var one sig R in B {}
fact { always R' = R.succ }
check { always one R } for 3 but 4 steps
run { some disj x, y: B | R = x and after R = y } for 3 but 4 steps
check { always R' = R } for 3 but exactly 2 B, 4 steps
";

#[test]
fn a_var_sig_keeps_its_multiplicity_in_every_state() {
    solve(POINTER, 0, Status::NoCounterexample);
    solve(POINTER, 1, Status::Instance);
    solve(POINTER, 2, Status::Counterexample);
}

const UNIVERSE: &str = "
var sig V {}
sig S {}
check { always univ = V + S } for 2 but 0 Int, 3 steps
check { always iden = (V + S) <: iden } for 2 but 0 Int, 3 steps
run { some V and after no V } for 2 but 0 Int, 3 steps
run { some V and no univ - S } for 2 but 0 Int, 3 steps
";

#[test]
fn univ_and_iden_hold_the_atoms_present_in_the_state() {
    solve(UNIVERSE, 0, Status::NoCounterexample);
    solve(UNIVERSE, 1, Status::NoCounterexample);
    solve(UNIVERSE, 2, Status::Instance);
    solve(UNIVERSE, 3, Status::NoInstance);
}

#[test]
fn the_outline_marks_var_signatures() {
    let outline = Model::parse(TRASH).unwrap().outline();
    let vars: Vec<(&str, bool)> = outline
        .signatures
        .iter()
        .map(|signature| (signature.name.as_str(), signature.var))
        .collect();
    assert_eq!(vars, [("File", true), ("Trash", true)]);
}

/// Alloy 6.2.0 refuses an exact scope on a var signature and any scope on a
/// var signature inside another, and lets a var `one` or `lone` signature
/// have a larger scope: its atom may change (ScopeComputer, issue #207).
#[test]
fn var_sig_scopes_follow_alloy() {
    for source in [
        "var sig A {} run {} for exactly 2 A",
        "sig P {} var sig A extends P {} run {} for 3 but 2 A",
        "var sig P {} var sig A extends P {} run {} for 3 but 2 A",
        "sig P {} var sig A in P {} run {} for 3 but 2 A",
        "one var sig O {} run {} for 3 but 0 O",
        "some var sig M {} run {} for 3 but 0 M",
    ] {
        let error = Model::parse(source)
            .err()
            .unwrap_or_else(|| panic!("{source}"));
        assert_eq!(error.kind, ErrorKind::Scope, "{source}: {}", error.message);
    }
    let lone = "lone var sig L {}
run { one L and L != L' and after one L } for 3 but 2 L, 3 steps
run { one L and L != L' and after one L } for 3 but 1 L, 3 steps
run { #L = 2 } for 3 but 2 L, 3 steps";
    solve(lone, 0, Status::Instance);
    solve(lone, 1, Status::NoInstance);
    solve(lone, 2, Status::NoInstance);
}

/// Tuples of atoms, and the members of the var signatures and var fields in
/// one state.
type Rows<'a> = &'a [&'a [&'a str]];
type State<'a> = &'a [(&'a str, Rows<'a>)];

/// An instance with the given atoms of each signature, static field tuples,
/// and the members of each var signature and var field state by state,
/// looping back to the first state.
fn traced(
    signatures: &[(&str, &[&str])],
    fields: &[(&str, Rows)],
    states: &[State],
) -> ralloy::Instance {
    let tuples = |rows: Rows| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|atom| atom.to_string()).collect())
            .collect()
    };
    ralloy::Instance {
        signatures: signatures
            .iter()
            .map(|(name, atoms)| {
                (
                    name.to_string(),
                    atoms.iter().map(|atom| atom.to_string()).collect(),
                )
            })
            .collect(),
        fields: fields
            .iter()
            .map(|(name, rows)| (name.to_string(), tuples(rows)))
            .collect(),
        trace: states
            .iter()
            .map(|state| {
                state
                    .iter()
                    .map(|(name, rows)| (name.to_string(), tuples(rows)))
                    .collect()
            })
            .collect(),
        back: Some(0),
    }
}

/// The evaluator checks what SAT declares for var hierarchies over the
/// whole trace (BoundsComputer, issue #207): each instance below breaks
/// one declaration and is invalid; the first of each model is valid.
#[test]
fn the_evaluator_checks_var_hierarchies_over_the_trace() {
    let status = |source: &str, instance: &ralloy::Instance| {
        let model = Model::parse(source).unwrap();
        let check = model.check_instance(0, instance, 1_000_000).unwrap();
        (check.status, check.reason)
    };
    let valid = (CheckStatus::Matched, None);
    let declaration = (CheckStatus::Invalid, Some(ralloy::CheckReason::Declaration));
    // Var siblings in a static parent: an atom never moves, and one in a
    // child stays there while it is in the parent.
    let siblings = "sig P {} var sig V, W extends P {} run {} for 2 but 3 steps";
    let atoms: &[(&str, &[&str])] = &[("P", &["p", "q"]), ("V", &["p"]), ("W", &["p", "q"])];
    for (trace, expected) in [
        (
            [
                [("V", &[&["p"][..]][..]), ("W", &[&["q"]])],
                [("V", &[&["p"]]), ("W", &[&["q"]])],
            ],
            valid,
        ),
        (
            [
                [("V", &[&["p"]]), ("W", &[])],
                [("V", &[]), ("W", &[&["p"]])],
            ],
            declaration,
        ),
        (
            [[("V", &[&["p"]]), ("W", &[])], [("V", &[]), ("W", &[])]],
            declaration,
        ),
    ] {
        let states: Vec<State> = trace.iter().map(|state| &state[..]).collect();
        assert_eq!(status(siblings, &traced(atoms, &[], &states)), expected);
    }
    // A var child of a var parent leaves the child only with the parent.
    let nested = "var sig P {} var sig V extends P {} run {} for 2 but 3 steps";
    let atoms: &[(&str, &[&str])] = &[("P", &["p", "q"]), ("V", &["p"])];
    for (trace, expected) in [
        (
            [
                [("P", &[&["p"][..], &["q"]][..]), ("V", &[&["p"]])],
                [("P", &[&["q"]]), ("V", &[])],
            ],
            valid,
        ),
        (
            [
                [("P", &[&["p"], &["q"]]), ("V", &[&["p"]])],
                [("P", &[&["p"]]), ("V", &[])],
            ],
            declaration,
        ),
    ] {
        let states: Vec<State> = trace.iter().map(|state| &state[..]).collect();
        assert_eq!(status(nested, &traced(atoms, &[], &states)), expected);
    }
    // An abstract var parent is its children in each state, and a static
    // signature inside a var one stays inside it.
    let covered = "abstract var sig A {} var sig B extends A {} var sig P {} sig Q extends P {}
run {} for 2 but 3 steps";
    let atoms: &[(&str, &[&str])] = &[("A", &["a"]), ("B", &["a"]), ("P", &["p"]), ("Q", &["p"])];
    let state = |a: &'static [&'static [&'static str]], b, p| [("A", a), ("B", b), ("P", p)];
    for (trace, expected) in [
        (
            [
                state(&[&["a"]], &[&["a"]], &[&["p"]]),
                state(&[], &[], &[&["p"]]),
            ],
            valid,
        ),
        (
            [
                state(&[&["a"]], &[&["a"]], &[&["p"]]),
                state(&[&["a"]], &[], &[&["p"]]),
            ],
            declaration,
        ),
        (
            [state(&[&["a"]], &[&["a"]], &[&["p"]]), state(&[], &[], &[])],
            declaration,
        ),
    ] {
        let states: Vec<State> = trace.iter().map(|state| &state[..]).collect();
        assert_eq!(status(covered, &traced(atoms, &[], &states)), expected);
    }
    // A var child's scope bounds the atoms it ever holds: B gets 3 - 2.
    let scoped = "abstract var sig A {} var sig B extends A {} sig C extends A {}
run {} for 3 but 2 C, 3 steps";
    let atoms: &[(&str, &[&str])] = &[("A", &["a", "b"]), ("B", &["a", "b"]), ("C", &[])];
    let state = |members: &'static [&'static [&'static str]]| [("A", members), ("B", members)];
    for (trace, expected) in [
        ([state(&[&["a"]]), state(&[&["a"]])], valid),
        (
            [state(&[&["a"]]), state(&[&["b"]])],
            (CheckStatus::Invalid, Some(ralloy::CheckReason::Scope)),
        ),
    ] {
        let states: Vec<State> = trace.iter().map(|state| &state[..]).collect();
        assert_eq!(status(scoped, &traced(atoms, &[], &states)), expected);
    }
    // A var subset signature leaves a static parent to the static checks:
    // its extends children still cover it (CodeRabbit on #414).
    let subset = "abstract sig A {} sig B extends A {} var sig V in A {}
run {} for 1 but 1 steps";
    for (b, expected) in [(&["a"][..], valid), (&[][..], declaration)] {
        let atoms: &[(&str, &[&str])] = &[("A", &["a"]), ("B", b), ("V", &[])];
        let states: &[State] = &[&[("V", &[])]];
        assert_eq!(status(subset, &traced(atoms, &[], states)), expected);
    }
    // A static field of a var signature keeps its owner in every state.
    let field = "sig T {} var sig V { f: lone T } run {} for 2 but 3 steps";
    let atoms: &[(&str, &[&str])] = &[("T", &["t"]), ("V", &["v"])];
    for (members, expected) in [(&[&["v"][..]][..], valid), (&[], declaration)] {
        let states: &[State] = &[&[("V", &[&["v"]])], &[("V", members)]];
        assert_eq!(
            status(field, &traced(atoms, &[("f", &[&["v", "t"]])], states)),
            expected
        );
    }
}

const BARE: &str = "
sig A {}
var sig B {}
var sig C in B {}
var sig D in A {}
var one sig R in A {}
check { always C in B } for 3 but 0 Int, 3 steps
check { always D in A } for 3 but 0 Int, 3 steps
check { always one R } for 3 but 0 Int, 3 steps
";

#[test]
fn declarations_of_var_sigs_hold_in_every_state_without_facts() {
    for index in 0..3 {
        solve(BARE, index, Status::NoCounterexample);
    }
}

/// An instance of `BARE` over atoms `a0, a1` of A and `b` of B, with the
/// members of each var signature in two states looping back to the first.
fn bare(states: [[&[&str]; 4]; 2]) -> ralloy::Instance {
    let names = ["B", "C", "D", "R"];
    ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            ("A".into(), vec!["a0".into(), "a1".into()]),
            ("B".into(), vec!["b".into()]),
            ("C".into(), vec!["b".into()]),
            ("D".into(), vec!["a0".into(), "a1".into()]),
            ("R".into(), vec!["a0".into(), "a1".into()]),
        ]),
        trace: states
            .iter()
            .map(|state| {
                names
                    .iter()
                    .zip(state)
                    .map(|(name, members)| {
                        let tuples = members.iter().map(|atom| vec![atom.to_string()]).collect();
                        (name.to_string(), tuples)
                    })
                    .collect()
            })
            .collect(),
        back: Some(0),
        ..ralloy::Instance::default()
    }
}

#[test]
fn the_evaluator_checks_var_declarations_state_by_state() {
    let model = Model::parse(BARE).unwrap();
    let valid = bare([
        [&["b"], &["b"], &["a0"], &["a0"]],
        [&[], &[], &["a1"], &["a1"]],
    ]);
    assert_eq!(
        model.check_instance(0, &valid, 1_000_000).unwrap().status,
        CheckStatus::Matched
    );
    // C holds b in the second state, where B does not.
    let outside = bare([[&["b"], &["b"], &[], &["a0"]], [&[], &["b"], &[], &["a0"]]]);
    // R, a `one` signature, holds no atom in the second state: within the
    // scope, against the multiplicity.
    let none = bare([[&["b"], &[], &[], &["a0"]], [&["b"], &[], &[], &[]]]);
    for instance in [outside, none] {
        let check = model.check_instance(0, &instance, 1_000_000).unwrap();
        assert_eq!(check.status, CheckStatus::Invalid, "{:?}", check.reason);
    }
}

#[test]
fn the_evaluator_keeps_absent_atoms_out_of_iden() {
    let model = Model::parse(UNIVERSE).unwrap();
    let instance = ralloy::Instance {
        signatures: std::collections::BTreeMap::from([
            ("V".into(), vec!["v".into()]),
            ("S".into(), vec!["s".into()]),
        ]),
        trace: vec![
            std::collections::BTreeMap::from([("V".into(), vec![vec!["v".into()]])]),
            std::collections::BTreeMap::from([("V".into(), Vec::new())]),
        ],
        back: Some(0),
        ..ralloy::Instance::default()
    };
    for index in [0, 1] {
        let check = model.check_instance(index, &instance, 1_000_000).unwrap();
        assert_eq!(
            check.status,
            CheckStatus::Matched,
            "command {index}: {:?}",
            check.reason
        );
    }
}

/// A field of a var signature, or over one, holds only atoms that are
/// members in each state: a static field's owner can never leave (#207).
const FIELDS: &str = "
sig Key {}
var sig Room { keys: set Key }
sig Guest { var holds: set Room }
check { always (keys.Key in Room) } for 3 but 0 Int, 4 steps
check { always (Guest.holds in Room) } for 3 but 0 Int, 4 steps
check { always (some keys implies after (keys.Key in Room)) } for 3 but 0 Int, 4 steps
run { some Guest.holds and eventually no Room } for 3 but 0 Int, 4 steps
run { some keys and eventually no Room } for 3 but 0 Int, 4 steps
";

#[test]
fn fields_of_and_over_var_sigs_hold_members_of_each_state() {
    for index in 0..3 {
        solve(FIELDS, index, Status::NoCounterexample);
    }
    solve(FIELDS, 3, Status::Instance);
    solve(FIELDS, 4, Status::NoInstance);
}

/// An abstract signature is the union of its `extends` children in each
/// state, and a static signature inside a var one stays a member of it in
/// every state (#207).
#[test]
fn abstract_var_sigs_and_static_sigs_inside_var_sigs_hold_in_each_state() {
    let abstract_var = "
abstract var sig A {}
var sig B, C extends A {}
check { always A = B + C } for 3 but 0 Int, 4 steps
run { some C and eventually (some B and no C) } for 3 but 0 Int, 4 steps
";
    solve(abstract_var, 0, Status::NoCounterexample);
    solve(abstract_var, 1, Status::Instance);
    let var_child = "
abstract sig A {}
var sig B extends A {}
sig C extends A {}
check { always B = B' } for 3 but 0 Int, 4 steps
";
    solve(var_child, 0, Status::NoCounterexample);
    let static_inside = "
var sig A {}
sig S extends A {}
check { always S in A } for 3 but 0 Int, 4 steps
run { some S and eventually no A } for 3 but 0 Int, 4 steps
run { some A and eventually no A } for 3 but 0 Int, 4 steps
";
    solve(static_inside, 0, Status::NoCounterexample);
    solve(static_inside, 1, Status::NoInstance);
    solve(static_inside, 2, Status::Instance);
}

/// The evaluator refuses a state where an abstract var signature holds an
/// atom of none of its children, or a static signature an atom outside its
/// var parent.
#[test]
fn the_evaluator_checks_abstract_and_nested_var_sigs_state_by_state() {
    let state =
        |pairs: &[(&str, &[&str])]| -> std::collections::BTreeMap<String, Vec<Vec<String>>> {
            pairs
                .iter()
                .map(|(name, atoms)| {
                    (
                        name.to_string(),
                        atoms.iter().map(|atom| vec![atom.to_string()]).collect(),
                    )
                })
                .collect()
        };
    let instance = |signatures: &[(&str, &[&str])], trace| ralloy::Instance {
        signatures: signatures
            .iter()
            .map(|(name, atoms)| {
                (
                    name.to_string(),
                    atoms.iter().map(|a| a.to_string()).collect(),
                )
            })
            .collect(),
        trace,
        back: Some(0),
        ..ralloy::Instance::default()
    };
    let abstract_var = Model::parse(
        "abstract var sig A {} var sig B, C extends A {} run {} for 2 but 0 Int, 2 steps",
    )
    .unwrap();
    let all = [("A", &["a0", "a1"][..]), ("B", &["a0"]), ("C", &["a1"])];
    let covered = instance(
        &all,
        vec![state(&[
            ("A", &["a0", "a1"]),
            ("B", &["a0"]),
            ("C", &["a1"]),
        ])],
    );
    let uncovered = instance(
        &all,
        vec![state(&[("A", &["a0", "a1"]), ("B", &["a0"]), ("C", &[])])],
    );
    assert_eq!(
        abstract_var
            .check_instance(0, &covered, 1_000_000)
            .unwrap()
            .status,
        CheckStatus::Matched
    );
    assert_eq!(
        abstract_var
            .check_instance(0, &uncovered, 1_000_000)
            .unwrap()
            .status,
        CheckStatus::Invalid
    );
    let nested =
        Model::parse("var sig A {} sig S extends A {} run {} for 2 but 0 Int, 2 steps").unwrap();
    let signatures = [("A", &["a0", "a1"][..]), ("S", &["a0"])];
    let inside = instance(&signatures, vec![state(&[("A", &["a0"])])]);
    let outside = instance(&signatures, vec![state(&[("A", &["a1"])])]);
    assert_eq!(
        nested.check_instance(0, &inside, 1_000_000).unwrap().status,
        CheckStatus::Matched
    );
    assert_eq!(
        nested
            .check_instance(0, &outside, 1_000_000)
            .unwrap()
            .status,
        CheckStatus::Invalid
    );
}
