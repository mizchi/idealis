//! One entry point for an Idealis model's questions (plan 0101). Each checker
//! declares, per question, whether it answers completely, within a bound, or
//! not at all; answers use the glossary's words, and `auto` prefers a
//! complete answer.
use serde::{Deserialize, Serialize};

pub mod explain;
pub mod project;
pub mod refinements;

/// A question a model asks: one of its checks, or the built-in multiplicity
/// check `Declarations` (plan 0099).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Temporal,
    Transition,
    Invariant,
    Reachable,
    /// `deadlock Name unless { … }` (issue #272): `holds` or `violated`.
    Deadlock,
    /// `always reachable Name { … }` (#441): `holds` or `violated`.
    #[serde(rename = "always_reachable")]
    AlwaysReachable,
}

impl Kind {
    /// Whether the traces of at most `steps` transitions answer the question
    /// within that bound (issue #246). They do not where the answer rests on
    /// what follows the last state.
    fn is_bounded(self) -> bool {
        match self {
            Self::Transition | Self::Invariant | Self::Reachable => true,
            Self::Temporal | Self::Deadlock | Self::AlwaysReachable => false,
        }
    }
}

/// How far a checker's answer reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Coverage {
    /// Every reachable state of every configuration.
    Complete,
    /// Traces of at most `steps` transitions from the initial state
    /// (issue #284): SAT's trace bound, or the depth bound a complete
    /// checker falls back to when its search does not finish (issue #246).
    Bounded { steps: usize },
    /// Nothing: the question was skipped, not checked (#283), or the
    /// checker failed and its answer is `error` (#330).
    None,
}

/// Whether a checker answers a question, and how far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Support {
    Yes(Coverage),
    No(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Holds,
    Violated,
    Reachable,
    Unreachable,
    /// No initial state: not a pass.
    Empty,
    /// An incomplete search could not establish a verdict.
    Unknown,
    /// The checker failed; never read as any other verdict.
    Error,
    /// The config the model was lowered from does not select the question
    /// (#283). Not an answer: never a pass, a failure or a definite result.
    Skipped,
}

impl Verdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Holds => "holds",
            Self::Violated => "violated",
            Self::Reachable => "reachable",
            Self::Unreachable => "unreachable",
            Self::Empty => "empty",
            Self::Unknown => "unknown",
            Self::Error => "error",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub question: String,
    pub checker: &'static str,
    pub verdict: Verdict,
    pub coverage: Coverage,
    /// The depth of a violation or a reachable state, in transitions, when
    /// known: the shortest for a complete search, the depth of its own
    /// witness for SAT, which need not be the shortest (issue #300).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<usize>,
    /// The values of an `always reachable` property's parameters (#443) that a
    /// violation is about, written as a command's arguments are.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub args: serde_json::Map<String, serde_json::Value>,
    /// Every value of these parameters with a violation (#448), nearest first:
    /// the first is the one `args` and `depth` are about. A longer list is
    /// cut; `detail` counts them all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lacking: Vec<Lacking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    /// The checker's temporal counterexample, if it found a cycle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lasso: Option<serde_json::Value>,
    /// The path to a SAT witness (issue #300).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
}

/// A value of an `always reachable` property's parameters that has reachable
/// states without a path to the condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Lacking {
    pub args: serde_json::Map<String, serde_json::Value>,
    /// The fewest steps to one of these states.
    pub depth: usize,
    /// How many of the states found they are.
    pub states: usize,
}

/// A witness's path from an initial state, or why it could not be read
/// back from the checker's own representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Trace {
    /// `config`, `initial`, `commands` and `finalState`, as the `witness`
    /// command and the external checker protocol write them.
    Path(serde_json::Value),
    /// Why no path was decoded; the verdict stands, the path is missing.
    Undecoded { undecoded: String },
}

