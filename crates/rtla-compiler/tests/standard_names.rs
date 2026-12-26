//! An operator is in scope only if the module declares or imports it, as SANY
//! v1.7.4 has it. FiniteSets and Sequences use Naturals without exporting it.

use serde_json::Value;
use std::collections::BTreeMap;

type Verdict = Result<(), String>;

fn read(cases: &str) -> Vec<Value> {
    serde_json::from_str(cases).unwrap()
}

fn analyze<'a>(sources: impl IntoIterator<Item = (&'a str, &'a str)>) -> Verdict {
    let (mut root, mut dependencies) = (None, vec![]);
    for (name, source) in sources {
        let module = rtla::parse_module(source).unwrap();
        if name == "Order" {
            root = Some(module);
        } else {
            dependencies.push(module);
        }
    }
    rtla_compiler::analyze_modules(&root.unwrap(), &dependencies, true)
        .map_err(|error| error.message)
}

fn definition(extends: &str, expression: &str) -> String {
    let extends = match extends {
        "" => String::new(),
        names => format!("EXTENDS {names}\n"),
    };
    format!("---- MODULE Order ----\n{extends}A == {expression}\n====\n")
}

/// Every name that the standard modules export, below each set of imports.
#[test]
fn a_standard_name_needs_the_module_that_exports_it() {
    // SANY knows these operators; this frontend has no meaning for them.
    let mut unsupported = BTreeMap::from([
        ("IsFiniteSet({})", "IsFiniteSet"),
        ("Permutations({1})", "Permutations"),
        ("Print(1, 2)", "Print"),
        ("PrintT(1)", "PrintT"),
        ("ToString(1)", "ToString"),
    ]);
    let (mut accepted, mut located, mut unlocated) = (0, 0, 0);
    for case in read(include_str!(
        "../../../fixtures/standard-names/imports.json"
    )) {
        let expression = case["expression"].as_str().unwrap();
        let sets = |verdict: &str| -> Vec<String> {
            serde_json::from_value(case[verdict].clone()).unwrap()
        };
        let unsupported = unsupported.remove(expression);
        for extends in sets("accepted") {
            let result = analyze([("Order", definition(&extends, expression).as_str())]);
            let expected = match unsupported {
                Some(name) => Err(format!("unresolved module operator {name}")),
                None => Ok(()),
            };
            assert_eq!(result, expected, "EXTENDS {extends}: {expression}");
            accepted += 1;
        }
        for extends in sets("refused") {
            let result = analyze([("Order", definition(&extends, expression).as_str())]);
            let error = result.expect_err(&format!("EXTENDS {extends}: {expression}"));
            let line = if extends.is_empty() { 2 } else { 3 };
            if error.contains(&format!(
                ". Module Order, line {line}, column {}: ",
                case["column"]
            )) {
                located += 1;
            } else {
                // The linker knows these names and reports them on its own.
                assert!(
                    error.ends_with(" is not imported in its defining module")
                        || unsupported.is_some_and(|name| {
                            error == format!("unresolved module operator {name}")
                        }),
                    "EXTENDS {extends}: {expression}: {error}"
                );
                unlocated += 1;
            }
        }
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
    assert_eq!((accepted, located, unlocated), (96, 57, 151));
}

/// Other ways to bring an operator into scope, and every place that uses one.
#[test]
fn an_operator_is_visible_where_sany_sees_it() {
    let missing = |name: &str| format!("missing module {name}");
    let unimported = |name: &str| format!("operator {name} is not imported in its defining module");
    // An INSTANCE of a standard module is not supported, nor one that takes a
    // standard operator for a constant of the same name.
    let mut unsupported = BTreeMap::from([
        ("instance", missing("Naturals")),
        ("instance_integers", missing("Integers")),
        ("instance_local", missing("Naturals")),
        ("instance_named_member", missing("Naturals")),
        ("extends_module_instance", missing("Naturals")),
        (
            "with_operator_from_naturals",
            "missing INSTANCE substitution +".into(),
        ),
    ]);
    // An earlier pass refuses these too, with a message that has no position.
    let mut unlocated = BTreeMap::from([
        ("argument_cardinality", unimported("Cardinality")),
        ("argument_len", unimported("Len")),
        ("argument_append", unimported("Append")),
        ("apalache_len", unimported("Len")),
        ("apalache_plus", unimported("+")),
        ("extends_module_local_instance", missing("Naturals")),
        ("extends_module_named_instance", missing("Naturals")),
        ("imported_module_missing_none", unimported("+")),
        ("instance_finitesets", missing("FiniteSets")),
        ("instance_later", missing("Naturals")),
        ("instance_module_local", missing("Naturals")),
        ("instance_named", missing("Naturals")),
        ("instance_naturals_negative", missing("Naturals")),
        ("instance_sequences", missing("Sequences")),
        (
            "own_infix_with_naturals",
            "builtin or imported symbol +".into(),
        ),
        (
            "position_unbounded_exists",
            "unbounded module quantification".into(),
        ),
        ("undefined_assign", unimported(":=")),
        // SANY points at the member, and this frontend at the whole name.
        (
            "undefined_underscore_member",
            "Unknown operator: `_I!Op'. Module Order, line 3, column 6: not defined".into(),
        ),
        (
            "with_nat_missing",
            "missing INSTANCE substitution Nat".into(),
        ),
        (
            "with_operator_missing",
            "missing INSTANCE substitution +".into(),
        ),
    ]);
    for case in read(include_str!("../../../fixtures/standard-names/cases.json")) {
        let name = case["name"].as_str().unwrap();
        let modules = case["modules"].as_object().unwrap();
        let result = analyze(
            modules
                .iter()
                .map(|(name, source)| (name.as_str(), source.as_str().unwrap())),
        );
        if case["sany"]["verdict"] == "accepted" {
            let expected = unsupported.remove(name).map_or(Ok(()), Err);
            assert_eq!(result, expected, "{name}");
            continue;
        }
        let error = result.expect_err(name);
        if let Some(message) = unlocated.remove(name) {
            assert_eq!(error, message, "{name}");
            continue;
        }
        let place = format!(
            ". Module {}, line {}, column {}: ",
            case["sany"]["module"].as_str().unwrap(),
            case["sany"]["line"],
            case["sany"]["column"]
        );
        assert!(
            error.contains(&place),
            "{name}: {error}; SANY: {}",
            case["sany"]
        );
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
    assert!(unlocated.is_empty(), "{unlocated:?}");
}
