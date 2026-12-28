//! Syntax, source locations and checked models for the Idealis language.
mod limits;
mod numeric;
mod refinement;
mod structured;
mod syntax;

pub use limits::{Allowed, LIMITS, Limit, Limits};
pub use numeric::validate as validate_integer_bounds;
pub use numeric::{
    Draws, Holding, Steps, fold_steps, integer_bounds, integer_element_bounds, operation_bounds,
    parameter_element_bounds,
};
pub use refinement::{Refinement, RefinementOperand};
use std::fmt;
pub use structured::{Case, Sequence, ValueDomain, ValueType, Variant};
pub use syntax::specification::{
    Claim as SpecificationClaim, ExampleBody, ExampleValues as SpecificationExampleValues,
    LawExample, LawRecord, Specification, Symbol as SpecificationSymbol, parse_specification,
    parse_specification_module,
};
pub use syntax::vocabulary::{
    LocalizedText, Vocabulary, VocabularyRole, VocabularyTerm, parse_vocabulary,
};
pub use syntax::walk;
pub use syntax::{
    Action, ActionResult, Arith, AtomName, BOOL, Binder, Check, CheckKind, CheckSelection, Compare,
    Config, DataKind, Expectation, Expr, Extremum, Fairness, FairnessKind, Fold, Formula, INT, Int,
    IntCompare, Model, Mult, NAT, Phase, Quantifier, RangeSort, Record, Relation, Scope, SetOp,
    Shape, TemporalCheck, TransitionCheck, Until,
};
pub use syntax::{
    atoms as atom_count, text_width_warnings, transition_predicate, uninitialized_vars,
    valid_language_tag, valid_term_id,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    Type,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}
impl Error {
    pub(crate) fn syntax(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Syntax,
            message: message.into(),
        }
    }
    /// Create a type or model diagnostic.
    pub fn kind(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Type,
            message: message.into(),
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {}", self.kind, self.message)
    }
}
impl std::error::Error for Error {}

/// A source diagnostic. A location is a zero-based Unicode character offset.
/// Type errors can point to their enclosing declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseDiagnostic {
    pub error: Error,
    pub offset: Option<usize>,
}

impl fmt::Display for ParseDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(formatter)
    }
}

impl std::error::Error for ParseDiagnostic {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Parses and checks a model.
pub fn parse(source: &str) -> Result<Model, Error> {
    parse_within(source, &Limits::default())
}

/// Parses and checks a model that keeps to `limits`.
pub fn parse_within(source: &str, limits: &Limits) -> Result<Model, Error> {
    syntax::parse(source, false, limits)
        .map(|located| located.model)
        .map_err(|diagnostic| diagnostic.error)
}

/// A model whose declarations and expressions have passed type checking.
#[derive(Clone, Debug)]
pub struct CheckedModel(Model);

impl CheckedModel {
    pub fn into_model(self) -> Model {
        self.0
    }

    /// The model with the written names of renamed parameters (#227), which
    /// only outputs read.
    pub fn with_written_parameters(
        mut self,
        written: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    ) -> CheckedModel {
        self.0.written_parameters = written;
        self
    }

    /// One check configuration of the model (plan 0166). The parser checked
    /// each config's pins in its scope, so the lowered model stays checked.
    pub fn configured(&self, name: &str) -> Option<CheckedModel> {
        self.0.configured(name).map(CheckedModel)
    }
}

impl std::ops::Deref for CheckedModel {
    type Target = Model;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Parses and checks a model, retaining the source location of an error when available.
pub fn parse_diagnostic(source: &str) -> Result<Model, ParseDiagnostic> {
    syntax::parse(source, false, &Limits::default()).map(|located| located.model)
}

/// A checked model with source offsets in characters.
pub struct LocatedModel<M = Model> {
    pub model: M,
    pub model_offset: usize,
    pub declarations: std::collections::BTreeMap<String, usize>,
    /// Source descriptions keyed by the character offset of the declaration.
    pub descriptions: std::collections::BTreeMap<usize, std::collections::BTreeMap<String, String>>,
    /// Mutable state read by each declaration, including expanded derived expressions.
    pub state_reads: std::collections::BTreeMap<usize, std::collections::BTreeSet<String>>,
    /// Source-level update groups and value branches, in source order per action.
    pub update_branches: std::collections::BTreeMap<String, Vec<UpdateBranch>>,
    /// Behaviors that another behavior includes (issue #247). They are not
    /// steps of the checked model.
    pub included: std::collections::BTreeSet<String>,
    /// For each including behavior, the variables assigned by an included
    /// update and the behaviors that wrote it: several where each changes its
    /// own rows (#416), the including one among them if it does so too.
    pub include_writers: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    >,
    /// The actions of each behavior with `when … includes` alternatives
    /// (#275), which is not a step of the checked model itself.
    pub alternatives: std::collections::BTreeMap<String, Vec<String>>,
    /// The character offset of each behavior's `guard`.
    pub guards: std::collections::BTreeMap<String, usize>,
}

/// One source-level `if` in an update, located before lowering.
#[derive(Clone)]
pub struct UpdateBranch {
    pub offset: usize,
    assignee: String,
    ancestors: Vec<bool>,
    /// Which of the assignments that the update makes to `assignee`, until
    /// they are one (#416).
    part: usize,
    sites: Vec<(String, Vec<usize>)>,
    binding: bool,
    value_conditional: bool,
    unreachable_reasons: [Option<String>; 2],
}

impl UpdateBranch {
    /// Assignment and enclosing arm choices used to find the condition after lowering.
    pub fn selector(&self) -> (&str, &[bool]) {
        (&self.assignee, &self.ancestors)
    }

