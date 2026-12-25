//! The consistency rules between the checkers' answers to one question
//! (issue #286). They read the answers only; no checker's search is reused.
use serde::{Deserialize, Serialize};

/// One checker's answer to a question, or why it gave none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub checker: String,
    pub verdict: Verdict,
    pub coverage: Cover,
    pub depth: Option<usize>,
    pub detail: Option<String>,
    /// The path the answer carries itself (SAT, issue #300), as the
    /// answer's JSON writes it.
    #[serde(default)]
    pub trace: Option<serde_json::Value>,
    /// The parameter values of an `always reachable` property that lack a
    /// path (#448), as the answer's JSON writes them.
    #[serde(default)]
    pub lacking: Vec<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Holds,
    Violated,
    Reachable,
    Unreachable,
    Empty,
    Unknown,
    Error,
    Unsupported,
    Panic,
    /// The config does not select the question (#283): not run, not a
    /// verdict, never compared.
    Skipped,
}

impl Verdict {
    /// A verdict about the model, as opposed to a non-answer.
    pub fn decided(self) -> bool {
        matches!(
            self,
            Self::Holds | Self::Violated | Self::Reachable | Self::Unreachable | Self::Empty
        )
    }

    fn witness(self) -> bool {
        matches!(self, Self::Violated | Self::Reachable)
    }

    fn negative(self) -> bool {
        matches!(self, Self::Holds | Self::Unreachable)
    }
}

/// `Bounded(k)` claims every trace of at most `k` steps (transitions) from
/// an initial state, which is what issue #284 says `steps = k` means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
    Complete,
    Bounded(usize),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// Two complete answers give different verdicts.
    CompleteVerdict,
    /// Two complete witnesses give different shortest depths.
    CompleteDepth,
    /// Two complete violations name different parameter values, or the same
    /// ones with another depth or count (#448).
    CompleteValues,
    /// A bounded holds/unreachable at `k` beside a witness at depth <= k.
    BoundedNegative,
    /// A bounded witness beside a complete holds/unreachable/empty.
    BoundedWitness,
    /// A deadlock question answered within a `steps` bound: the states of
    /// the last level are not expanded, so a bound cannot answer it (#274).
    BoundedDeadlock,
    /// A bounded witness deeper than its bound, or shallower than a
    /// complete search's shortest witness (issue #300). A SAT instance need
    /// not be the shortest, so a deeper one is no contradiction.
    BoundedDepth,
    /// An answer `check_with` replaced with an error because it contradicts
    /// the checker's declaration or the question (review of #302).
    InvalidAnswer,
    /// A checker panicked.
    Panic,
    /// A counterexample does not replay in the reference checker.
    Replay,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    pub rule: Rule,
    /// The checker the rule blames first: the bounded one for the bounded
    /// rules, the panicking or replayed one, else the first of the pair.
    pub checker: String,
    pub other: Option<String>,
    pub detail: String,
}

