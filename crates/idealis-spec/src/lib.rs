//! A specification in Pkl (`pkl eval -f json`): a ubiquitous language of
//! terms bound to model declarations and code symbols, and rules grounded by
//! claims about model checks (plan 0092).
//!
//! [`links`] decides everything that is static: unique ids, resolving
//! references, a closed vocabulary over the referenced models, claimed
//! checks and expectations that fit their checks. Semantic drift between
//! the rendered glossary and prose is left to `jev-lint docs`.
mod adoption;
mod clauses;
mod comparison;
mod laws;
mod specification;
mod vocabulary;
pub use adoption::{
    AdoptionBlocker, EvaluationRevision, Evidence, GoalMeasurement, SemanticComparison,
    assess_adoption,
};
pub use clauses::{
    ClauseEvidence, ClauseReport, LinkStatus, ModelCheck, ReviewStatus, clause_report,
};
pub use comparison::{
    Checker, CheckerReceipt, ComparisonPlan, ComparisonResult, compare_receipts, run_checker,
};
pub use laws::{
    ExampleReport, ExampleResult, LawExamples, LawExamplesStatus, evaluate_law_examples,
};
pub use specification::{
    LoadedSpecification, SpecificationIndex, compile_specification, is_specification_file,
    load_specification, load_specification_at, read_spec, read_spec_at, require_specification_file,
    specification_imports, symbol_site,
};
pub use vocabulary::{compile_vocabulary, vocabulary_uses};

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub use idealis_syntax::LocalizedText as Text;
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ModelRef {
    pub path: String,
    pub name: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CodeRef {
    pub path: String,
    pub symbol: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Term {
    pub id: String,
    pub kind: String,
    pub group: String,
    pub name: Text,
    pub definition: Text,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub avoid: Vec<String>,
    #[serde(default)]
    pub model: Vec<ModelRef>,
    #[serde(default)]
    pub code: Vec<CodeRef>,
    #[serde(default)]
    pub flow: Option<TermFlow>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermFlow {
    pub role: String,
    pub input: Vec<String>,
    pub output: Vec<String>,
    pub compared_with: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Claim {
    pub model: String,
    pub check: String,
    pub expect: String,
    #[serde(default)]
    pub integration: bool,
}
/// A sentence within a rule with its own model claim and correspondence review.
#[derive(Clone, Debug, Deserialize)]
pub struct Clause {
    pub id: String,
    pub text: Text,
    pub claim: Option<Claim>,
    pub reviewed: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Rule {
    pub id: String,
    pub context: Option<String>,
    pub text: Text,
    pub terms: Vec<String>,
    #[serde(default)]
    pub claims: Vec<Claim>,
    #[serde(default)]
    pub clauses: Vec<Clause>,
    pub unformalized: Option<String>,
    /// Present when the rule was declared as a `law` (plan 0145).
    #[serde(default)]
    pub law: Option<LawRecord>,
}

/// What a `law` adds to a rule (plan 0145).
#[derive(Clone, Debug, Deserialize)]
pub struct LawRecord {
    /// The contract or decision the law comes from.
    pub authority: Text,
    /// What the law assumes about the world outside the model.
    #[serde(default)]
    pub assumes: Option<Text>,
    /// What the law does not establish.
    pub limits: Text,
    #[serde(default)]
    pub examples: Vec<LawExample>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExampleExpect {
    /// The claim's property must be false on the example.
    Rejects,
    /// The claim's property must be true on the example.
    Admits,
}

/// A state (for an invariant) or a step (for a transition).
#[derive(Clone, Debug, Deserialize)]
pub struct LawExample {
    pub name: String,
    pub expect: ExampleExpect,
    #[serde(default)]
    pub state: Option<ExampleValues>,
    #[serde(default)]
    pub step: Option<LawStep>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LawStep {
    pub action: String,
    pub args: BTreeMap<String, String>,
    pub before: ExampleValues,
    pub after: ExampleValues,
}

pub use idealis_semantics::reference::ExampleValues;

impl Rule {
    pub fn all_claims(&self) -> impl Iterator<Item = &Claim> {
        self.claims.iter().chain(
            self.clauses
                .iter()
                .filter_map(|clause| clause.claim.as_ref()),
        )
    }
}
/// An implementation checked against a model by a named test (plan 0093).
#[derive(Clone, Debug, Deserialize)]
pub struct Grounding {
    pub id: Option<String>,
    pub model: String,
    pub context: Option<String>,
    pub implementation: CodeRef,
    pub test: CodeRef,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Spec {
    pub id: String,
    pub name: Text,
    pub groups: Vec<String>,
    pub terms: Vec<Term>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub groundings: Vec<Grounding>,
}

/// Reads a JSON module with a `spec` property, as produced by `pkl eval -f json`.
/// Lists whose Pkl default is empty may be omitted.
pub fn from_json(json: &str) -> Result<Spec, String> {
    #[derive(Deserialize)]
    struct Module {
        spec: Spec,
    }
    serde_json::from_str::<Module>(json)
        .map(|module| module.spec)
        .map_err(|error| format!("spec JSON: {error}"))
}

/// A broken link, named by the check of plan 0092 it fails.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    /// D1..D4.
    pub check: &'static str,
    pub message: String,
}
fn problem(check: &'static str, message: impl Into<String>) -> Problem {
    Problem {
        check,
        message: message.into(),
    }
}

/// Whether `symbol` occurs in `source` as a whole identifier.
fn occurs(source: &str, symbol: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    source.match_indices(symbol).any(|(start, _)| {
        let before = source[..start].chars().next_back();
        let after = source[start + symbol.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// Static checks D1..D4 against files under `root`. Model files are parsed
/// with rmodel; code files are read as text.
pub fn links(spec: &Spec, root: &Path) -> Vec<Problem> {
    let mut problems = Vec::new();
    // D1: unique ids, known groups, known terms in rules.
    let mut ids = BTreeSet::new();
    for term in &spec.terms {
        if !ids.insert(term.id.as_str()) {
            problems.push(problem("D1", format!("duplicate term {}", term.id)));
        }
        if !spec.groups.contains(&term.group) {
            problems.push(problem(
                "D1",
                format!("{}: unknown group {}", term.id, term.group),
            ));
        }
    }
    let mut rule_ids = BTreeSet::new();
    for rule in &spec.rules {
        if !rule_ids.insert(rule.id.as_str()) {
            problems.push(problem("D1", format!("duplicate rule {}", rule.id)));
        }
        let mut clause_ids = BTreeSet::new();
        for clause in &rule.clauses {
            if clause.id.is_empty() || !clause_ids.insert(clause.id.as_str()) {
                problems.push(problem(
                    "D1",
                    format!("{}: empty or duplicate clause id {:?}", rule.id, clause.id),
                ));
            }
        }
        for term in &rule.terms {
            if !ids.contains(term.as_str()) {
                problems.push(problem("D1", format!("{}: unknown term {term}", rule.id)));
            }
        }
    }
    // D2: references resolve.
    let mut models: BTreeMap<&str, Option<idealis_syntax::Model>> = BTreeMap::new();
    let paths = spec
        .terms
        .iter()
        .flat_map(|term| term.model.iter().map(|reference| reference.path.as_str()))
        .chain(
            spec.rules
                .iter()
                .flat_map(|rule| rule.all_claims().map(|claim| claim.model.as_str())),
        )
        .chain(
            spec.groundings
                .iter()
                .map(|grounding| grounding.model.as_str()),
        );
    for path in paths {
        models
            .entry(path)
            .or_insert_with(|| match std::fs::read_to_string(root.join(path)) {
                Ok(source) => match idealis_syntax::parse(&source) {
                    Ok(model) => Some(model),
                    Err(error) => {
                        problems.push(problem("D2", format!("{path}: {error}")));
                        None
                    }
                },
                Err(error) => {
                    problems.push(problem("D2", format!("{path}: {error}")));
                    None
                }
            });
    }
    let declarations = |model: &idealis_syntax::Model| -> Vec<String> {
        model
            .sigs
            .iter()
            .cloned()
            .chain(
                model
                    .enums
                    .iter()
                    .flat_map(|(name, members)| std::iter::once(name).chain(members).cloned()),
            )
            .chain(model.relations.iter().map(|relation| relation.name.clone()))
            .chain(model.actions.iter().map(|action| action.name.clone()))
            .collect()
    };
    let mut bound: BTreeSet<(String, String)> = BTreeSet::new();
    for term in &spec.terms {
        for reference in &term.model {
            let Some(Some(model)) = models.get(reference.path.as_str()) else {
                continue;
            };
            // A term may name a declaration or a check (plan 0092); D3 still
            // requires claims for checks (review of #103).
            if !declarations(model).contains(&reference.name)
                && !model
                    .checks
                    .iter()
                    .any(|check| check.name == reference.name)
                && !model
                    .transitions
                    .iter()
                    .any(|check| check.name == reference.name)
            {
                problems.push(problem(
                    "D2",
                    format!(
                        "{}: {} declares no {}",
                        term.id, reference.path, reference.name
                    ),
                ));
            }
            if !bound.insert((reference.path.clone(), reference.name.clone())) {
                problems.push(problem(
                    "D2",
                    format!(
                        "{} {} is bound to more than one term",
                        reference.path, reference.name
                    ),
                ));
            }
        }
        for reference in &term.code {
            match std::fs::read_to_string(root.join(&reference.path)) {
                Ok(source) if occurs(&source, &reference.symbol) => {}
                Ok(_) => problems.push(problem(
                    "D2",
                    format!(
                        "{}: {} has no identifier {}",
                        term.id, reference.path, reference.symbol
                    ),
                )),
                Err(error) => problems.push(problem(
                    "D2",
                    format!("{}: {}: {error}", term.id, reference.path),
                )),
            }
        }
    }
    for grounding in &spec.groundings {
        for reference in [&grounding.implementation, &grounding.test] {
            match std::fs::read_to_string(root.join(&reference.path)) {
                Ok(source) if occurs(&source, &reference.symbol) => {}
                Ok(_) => problems.push(problem(
                    "D2",
                    format!(
                        "grounding of {}: {} has no identifier {}",
                        grounding.model, reference.path, reference.symbol
                    ),
                )),
                Err(error) => problems.push(problem(
                    "D2",
                    format!(
                        "grounding of {}: {}: {error}",
                        grounding.model, reference.path
                    ),
                )),
            }
        }
    }
    // D3: a closed vocabulary over the referenced models, and every check
    // claimed.
    let claimed: BTreeSet<(String, String)> = spec
        .rules
        .iter()
        .flat_map(|rule| {
            rule.all_claims()
                .map(|claim| (claim.model.clone(), claim.check.clone()))
        })
        .collect();
    for (path, model) in &models {
        let Some(model) = model else { continue };
        for name in declarations(model) {
            if !bound.contains(&(path.to_string(), name.clone())) {
                problems.push(problem("D3", format!("{path}: {name} is bound to no term")));
            }
        }
        let checks = model
            .checks
            .iter()
            .map(|check| &check.name)
            .chain(model.transitions.iter().map(|check| &check.name));
        for name in checks {
            if !claimed.contains(&(path.to_string(), name.clone())) {
                problems.push(problem(
                    "D3",
                    format!("{path}: check {name} is claimed by no rule"),
                ));
            }
        }
    }
    // D4: claims fit their checks; rules are grounded or say why not.
    let mut seen = BTreeSet::new();
    for rule in &spec.rules {
        // A law's examples are judged by one direct claim; the parser
        // enforces this, JSON written another way is checked here.
        let claims = rule.all_claims().count();
        if rule.law.is_some() && claims > 0 && (claims != 1 || rule.claims.len() != 1) {
            problems.push(problem(
                "D4",
                format!("{} is a law and needs exactly one claim", rule.id),
            ));
        }
        if rule.all_claims().next().is_none()
            && rule.unformalized.as_deref().is_none_or(str::is_empty)
        {
            problems.push(problem(
                "D4",
                format!("{} has no claim and no reason", rule.id),
            ));
        }
        for claim in rule.all_claims() {
            if !seen.insert((claim.model.as_str(), claim.check.as_str())) {
                problems.push(problem(
                    "D4",
                    format!("{} {} is claimed twice", claim.model, claim.check),
                ));
            }
            let Some(Some(model)) = models.get(claim.model.as_str()) else {
                continue;
            };
            let Some((kind, _)) = clauses::lookup_check(model, &claim.check) else {
                problems.push(problem(
                    "D4",
                    format!("{}: {} has no check {}", rule.id, claim.model, claim.check),
                ));
                continue;
            };
            if !kind.accepts(&claim.expect) {
                let kind = kind.name();
                problems.push(problem(
                    "D4",
                    format!(
                        "{}: {} expects {} of a {kind} check",
                        rule.id, claim.check, claim.expect
                    ),
                ));
            } else if let Some(expected) = model.expected(&claim.check)
                && expected.as_str() != claim.expect
            {
                // Plan 0164: `expect` in the model, or the default, and the
                // claim state the same verdict.
                problems.push(problem(
                    "D4",
                    format!(
                        "{}: {} is claimed {} but the model expects {}",
                        rule.id,
                        claim.check,
                        claim.expect,
                        expected.as_str()
                    ),
                ));
            }
        }
    }
    problems.sort();
    problems
}

/// The Japanese glossary and rules as Markdown: what jev-lint reads.
pub fn render(spec: &Spec, source: &str) -> String {
    fn display<'a>(text: &'a Text, language: &str) -> &'a str {
        text.get(language)
            .or_else(|| text.get("default"))
            .or_else(|| text.values().next())
            .map_or("", String::as_str)
    }
    let mut out = format!(
        "# {}\n\n<!-- Generated from {source} by idealis-spec (plan 0092). Do not edit. -->\n",
        display(&spec.name, "ja")
    );
    for group in &spec.groups {
        out.push_str(&format!("\n## {group}\n"));
        for term in spec.terms.iter().filter(|term| &term.group == group) {
            out.push_str(&format!(
                "\n### {}（{}）\n\n{}\n\n",
                display(&term.name, "ja"),
                display(&term.name, "en"),
                display(&term.definition, "ja")
            ));
            out.push_str(&format!("- id: `{}`\n", term.id));
            if let Some(flow) = &term.flow {
                out.push_str(&format!("- 種類: `{}`\n", flow.role));
                for (label, references) in [
                    ("入力", &flow.input),
                    ("出力", &flow.output),
                    ("比較先", &flow.compared_with),
                ] {
                    if !references.is_empty() {
                        let ids = references
                            .iter()
                            .map(|id| format!("`{id}`"))
                            .collect::<Vec<_>>();
                        out.push_str(&format!("- {label}: {}\n", ids.join("、")));
                    }
                }
            }
            if !term.aliases.is_empty() {
                out.push_str(&format!("- 同じ意味の語: {}\n", term.aliases.join("、")));
            }
            if !term.avoid.is_empty() {
                out.push_str(&format!(
                    "- この意味に使わない語: {}\n",
                    term.avoid.join("、")
                ));
            }
            for reference in &term.model {
                out.push_str(&format!(
                    "- モデル: `{}` の `{}`\n",
                    reference.path, reference.name
                ));
            }
            for reference in &term.code {
                out.push_str(&format!(
                    "- コード: `{}` の `{}`\n",
                    reference.path, reference.symbol
                ));
            }
        }
    }
    if !spec.groundings.is_empty() {
        out.push_str("\n## 実装の照合\n\n");
        for grounding in &spec.groundings {
            out.push_str(&format!(
                "- `{}` の `{}` を、`{}` の `{}` がモデル `{}` と照合する\n",
                grounding.implementation.path,
                grounding.implementation.symbol,
                grounding.test.path,
                grounding.test.symbol,
                grounding.model
            ));
        }
    }
    if !spec.rules.is_empty() {
        out.push_str("\n## rule\n");
        for rule in &spec.rules {
            out.push_str(&format!(
                "\n### {}\n\n{}\n\n",
                rule.id,
                display(&rule.text, "ja")
            ));
            for claim in &rule.claims {
                out.push_str(&format!(
                    "- `{}` の `{}` は {}\n",
                    claim.model, claim.check, claim.expect
                ));
            }
            for clause in &rule.clauses {
                out.push_str(&format!(
                    "- `{}`　{}\n",
                    clause.id,
                    display(&clause.text, "ja")
                ));
                if let Some(claim) = &clause.claim {
                    out.push_str(&format!(
                        "  - `{}` の `{}` は {}\n",
                        claim.model, claim.check, claim.expect
                    ));
                }
            }
            if let Some(reason) = &rule.unformalized {
                out.push_str(&format!("- 形式化しない理由: {reason}\n"));
            }
        }
    }
    out
}

/// Inputs of the `jev-lint docs` manifest (plan 0092).
pub struct Drift<'a> {
    /// The rendered glossary every crate document is compared against.
    pub glossary: &'a str,
    /// Crate documents, compared with the glossary for terminology (J1).
    pub documents: Vec<String>,
    /// Rendered rule lists and their specifications: each rule is compared
    /// with every model its claims name (J2).
    pub rules: Vec<(&'a str, &'a Spec)>,
    /// Control comparisons: (id, mode, reference, target path, heading).
    pub controls: Vec<(&'a str, &'a str, &'a str, &'a str, Option<&'a str>)>,
}

fn source_id(path: &str) -> String {
    path.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// The manifest for `jev-lint docs --document-manifest`, derived from the
/// specifications so a new rule or crate document is compared without a
/// hand edit.
pub fn documents_manifest(drift: &Drift<'_>) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let mut files = serde_json::Map::new();
    let mut clash = None;
    // Two paths with one source id would silently merge (review of #103).
    let mut register = |path: &str, role: &str| {
        let id = source_id(path);
        match files.get(&id) {
            Some(existing) if existing["path"] != path => {
                clash.get_or_insert_with(|| {
                    format!("{path} and {} share the source id {id}", existing["path"])
                });
            }
            Some(_) => {}
            None => {
                files.insert(id, json!({"path": path, "role": role}));
            }
        }
    };
    register(drift.glossary, "reference");
    for document in &drift.documents {
        register(document, "document");
    }
    let mut comparisons = Vec::new();
    for document in &drift.documents {
        comparisons.push(json!({
            "id": format!("terms-{}", source_id(document)),
            "topic": "idealis の語彙（用語集）の定義・避ける語と、この文書での語の使い方",
            "mode": "terminology",
            "reference": {"source": source_id(drift.glossary)},
            "target": {"source": source_id(document)},
        }));
    }
    for (rendered, spec) in &drift.rules {
        register(rendered, "document");
        for rule in &spec.rules {
            let models: BTreeSet<&str> = rule
                .all_claims()
                .map(|claim| claim.model.as_str())
                .collect();
            for model in models {
                register(model, "reference");
                let prefix = if rule
                    .id
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_uppercase)
                {
                    "rule"
                } else {
                    "native-rule"
                };
                comparisons.push(json!({
                    "id": format!("{prefix}-{}-{}", rule.id.to_ascii_lowercase(), source_id(model)),
                    "topic": format!("rule {} の文と、モデル {model} の宣言・action・checkの意味", rule.id),
                    "mode": "semantic",
                    "reference": {"source": source_id(model)},
                    "target": {"source": source_id(rendered), "heading": rule.id},
                }));
            }
        }
    }
    for (id, mode, reference, target, heading) in &drift.controls {
        register(reference, "reference");
        register(target, "document");
        let mut selector = json!({"source": source_id(target)});
        if let Some(heading) = heading {
            selector["heading"] = json!(heading);
        }
        comparisons.push(json!({
            "id": format!("control-{id}"),
            "topic": if *mode == "terminology" {
                "idealis の語彙（用語集）の定義・避ける語と、この文書での語の使い方".to_owned()
            } else {
                format!("rule {} の文と、モデル {reference} の宣言・action・checkの意味", heading.unwrap_or(id))
            },
            "mode": mode,
            "reference": {"source": source_id(reference)},
            "target": selector,
        }));
    }
    let mut roots: Vec<String> = files
        .values()
        .map(|file| file["path"].as_str().unwrap().to_owned())
        .collect();
    roots.sort();
    if let Some(clash) = clash {
        return Err(clash);
    }
    Ok(json!({
        "schema": "jev-lint-documents-manifest-1",
        "roots": roots,
        "files": files,
        "comparisons": comparisons,
    }))
}