/// Why a search could not cover the question's declared range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Diagnostic {
    Budget {
        resource: String,
    },
    ScopeExit {
        #[serde(skip_serializing_if = "Option::is_none")]
        depth: Option<usize>,
    },
    DeclarationViolation {
        #[serde(skip_serializing_if = "Option::is_none")]
        depth: Option<usize>,
    },
    EnumerationLimit {
        relation: String,
    },
    ArgumentEnumerationLimit {
        action: String,
        sort: String,
    },
    ConditionLimit {
        formula: String,
        conditions: u64,
    },
    /// A fact, `init`, guard or update failed to evaluate, such as a
    /// `choose` from an empty set (#320): the search stopped there.
    EvaluationError {
        message: String,
    },
}

impl Diagnostic {
    fn budget(resource: impl Into<String>) -> Self {
        Self::Budget {
            resource: resource.into(),
        }
    }
}

/// The reason in words, with the argument that raises a budget.
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at = |depth: &Option<usize>| match depth {
            Some(depth) => format!(" after {depth} steps"),
            None => String::new(),
        };
        match self {
            Self::Budget { resource } if resource == "states" => {
                write!(
                    f,
                    "the budget of states ran out; a larger --max-states may answer it"
                )
            }
            Self::Budget { resource } => write!(f, "the budget of {resource} ran out"),
            Self::ScopeExit { depth } => write!(f, "a value leaves its scope{}", at(depth)),
            Self::DeclarationViolation { depth } => {
                write!(f, "a declaration is broken{}", at(depth))
            }
            Self::EnumerationLimit { relation } => {
                write!(f, "{relation} has too many values to list")
            }
            Self::ArgumentEnumerationLimit { action, sort } => {
                write!(f, "{action}: {sort} has too many values to list")
            }
            Self::ConditionLimit {
                formula,
                conditions,
            } => write!(f, "{formula} tests {conditions} conditions"),
            Self::EvaluationError { message } => f.write_str(message),
        }
    }
}

/// Translate reference coverage information without inferring causes from a verdict.
pub fn reference_diagnostics(
    scope: idealis_model::reference::Outcome,
    stop: Option<&idealis_model::reference::StopReason>,
) -> Vec<Diagnostic> {
    use idealis_model::reference::{Outcome, StopReason};
    let mut diagnostics = Vec::new();
    if let Outcome::Violated { depth } = scope {
        diagnostics.push(Diagnostic::ScopeExit { depth: Some(depth) });
    }
    match stop {
        Some(StopReason::Budget) => diagnostics.push(Diagnostic::budget("states")),
        Some(StopReason::ArgumentBudget) => diagnostics.push(Diagnostic::budget("arguments")),
        Some(StopReason::EnumerationLimit { relation }) => {
            diagnostics.push(Diagnostic::EnumerationLimit {
                relation: relation.clone(),
            });
        }
        Some(StopReason::ArgumentEnumerationLimit { action, sort }) => {
            diagnostics.push(Diagnostic::ArgumentEnumerationLimit {
                action: action.clone(),
                sort: sort.clone(),
            });
        }
        Some(StopReason::ConditionLimit {
            formula,
            conditions,
        }) => {
            diagnostics.push(Diagnostic::ConditionLimit {
                formula: formula.clone(),
                conditions: *conditions,
            });
        }
        Some(StopReason::Evaluation { message }) => {
            diagnostics.push(Diagnostic::EvaluationError {
                message: message.clone(),
            });
        }
        None => {}
    }
    diagnostics
}

impl Answer {
    /// A witness, or a negative answer over the complete space.
    pub fn definite(&self) -> bool {
        match self.verdict {
            Verdict::Violated | Verdict::Reachable => true,
            Verdict::Holds | Verdict::Unreachable | Verdict::Empty => {
                self.coverage == Coverage::Complete
            }
            Verdict::Unknown | Verdict::Error | Verdict::Skipped => false,
        }
    }
}

/// Budgets shared by the checkers.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub states: usize,
    pub work: u64,
    pub sat: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            states: 2_000_000,
            work: 500_000_000,
            sat: 50_000_000,
        }
    }
}