/// Every rule the answers to one question break; `deadlock` marks a
/// `deadlock` property.
pub fn violations(replies: &[Reply], deadlock: bool) -> Vec<Violation> {
    let mut found = Vec::new();
    for reply in replies {
        if reply.verdict.witness()
            && let (Cover::Bounded(steps), Some(depth)) = (reply.coverage, reply.depth)
            && depth > steps
        {
            found.push(Violation {
                rule: Rule::BoundedDepth,
                checker: reply.checker.clone(),
                other: None,
                detail: format!(
                    "{:?} at depth {depth}, bounded steps {steps}",
                    reply.verdict
                ),
            });
        }
        if deadlock
            && reply.verdict.decided()
            && let Cover::Bounded(steps) = reply.coverage
        {
            found.push(Violation {
                rule: Rule::BoundedDeadlock,
                checker: reply.checker.clone(),
                other: None,
                detail: format!("{:?} bounded steps {steps}", reply.verdict),
            });
        }
        if reply.verdict == Verdict::Error
            && reply
                .detail
                .as_deref()
                .is_some_and(|detail| idealis_check::INVALID_ANSWERS.contains(&detail))
        {
            found.push(Violation {
                rule: Rule::InvalidAnswer,
                checker: reply.checker.clone(),
                other: None,
                detail: reply.detail.clone().unwrap_or_default(),
            });
        }
        if reply.verdict == Verdict::Panic {
            found.push(Violation {
                rule: Rule::Panic,
                checker: reply.checker.clone(),
                other: None,
                detail: reply.detail.clone().unwrap_or_default(),
            });
        }
    }
    for (i, a) in replies.iter().enumerate() {
        for (j, b) in replies.iter().enumerate() {
            if i == j || !a.verdict.decided() || !b.verdict.decided() {
                continue;
            }
            let blame = |rule, detail: String| Violation {
                rule,
                checker: a.checker.clone(),
                other: Some(b.checker.clone()),
                detail,
            };
            // Unordered pairs once for the symmetric rule.
            if i < j && a.coverage == Cover::Complete && b.coverage == Cover::Complete {
                if a.verdict != b.verdict {
                    found.push(blame(
                        Rule::CompleteVerdict,
                        format!(
                            "{} {:?} vs {} {:?}",
                            a.checker, a.verdict, b.checker, b.verdict
                        ),
                    ));
                } else if a.verdict.witness()
                    && let (Some(x), Some(y)) = (a.depth, b.depth)
                    && x != y
                {
                    found.push(blame(
                        Rule::CompleteDepth,
                        format!("{} depth {x} vs {} depth {y}", a.checker, b.checker),
                    ));
                } else if a.lacking != b.lacking {
                    let shown = |reply: &Reply| {
                        serde_json::to_string(&reply.lacking).expect("serializable values")
                    };
                    found.push(blame(
                        Rule::CompleteValues,
                        format!(
                            "{} lacks {} vs {} {}",
                            a.checker,
                            shown(a),
                            b.checker,
                            shown(b)
                        ),
                    ));
                }
            }
            if let Cover::Bounded(steps) = a.coverage {
                if a.verdict.negative()
                    && b.verdict.witness()
                    && let Some(depth) = b.depth
                    && depth <= steps
                {
                    found.push(blame(
                        Rule::BoundedNegative,
                        format!(
                            "{} {:?} bounded steps {steps}, {} {:?} at depth {depth}",
                            a.checker, a.verdict, b.checker, b.verdict
                        ),
                    ));
                }
                if a.verdict == b.verdict
                    && a.verdict.witness()
                    && b.coverage == Cover::Complete
                    && let (Some(depth), Some(shortest)) = (a.depth, b.depth)
                    && depth < shortest
                {
                    found.push(blame(
                        Rule::BoundedDepth,
                        format!(
                            "{} {:?} at depth {depth}, {} shortest at depth {shortest}",
                            a.checker, a.verdict, b.checker
                        ),
                    ));
                }
                if a.verdict.witness()
                    && b.coverage == Cover::Complete
                    && (b.verdict.negative() || b.verdict == Verdict::Empty)
                {
                    found.push(blame(
                        Rule::BoundedWitness,
                        format!(
                            "{} {:?} bounded steps {steps}, {} {:?} complete",
                            a.checker, a.verdict, b.checker, b.verdict
                        ),
                    ));
                }
            }
        }
    }
    found
}

