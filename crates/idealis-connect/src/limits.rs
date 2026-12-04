//! Structural limits of a session. Defaults keep the historical values; callers may raise
//! them up to [`Limits::CEILING`], which bounds memory and time and is not configurable.
use crate::Error;
use serde::{Deserialize, Serialize};

/// Configurable structural limits. On the wire each field is optional and defaults to
/// [`Limits::default`]; an absent `limits` object means all defaults.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    /// Actions per case, and the largest allowed generator `maxLength`.
    pub max_actions: u32,
    /// Valid cases requested by one property session. `maxAttempts` may be up to 16 times this.
    pub max_cases: u32,
    /// Generator states.
    pub max_states: u32,
    /// Generator transitions (edges) summed over all states.
    pub max_transitions: u32,
    /// Serialized trial records kept in one session result.
    pub max_trial_bytes: u32,
}

/// Which limit was exceeded, the configured value, the observed size and the hard ceiling.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LimitExceeded {
    pub name: String,
    pub configured: u64,
    pub actual: u64,
    pub ceiling: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_actions: 128,
            max_cases: 256,
            max_states: 1024,
            max_transitions: 10_000,
            max_trial_bytes: 16 * 1024 * 1024,
        }
    }
}

/// `maxAttempts` may be at most this multiple of `maxCases` (4096 with the defaults).
pub(crate) const ATTEMPTS_PER_CASE: u32 = 16;

#[derive(Clone, Copy)]
pub(crate) enum Limit {
    Actions,
    Cases,
    States,
    Transitions,
    TrialBytes,
}

impl Limit {
    const ALL: [Self; 5] = [
        Self::Actions,
        Self::Cases,
        Self::States,
        Self::Transitions,
        Self::TrialBytes,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Actions => "maxActions",
            Self::Cases => "maxCases",
            Self::States => "maxStates",
            Self::Transitions => "maxTransitions",
            Self::TrialBytes => "maxTrialBytes",
        }
    }
    fn flag(self) -> &'static str {
        match self {
            Self::Actions => "--max-actions",
            Self::Cases => "--max-cases",
            Self::States => "--max-states",
            Self::Transitions => "--max-transitions",
            Self::TrialBytes => "--max-trial-bytes",
        }
    }
    fn rust(self) -> &'static str {
        match self {
            Self::Actions => "max_actions",
            Self::Cases => "max_cases",
            Self::States => "max_states",
            Self::Transitions => "max_transitions",
            Self::TrialBytes => "max_trial_bytes",
        }
    }
    fn of(self, limits: &Limits) -> u32 {
        match self {
            Self::Actions => limits.max_actions,
            Self::Cases => limits.max_cases,
            Self::States => limits.max_states,
            Self::Transitions => limits.max_transitions,
            Self::TrialBytes => limits.max_trial_bytes,
        }
    }
}

impl Limits {
    /// Hard ceilings. Raising a limit beyond them is rejected rather than silently allowed.
    pub const CEILING: Self = Self {
        max_actions: 4096,
        max_cases: 65_536,
        max_states: 1_048_576,
        max_transitions: 4_194_304,
        max_trial_bytes: 256 * 1024 * 1024,
    };

    /// Rejects zero and values above [`Limits::CEILING`], naming the field.
    pub fn validate(&self) -> Result<(), Error> {
        for limit in Limit::ALL {
            let value = limit.of(self);
            let ceiling = limit.of(&Self::CEILING);
            if value == 0 || value > ceiling {
                return Err(Error::protocol(format!(
                    "limits.{} must be between 1 and {ceiling}, got {value}",
                    limit.name()
                )));
            }
        }
        Ok(())
    }

    /// Fails with a named resource error when `actual` exceeds the configured limit.
    pub(crate) fn check(&self, limit: Limit, actual: usize, what: &str) -> Result<(), Error> {
        let configured = limit.of(self);
        if actual <= configured as usize {
            return Ok(());
        }
        let ceiling = limit.of(&Self::CEILING);
        let name = limit.name();
        let hint = match limit {
            Limit::States | Limit::Transitions => {
                ", or reduce the model domains or use a verified state projection"
            }
            Limit::Cases => ", or split the run into several sessions with different seeds",
            _ => "",
        };
        Err(Error {
            kind: crate::ErrorKind::Resource,
            message: format!(
                "{what} is {actual}, exceeding limits.{name} = {configured}; raise limits.{name} \
                 (Rust: Limits::{}, idealis drive: {}) up to the hard ceiling {ceiling}{hint}",
                limit.rust(),
                limit.flag(),
            ),
            limit: Some(LimitExceeded {
                name: name.into(),
                configured: configured.into(),
                actual: actual as u64,
                ceiling: ceiling.into(),
            }),
        })
    }
}
