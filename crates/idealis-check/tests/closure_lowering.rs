//! `closure` and `reachableFrom` under every checker (issue #287). The TLA+
//! lowering builds their fixpoints level by level; these models cover
//! nesting, quantifiers, sums, named entity members, transitions, temporal
//! properties, an enum much larger than the relation, and a long chain.
use idealis_check::{Budget, Coverage, Selection, Verdict};
use std::path::PathBuf;

fn fixture(name: &str) -> idealis_model::Model {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure-lowering")
        .join(name);
    idealis_model::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every checker answers every question, explicit answers it completely,
/// and no two definite answers disagree.
fn answers(name: &str) -> Vec<(String, Verdict)> {
    let model = fixture(name);
    let mut explicit = Vec::new();
    for question in idealis_check::questions(&model) {
        let report =
            idealis_check::check(&model, &question.name, &Selection::All, Budget::default())
                .unwrap();
        assert!(
            !report.disagreement,
            "{name} {}: {:?}",
            question.name, report.answers
        );
        for answer in &report.answers {
            assert_ne!(answer.verdict, Verdict::Error, "{name}: {answer:?}");
        }
        let answer = report
            .answers
            .iter()
            .find(|answer| answer.checker == "explicit")
            .unwrap_or_else(|| panic!("{name} {}: no explicit answer", question.name));
        assert_eq!(answer.coverage, Coverage::Complete, "{name}: {answer:?}");
        assert!(
            !matches!(answer.verdict, Verdict::Unknown),
            "{name}: {answer:?}"
        );
        explicit.push((question.name.clone(), answer.verdict.clone()));
    }
    explicit
}

#[test]
fn closures_agree_across_checkers() {
    for name in ["paths.ideal", "named-cycle.ideal", "sum-closure.ideal"] {
        answers(name);
    }
}

#[test]
fn a_relation_on_a_large_enum_is_answered_by_the_explicit_checker() {
    // 80 nodes, two of them linked: rtlc refused one level per atom of
    // the model with "Safety evaluation nesting exceeds 256".
    assert_eq!(
        answers("sparse-domain.ideal"),
        [
            ("ClosureSmall".to_owned(), Verdict::Holds),
            ("ReachSmall".to_owned(), Verdict::Holds),
            (idealis_model::DECLARATIONS.to_owned(), Verdict::Holds),
        ]
    );
}

#[test]
fn a_chain_of_forty_nodes_on_a_large_enum_is_followed_to_its_end() {
    assert_eq!(
        answers("long-chain.ideal"),
        [
            ("ChainReachesItsEnd".to_owned(), Verdict::Holds),
            ("ClosureReachesItsEnd".to_owned(), Verdict::Holds),
            ("ExtensionIsReached".to_owned(), Verdict::Holds),
            ("NothingPastTheChain".to_owned(), Verdict::Holds),
            ("ExtendedChain".to_owned(), Verdict::Reachable),
            (idealis_model::DECLARATIONS.to_owned(), Verdict::Holds),
        ]
    );
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// TLC's verdicts in tlc.json were recorded for exactly the text these
/// models lower to now; rerun evals/experiments/closure-lowering/tlc.sh
/// after changing the lowering.
#[test]
fn tlc_agrees_with_the_explicit_checker_on_the_current_lowerings() {
    let oracle: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/closure-lowering/tlc.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let rows = oracle["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 37);
    for row in rows {
        let file = row["model"].as_str().unwrap();
        let question = row["question"].as_str().unwrap();
        let model = fixture(file);
        let (source, _) = idealis_model::to_tla(&model, question).unwrap();
        let source = source.replacen(
            &format!("MODULE {} ", model.name),
            &format!("MODULE {}_{question} ", model.name),
            1,
        );
        assert_eq!(
            sha256_hex(source.as_bytes()),
            row["tlaSha256"],
            "{file} {question}"
        );
        let report = idealis_check::check(
            &model,
            question,
            &Selection::Named("explicit".to_owned()),
            Budget::default(),
        )
        .unwrap();
        let found = match report.answers[0].verdict {
            Verdict::Violated | Verdict::Reachable => "found",
            Verdict::Holds | Verdict::Unreachable => "none",
            ref other => panic!("{file} {question}: explicit answered {other:?}"),
        };
        assert_eq!(row["tlc"], found, "{file} {question}");
    }
}
