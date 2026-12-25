//! A name is in scope only after its declaration, as SANY v1.7.4 has it.

use serde_json::Value;
use std::collections::BTreeMap;

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!(
        "../../../fixtures/declaration-order/cases.json"
    ))
    .unwrap()
}

fn analyze(case: &Value) -> Result<(), rtla_compiler::CompileError> {
    let mut root = None;
    let mut dependencies = vec![];
    for (name, source) in case["modules"].as_object().unwrap() {
        let module = rtla::parse_module(source.as_str().unwrap()).unwrap();
        if name == "Order" {
            root = Some(module);
        } else {
            dependencies.push(module);
        }
    }
    rtla_compiler::analyze_modules(&root.unwrap(), &dependencies, true)
}

/// Inputs that SANY accepts and this frontend refuses for another reason: it
/// has no name that is bound in one place and defined in another.
fn unsupported() -> BTreeMap<&'static str, &'static str> {
    let bound = "duplicate bound name C";
    let parameter = "duplicate lexical parameter C";
    BTreeMap::from([
        ("bound_repeats_outer_name_later", bound),
        ("bound_same_name_later", bound),
        ("bound_tuple_same_name_later", bound),
        ("choose_same_name_later", bound),
        ("filter_same_name_later", bound),
        ("function_head_same_name_later", bound),
        ("function_same_name_later", bound),
        ("map_same_name_later", bound),
        ("unbounded_choose_same_name_later", bound),
        ("lambda_same_name_later", parameter),
        ("operator_parameter_same_name_later", parameter),
        ("parameter_same_name_later", parameter),
        ("let_local_same_name_later", "duplicate LET definition C"),
        (
            "instance_parameter_same_name_later",
            "conflicting INSTANCE parameter C",
        ),
    ])
}

/// Inputs that SANY refuses and an earlier pass of this frontend refuses too,
/// with a message that has no position.
fn unlocated() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("bound_set_same_name_later", "duplicate bound name S"),
        ("bound_uses_itself", "unresolved module identifier c"),
        (
            "instance_implicit_extended_later",
            "INSTANCE variable substitution requires a state variable",
        ),
        (
            "instance_unnamed_hidden_local",
            "unresolved module identifier Hidden",
        ),
        (
            "instance_uses_instance_later",
            "unresolved module identifier J!Top",
        ),
        (
            "let_definition_name_as_module_later",
            "duplicate LET definition C",
        ),
        ("sibling_let_not_visible", "unresolved module identifier c"),
        ("unknown_name", "unresolved module identifier Missing"),
        ("used_after_same_bound_name", "duplicate bound name C"),
        ("used_after_same_let_name", "duplicate LET definition C"),
        (
            "used_after_same_parameter_name",
            "duplicate lexical parameter C",
        ),
        (
            "used_beside_same_lambda_name",
            "duplicate lexical parameter C",
        ),
    ])
}

#[test]
fn every_order_that_sany_refuses_is_refused() {
    let cases = cases();
    let refused: Vec<_> = cases
        .iter()
        .filter(|case| case["sany"]["verdict"] == "refused")
        .collect();
    assert_eq!(refused.len(), 75);
    let accepted: Vec<_> = refused
        .iter()
        .filter(|case| analyze(case).is_ok())
        .map(|case| case["name"].as_str().unwrap())
        .collect();
    assert!(accepted.is_empty(), "accepted: {accepted:#?}");
}