    /// Restore a selector carried alongside the lowered model. The search
    /// resolves it against the checked action before evaluating it.
    pub fn from_selector(offset: usize, assignee: String, ancestors: Vec<bool>) -> Self {
        Self {
            offset,
            assignee,
            ancestors,
            part: 0,
            sites: Vec::new(),
            binding: false,
            value_conditional: false,
            unreachable_reasons: [None, None],
        }
    }

    pub fn is_value_conditional(&self) -> bool {
        self.value_conditional
    }

    /// Assignment and child paths for a conditional inside an expression.
    pub fn value_sites(&self) -> &[(String, Vec<usize>)] {
        &self.sites
    }

    pub fn binding_name(&self) -> Option<&str> {
        self.binding.then_some(&self.assignee)
    }

    pub fn with_value_sites(mut self, sites: Vec<(String, Vec<usize>)>, binding: bool) -> Self {
        self.sites = sites;
        self.binding = binding;
        self
    }

    pub fn with_value_conditional(mut self, value_conditional: bool) -> Self {
        self.value_conditional = value_conditional;
        self
    }

    /// Coverage expectations for the then and else arms, in source order.
    pub fn unreachable_reasons(&self) -> &[Option<String>; 2] {
        &self.unreachable_reasons
    }

    pub fn with_unreachable_reasons(mut self, reasons: [Option<String>; 2]) -> Self {
        self.unreachable_reasons = reasons;
        self
    }
}

pub fn parse_located(source: &str) -> Result<LocatedModel, ParseDiagnostic> {
    syntax::parse(source, true, &Limits::default())
}

/// Retain locations and the type-checking boundary for a source model.
pub fn parse_located_checked(source: &str) -> Result<LocatedModel<CheckedModel>, ParseDiagnostic> {
    parse_located_checked_within(source, &Limits::default())
}

/// `parse_located_checked` for a model that keeps to `limits`.
pub fn parse_located_checked_within(
    source: &str,
    limits: &Limits,
) -> Result<LocatedModel<CheckedModel>, ParseDiagnostic> {
    let LocatedModel {
        model,
        model_offset,
        declarations,
        descriptions,
        state_reads,
        update_branches,
        included,
        include_writers,
        alternatives,
        guards,
    } = syntax::parse(source, true, limits)?;
    Ok(LocatedModel {
        model: CheckedModel(model),
        model_offset,
        declarations,
        descriptions,
        state_reads,
        update_branches,
        included,
        include_writers,
        alternatives,
        guards,
    })
}

/// The binders of a model as the parser reads them, before type checking
/// (#227): each with its uses and whether it shadows a declaration.
pub fn binders(source: &str) -> Result<Vec<Binder>, ParseDiagnostic> {
    binders_within(source, &Limits::default())
}

/// `binders` for a model that keeps to `limits`.
pub fn binders_within(source: &str, limits: &Limits) -> Result<Vec<Binder>, ParseDiagnostic> {
    syntax::binders(source, limits)
}

/// The names the checker gives a model's own declarations that the source
/// does not write (#227): `Enum_member` for a member shared by several
/// enums. A name chosen for a renamed binder must avoid them.
pub fn internal_names(source: &str) -> Result<std::collections::BTreeSet<String>, ParseDiagnostic> {
    internal_names_within(source, &Limits::default())
}

/// `internal_names` for a model that keeps to `limits`.
pub fn internal_names_within(
    source: &str,
    limits: &Limits,
) -> Result<std::collections::BTreeSet<String>, ParseDiagnostic> {
    syntax::internal_names(source, limits)
}

/// Type-checks a syntax tree that did not come from the parser, such as
/// one read from the JSON IR (plan 0108), and returns it ready for the
/// checkers (arithmetic rewritten, Bool added when mentioned).
pub fn validate(model: Model) -> Result<Model, Error> {
    syntax::validate(model)
}

/// Check a model constructed outside the source parser.
pub fn validate_checked(model: Model) -> Result<CheckedModel, Error> {
    validate(model).map(CheckedModel)
}

/// The name of the built-in check that no transition breaks a var's
/// multiplicity (plan 0099).
pub const DECLARATIONS: &str = "Declarations";
/// The built-in check that every state reached keeps its integers within
/// the scope's `Int = lo..hi` (plan 0103). When it fails, the search is not
/// complete and a check without a witness is unknown.
pub const SCOPE: &str = "Scope";
