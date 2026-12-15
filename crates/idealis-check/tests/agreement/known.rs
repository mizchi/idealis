//! Broken rules that are open issues. Each entry must still occur: when a
//! fix makes one disappear, the run fails until the entry is removed, so
//! the list only shrinks.
use crate::rules::{Rule, Violation};

pub struct Known {
    pub issue: u32,
    /// `path|model|config|question`, or `random:seed|-|-|question`.
    pub key: &'static str,
    pub rule: Rule,
    /// The checker the rule blames (`Violation::checker`).
    pub checker: &'static str,
}

/// Issue #284: SAT runs `steps` states, one transition fewer than the
/// bound it reports, so a violation or goal at exactly that depth is
/// answered holds/unreachable (bounded). Fix branch: fix/sat-steps.
pub const KNOWN: &[Known] = &[
    Known {
        issue: 284,
        key: "random:27|-|-|Reach0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:45|-|-|Inv1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:73|-|-|Inv1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:89|-|-|Reach0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:111|-|-|Inv1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:116|-|-|Reach1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:117|-|-|Step0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:134|-|-|Reach0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:195|-|-|Reach1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:250|-|-|Inv1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:253|-|-|Reach0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:264|-|-|Inv1",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
    Known {
        issue: 284,
        key: "random:297|-|-|Reach0",
        rule: Rule::BoundedNegative,
        checker: "sat",
    },
];

pub fn find(key: &str, violation: &Violation) -> Option<usize> {
    KNOWN.iter().position(|known| {
        known.key == key && known.rule == violation.rule && known.checker == violation.checker
    })
}
