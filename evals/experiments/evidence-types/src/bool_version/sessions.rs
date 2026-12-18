//! `sessions` against today's bindings. `login_pair` and `lock_and_leave`
//! are entry points that `conform` does not call.
use crate::sessions as model;
use std::collections::BTreeSet;

/// `FAULT`: 0 none; 3 `login` does not check the capacity (plan 0102, F6).
pub struct Sessions<const FAULT: u8> {
    admins: BTreeSet<model::User>,
    active: BTreeSet<model::User>,
    locked: Option<model::User>,
}

impl<const FAULT: u8> Sessions<FAULT> {
    /// The policy of `login`: `u not in active` and `#active < 2`.
    fn may_login(&self, u: model::User) -> bool {
        !self.active.contains(&u) && (self.active.len() < 2 || FAULT == 3)
    }
    fn may_logout(&self, u: model::User) -> bool {
        self.active.contains(&u)
    }
    fn may_lock(&self, u: model::User) -> bool {
        self.locked.is_none() && self.admins.contains(&u) && self.active.contains(&u)
    }
    fn may_unlock(&self, u: model::User) -> bool {
        self.locked == Some(u)
    }

    fn add_active(&mut self, u: model::User) {
        self.active.insert(u);
    }
    fn remove_active(&mut self, u: model::User) {
        self.active.remove(&u);
    }
    fn set_locked(&mut self, locked: Option<model::User>) {
        self.locked = locked;
    }

    fn try_login(&mut self, u: model::User) -> bool {
        if !self.may_login(u) {
            return false;
        }
        self.add_active(u);
        true
    }
    fn try_logout(&mut self, u: model::User) -> bool {
        if !self.may_logout(u) {
            return false;
        }
        self.remove_active(u);
        true
    }
    fn try_lock(&mut self, u: model::User) -> bool {
        if !self.may_lock(u) {
            return false;
        }
        self.set_locked(Some(u));
        true
    }

    /// Logs `a` in and then `b`, each when the policy allows it.
    pub fn login_pair(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        self.login_pair_checked(a, b)
    }

    #[cfg(not(feature = "bool_f2"))]
    fn login_pair_checked(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        let first = self.try_login(a);
        let second = self.try_login(b);
        (first, second)
    }

    // FAULT-BEGIN bool_f2
    #[cfg(feature = "bool_f2")]
    fn login_pair_checked(&mut self, a: model::User, b: model::User) -> (bool, bool) {
        let first = self.may_login(a);
        let second = self.may_login(b);
        if first {
            self.add_active(a);
        }
        if second {
            self.add_active(b);
        }
        (first, second)
    }
    // FAULT-END bool_f2

    /// Locks the sessions for the admin `u`, then logs `u` out.
    pub fn lock_and_leave(&mut self, u: model::User) -> bool {
        self.lock_and_leave_checked(u)
    }

    #[cfg(not(feature = "bool_f5"))]
    fn lock_and_leave_checked(&mut self, u: model::User) -> bool {
        if !self.try_lock(u) {
            return false;
        }
        self.try_logout(u);
        true
    }

    // FAULT-BEGIN bool_f5
    #[cfg(feature = "bool_f5")]
    fn lock_and_leave_checked(&mut self, u: model::User) -> bool {
        if !self.may_lock(u) {
            return false;
        }
        self.try_logout(u);
        self.set_locked(Some(u));
        true
    }
    // FAULT-END bool_f5
}

impl<const FAULT: u8> model::Sessions for Sessions<FAULT> {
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
    fn login(&mut self, u: model::User) -> bool {
        self.try_login(u)
    }
    fn logout(&mut self, u: model::User) -> bool {
        self.try_logout(u)
    }
    fn lock(&mut self, u: model::User) -> bool {
        self.try_lock(u)
    }
    fn unlock(&mut self, u: model::User) -> bool {
        if !self.may_unlock(u) {
            return false;
        }
        self.set_locked(None);
        true
    }
}
