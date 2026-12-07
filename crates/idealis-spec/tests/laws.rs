//! `law`: a rule with its authority, limits and examples (plan 0145).
use idealis_spec::{ExampleExpect, compile_specification, from_json};

const SOURCE: &str = r#"
specification "library" {
  name = "Library"
  model = "fixtures/law-examples/library/library.ideal"

  term "copy" {
    kind = entity
    name = "copy"
    description = "A copy held by the library."
  }

  law #LOAN-IS-RECORDED {
    text = { en: "Every lent copy is in the loan record.", ja: "貸出中の本は貸出記録に載っている。" }
    authority = "docs/ideal-tutorial.md"
    assumes = "Copies are never destroyed."
    limits = { en: "Only one copy is checked." }
    terms = ["copy"]
    claim LoanIsRecorded holds
    rejects "unrecorded loan" {
      state { borrower = Copy0 -> Aki, everBorrowed = none }
    }
    admits "recorded loan" {
      state { borrower = Copy0 -> Aki + Copy1 -> Ren, everBorrowed = Copy0 + Copy1 }
    }
  }

  law #RETURN-KEEPS-RECORD {
    text = "Returning a copy keeps the loan record."
    authority = "docs/ideal-tutorial.md"
    limits = "Only giveBack is checked."
    terms = ["copy"]
    claim ReturnKeepsRecord holds
    rejects "erased on return" {
      step giveBack(c = Copy0, m = Aki) {
        before { everBorrowed = Copy0 }
        after { everBorrowed = none }
      }
    }
  }
}
"#;

#[test]
fn a_law_lowers_to_a_rule_with_its_record() {
    let value = compile_specification(SOURCE).unwrap();
    let spec = from_json(&value.to_string()).unwrap();
    let rule = &spec.rules[0];
    assert_eq!(rule.id, "LOAN-IS-RECORDED");
    assert_eq!(rule.claims[0].check, "LoanIsRecorded");
    let law = rule.law.as_ref().expect("a law record");
    assert_eq!(law.authority["default"], "docs/ideal-tutorial.md");
    assert_eq!(
        law.assumes.as_ref().unwrap()["default"],
        "Copies are never destroyed."
    );
    assert_eq!(law.limits["en"], "Only one copy is checked.");

    let [rejects, admits] = law.examples.as_slice() else {
        panic!("two examples")
    };
    assert_eq!(rejects.name, "unrecorded loan");
    assert_eq!(rejects.expect, ExampleExpect::Rejects);
    let state = rejects.state.as_ref().unwrap();
    assert_eq!(
        state["borrower"].iter().collect::<Vec<_>>(),
        [&vec!["Copy0".to_owned(), "Aki".to_owned()]]
    );
    assert!(state["everBorrowed"].is_empty());
    assert_eq!(admits.expect, ExampleExpect::Admits);
    assert_eq!(admits.state.as_ref().unwrap()["everBorrowed"].len(), 2);

    let step = spec.rules[1].law.as_ref().unwrap().examples[0]
        .step
        .as_ref()
        .unwrap();
    assert_eq!(step.action, "giveBack");
    assert_eq!(step.args["c"], "Copy0");
    assert_eq!(step.before["everBorrowed"].len(), 1);
    assert!(step.after["everBorrowed"].is_empty());
}

#[test]
fn a_plain_rule_has_no_law_record() {
    let source = SOURCE.replacen("law #LOAN", "rule #LOAN", 1);
    let source = source
        .replace("    authority = \"docs/ideal-tutorial.md\"\n    assumes = \"Copies are never destroyed.\"\n    limits = { en: \"Only one copy is checked.\" }\n", "");
    let start = source.find("    rejects \"unrecorded").unwrap();
    let end = source.find("  law #RETURN").unwrap();
    let source = format!("{}  }}\n\n{}", &source[..start], &source[end..]);
    let spec = from_json(&compile_specification(&source).unwrap().to_string()).unwrap();
    assert!(spec.rules[0].law.is_none());
    assert!(spec.rules[1].law.is_some());
}

