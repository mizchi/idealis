//! `permissions` against today's bindings: `read` and `close` check and
//! apply in one method that returns whether it applied. `bulk_read` and
//! `switch` are entry points that `conform` does not call.
use crate::permissions as model;
use std::collections::{BTreeMap, BTreeSet};

/// `FAULT`: 0 none; 1 `read` does not check the grant and 2 `close` leaves
/// the document open (plan 0102, F6); 4 `read` allows a document that any
/// role reads (F3).
pub struct Permissions<const FAULT: u8> {
    config: model::Config,
    pub(crate) open: BTreeMap<model::User, BTreeSet<model::Doc>>,
}

impl<const FAULT: u8> Permissions<FAULT> {
    /// The policy of `read`: `d in u.grants.reads`.
    fn may_read(&self, u: model::User, d: model::Doc) -> bool {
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

    /// The policy of `close`: `d in u.open`.
    fn may_close(&self, u: model::User, d: model::Doc) -> bool {
        self.open.get(&u).is_some_and(|docs| docs.contains(&d))
    }

    fn open_doc(&mut self, u: model::User, d: model::Doc) {
        self.open.entry(u).or_default().insert(d);
    }

    fn close_doc(&mut self, u: model::User, d: model::Doc) {
        if FAULT != 2 {
            if let Some(docs) = self.open.get_mut(&u) {
                docs.remove(&d);
            }
        }
    }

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

    #[cfg(not(any(feature = "bool_f1", feature = "bool_f1_direct")))]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        if !self.may_read(u, d) {
            return false;
        }
        self.open_doc(u, d);
        true
    }

    // FAULT-BEGIN bool_f1
    #[cfg(feature = "bool_f1")]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        self.open_doc(u, d);
        true
    }
    // FAULT-END bool_f1

    // FAULT-BEGIN bool_f1_direct
    #[cfg(feature = "bool_f1_direct")]
    fn bulk_read_one(&mut self, u: model::User, d: model::Doc) -> bool {
        self.open.entry(u).or_default().insert(d);
        true
    }
    // FAULT-END bool_f1_direct

    /// Moves `u` from the open document `from` to `to`, when `u` may read
    /// `to`; says whether it moved.
    pub fn switch(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        self.switch_checked(u, from, to)
    }

    #[cfg(not(feature = "bool_f4"))]
    fn switch_checked(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        if !(self.may_close(u, from) && self.may_read(u, to)) {
            return false;
        }
        self.close_doc(u, from);
        self.open_doc(u, to);
        true
    }

    // FAULT-BEGIN bool_f4
    #[cfg(feature = "bool_f4")]
    fn switch_checked(&mut self, u: model::User, from: model::Doc, to: model::Doc) -> bool {
        if !(self.may_close(u, from) && self.may_read(u, from)) {
            return false;
        }
        self.close_doc(u, from);
        self.open_doc(u, to);
        true
    }
    // FAULT-END bool_f4
}

impl<const FAULT: u8> model::Permissions for Permissions<FAULT> {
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
    fn read(&mut self, u: model::User, d: model::Doc) -> bool {
        if !self.may_read(u, d) {
            return false;
        }
        self.open_doc(u, d);
        true
    }
    fn close(&mut self, u: model::User, d: model::Doc) -> bool {
        if !self.may_close(u, d) {
            return false;
        }
        self.close_doc(u, d);
        true
    }
}
