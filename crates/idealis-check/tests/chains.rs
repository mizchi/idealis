//! Chains of order comparisons in one direction (#323) answer as the
//! comparisons written out with `and`, in conditions and in `where`.
#[path = "support/same_answers.rs"]
mod same_answers;
use same_answers::{answer, same_answers};

#[test]
fn chains_answer_as_the_comparisons_written_out() {
    let found = same_answers("chains.ideal", "chains-expanded.ideal");
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(answer(&found, "Ordered", checker).0, "holds");
        assert_eq!(
            answer(&found, "LevelBelowTwo", checker),
            ("violated".into(), "complete".into(), Some(3))
        );
        assert_eq!(
            answer(&found, "Caught", checker),
            ("reachable".into(), "complete".into(), Some(2))
        );
    }
}
