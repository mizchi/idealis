//! Scopes ralloy derives the way Alloy 6.2.0's ScopeComputer does (#211).
//! The answers these scopes give are replayed against Alloy in the `scopes`
//! oracle group; the refusals below were each checked to be errors in Alloy.
use ralloy::Model;
use std::collections::BTreeMap;

fn scopes(source: &str) -> BTreeMap<String, (usize, bool)> {
    let model = Model::parse(source).unwrap();
    model.commands()[0]
        .scope
        .signatures
        .iter()
        .map(|signature| (signature.name.clone(), (signature.maximum, signature.exact)))
        .collect()
}

fn refusal(source: &str) -> String {
    match Model::parse(source) {
        Ok(_) => panic!("accepted: {source}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn an_abstract_signature_is_the_sum_of_its_scoped_children() {
    let scopes = scopes(
        "sig Component {}
         abstract sig Capability {}
         one sig Read, Write extends Capability {}
         run { some Component } for 2 Component",
    );
    assert_eq!(scopes["Component"], (2, false));
    assert_eq!(scopes["Capability"], (2, false));
    assert_eq!(scopes["Read"], (1, true));
    assert_eq!(scopes["Write"], (1, true));
}

#[test]
fn the_one_unscoped_child_gets_what_its_parent_leaves() {
    let source =
        |scope: &str| format!("abstract sig A {{}} sig B, C extends A {{}} run {{}} for {scope}");
    let given = scopes(&source("3 but 2 B"));
    assert_eq!(
        (given["A"], given["B"], given["C"]),
        ((3, false), (2, false), (1, false))
    );
    let given = scopes(&source("3 but 3 A, 1 B"));
    assert_eq!(given["C"], (2, false));
    // Alloy leaves nothing rather than a negative count.
    let given = scopes(&source("2 but 3 B"));
    assert_eq!(given["C"], (0, false));
    let given = scopes("abstract sig A {} lone sig L extends A {} sig B extends A {} run {} for 3");
    assert_eq!((given["L"], given["B"]), ((1, false), (2, false)));
}

#[test]
fn nested_abstract_signatures_add_up_from_the_leaves() {
    let scopes = scopes(
        "sig Root {}
         abstract sig Kind {}
         abstract sig Group extends Kind {}
         one sig X, Y extends Group {}
         one sig Z extends Kind {}
         lone sig Spare extends Kind {}
         run {} for 1 Root",
    );
    assert_eq!(scopes["Group"], (2, false));
    assert_eq!(scopes["Kind"], (4, false));
}

#[test]
fn an_enum_is_as_large_as_its_members() {
    let scopes = scopes("enum Color { Red, Green } sig Light {} run {} for 2 Light");
    assert_eq!(scopes["Color"], (2, false));
}

#[test]
fn a_signature_alloy_cannot_scope_is_still_refused() {
    assert!(refusal("sig A {} sig B {} run {} for 2 A").contains("missing scope for B"));
    // The parent has no scope and its only child none either.
    assert!(
        refusal("sig L {} abstract sig Part {} sig Bolt extends Part {} run {} for 2 L, 0 Int")
            .contains("missing scope for Part")
    );
    // Two unscoped children leave the abstract parent unknown.
    assert!(
        refusal("abstract sig A {} sig B, C extends A {} run {} for 1 B")
            .contains("missing scope for A")
    );
}
