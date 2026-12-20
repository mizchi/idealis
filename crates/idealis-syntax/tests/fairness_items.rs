//! The items of `with { … }` are separated like every other block: by
//! spaces, line breaks or commas, with a trailing comma allowed (#326).

fn temporal(fairness: &str) -> idealis_syntax::Model {
    let source = format!(
        "model M {{\n  var x: one Bool\n  init {{ x = false }}\n  behavior a() {{ update {{ x = true }} }}\n  behavior b() {{ update {{ x = false }} }}\n  leads_to L with {{ {fairness} }} {{ not x }} {{ x }}\n}}\n"
    );
    idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{fairness}: {error}"))
}

#[test]
fn fairness_items_take_commas_like_other_blocks() {
    let spaced = temporal("weak a strong b");
    for written in [
        "weak a, strong b",
        "weak a,\n    strong b,",
        "weak a\n    strong b",
    ] {
        let model = temporal(written);
        assert_eq!(
            format!("{:?}", model.temporal[0].fairness),
            format!("{:?}", spaced.temporal[0].fairness),
            "{written}"
        );
    }
}

#[test]
fn a_fairness_list_does_not_start_with_or_repeat_a_comma() {
    for written in [", weak a", "weak a,, strong b"] {
        let source = format!(
            "model M {{\n  var x: one Bool\n  init {{ x = false }}\n  behavior a() {{ update {{ x = true }} }}\n  leads_to L with {{ {written} }} {{ not x }} {{ x }}\n}}\n"
        );
        assert!(idealis_syntax::parse(&source).is_err(), "{written}");
    }
}
