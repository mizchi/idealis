//! `sessions` against the evidence layer. `login_pair` and `lock_and_leave`
//! are entry points that `conform` does not call.
use crate::evidence_sessions::{
    self as layer, Evidence, args, check_lock, check_login, check_logout,
};
use crate::sessions as model;
use std::collections::BTreeSet;

/// `FAULT`: 0 none; 3 `login` does not check the capacity (plan 0102, F6).
pub struct Sessions<const FAULT: u8> {
    admins: BTreeSet<model::User>,
    active: BTreeSet<model::User>,
    locked: Option<model::User>,
}

impl<const FAULT: u8> layer::Policy for Sessions<FAULT> {
    /// `u not in active` and `#active < 2`.
    fn allow_login(&self, u: model::User) -> bool {
        !self.active.contains(&u) && (self.active.len() < 2 || FAULT == 3)
    }
    fn allow_logout(&self, u: model::User) -> bool {
        self.active.contains(&u)
    }
    fn allow_lock(&self, u: model::User) -> bool {
        self.locked.is_none() && self.admins.contains(&u) && self.active.contains(&u)
    }
    fn allow_unlock(&self, u: model::User) -> bool {
        self.locked == Some(u)
    }
}

impl<const FAULT: u8> layer::Operations for Sessions<FAULT> {
    fn new(config: &model::Config) -> Self {
        Self {
            admins: config.admins.clone(),
            active: BTreeSet::new(),
            locked: None,
        }
    }
    fn state(&self) -> model::State {
        model::State {
            active: self.active.clone(),
            locked: self.locked,
        }
    }
    fn login(&mut self, evidence: Evidence<args::login>) {
        self.active.insert(evidence.args().u);
    }
    fn logout(&mut self, evidence: Evidence<args::logout>) {
        self.active.remove(&evidence.args().u);
    }
    fn lock(&mut self, evidence: Evidence<args::lock>) {
        self.locked = Some(evidence.args().u);
    }
    fn unlock(&mut self, _evidence: Evidence<args::unlock>) {
        self.locked = None;
    }
}

impl<const FAULT: u8> Sessions<FAULT> {
    /// Logs `a` in and then `b`, each when the policy allows it.
    pub fn login_pair(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        self.login_pair_checked(a, b)
    }

    #[cfg(not(feature = "evidence_f2"))]
    fn login_pair_checked(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        let first = check_login(self, a)
            .map(|allowed| allowed.commit())
            .is_some();
        let second = check_login(self, b)
            .map(|allowed| allowed.commit())
            .is_some();
        (first, second)
    }

    // FAULT-BEGIN evidence_f2
    #[cfg(feature = "evidence_f2")]
    fn login_pair_checked(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        let first = check_login(self, a);
        let second = check_login(self, b);
        let result = (first.is_some(), second.is_some());
        if let Some(allowed) = first {
            allowed.commit();
        }
        if let Some(allowed) = second {
            allowed.commit();
        }
        result
    }
    // FAULT-END evidence_f2

    /// Locks the sessions for the admin `u`, then logs `u` out.
    pub fn lock_and_leave(&mut self, u: model::User) -> bool {
        self.lock_and_leave_checked(u)
    }

    #[cfg(not(feature = "evidence_f5"))]
    fn lock_and_leave_checked(&mut self, u: model::User) -> bool {
        let Some(locking) = check_lock(self, u) else {
            return false;
        };
        locking.commit();
        if let Some(leaving) = check_logout(self, u) {
            leaving.commit();
        }
        true
    }

    // FAULT-BEGIN evidence_f5
    #[cfg(feature = "evidence_f5")]
    fn lock_and_leave_checked(&mut self, u: model::User) -> bool {
        let Some(locking) = check_lock(self, u) else {
            return false;
        };
        if let Some(leaving) = check_logout(self, u) {
            leaving.commit();
        }
        locking.commit();
        true
    }
    // FAULT-END evidence_f5
}
