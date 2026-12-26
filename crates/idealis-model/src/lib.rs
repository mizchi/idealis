//! Compatibility API for Idealis model parsing, evaluation and adapters.

pub mod bindings;
mod emit;
mod print;

pub use emit::{
    GoalTla, GroundAction, TemporalWitnessTla, alloy_compiles, alloy_label, alloy_steps,
    alloy_supports, alloy_temporal_supports, alloy_transition_supports, tla_goal_supports,
    tla_supports, to_alloy, to_tla, to_tla_goal, to_tla_temporal_witness,
};
pub use idealis_semantics::reference;
pub use idealis_syntax::{
    Action, ActionResult, Arith, BOOL, Binder, Case, Check, CheckKind, CheckSelection,
    CheckedModel, Compare, Config, DECLARATIONS, DataKind, Error, ErrorKind, Expectation, Expr,
    Extremum, Fairness, FairnessKind, Fold, Formula, INT, Int, IntCompare, LIMITS, Limit, Limits,
    LocalizedText, LocatedModel, Model, Mult, NAT, ParseDiagnostic, Phase, Quantifier, RangeSort,
    Record, Refinement, RefinementOperand, Relation, SCOPE, Scope, Sequence, SetOp, Shape,
    TemporalCheck, TransitionCheck, Until, UpdateBranch, ValueType, Variant, Vocabulary,
    VocabularyRole, VocabularyTerm, binders, binders_within, internal_names, internal_names_within,
    parse, parse_diagnostic, parse_located, parse_located_checked, parse_located_checked_within,
    parse_vocabulary, parse_within, text_width_warnings, uninitialized_vars, valid_language_tag,
    valid_term_id, validate, validate_checked, walk,
};
pub use print::quint_like;
