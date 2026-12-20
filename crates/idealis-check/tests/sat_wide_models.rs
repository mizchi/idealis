// SAT answers a model whose lowered step relation is long: one disjunct per
// behavior and the frame of every var (issue #303). Before, ralloy refused
// the step fact of this model, 60 behaviors long, with "expression exceeds
// 512 tokens". The answer matches the reference checker's.
use idealis_check::{Budget, Selection, Verdict};

const BEHAVIORS: usize = 60;

fn wide() -> idealis_model::Model {
    let mut source = String::from(
        "model Wide {\n\
         entity W\n\
         var done: set W\n\
         var seen: set W\n\
         init { no done no seen }\n",
    );
    for index in 0..BEHAVIORS {
        source.push_str(&format!(
            "behavior mark{index}(w: W) {{ guard {{ w not in done }} update {{ done = done + w }} }}\n"
        ));
    }
    source.push_str(
        "invariant SeenStaysEmpty { no seen }\n\
         invariant FewDone { #done < 2 }\n\
         reachable AllDone { #done = 3 }\n\
         reachable SeenSome { some seen }\n\
         scope W = 3, steps = 3\n}\n",
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn verdict(model: &idealis_model::Model, question: &str, checker: &str) -> Verdict {
    let report = idealis_check::check(
        model,
        question,
        &Selection::Named(checker.into()),
        Budget::default(),
    )
    .unwrap_or_else(|error| panic!("{checker} {question}: {error}"));
    let answer = report.answers.into_iter().next().unwrap();
    assert_eq!(answer.detail, None, "{checker} {question}");
    answer.verdict
}

#[test]
fn sat_answers_a_wide_model_like_the_reference() {
    let model = wide();
    for (question, expected) in [
        ("SeenStaysEmpty", Verdict::Holds),
        ("FewDone", Verdict::Violated),
        ("AllDone", Verdict::Reachable),
        ("SeenSome", Verdict::Unreachable),
    ] {
        assert_eq!(
            verdict(&model, question, "reference"),
            expected,
            "{question}"
        );
        assert_eq!(verdict(&model, question, "sat"), expected, "{question}");
    }
}
