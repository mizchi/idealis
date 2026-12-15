//! Commas between the statements of `update` (#323) answer as one
//! statement per line, under every checker.
#[path = "support/same_answers.rs"]
mod same_answers;
use same_answers::{answer, same_answers};

#[test]
fn commas_in_update_answer_as_newlines() {
    let found = same_answers("update-commas.ideal", "update-commas-newlines.ideal");
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&found, "ThreeMoves", checker),
            ("reachable".into(), "complete".into(), Some(3))
        );
        assert_eq!(answer(&found, "LastIsOther", checker).0, "holds");
    }
}
