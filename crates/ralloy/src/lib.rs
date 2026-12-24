mod check;
#[cfg(test)]
mod corpus;
mod engine;
mod eval;
mod instance;
mod library;
mod outline;
mod parser;
mod ranges;
mod sat;
mod search;
mod skolem;
mod syntax;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use engine::Engine;
pub use outline::{
    Finding, Lint, Outline, OutlineAssertion, OutlineCommand, OutlineField, OutlineParent,
    OutlinePredicate, OutlineSignature, References, Severity,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorKind {
    Syntax,
    Unsupported,
    Type,
    Scope,
    Resource,
    Protocol,
}

#[derive(Debug, Serialize)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}
impl Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}: {}", self.kind, self.message)
    }
}
impl std::error::Error for Error {}

/// Declaration counts after expanding multi-name declarations.
pub struct DeclarationCounts {
    pub signatures: usize,
    pub fields: usize,
    pub predicates_and_assertions: usize,
    pub commands: usize,
}

/// Bounds on declarations, so a hostile source cannot make type checking
/// and lowering unbounded.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    signatures: usize,
    fields: usize,
    predicates_and_assertions: usize,
    commands: usize,
    /// Analysis needs a command; an outline reads a module of declarations.
    pub commands_required: bool,
}
impl Limits {
    /// The type masks of 64 bits give each signature, `Int` and `String` a
    /// bit. Alloy's own models declare up to 11 fields and 75 preds.
    pub const ANALYSIS: Self = Self {
        signatures: 62,
        fields: 32,
        predicates_and_assertions: 128,
        commands: 64,
        commands_required: true,
    };
    /// An outline neither type checks nor lowers: the bound only keeps the
    /// syntax tree of a hostile source small.
    pub const OUTLINE: Self = Self {
        signatures: 1024,
        fields: 1024,
        predicates_and_assertions: 1024,
        commands: 1024,
        commands_required: false,
    };
}

