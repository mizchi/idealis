//! Truth on a concrete, replayed ultimately periodic behavior.
use super::{Atom, Next, Runtime, Scene, Snapshot, bindings};
use idealis_syntax::{Action, Fairness, FairnessKind, Formula, TemporalCheck, Until};
use std::collections::BTreeMap;

#[derive(Debug)]
pub enum LassoError {
    Invalid(String),
    Unverified(String),
}

type Binding = BTreeMap<String, Atom>;

fn charge(work: &mut u64) -> Result<(), LassoError> {
    *work = work.checked_sub(1).ok_or_else(|| {
        LassoError::Unverified("temporal verification work budget exhausted".into())
    })?;
    Ok(())
}

impl Runtime<'_> {
    /// Check a replayed lasso, including the repeated closing state at the
    /// end. Without `loop_start` the states are a finite path, which only
    /// the safety part of `until` and `unless` can break (#323).
    pub fn verify_temporal_lasso(
        &self,
        configuration: &Snapshot,
        states: &[Snapshot],
        loop_start: Option<usize>,
        name: &str,
        mut work: u64,
    ) -> Result<(), LassoError> {
        let check = self
            .model
            .temporal
            .iter()
            .find(|check| check.name == name)
            .ok_or_else(|| LassoError::Invalid(format!("no temporal property named {name}")))?;
        // A supplied loop must close before any part of the lasso counts.
        if let Some(loop_start) = loop_start {
            let Some(cycle) = states.get(loop_start..).filter(|cycle| cycle.len() >= 2) else {
                return Err(LassoError::Invalid(
                    "loopStart must name a state before the closing edge".into(),
                ));
            };
            if cycle.last() != cycle.first() {
                return Err(LassoError::Invalid(
                    "last replayed step does not close the loop".into(),
                ));
            }
        }
        if let Some(until) = &check.until {
            // On a lasso the path goes round the loop twice, so a wait that
            // starts late in the loop reaches its earlier states again.
            let path: Vec<&Snapshot> = match loop_start {
                Some(start) => states
                    .iter()
                    .chain(states.get(start + 1..).into_iter().flatten())
                    .collect(),
                None => states.iter().collect(),
            };
            if self
                .until_violation(configuration, &path, check, until, &mut work)?
                .is_some()
            {
                return Ok(());
            }
            if loop_start.is_none() || !until.strong {
                return Err(LassoError::Invalid(format!("path does not violate {name}")));
            }
        }
        let Some(loop_start) = loop_start else {
            return Err(LassoError::Invalid(
                "temporal witness requires loopStart".into(),
            ));
        };
        let cycle = &states[loop_start..];
        for fairness in check.fairness.as_ref().unwrap_or(&self.model.fairness) {
            let actions: Vec<&Action> = fairness
                .actions
                .iter()
                .map(|name| {
                    self.model
                        .actions
                        .iter()
                        .find(|action| &action.name == name)
                        .expect("checked fairness action")
                })
                .collect();
            for action in &actions {
                self.check_groundings(&action.params)?;
            }
            let mut sample = |pair: &[Snapshot], action: &Action, bound: &Binding| {
                charge(&mut work)?;
                let step = self.fair_step(configuration, pair, action, bound);
                self.evaluated()?;
                Ok(step)
            };
            let fair = if let ([action], true) = (actions.as_slice(), fairness.each) {
                let mut all_fair = true;
                for bound in bindings(&self.universe, &action.params) {
                    if !fair_cycle(fairness, cycle, |pair| sample(pair, action, &bound))? {
                        all_fair = false;
                        break;
                    }
                }
                all_fair
            } else {
                // A group is enabled when any member is, and taken when
                // any member is (plan 0166).
                fair_cycle(fairness, cycle, |pair| {
                    let mut enabled = false;
                    for action in &actions {
                        for bound in bindings(&self.universe, &action.params) {
                            let (candidate_enabled, taken) = sample(pair, action, &bound)?;
                            if taken {
                                return Ok((true, true));
                            }
                            enabled |= candidate_enabled;
                        }
                    }
                    Ok((enabled, false))
                })?
            };
            if !fair {
                return Err(LassoError::Invalid(format!(
                    "lasso does not satisfy fairness for {}",
                    fairness.subject()
                )));
            }
        }
        self.check_groundings(&check.params)?;
        for bound in bindings(&self.universe, &check.params) {
            let mut holds = |state: &Snapshot, formula: &Formula| {
                charge(&mut work)?;
                let relations = self.relations(&configuration.0, &state.0);
                let holds = self.universe.formula(
                    formula,
                    &Scene {
                        relations: &relations,
                        after: None,
                        bound: &bound,
                        carried: None,
                    },
                );
                self.evaluated()?;
                Ok(holds)
            };
            if check.always {
                // `<>[]P` fails when the repeated part has a state without P.
                for state in &states[loop_start..states.len() - 1] {
                    if !holds(state, &check.formula)? {
                        return Ok(());
                    }
                }
                continue;
            }
            let mut unfulfilled = check.trigger.is_none();
            for (index, state) in states[..states.len() - 1].iter().enumerate().rev() {
                if holds(state, &check.formula)? {
                    // A response in the repeated part satisfies every trigger.
                    if index >= loop_start || check.trigger.is_none() {
                        unfulfilled = false;
                    }
                    break;
                }
                if let Some(trigger) = &check.trigger
                    && holds(state, trigger)?
                {
                    unfulfilled = true;
                }
            }
            if unfulfilled {
                return Ok(());
            }
        }
        Err(LassoError::Invalid(format!(
            "lasso does not violate {name}"
        )))
    }

    /// The first state of `path` where a wait of `until` or `unless` has
    /// not ended and its second condition is false (#323), for some
    /// argument tuple. A wait starts in a state where the trigger holds and
    /// ends in one where the third condition holds.
    pub fn until_violation(
        &self,
        configuration: &Snapshot,
        path: &[&Snapshot],
        check: &TemporalCheck,
        until: &Until,
        work: &mut u64,
    ) -> Result<Option<usize>, LassoError> {
        let trigger = check
            .trigger
            .as_ref()
            .expect("until and unless have a trigger");
        self.check_groundings(&check.params)?;
        let mut first: Option<usize> = None;
        for bound in bindings(&self.universe, &check.params) {
            let mut holds = |state: &Snapshot, formula: &Formula| {
                charge(work)?;
                let relations = self.relations(&configuration.0, &state.0);
                let holds = self.universe.formula(
                    formula,
                    &Scene {
                        relations: &relations,
                        after: None,
                        bound: &bound,
                        carried: None,
                    },
                );
                self.evaluated()?;
                Ok::<_, LassoError>(holds)
            };
            let mut waiting = false;
            for (index, state) in path.iter().enumerate() {
                if first.is_some_and(|first| first <= index) {
                    break;
                }
                waiting = (waiting || holds(state, trigger)?) && !holds(state, &check.formula)?;
                if waiting && !holds(state, &until.hold)? {
                    first = Some(index);
                    break;
                }
            }
        }
        Ok(first)
    }

    /// A formula on the lasso failed to evaluate (#320): the lasso shows
    /// an error, not a violation.
    fn evaluated(&self) -> Result<(), LassoError> {
        match self.universe.take_fault() {
            Some(message) => Err(LassoError::Invalid(message)),
            None => Ok(()),
        }
    }

    fn check_groundings(&self, params: &[(String, String)]) -> Result<(), LassoError> {
        match self.universe.argument_count(params) {
            Some(0) => Ok(()),
            Some(_) if params.iter().all(|(_, sort)| self.universe.can_index(sort)) => Ok(()),
            _ => Err(LassoError::Unverified(
                "temporal parameter domains exceed the reference enumeration range".into(),
            )),
        }
    }

    fn fair_step(
        &self,
        configuration: &Snapshot,
        pair: &[Snapshot],
        action: &Action,
        bound: &Binding,
    ) -> (bool, bool) {
        let before = &pair[0];
        let after = &pair[1];
        let relations = self.relations(&configuration.0, &before.0);
        let scene = Scene {
            relations: &relations,
            after: None,
            bound,
            carried: None,
        };
        let Some(next) = self.next(action, &scene, before) else {
            return (false, false);
        };
        // Fair_A in the lowering restricts the pre-state. Even a successor
        // outside the replayable domain can enable its nonstuttering action.
        let candidate = match next {
            Next::State(state) | Next::Outside(state) | Next::Broken(state) => state,
        };
        let enabled = candidate != *before;
        (enabled, enabled && candidate == *after)
    }
}

fn fair_cycle(
    fairness: &Fairness,
    cycle: &[Snapshot],
    mut sample: impl FnMut(&[Snapshot]) -> Result<(bool, bool), LassoError>,
) -> Result<bool, LassoError> {
    let mut ever_enabled = false;
    for pair in cycle.windows(2) {
        let (enabled, taken) = sample(pair)?;
        if taken || fairness.kind == FairnessKind::Weak && !enabled {
            return Ok(true);
        }
        ever_enabled |= enabled;
    }
    Ok(!ever_enabled)
}
