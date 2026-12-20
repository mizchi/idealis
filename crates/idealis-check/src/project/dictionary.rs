use super::{byte_offset, position};
use idealis_model::{CheckedModel, VocabularyRole};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    id: String,
    terms: Vec<Term>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Term {
    id: String,
    kind: String,
    name: BTreeMap<String, String>,
    definition: BTreeMap<String, String>,
    /// What the term names in models, as `(path, name)` (#326).
    #[serde(skip)]
    model: Vec<(String, String)>,
}

pub(super) struct Dictionary {
    id: String,
    terms: BTreeMap<String, Term>,
}

impl Dictionary {
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let error = |message: String| format!("{}: {message}", path.display());
        let text = std::fs::read_to_string(path).map_err(|e| error(e.to_string()))?;
        let document: Document = if path
            .extension()
            .is_some_and(|extension| extension == "ideal")
        {
            idealis_spec::require_specification_file(path)?;
            let vocabulary = idealis_model::parse_vocabulary(&text).map_err(|diagnostic| {
                let location = diagnostic.offset.map_or_else(
                    || path.display().to_string(),
                    |offset| position(path, &text[..byte_offset(&text, offset)]),
                );
                format!("{location}: {}", diagnostic.error)
            })?;
            Document {
                id: vocabulary.id,
                terms: vocabulary
                    .terms
                    .into_iter()
                    .map(|term| Term {
                        id: term.id,
                        kind: term.role.as_str().into(),
                        name: term.name,
                        definition: term.description,
                        model: term.model,
                    })
                    .collect(),
            }
        } else {
            let value: Value = serde_json::from_str(&text).map_err(|e| error(e.to_string()))?;
            match value.get("spec") {
                Some(_) => {
                    return Self::from_spec(path, idealis_spec::from_json(&text).map_err(error)?);
                }
                None => serde_json::from_value(value).map_err(|e| error(e.to_string()))?,
            }
        };
        Self::from_document(path, document)
    }

    pub(super) fn from_spec(path: &Path, spec: idealis_spec::Spec) -> Result<Self, String> {
        Self::from_document(
            path,
            Document {
                id: spec.id,
                terms: spec
                    .terms
                    .into_iter()
                    .map(|term| Term {
                        id: term.id,
                        kind: term.flow.map_or(term.kind, |flow| flow.role),
                        name: term.name,
                        definition: term.definition,
                        model: term
                            .model
                            .into_iter()
                            .map(|reference| (reference.path, reference.name))
                            .collect(),
                    })
                    .collect(),
            },
        )
    }

    fn from_document(path: &Path, document: Document) -> Result<Self, String> {
        let error = |message| format!("{}: {message}", path.display());
        if !idealis_model::valid_term_id(&document.id) {
            return Err(error(format!("invalid dictionary ID {:?}", document.id)));
        }
        let mut terms = BTreeMap::new();
        for mut term in document.terms {
            let id = term.id.clone();
            let label = format!("{}: term {id}", path.display());
            super::localization::normalize_text(&label, &mut term.name)?;
            super::localization::normalize_text(&label, &mut term.definition)?;
            if !idealis_model::valid_term_id(&id) {
                return Err(error(format!("invalid term ID {id:?}")));
            }
            if VocabularyRole::from_name(&term.kind).is_none() {
                return Err(error(format!("{id}: unknown term kind {}", term.kind)));
            }
            if term.name.is_empty()
                || term.definition.is_empty()
                || term
                    .name
                    .values()
                    .chain(term.definition.values())
                    .any(|s| s.trim().is_empty())
            {
                return Err(error(format!(
                    "{id}: name and definition need nonempty translations"
                )));
            }
            if terms.insert(id.clone(), term).is_some() {
                return Err(error(format!("duplicate dictionary term {id}")));
            }
        }
        Ok(Self {
            id: document.id,
            terms,
        })
    }

    pub(super) fn check_translations(
        &self,
        policy: &super::Localization,
        issues: &mut Vec<String>,
    ) {
        for term in self.terms.values() {
            policy.check(&format!("term {} name", term.id), &term.name, issues);
            policy.check(
                &format!("term {} description", term.id),
                &term.definition,
                issues,
            );
        }
    }

    /// Each term with the names it denotes in `model`, from its
    /// `model = [{ path, name }]` references; `targets` gives the linked
    /// names a reference denotes. A target must exist and be of the term's
    /// kind.
    pub(super) fn report(
        &self,
        model: &CheckedModel,
        targets: impl Fn(&str, &str) -> Vec<String>,
    ) -> Result<Value, String> {
        let mut terms = Vec::new();
        for term in self.terms.values() {
            let mut names = Vec::new();
            for (path, name) in &term.model {
                for target in targets(path, name) {
                    let id = &term.id;
                    let kind = model
                        .term_target_kind(&target)
                        .ok_or_else(|| format!("term {id}: {path} declares no {name}"))?;
                    let expected = &term.kind;
                    if expected != kind {
                        return Err(format!(
                            "term {id} expects {expected}, but {target} is {kind}"
                        ));
                    }
                    names.push(target);
                }
            }
            let mut entry = json!(term);
            entry["targets"] = json!(names);
            terms.push(entry);
        }
        Ok(json!({"id": self.id, "terms": terms}))
    }
}
