use idealis_spec::{Spec, Text};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Localization {
    required: Vec<String>,
    fallback: Vec<String>,
}

impl Default for Localization {
    fn default() -> Self {
        Self {
            required: Vec::new(),
            fallback: vec!["en".into(), "ja".into()],
        }
    }
}

impl Localization {
    pub(super) fn normalize(&mut self, path: &str) -> Result<(), String> {
        for languages in [&mut self.required, &mut self.fallback] {
            let mut seen = BTreeSet::new();
            for tag in languages {
                tag.make_ascii_lowercase();
                if tag == "default" || !idealis_model::valid_language_tag(tag) {
                    return Err(format!("{path}: invalid localization language {tag:?}"));
                }
                if !seen.insert(tag.clone()) {
                    return Err(format!(
                        "{path}: duplicate language {tag:?} in localization"
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn check(&self, label: &str, text: &Text, issues: &mut Vec<String>) {
        for tag in &self.required {
            if !text.get(tag).is_some_and(|value| !value.trim().is_empty()) {
                issues.push(format!("{label}: missing translation {tag}"));
            }
        }
    }

    pub(super) fn check_spec(&self, spec: &Spec, issues: &mut Vec<String>) {
        self.check(
            &format!("specification {} name", spec.id),
            &spec.name,
            issues,
        );
        for term in &spec.terms {
            self.check(&format!("term {} name", term.id), &term.name, issues);
            self.check(
                &format!("term {} description", term.id),
                &term.definition,
                issues,
            );
        }
        for rule in &spec.rules {
            self.check(&format!("rule {} text", rule.id), &rule.text, issues);
            for clause in &rule.clauses {
                self.check(
                    &format!("rule {} clause {} text", rule.id, clause.id),
                    &clause.text,
                    issues,
                );
            }
        }
    }
}