#[test]
fn a_law_needs_its_record_and_exactly_one_target() {
    let cases = [
        (
            "authority",
            "    authority = \"docs/ideal-tutorial.md\"\n    assumes",
            "    assumes",
        ),
        (
            "limits",
            "    limits = { en: \"Only one copy is checked.\" }\n",
            "",
        ),
        ("claim", "    claim LoanIsRecorded holds\n", ""),
        (
            "one claim",
            "    claim LoanIsRecorded holds\n",
            "    claim LoanIsRecorded holds\n    claim RenNeverBorrows holds\n",
        ),
        (
            "clause",
            "    claim LoanIsRecorded holds\n",
            "    clause \"a\" { text = \"x\" claim LoanIsRecorded holds }\n",
        ),
        (
            "integration",
            "    claim LoanIsRecorded holds\n",
            "    integration LoanIsRecorded holds\n",
        ),
        (
            "example name",
            "admits \"recorded loan\"",
            "admits \"unrecorded loan\"",
        ),
        (
            "empty state",
            "state { borrower = Copy0 -> Aki, everBorrowed = none }",
            "state { }",
        ),
        (
            "duplicate var",
            "everBorrowed = none }",
            "everBorrowed = none, everBorrowed = none }",
        ),
        (
            "triple",
            "Copy0 -> Aki, everBorrowed = none",
            "Copy0 -> Aki -> Ren, everBorrowed = none",
        ),
        (
            "rule field on law",
            "    terms = [\"copy\"]\n    claim LoanIsRecorded",
            "    terms = [\"copy\"]\n    reviewed = \"x\"\n    claim LoanIsRecorded",
        ),
        (
            "duplicate id",
            "law #RETURN-KEEPS-RECORD",
            "law #LOAN-IS-RECORDED",
        ),
    ];
    for (name, before, after) in cases {
        assert!(SOURCE.contains(before), "{name}: fixture text");
        let result = compile_specification(&SOURCE.replacen(before, after, 1));
        assert!(result.is_err(), "{name}: accepted");
    }
}

#[test]
fn an_unformalized_law_keeps_its_reason_and_has_no_examples() {
    let source = SOURCE.replacen(
        "    claim LoanIsRecorded holds\n",
        "    unformalized = \"Prose only\"\n",
        1,
    );
    let start = source.find("    rejects \"unrecorded").unwrap();
    let end = source.find("  law #RETURN").unwrap();
    let source = format!("{}  }}\n\n{}", &source[..start], &source[end..]);
    let spec = from_json(&compile_specification(&source).unwrap().to_string()).unwrap();
    assert_eq!(spec.rules[0].unformalized.as_deref(), Some("Prose only"));
    assert!(spec.rules[0].law.as_ref().unwrap().examples.is_empty());

    // Examples need a claim to judge them.
    let with_examples = SOURCE.replacen(
        "    claim LoanIsRecorded holds\n",
        "    unformalized = \"Prose only\"\n",
        1,
    );
    assert!(compile_specification(&with_examples).is_err());
}

#[test]
fn an_example_value_can_be_a_negative_integer() {
    let source = SOURCE.replacen(
        "state { borrower = Copy0 -> Aki, everBorrowed = none }",
        "state { borrower = Copy0 -> Aki, everBorrowed = none, balance = -1 + 2 }",
        1,
    );
    let spec = from_json(&compile_specification(&source).unwrap().to_string()).unwrap();
    let state = spec.rules[0].law.as_ref().unwrap().examples[0]
        .state
        .as_ref()
        .unwrap();
    assert_eq!(
        state["balance"].iter().collect::<Vec<_>>(),
        [&vec!["-1".to_owned()], &vec!["2".to_owned()]]
    );
}

#[test]
fn a_law_read_from_json_needs_exactly_one_claim() {
    // The parser refuses these; JSON written another way is checked too.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let compiled = compile_specification(SOURCE).unwrap();
    let rule = |value: &serde_json::Value| value["spec"]["rules"][0].clone();
    let mut two = compiled.clone();
    let claim = rule(&compiled)["claims"][0].clone();
    let mut second = claim.clone();
    second["check"] = serde_json::json!("RenNeverBorrows");
    two["spec"]["rules"][0]["claims"] = serde_json::json!([claim, second]);
    let mut in_clause = compiled.clone();
    in_clause["spec"]["rules"][0]["claims"] = serde_json::json!([]);
    in_clause["spec"]["rules"][0]["clauses"] = serde_json::json!([
        {"id": "ONLY", "text": {"default": "Only clause."}, "claim": claim}
    ]);
    for (name, value) in [("two claims", two), ("a clause claim", in_clause)] {
        let spec = from_json(&value.to_string()).unwrap();
        let problems = idealis_spec::links(&spec, &root);
        assert!(
            problems
                .iter()
                .any(|problem| problem.check == "D4"
                    && problem.message.contains("exactly one claim")),
            "{name}: {problems:?}"
        );
    }
}