pub trait Checker {
    fn name(&self) -> &'static str;
    fn supports(&self, model: &idealis_model::Model, question: &Question) -> Support;
    /// Answers a question the checker supports.
    fn answer(&self, model: &idealis_model::Model, question: &Question, budget: Budget) -> Answer;
}

/// The model's questions, its checks first and `Declarations` last.
pub fn questions(model: &idealis_model::Model) -> Vec<Question> {
    model
        .checks
        .iter()
        .map(|check| Question {
            name: check.name.clone(),
            kind: match check.kind {
                idealis_model::CheckKind::Invariant => Kind::Invariant,
                idealis_model::CheckKind::Reachable => Kind::Reachable,
                idealis_model::CheckKind::Deadlock => Kind::Deadlock,
                idealis_model::CheckKind::AlwaysReachable => Kind::AlwaysReachable,
            },
        })
        .chain(model.temporal.iter().map(|check| Question {
            name: check.name.clone(),
            kind: Kind::Temporal,
        }))
        .chain(model.transitions.iter().map(|check| Question {
            name: check.name.clone(),
            kind: Kind::Transition,
        }))
        .chain(std::iter::once(Question {
            name: idealis_model::DECLARATIONS.to_owned(),
            kind: Kind::Invariant,
        }))
        .collect()
}

