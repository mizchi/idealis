//! `permissions` against the evidence layer: the policy is `Policy`, and
//! `read` and `close` apply with their evidence. `bulk_read` and `switch`
//! are entry points that `conform` does not call.
use crate::evidence_permissions::{self as layer, Evidence, args, check_close, check_read};
use crate::permissions as model;
use std::collections::{BTreeMap, BTreeSet};

/// `FAULT`: 0 none; 1 `read` does not check the grant and 2 `close` leaves
/// the document open (plan 0102, F6); 4 `read` allows a document that any
/// role reads (F3).
pub struct Permissions<const FAULT: u8> {
    config: model::Config,
    pub(crate) open: BTreeMap<model::User, BTreeSet<model::Doc>>,
}

impl<const FAULT: u8> layer::Policy for Permissions<FAULT> {
    /// `d in u.grants.reads`.
    fn allow_read(&self, u: model::User, d: model::Doc) -> bool {
        match FAULT {
            1 => true,
            4 => self.config.reads.values().any(|docs| docs.contains(&d)),
            _ => self
                .config
                .grants
                .get(&u)
                .into_iter()
                .flatten()
                .any(|role| {
                    self.config
                        .reads
                        .get(role)
                        .is_some_and(|docs| docs.contains(&d))
                }),
        }
    }

    /// `d in u.open`.
    fn allow_close(&self, u: model::User, d: model::Doc) -> bool {
        self.open.get(&u).is_some_and(|docs| docs.contains(&d))
    }
}

impl<const FAULT: u8> layer::Operations for Permissions<FAULT> {
    fn new(config: &model::Config) -> Self {
        Self {
            config: config.clone(),
            open: BTreeMap::new(),
        }
    }
    fn state(&self) -> model::State {
        model::State {
            open: self.open.clone(),
        }
    }
    fn read(&mut self, evidence: Evidence<args::read>) {
        let args::read { u, d } = evidence.args().clone();
        self.open.entry(u).or_default().insert(d);
    }
    fn close(&mut self, evidence: Evidence<args::close>) {
        let args::close { u, d } = evidence.args().clone();
        if FAULT != 2 {
            if let Some(docs) = self.open.get_mut(&u) {
                docs.remove(&d);
            }
        }
    }
}

impl<const FAULT: u8> Permissions<FAULT> {
    /// Opens each of `docs` that `u` may read; returns the ones it opened.
    pub fn bulk_read(&mut self, u: model::User, docs: &[model::Doc]) -> Vec<model::Doc> {
        let mut opened = Vec::new();
        for &d in docs {
            if self.bulk_read_one(u, d) {
                opened.push(d);
            }
        }
        opened
    }

    #[cfg(not(any(feature = "evidence_f1", feature = "evidence_f1_direct")))]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        let Some(reading) = check_read(self, u, d) else {
            return false;
        };
        reading.commit();
        true
    }

    // FAULT-BEGIN evidence_f1
    #[cfg(feature = "evidence_f1")]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        layer::Operations::read(
            self,
            Evidence {
                args: args::read { u, d },
            },
        );
        true
    }
    // FAULT-END evidence_f1

    // FAULT-BEGIN evidence_f1_direct
    #[cfg(feature = "evidence_f1_direct")]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        self.open.entry(u).or_default().insert(d);
        true
    }
    // FAULT-END evidence_f1_direct

    /// Moves `u` from the open document `from` to `to`, when `u` may read
    /// `to`; says whether it moved.
    pub fn switch(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        self.switch_checked(u, from, to)
    }

    // The decision comes first: `Allowed` for `read` would hold `self`
    // while `close` applies. Each operation checks again when it applies.
    #[cfg(not(feature = "evidence_f4"))]
    fn switch_checked(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        use layer::Policy;
        if !(self.allow_close(u, from) && self.allow_read(u, to)) {
            return false;
        }
        let Some(closing) = check_close(self, u, from) else {
            return false;
        };
        closing.commit();
        let Some(reading) = check_read(self, u, to) else {
            return false;
        };
        reading.commit();
        true
    }

    // FAULT-BEGIN evidence_f4
    #[cfg(feature = "evidence_f4")]
    fn switch_checked(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        use layer::Policy;
        if !(self.allow_close(u, from) && self.allow_read(u, from)) {
            return false;
        }
        let Some(closing) = check_close(self, u, from) else {
            return false;
        };
        closing.commit();
        let Some(reading) = check_read(self, u, to) else {
            return false;
        };
        reading.commit();
        true
    }
    // FAULT-END evidence_f4
}
