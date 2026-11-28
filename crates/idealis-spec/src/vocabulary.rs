use crate::Spec;
use idealis_syntax::{LocalizedText, ParseDiagnostic, Vocabulary};
use serde_json::{Value, json};

/// Lower a checked vocabulary to the same JSON module read by `from_json`.
pub fn compile_vocabulary(source: &str) -> Result<Value, String> {
    let vocabulary = idealis_syntax::parse_vocabulary(source)
        .map_err(|diagnostic| describe_syntax_error(source, diagnostic))?;
    // Preserve the JSON imported by existing Pkl modules.
    let mut vocabulary = vocabulary;
    for text in std::iter::once(&mut vocabulary.name).chain(
        vocabulary
            .terms
            .iter_mut()
            .flat_map(|term| [&mut term.name, &mut term.description]),
    ) {
        if let Some(shared) = text.remove("default") {
            text.entry("ja".into()).or_insert_with(|| shared.clone());
            text.entry("en".into()).or_insert(shared);
        }
    }
    Ok(vocabulary_json(&vocabulary))
}

pub(super) fn describe_syntax_error(source: &str, diagnostic: ParseDiagnostic) -> String {
    diagnostic.offset.map_or_else(
        || diagnostic.error.to_string(),
        |offset| {
            let (mut line, mut column) = (1, 1);
            for c in source.chars().take(offset) {
                if c == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
            }
            format!("{line}:{column}: {}", diagnostic.error)
        },
    )
}

pub(super) fn text_json(text: &LocalizedText) -> Value {
    json!(text)
}

pub(super) fn vocabulary_json(vocabulary: &Vocabulary) -> Value {
    let group = vocabulary
        .name
        .get("ja")
        .or_else(|| vocabulary.name.get("default"))
        .or_else(|| vocabulary.name.values().next())
        .unwrap_or(&vocabulary.id);
    let mut groups = vec![group];
    let terms: Vec<_> = vocabulary
        .terms
        .iter()
        .map(|term| {
            let code: Vec<_> = term
                .code
                .iter()
                .chain(&term.additional_code)
                .map(|(path, symbol)| json!({"path": path, "symbol": symbol}))
                .collect();
            let kind = term.role.domain_kind();
            let group = term.group.as_ref().unwrap_or(group);
            if !groups.contains(&group) {
                groups.push(group);
            }
            let mut entry = json!({
                "id": term.id,
                "kind": kind.unwrap_or("concept"),
                "group": group,
                "name": text_json(&term.name),
                "definition": text_json(&term.description),
                "code": code,
            });
            if let Some(context) = &term.context {
                entry["context"] = json!(context);
            }
            if !term.model.is_empty() {
                entry["model"] = json!(
                    term.model
                        .iter()
                        .map(|(path, name)| json!({"path": path, "name": name}))
                        .collect::<Vec<_>>()
                );
            }
            if !term.aliases.is_empty() {
                entry["aliases"] = json!(term.aliases);
            }
            if !term.avoid.is_empty() {
                entry["avoid"] = json!(term.avoid);
            }
            if kind.is_none() {
                entry["flow"] = json!({
                    "role": term.role.as_str(),
                    "input": term.input,
                    "output": term.output,
                    "comparedWith": term.compared_with,
                });
            }
            entry
        })
        .collect();
    json!({"spec": {
        "id": vocabulary.id,
        "name": text_json(&vocabulary.name),
        "groups": groups,
        "terms": terms,
    }})
}

/// Invert the typed tool references for a vocabulary ID.
pub fn vocabulary_uses(spec: &Spec, id: &str) -> Result<Value, String> {
    if !spec.terms.iter().any(|term| term.id == id) {
        return Err(format!("unknown term {id}"));
    }
    let mut producers = Vec::new();
    let mut consumers = Vec::new();
    let mut compared_by = Vec::new();
    for term in &spec.terms {
        if let Some(flow) = &term.flow {
            if flow.input.iter().any(|input| input == id) {
                consumers.push(&term.id);
            }
            if flow.output.iter().any(|output| output == id) {
                producers.push(&term.id);
            }
            if flow.compared_with.iter().any(|other| other == id) {
                compared_by.push(&term.id);
            }
        }
    }
    Ok(json!({"id": id, "producers": producers, "consumers": consumers, "comparedBy": compared_by}))
}