/// How many answers to the question are verdicts; a question with fewer
/// than two was not compared, whatever the rules say.
pub fn decided(replies: &[Reply]) -> usize {
    replies.iter().filter(|r| r.verdict.decided()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(checker: &str, verdict: Verdict, coverage: Cover, depth: Option<usize>) -> Reply {
        Reply {
            checker: checker.into(),
            verdict,
            coverage,
            depth,
            detail: None,
            trace: None,
            lacking: Vec::new(),
        }
    }

    fn rules(replies: &[Reply]) -> Vec<Rule> {
        violations(replies, false)
            .into_iter()
            .map(|v| v.rule)
            .collect()
    }

    use Cover::{Bounded, Complete};
    use Verdict::*;

    #[test]
    fn complete_answers_must_share_verdict_and_witness_depth() {
        let agree = [
            reply("reference", Violated, Complete, Some(2)),
            reply("rprob", Violated, Complete, Some(2)),
        ];
        assert!(rules(&agree).is_empty());
        let verdict = [
            reply("reference", Violated, Complete, Some(2)),
            reply("explicit", Holds, Complete, None),
        ];
        assert_eq!(rules(&verdict), [Rule::CompleteVerdict]);
        let depth = [
            reply("reference", Reachable, Complete, Some(2)),
            reply("rprob", Reachable, Complete, Some(3)),
        ];
        assert_eq!(rules(&depth), [Rule::CompleteDepth]);
        let mut values =
            ["reference", "explicit"].map(|checker| reply(checker, Violated, Complete, Some(2)));
        let lacks = |states: usize| {
            vec![serde_json::json!({"args": {"d": "Inner"}, "depth": 2, "states": states})]
        };
        values[0].lacking = lacks(1);
        values[1].lacking = lacks(1);
        assert!(rules(&values).is_empty());
        values[1].lacking = lacks(2);
        assert_eq!(rules(&values), [Rule::CompleteValues]);
    }

    #[test]
    fn a_bounded_negative_answer_covers_the_witness_at_exactly_its_bound() {
        // Issue #284: SAT's holds at steps 3 beside a violation at depth 3.
        let at_bound = [
            reply("sat", Holds, Bounded(3), None),
            reply("reference", Violated, Complete, Some(3)),
        ];
        let found = violations(&at_bound, false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, Rule::BoundedNegative);
        assert_eq!(found[0].checker, "sat");
        let beyond = [
            reply("sat", Holds, Bounded(3), None),
            reply("reference", Violated, Complete, Some(4)),
        ];
        assert!(rules(&beyond).is_empty());
        let bounded_witness = [
            reply("sat", Unreachable, Bounded(3), None),
            reply("explicit", Reachable, Bounded(3), Some(1)),
        ];
        assert_eq!(rules(&bounded_witness), [Rule::BoundedNegative]);
    }

    #[test]
    fn a_bounded_witness_contradicts_a_complete_negative_or_empty_answer() {
        for negative in [Holds, Empty] {
            let replies = [
                reply("sat", Violated, Bounded(2), None),
                reply("rprob", negative, Complete, None),
            ];
            assert_eq!(rules(&replies), [Rule::BoundedWitness]);
        }
    }

    #[test]
    fn a_bounded_witness_lies_within_its_bound_and_not_below_the_shortest() {
        // Issue #300: SAT's witness need not be the shortest.
        let deeper = [
            reply("sat", Violated, Bounded(3), Some(3)),
            reply("reference", Violated, Complete, Some(2)),
        ];
        assert!(rules(&deeper).is_empty());
        let shallower = [
            reply("sat", Violated, Bounded(3), Some(1)),
            reply("reference", Violated, Complete, Some(2)),
        ];
        let found = violations(&shallower, false);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].rule, found[0].checker.as_str()),
            (Rule::BoundedDepth, "sat")
        );
        let beyond = [reply("sat", Reachable, Bounded(2), Some(3))];
        assert_eq!(rules(&beyond), [Rule::BoundedDepth]);
    }

    #[test]
    fn an_answer_that_fails_validation_is_a_violation() {
        // Review of #302: SAT's witness beyond its bound became an error
        // that no rule counted.
        let mut invalid = reply("sat", Error, Bounded(2), None);
        invalid.detail = Some("witness depth lies outside the declared coverage".into());
        assert_eq!(rules(&[invalid]), [Rule::InvalidAnswer]);
        let mut failed = reply("sat", Error, Bounded(2), None);
        failed.detail = Some("Resource: expression exceeds 512 tokens".into());
        assert!(rules(&[failed]).is_empty());
    }

    #[test]
    fn non_answers_neither_agree_nor_disagree_and_a_panic_is_a_violation() {
        let replies = [
            reply("reference", Unknown, Complete, None),
            reply("explicit", Error, Complete, None),
            reply("sat", Unsupported, Cover::None, None),
            reply("rprob", Violated, Complete, Some(1)),
        ];
        assert!(rules(&replies).is_empty());
        assert_eq!(decided(&replies), 1);
        let panicked = [reply("rprob", Panic, Cover::None, None)];
        assert_eq!(rules(&panicked), [Rule::Panic]);
    }

    #[test]
    fn a_deadlock_question_is_never_answered_within_a_bound_and_complete_answers_agree() {
        let bounded = [
            reply("reference", Holds, Bounded(3), None),
            reply("rprob", Holds, Complete, None),
        ];
        assert!(violations(&bounded, false).is_empty());
        let found: Vec<Rule> = violations(&bounded, true)
            .into_iter()
            .map(|v| v.rule)
            .collect();
        assert_eq!(found, [Rule::BoundedDeadlock]);
        let complete = [
            reply("reference", Violated, Complete, Some(2)),
            reply("rprob", Holds, Complete, None),
        ];
        let found: Vec<Rule> = violations(&complete, true)
            .into_iter()
            .map(|v| v.rule)
            .collect();
        assert_eq!(found, [Rule::CompleteVerdict]);
    }

    /// #283: a question a config does not select is skipped, not answered.
    /// A skipped reply is never compared and is not a verdict.
    #[test]
    fn a_skipped_reply_is_not_compared() {
        let skipped = [
            reply("reference", Skipped, Cover::None, None),
            reply("explicit", Violated, Complete, Some(2)),
            reply("sat", Holds, Bounded(3), None),
        ];
        let found = rules(&skipped);
        assert_eq!(found, [Rule::BoundedNegative]);
        assert_eq!(decided(&skipped), 2);
        assert!(!Skipped.decided());
    }
}
