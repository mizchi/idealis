use crate::Error;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Versioned {
    pub id: String,
    pub version: String,
}

impl Versioned {
    pub fn new(id: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            version: version.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum DeviceKind {
    Hardware,
    Software,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Gpu {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub adapter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub driver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub kind: Option<DeviceKind>,
    /// How device times were read, including the unit or the tick period.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub timestamps: Option<String>,
}

/// What the host chose to record about a run. A missing field means "not recorded".
/// Nothing is collected automatically, so that no environment variable leaks into a report.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Provenance {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub seed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub generator: Option<Versioned>,
    /// The version of the input set.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub inputs: Option<Versioned>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub git_sha: Option<String>,
    /// Version of each implementation, by its ID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "typescript",
        ts(as = "Option<BTreeMap<String, String>>", optional)
    )]
    pub implementations: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub compiler: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub build_flags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub cpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub gpu: Option<Gpu>,
    /// Such as `native`, `node 24.1` or `chromium 140`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub runtime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub scope: Option<String>,
}

/// Which conditions must agree between two runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// Replay the same inputs, possibly on another implementation or machine.
    SameInputs,
    /// Compare times. The commit and the implementation versions may differ.
    SamePerformance,
    Everything,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConditionState {
    Different,
    /// Recorded by only one of the two runs.
    Missing,
    /// Recorded by neither, so nothing is known about it.
    Unrecorded,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionDifference {
    pub field: String,
    pub state: ConditionState,
    pub left: Option<String>,
    pub right: Option<String>,
}

impl Provenance {
    /// Fields that are not known to be equal. Equal fields are left out.
    pub fn differences(&self, other: &Self, purpose: Purpose) -> Vec<ConditionDifference> {
        self.fields()
            .into_iter()
            .zip(other.fields())
            .filter(|((_, kind, _), _)| match purpose {
                Purpose::SameInputs => *kind == Kind::Input,
                Purpose::SamePerformance => *kind != Kind::Subject,
                Purpose::Everything => true,
            })
            .filter_map(|((field, _, left), (_, _, right))| {
                let state = match (&left, &right) {
                    (Some(left), Some(right)) if left == right => return None,
                    (Some(_), Some(_)) => ConditionState::Different,
                    (None, None) => ConditionState::Unrecorded,
                    _ => ConditionState::Missing,
                };
                Some(ConditionDifference {
                    field: field.into(),
                    state,
                    left,
                    right,
                })
            })
            .collect()
    }

    fn fields(&self) -> [(&'static str, Kind, Option<String>); 12] {
        fn json(value: &impl Serialize) -> String {
            serde_json::to_string(value).expect("serializable provenance")
        }
        let versioned = |value: &Option<Versioned>| value.as_ref().map(json);
        [
            ("seed", Kind::Input, self.seed.clone()),
            ("generator", Kind::Input, versioned(&self.generator)),
            ("inputs", Kind::Input, versioned(&self.inputs)),
            ("git_sha", Kind::Subject, self.git_sha.clone()),
            (
                "implementations",
                Kind::Subject,
                (!self.implementations.is_empty()).then(|| json(&self.implementations)),
            ),
            ("compiler", Kind::Environment, self.compiler.clone()),
            (
                "build_flags",
                Kind::Environment,
                self.build_flags.as_ref().map(json),
            ),
            ("os", Kind::Environment, self.os.clone()),
            ("cpu", Kind::Environment, self.cpu.clone()),
            ("gpu", Kind::Environment, self.gpu.as_ref().map(json)),
            ("runtime", Kind::Environment, self.runtime.clone()),
            ("scope", Kind::Environment, self.scope.clone()),
        ]
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Input,
    /// What a comparison is meant to vary.
    Subject,
    Environment,
}

/// A report together with the conditions it ran under.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Recorded<R> {
    pub version: u32,
    pub provenance: Provenance,
    pub report: R,
}

impl<R> Recorded<R> {
    pub fn new(provenance: Provenance, report: R) -> Self {
        Self {
            version: 1,
            provenance,
            report,
        }
    }

    pub fn map<S>(self, convert: impl FnOnce(R) -> S) -> Recorded<S> {
        Recorded::new(self.provenance, convert(self.report))
    }
}

impl<R: DeserializeOwned> Recorded<R> {
    /// Read a recorded report, or a bare report saved without provenance.
    pub fn from_json(text: &str) -> Result<Self, Error> {
        let error = |error: serde_json::Error| Error(error.to_string());
        let value: serde_json::Value = serde_json::from_str(text).map_err(error)?;
        if value.get("provenance").is_none() {
            let report = serde_json::from_value(value).map_err(error)?;
            return Ok(Self::new(Provenance::default(), report));
        }
        let recorded: Self = serde_json::from_value(value).map_err(error)?;
        if recorded.version != 1 {
            return Err(Error(format!(
                "unsupported record version {}",
                recorded.version
            )));
        }
        Ok(recorded)
    }
}