/// The registered checkers, in `auto`'s order of preference.
pub fn checkers() -> Vec<Box<dyn Checker>> {
    vec![
        Box::new(checkers::Reference),
        Box::new(checkers::Explicit),
        Box::new(checkers::Sat),
        Box::new(checkers::Rprob),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The first checker with a complete answer, else the first with any.
    Auto,
    Named(String),
    All,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NoQuestion(String),
    NoChecker(String),
    DuplicateChecker(&'static str),
    /// No checker answers the question; each one's reason.
    Unsupported(String, Vec<(&'static str, String)>),
    /// No checker answers the question, which the config also skips (#283).
    UnsupportedSkipped(String, Vec<(&'static str, String)>, String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoQuestion(name) => write!(f, "no question named {name}"),
            Error::NoChecker(name) => write!(f, "no checker named {name}"),
            Error::DuplicateChecker(name) => write!(f, "duplicate checker {name}"),
            Error::Unsupported(name, reasons) => {
                write!(f, "no checker answers {name}:")?;
                for (checker, reason) in reasons {
                    write!(f, " {checker}: {reason};")?;
                }
                Ok(())
            }
            Error::UnsupportedSkipped(name, reasons, skipped) => {
                write!(f, "{}", Error::Unsupported(name.clone(), reasons.clone()))?;
                write!(f, " {name} is also {skipped}")
            }
        }
    }
}

/// The answers to one question, and whether two definite answers disagree.
#[derive(Debug, Serialize)]
pub struct Report {
    /// The model the question belongs to, when its file has several
    /// (issue #248); absent for a file with one model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub question: String,
    /// The check configuration the question was answered in (plan 0166);
    /// absent for a model without configs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    pub answers: Vec<Answer>,
    pub disagreement: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<UnsupportedChecker>,
}

#[derive(Debug, Serialize)]
pub struct UnsupportedChecker {
    pub checker: &'static str,
    pub reason: String,
}

pub fn check(
    model: &idealis_model::Model,
    name: &str,
    selection: &Selection,
    budget: Budget,
) -> Result<Report, Error> {
    let checkers = checkers();
    let registered: Vec<_> = checkers.iter().map(Box::as_ref).collect();
    check_with(model, name, selection, budget, &registered)
}

/// Check a question with an ordered list of caller-supplied checkers.
pub fn check_with(
    model: &idealis_model::Model,
    name: &str,
    selection: &Selection,
    budget: Budget,
    registered: &[&dyn Checker],
) -> Result<Report, Error> {
    let question = questions(model)
        .into_iter()
        .find(|question| question.name == name)
        .ok_or_else(|| Error::NoQuestion(name.to_owned()))?;
    let mut names = std::collections::BTreeSet::new();
    for checker in registered {
        if !names.insert(checker.name()) {
            return Err(Error::DuplicateChecker(checker.name()));
        }
    }
    let candidates: Vec<&dyn Checker> = match selection {
        Selection::Named(wanted) => vec![
            registered
                .iter()
                .copied()
                .find(|checker| checker.name() == wanted)
                .ok_or_else(|| Error::NoChecker(wanted.clone()))?,
        ],
        _ => registered.to_vec(),
    };
    // #283: properties the config skips take no part in support or search.
    let asked = model.asking(&question.name);
    let model = &asked;
    let mut reasons = Vec::new();
    let mut supported = Vec::new();
    for checker in candidates {
        match checker.supports(model, &question) {
            Support::Yes(coverage) => supported.push((checker, coverage)),
            Support::No(reason) => reasons.push((checker.name(), reason)),
        }
    }
    let skip = model.skipped(&question.name);
    if supported.is_empty() {
        // #283: skipping a question does not hide that no checker answers it.
        return Err(match skip {
            Some(reason) => Error::UnsupportedSkipped(question.name, reasons, reason),
            None => Error::Unsupported(question.name, reasons),
        });
    }
    if let Some(reason) = skip {
        return Ok(skipped(question, selection, supported, reasons, reason));
    }
    let chosen = match selection {
        Selection::Auto => {
            let complete = supported
                .iter()
                .find(|(_, coverage)| *coverage == Coverage::Complete);
            vec![*complete.unwrap_or(&supported[0])]
        }
        _ => supported,
    };
    let answers: Vec<Answer> = chosen
        .iter()
        .map(|&(checker, coverage)| {
            let answer = checker.answer(model, &question, budget);
            validate_answer(model, checker, &question, coverage, answer)
        })
        .collect();
    let disagreement = answers
        .iter()
        .enumerate()
        .any(|(i, a)| answers[i + 1..].iter().any(|b| answers_disagree(a, b)));
    Ok(Report {
        model: None,
        question: question.name,
        config: None,
        answers,
        disagreement,
        unsupported: reasons
            .into_iter()
            .map(|(checker, reason)| UnsupportedChecker { checker, reason })
            .collect(),
    })
}

/// The details of an `error` that `check_with` puts in place of an answer
/// that contradicts the checker's declaration or the question: a checker
/// bug, unlike an error the checker reports itself.
pub const INVALID_ANSWERS: [&str; 4] = [
    "answer identifies a different checker or question",
    "answer coverage differs from declared support",
    "answer verdict does not fit the question",
    "witness depth lies outside the declared coverage",
];

/// The report for a question the model skips (#283): one `skipped` answer
/// from each checker the selection would have asked, without running any.
/// The checkers that cannot answer it stay unsupported, as in a config that
/// checks it.
fn skipped(
    question: Question,
    selection: &Selection,
    supported: Vec<(&dyn Checker, Coverage)>,
    reasons: Vec<(&'static str, String)>,
    reason: String,
) -> Report {
    let asked: Vec<&'static str> = if *selection == Selection::Auto {
        let complete = supported
            .iter()
            .find(|(_, coverage)| *coverage == Coverage::Complete);
        vec![complete.unwrap_or(&supported[0]).0.name()]
    } else {
        supported
            .iter()
            .map(|(checker, _)| checker.name())
            .collect()
    };
    Report {
        model: None,
        answers: asked
            .into_iter()
            .map(|checker| Answer {
                question: question.name.clone(),
                checker,
                verdict: Verdict::Skipped,
                coverage: Coverage::None,
                depth: None,
                args: serde_json::Map::new(),
                lacking: Vec::new(),
                detail: Some(reason.clone()),
                diagnostics: Vec::new(),
                lasso: None,
                trace: None,
            })
            .collect(),
        question: question.name,
        config: None,
        disagreement: false,
        unsupported: reasons
            .into_iter()
            .map(|(checker, reason)| UnsupportedChecker { checker, reason })
            .collect(),
    }
}

impl Report {
    /// Whether no checker answered: the model skips the question (#283).
    pub fn skipped(&self) -> bool {
        self.answers
            .iter()
            .all(|answer| answer.verdict == Verdict::Skipped)
            && !self.answers.is_empty()
    }
}

fn validate_answer(
    model: &idealis_model::Model,
    checker: &dyn Checker,
    question: &Question,
    coverage: Coverage,
    answer: Answer,
) -> Answer {
    // A checker that declares complete coverage may fall back to the model's
    // depth bound when its complete search does not finish (issue #246).
    let fallback = coverage == Coverage::Complete
        && question.kind.is_bounded()
        && model
            .scope
            .steps
            .is_some_and(|steps| answer.coverage == Coverage::Bounded { steps });
    let problem = if answer.question != question.name || answer.checker != checker.name() {
        INVALID_ANSWERS[0]
    } else if answer.verdict == Verdict::Error {
        // A failed checker covers nothing, whatever it declared (#330).
        return Answer {
            coverage: Coverage::None,
            ..answer
        };
    } else if answer.coverage != coverage && !fallback {
        INVALID_ANSWERS[1]
    } else if match answer.verdict {
        Verdict::Reachable | Verdict::Unreachable => question.kind != Kind::Reachable,
        Verdict::Holds | Verdict::Violated => question.kind == Kind::Reachable,
        _ => false,
    } {
        INVALID_ANSWERS[2]
    } else if let Coverage::Bounded { steps } = answer.coverage
        && matches!(answer.verdict, Verdict::Reachable | Verdict::Violated)
        && answer.depth.is_some_and(|depth| depth > steps)
    {
        INVALID_ANSWERS[3]
    } else {
        return answer;
    };
    Answer {
        question: question.name.clone(),
        checker: checker.name(),
        verdict: Verdict::Error,
        coverage: Coverage::None,
        depth: None,
        args: serde_json::Map::new(),
        lacking: Vec::new(),
        detail: Some(problem.into()),
        diagnostics: Vec::new(),
        lasso: None,
        trace: None,
    }
}

/// Two answers contradict each other. A bounded negative answer only claims
/// there is no witness within its `steps` transitions, so a deeper witness
/// from a complete search does not contradict it.
pub fn disagree(a: &Answer, b: &Answer, _model_steps: usize) -> bool {
    answers_disagree(a, b)
}

fn answers_disagree(a: &Answer, b: &Answer) -> bool {
    // A failed evaluation is a fact about the model (#320): a complete
    // search that answers without meeting it took another path.
    let evaluation_error = |answer: &Answer| {
        answer.verdict == Verdict::Error
            && answer
                .diagnostics
                .iter()
                .any(|diagnostic| matches!(diagnostic, Diagnostic::EvaluationError { .. }))
    };
    let complete = |answer: &Answer| {
        answer.coverage == Coverage::Complete
            && !matches!(
                answer.verdict,
                Verdict::Unknown | Verdict::Error | Verdict::Skipped
            )
    };
    if (evaluation_error(a) && complete(b)) || (evaluation_error(b) && complete(a)) {
        return true;
    }
    let decided = |answer: &Answer| {
        !matches!(
            answer.verdict,
            Verdict::Unknown | Verdict::Error | Verdict::Skipped
        )
    };
    if !decided(a) || !decided(b) || a.verdict == b.verdict {
        return false;
    }
    for (bounded, other) in [(a, b), (b, a)] {
        if let Coverage::Bounded { steps } = bounded.coverage
            && matches!(bounded.verdict, Verdict::Holds | Verdict::Unreachable)
        {
            if other.depth.is_some_and(|depth| depth > steps) {
                return false;
            }
            // A run with no instance cannot tell empty from unreachable.
            if bounded.verdict == Verdict::Unreachable && other.verdict == Verdict::Empty {
                return false;
            }
        }
    }
    true
}

pub mod checkers;
pub mod conform;
pub mod inductive;
pub mod ir;
pub mod mutate;
pub mod schema;