impl DeclarationCounts {
    pub fn check_limits(&self) -> Result<(), Error> {
        self.check_within(Limits::ANALYSIS)
    }
    pub(crate) fn check_within(&self, limits: Limits) -> Result<(), Error> {
        for (count, limit, declarations) in [
            (self.signatures, limits.signatures, "signatures"),
            (self.fields, limits.fields, "fields"),
            (
                self.predicates_and_assertions,
                limits.predicates_and_assertions,
                "predicates and assertions",
            ),
            (self.commands, limits.commands, "commands"),
        ] {
            if count > limit {
                return Err(Error::new(
                    ErrorKind::Resource,
                    format!(
                        "Alloy declaration limit: {count} {declarations} exceed the limit of {limit}"
                    ),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Run,
    Check,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Instance,
    Counterexample,
    NoInstance,
    NoCounterexample,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    Matched,
    Mismatch,
    Invalid,
    Unknown,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckReason {
    Scope,
    Declaration,
    Facts,
    Property,
    Work,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstanceCheck {
    pub command: Command,
    pub status: CheckStatus,
    pub reason: Option<CheckReason>,
    pub stats: Stats,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignatureScope {
    pub name: String,
    pub maximum: usize,
    pub exact: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub signatures: Vec<SignatureScope>,
    pub integer_bitwidth: usize,
    /// The trace length of a temporal model (plan 0090).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<usize>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Command {
    pub label: String,
    pub kind: Kind,
    pub scope: Scope,
    /// The `expect N` of the command: 0 when no instance (or counterexample)
    /// is expected, any other number when one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<u32>,
}
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub signatures: BTreeMap<String, Vec<String>>,
    /// Tuples of each field, owner atom first; binary fields have pairs.
    /// In a temporal model only the static fields (plan 0090).
    pub fields: BTreeMap<String, Vec<Vec<String>>>,
    /// A temporal model's trace: the `var` fields in each state.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trace: Vec<BTreeMap<String, Vec<Vec<String>>>>,
    /// The state the last one is followed by, closing the lasso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<usize>,
}
#[derive(Default, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stats {
    pub work: u64,
    pub candidates: u64,
    pub fact_instances: u64,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Analysis {
    pub command: Command,
    pub status: Status,
    pub instance: Option<Instance>,
    pub stats: Stats,
}

pub struct Model {
    syntax: syntax::Module,
    commands: Vec<Command>,
}
impl Model {
    pub fn parse(source: &str) -> Result<Self, Error> {
        Self::parse_with_modules(source, &BTreeMap::new())
    }
    /// Parses a model whose `open`s name the modules in `modules` (path to
    /// source) or a built-in module such as `util/boolean`.
    pub fn parse_with_modules(
        source: &str,
        modules: &BTreeMap<String, String>,
    ) -> Result<Self, Error> {
        let mut syntax = parser::parse_with_modules(source, modules)?;
        let commands = check::validate(&syntax)?;
        syntax.hierarchy = check::hierarchy(&syntax)?;
        Ok(Self { syntax, commands })
    }
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }
    pub fn check_instance(
        &self,
        command: usize,
        instance: &Instance,
        max_work: u64,
    ) -> Result<InstanceCheck, Error> {
        let (metadata, body, syntax) = self.get_command(command)?;
        instance::check(&syntax, metadata, body, instance, max_work)
    }
    /// Declarations and the names each one refers to, read from the syntax
    /// tree without analyzing any command.
    pub fn outline(&self) -> Outline {
        outline::outline(&self.syntax)
    }
    /// The outline of a source without checking it for analysis: no type
    /// check, no bound on scopes, more declarations than analysis takes, and
    /// no command required. For models too large to analyze.
    pub fn read_outline(
        source: &str,
        modules: &BTreeMap<String, String>,
    ) -> Result<Outline, Error> {
        let syntax = parser::parse_within(source, modules, Limits::OUTLINE)?;
        Ok(outline::outline(&syntax))
    }
    /// Unused declarations and checks whose premise no structure satisfies.
    /// Each premise is analyzed as a run with the check's scope and up to
    /// `max_work`; an undecided premise is reported, not skipped.
    pub fn lint(&self, max_work: u64) -> Result<Lint, Error> {
        outline::lint(&self.syntax, &self.commands, max_work)
    }
    pub fn analyze(&self, command: usize, max_work: u64) -> Result<Analysis, Error> {
        let (metadata, body, syntax) = self.get_command(command)?;
        search::analyze(&syntax, metadata, body, max_work)
    }
    /// Measurement hook (plan 0087): one backend regardless of width, or
    /// `None` when the SAT backend does not cover the model. Not a stable API.
    #[doc(hidden)]
    pub fn analyze_backend(
        &self,
        command: usize,
        max_work: u64,
        sat: bool,
    ) -> Result<Option<Analysis>, Error> {
        let (metadata, body, syntax) = self.get_command(command)?;
        if !sat::supported_for(&syntax, body)
            || !sat
                && (syntax.temporal_for(body) || search::wide_field(&syntax, metadata).is_some())
        {
            return Ok(None);
        }
        Ok(Some(if sat {
            sat::analyze(&syntax, metadata, body, max_work)
        } else {
            search::enumerate(&syntax, metadata, body, max_work)
        }))
    }
    /// The bits the enumerator's field slots choose for a command (plan 0087).
    #[doc(hidden)]
    pub fn search_width(&self, command: usize) -> Result<usize, Error> {
        let (metadata, _, syntax) = self.get_command(command)?;
        Ok(sat::width(&syntax, metadata))
    }
    /// A command, its body, and the module it sees (without the skolem
    /// relations of other commands).
    fn get_command(
        &self,
        command: usize,
    ) -> Result<
        (
            &Command,
            &syntax::Expr,
            std::borrow::Cow<'_, syntax::Module>,
        ),
        Error,
    > {
        let metadata = self
            .commands
            .get(command)
            .ok_or_else(|| Error::new(ErrorKind::Protocol, "command index out of range"))?;
        let body = &self.syntax.commands[command].body;
        let body = if let (Kind::Check, syntax::Expr::Name(name)) = (metadata.kind, body) {
            &self.syntax.assertions[name]
        } else {
            body
        };
        let syntax = match skolem::for_command(&self.syntax, command) {
            Some(module) => std::borrow::Cow::Owned(module),
            None => std::borrow::Cow::Borrowed(&self.syntax),
        };
        Ok((metadata, body, syntax))
    }
}