#[test]
fn every_order_that_sany_accepts_is_accepted() {
    let mut unsupported = unsupported();
    let cases = cases();
    let accepted: Vec<_> = cases
        .iter()
        .filter(|case| case["sany"]["verdict"] == "accepted")
        .collect();
    assert_eq!(accepted.len(), 48);
    for case in accepted {
        let name = case["name"].as_str().unwrap();
        match (analyze(case), unsupported.remove(name)) {
            (Ok(()), None) => {}
            (Err(error), Some(reason)) => assert_eq!(error.message, reason, "{name}"),
            (result, reason) => panic!("{name}: {result:?}, expected {reason:?}"),
        }
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

/// Every diagnostic but the `unlocated` ones names the line that SANY names.
#[test]
fn an_early_use_is_reported_where_sany_reports_it() {
    let mut unlocated = unlocated();
    let cases = cases();
    for case in cases
        .iter()
        .filter(|case| case["sany"]["verdict"] == "refused")
    {
        let name = case["name"].as_str().unwrap();
        let error = analyze(case).unwrap_err();
        if let Some(message) = unlocated.remove(name) {
            assert_eq!(error.message, message, "{name}");
            continue;
        }
        let place = format!(
            ". Module {}, line {}, column ",
            case["sany"]["module"].as_str().unwrap(),
            case["sany"]["line"]
        );
        assert!(
            error.message.contains(&place),
            "{name}: {error}; SANY: {}",
            case["sany"]
        );
    }
    assert!(unlocated.is_empty(), "{unlocated:?}");
}

#[test]
fn an_early_use_explains_where_the_name_is_declared() {
    let message = |body: &str| {
        let source = format!("---- MODULE Order ----\nEXTENDS Naturals\n{body}\n====\n");
        rtla_compiler::analyze_modules(&rtla::parse_module(&source).unwrap(), &[], true)
            .unwrap_err()
            .message
    };
    assert_eq!(
        message("A == 1 + B\nB == 1"),
        "Unknown operator: `B'. Module Order, line 3, column 10: declared later, at line 4"
    );
    assert_eq!(
        message("F(n) == IF n = 0 THEN 0 ELSE F(n - 1)"),
        "Unknown operator: `F'. Module Order, line 3, column 30: used in its own declaration, at line 3"
    );
}

/// TLC reads only the modules that the root extends or instantiates, so what
/// else a caller passes cannot change the verdict, not even a cyclic import.
#[test]
fn modules_that_the_root_does_not_import_are_not_read() {
    let analyze = |root: &str, others: &[&str]| {
        let others: Vec<_> = others
            .iter()
            .map(|source| rtla::parse_module(source).unwrap())
            .collect();
        rtla_compiler::analyze_modules(&rtla::parse_module(root).unwrap(), &others, true)
    };
    let cycle = [
        "---- MODULE A ----\nEXTENDS B\n====\n",
        "---- MODULE B ----\nEXTENDS A\n====\n",
    ];
    let late = "---- MODULE Late ----\nUse == Name\nName == 1\n====\n";
    let root = |body: &str| format!("---- MODULE Order ----\n{body}\n====\n");
    analyze(&root("Top == 1"), &[cycle[0], cycle[1], late]).unwrap();

    let error = analyze(&root("EXTENDS A"), &cycle).unwrap_err();
    assert!(error.message.contains("cyclic module import"), "{error}");
    // An import counts wherever it is written, and through other modules.
    let through = "---- MODULE Through ----\nEXTENDS Late\n====\n";
    for body in [
        "EXTENDS Through",
        "INSTANCE Through",
        "I == INSTANCE Through",
        "LOCAL I == INSTANCE Through",
        "Top == LET I == INSTANCE Through IN 1",
    ] {
        let error = analyze(&root(body), &[through, late]).unwrap_err();
        assert!(
            error
                .message
                .starts_with("Unknown operator: `Name'. Module Late, line 2,"),
            "{body}: {error}"
        );
    }
}

/// The two models that TLC v1.7.4 stopped at with exit code 150, and that this
/// frontend checked as complete.
#[test]
fn the_recorded_forward_references_are_refused() {
    for source in [
        include_str!(
            "../../../fixtures/tlc-operator-sharing/sharing-prime-forward-reference/Differential.tla"
        ),
        include_str!(
            "../../../fixtures/tlc-operator-sharing/sharing-enabled-forward-reference/Differential.tla"
        ),
    ] {
        let error = rtla_compiler::analyze_modules(&rtla::parse_module(source).unwrap(), &[], true)
            .unwrap_err();
        assert_eq!(
            error.message,
            "Unknown operator: `Act'. Module Differential, line 5, column 9: declared later, at line 7"
        );
    }
}
