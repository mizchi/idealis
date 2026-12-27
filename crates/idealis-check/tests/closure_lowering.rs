//! `closure` and `reachableFrom` under every checker (issue #287). The TLA+
//! lowering builds their fixpoints level by level; these models cover
//! nesting, quantifiers, sums, named entity members, transitions, temporal
//! properties, an enum much larger than the relation, and a long chain.
use idealis_check::{Answer, Budget, Coverage, Selection, Verdict};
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

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

/// What a checker answers to the question `K` of a model.
fn asked(source: &str, checker: &Selection) -> Answer {
    let model = idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let report = idealis_check::check(&model, "K", checker, Budget::default())
        .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    report.answers[0].clone()
}

fn agreed(source: &str, verdict: Verdict) {
    for checker in CHECKERS {
        let answer = asked(source, &Selection::Named(checker.into()));
        assert_eq!(answer.verdict, verdict, "{checker}: {answer:?}\n{source}");
    }
}

/// Five tiles, linked one after the other by `link`.
fn walk(question: &str) -> String {
    format!(
        "model Walk {{
  entity Tile = 1..5
  var at: one Tile
  var next: Tile -> lone Tile
  init {{ at = 1, next = {{}} }}
  behavior link() {{ update {{ next = map(t: Tile | select(u: Tile | u = t + 1)) }} }}
  {question}
  scope Int = 0..6
}}"
    )
}

/// The model has no atom at all, so that the levels cannot be counted by the
/// atoms of the model (#470).
#[test]
fn paths_through_a_range_sort_are_followed_to_their_end() {
    for (formula, verdict) in [
        ("after(reachableFrom(at, next)) = Tile", Verdict::Holds),
        ("after(at.closure(next)) = 2..5", Verdict::Holds),
        ("after(#closure(next)) = 10", Verdict::Holds),
        ("after(#reachableFrom(at, next)) < 5", Verdict::Violated),
        ("5 not in after(at.closure(next))", Verdict::Violated),
        (
            "all t: Tile | after(#reachableFrom(t, next + t -> t)) = 6 - t",
            Verdict::Holds,
        ),
    ] {
        agreed(
            &walk(&format!("transition K on link {{ {formula} }}")),
            verdict,
        );
    }
    for formula in [
        "reachableFrom(at, map(t: Tile | select(u: Tile | u = t + 1))) = Tile",
        "#closure(map(t: Tile | select(u: Tile | u = t + 1))) = 10",
        "reachableFrom(at, Tile -> Tile) = Tile",
    ] {
        agreed(
            &walk(&format!("invariant K {{ {formula} }}")),
            Verdict::Holds,
        );
    }
}

/// `explicit` answers these questions where no checker is named.
#[test]
fn a_goal_at_the_end_of_a_path_is_reached() {
    for question in [
        "eventually K with { weak link } { 5 in reachableFrom(at, next) }",
        "leads_to K with { weak link } { no next } { 5 in at.closure(next) }",
    ] {
        let answer = asked(&walk(question), &Selection::Auto);
        assert_eq!(answer.checker, "explicit");
        assert_eq!(answer.verdict, Verdict::Holds, "{answer:?}");
    }
}

#[test]
fn paths_through_records_are_followed_to_their_end() {
    let school = |formula: &str| {
        format!(
            "enum Level = A | B
data Grade = {{ oral: Level, written: Level }}
model School {{
  var link: Grade -> lone Grade
  init {{ link = {{}} }}
  behavior join(a: Grade, b: Grade, c: Grade, d: Grade) {{
    guard {{
      a.oral = A and a.written = A and b.oral = A and b.written = B
      c.oral = B and c.written = A and d.oral = B and d.written = B
    }}
    update {{ link = (a -> b) + (b -> c) + (c -> d) }}
  }}
  transition K on join {{ {formula} }}
  scope Int = 0..6
}}"
        )
    };
    for (formula, verdict) in [
        ("after(#reachableFrom(a, link)) = 4", Verdict::Holds),
        ("after(#reachableFrom(a, link)) < 4", Verdict::Violated),
        (
            "after(#reachableFrom(b, link + d -> a)) = 4",
            Verdict::Holds,
        ),
        (
            "after(#reachableFrom(a, map(g: Grade | g.link))) = 4",
            Verdict::Holds,
        ),
    ] {
        agreed(&school(formula), verdict);
    }
}

/// The records of a computed graph can hold integers outside the scope, so
/// that there are more of them than the sort has. Where the lowering cannot
/// count them, it says so rather than answer from a part of the paths.
#[test]
fn a_graph_that_leaves_the_scope_is_followed_or_an_error() {
    let steps = |edges: &str| {
        format!(
            "data Step = {{ at: Int }}
model Walk {{
  var from: one Step
  init {{ from = Step {{ at: 0 }} }}
  behavior stay() {{ update {{ from = from }} }}
  invariant K {{ #reachableFrom(from, {edges}) = 7 }}
  scope Int = 0..1
}}"
        )
    };
    let step = |n: i64| format!("Step {{ at: {n} }}");
    let rows: Vec<String> = (0..6)
        .map(|n| format!("({} -> {})", step(n), step(n + 1)))
        .collect();
    let values: Vec<String> = (0..6).map(step).collect();
    // Each row adds two values to the count.
    let counted = steps(&rows.join(" + "));
    // The rows of a map count as one.
    let mapped = steps(&format!(
        "map(s: {{{}}} | Step {{ at: s.at + 1 }})",
        values.join(", ")
    ));
    let verdict =
        |source: &str, checker: &str| asked(source, &Selection::Named(checker.into())).verdict;
    assert_eq!(verdict(&counted, "reference"), Verdict::Holds);
    assert_eq!(verdict(&counted, "explicit"), Verdict::Holds);
    assert_eq!(verdict(&mapped, "reference"), Verdict::Holds);
    assert_eq!(verdict(&mapped, "explicit"), Verdict::Error);
}
