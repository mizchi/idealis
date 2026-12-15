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

/// Empty: the #284 entries (SAT covered one transition fewer than
/// `steps`) stopped occurring once `steps` counted transitions in every
/// checker.
pub const KNOWN: &[Known] = &[];

pub fn find(key: &str, violation: &Violation) -> Option<usize> {
    KNOWN.iter().position(|known| {
        known.key == key && known.rule == violation.rule && known.checker == violation.checker
    })
}
