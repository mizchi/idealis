//! Compose ordered source fragments before passing them to the existing parser.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
mod component;
mod composition;
mod contracts;
mod dictionary;
mod format;
mod localization;
use localization::Localization;
pub mod impact;
pub use contracts::check_contracts;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    fragments: Vec<FragmentInput>,
    exports: Option<Vec<String>>,
    dictionary: Option<PathBuf>,
    specification: Option<PathBuf>,
    #[serde(default)]
    localization: Localization,
    #[serde(default)]
    domains: Vec<Domain>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Domain {
    id: String,
    name: idealis_spec::Text,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    contexts: Vec<Context>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Context {
    id: String,
    name: idealis_spec::Text,
    models: Vec<String>,
}

struct ContextMembership {
    domain: String,
    context: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FragmentInput {
    Plain(PathBuf),
    Instance(Instance),
    Component(ComponentInstance),
    /// A fragment lowered from a `.ideal` composition (plan 0164).
    #[serde(skip)]
    Edited(composition::Edited),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentInstance {
    component: PathBuf,
    namespace: String,
    #[serde(default)]
    ports: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    path: PathBuf,
    namespace: String,
    #[serde(default)]
    ports: BTreeMap<String, Port>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    state: String,
    access: Access,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Access {
    Read,
    Write,
}

/// Type-check a component in its declared interface context.
pub fn check_component(path: &str) -> Result<serde_json::Value, String> {
    let checked = component::load(Path::new(path))?;
    let ports: serde_json::Map<String, serde_json::Value> = checked.ports.into_iter().map(|(name, contract)| {
        let access = match contract.access {
            Access::Read => "read",
            Access::Write => "write",
        };
        (name, serde_json::json!({"shape": component::shape_text(&contract.shape), "access": access}))
    }).collect();
    let mut output =
        serde_json::json!({"status":"typed", "ports": ports, "operations": checked.operations});
    if let Some(contract) = checked.contract {
        output["contract"] = serde_json::json!(contract);
    }
    Ok(output)
}

/// A `.ideal` file written with the composition syntax (plan 0164).
pub fn is_composition_file(path: &str) -> bool {
    is_model_source(Path::new(path))
        && std::fs::read_to_string(path).is_ok_and(|text| composition::is_composition(&text))
}

pub fn is_manifest(path: &str) -> bool {
    path.ends_with(".project.json") || path.ends_with(".rmodel.json")
}

fn is_model_source(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("ideal")
}

/// The `.model` extension was an older name of `.ideal` (#326). Once the
/// grammar is settled it is an error, so that one extension names the
/// language; recorded files are renamed rather than read under it.
fn reject_old_extension(path: &Path) -> Result<(), String> {
    if path.extension().and_then(|extension| extension.to_str()) == Some("model") {
        return Err(format!(
            "{}: the .model extension is no longer read; rename the file to .ideal",
            path.display()
        ));
    }
    Ok(())
}

pub fn load_source(path: &str) -> Result<String, String> {
    let source = read_source(path)?;
    if source
        .fragments
        .iter()
        .any(|fragment| fragment.instance.is_some())
    {
        source.model(path)?;
    }
    Ok(source.text)
}

/// Load source, preserving the original file and position when parsing fails.
pub fn load_model_source(path: &str) -> Result<(idealis_model::Model, String), String> {
    load_checked_model_source(path).map(|(model, source)| (model.into_model(), source))
}

/// Load source, including project links, into the validated model boundary.
pub fn load_checked_model_source(
    path: &str,
) -> Result<(idealis_model::CheckedModel, String), String> {
    let source = read_source(path)?;
    let model = source.located_model(path)?.model;
    Ok((model, source.text))
}

/// Load source like `load_checked_model_source`, keeping its check
/// configurations (plan 0166) for a caller that selects one.
pub fn load_configurable_model_source(
    path: &str,
) -> Result<(idealis_model::CheckedModel, String), String> {
    let source = read_source(path)?;
    let model = source.located_model_with_configs(path)?.model;
    Ok((model, source.text))
}

/// Load source like `load_checked_model_source`, with where its text was
/// written (issue #227): a composition's text is assembled from its files
/// with names put in instance namespaces.
pub fn load_checked_model_written(
    path: &str,
) -> Result<(idealis_model::CheckedModel, String, Written), String> {
    let source = read_source(path)?;
    let located = source.located_model(path)?;
    let text = source.text.clone();
    // An alternative's action is declared by its behavior (#275), with
    // its guard.
    let mut declarations = located.declarations;
    let mut guards = located.guards;
    for (behavior, actions) in &located.alternatives {
        for offsets in [&mut declarations, &mut guards] {
            if let Some(&offset) = offsets.get(behavior) {
                for action in actions {
                    offsets.insert(action.clone(), offset);
                }
            }
        }
    }
    Ok((
        located.model,
        text,
        Written {
            source,
            declarations,
            guards,
        },
    ))
}

/// Maps the loaded text of a model back to the files the user wrote.
pub struct Written {
    source: Source,
    /// The character offset of each declaration in the loaded text.
    declarations: BTreeMap<String, usize>,
    /// The character offset of each behavior's `guard` in the loaded text.
    guards: BTreeMap<String, usize>,
}

impl Written {
    /// The 1-based line of the loaded text that declares `name`.
    pub fn declaration_line(&self, name: &str) -> Option<usize> {
        self.line_number(*self.declarations.get(name)?)
    }

    /// The 1-based line of the loaded text with the `guard` of `behavior`.
    pub fn guard_line(&self, behavior: &str) -> Option<usize> {
        self.line_number(*self.guards.get(behavior)?)
    }

    fn line_number(&self, offset: usize) -> Option<usize> {
        Some(
            self.source
                .text
                .chars()
                .take(offset)
                .filter(|&c| c == '\n')
                .count()
                + 1,
        )
    }

    /// The file, the 1-based line and that line as written, for a byte
    /// offset of the loaded text.
    pub fn line(&self, byte: usize) -> (PathBuf, usize, String) {
        let index = self
            .source
            .fragments
            .partition_point(|fragment| fragment.start <= byte);
        let fragment = &self.source.fragments[index.max(1) - 1];
        let original = fragment.original_byte(byte - fragment.start.min(byte));
        let before = &fragment.original[..original];
        let start = before.rfind('\n').map_or(0, |end| end + 1);
        let line = fragment.original[start..]
            .lines()
            .next()
            .unwrap_or_default();
        (
            fragment.path.clone(),
            before.matches('\n').count() + 1,
            line.to_owned(),
        )
    }

    /// A name of the loaded model as the composition writes it: an
    /// instance's `east_head` is `east.head`. A name that a file outside
    /// the instances writes itself is kept.
    pub fn name(&self, name: &str) -> String {
        self.source.source_names(name)
    }
}

/// The error for a command that does not take a model with configs.
pub fn with_configs(path: &str, model: &idealis_model::Model) -> String {
    format!(
        "{path}: model {} has configs {}; this command checks a model without configs",
        model.name,
        model.config_names().collect::<Vec<_>>().join(", ")
    )
}

pub struct SpecificationModel {
    pub model: idealis_model::Model,
    pub integration_contexts: BTreeSet<String>,
}

/// Load the model once and identify the contexts that interact through its named ports.
pub fn load_spec_model(path: &str) -> Result<SpecificationModel, String> {
    let source = read_source(path)?;
    let model = source.model(path)?;
    let mut ports: BTreeMap<&str, Vec<(&str, Access)>> = BTreeMap::new();
    for instance in source
        .fragments
        .iter()
        .filter_map(|fragment| fragment.instance.as_ref())
    {
        let Some(membership) = source.context_memberships.get(&instance.namespace) else {
            continue;
        };
        for port in instance.ports.values() {
            ports
                .entry(&port.state)
                .or_default()
                .push((&membership.context, port.access));
        }
    }
    let mut contexts = BTreeSet::new();
    for endpoints in ports.values() {
        for &(writer, access) in endpoints {
            if access != Access::Write {
                continue;
            }
            for &(reader, access) in endpoints {
                if access == Access::Read && writer != reader {
                    contexts.extend([writer.to_owned(), reader.to_owned()]);
                }
            }
        }
    }
    Ok(SpecificationModel {
        model,
        integration_contexts: contexts,
    })
}

/// Index resolved model declarations and model-side references in the assembled source.
pub fn index_spec_model(
    path: &Path,
    key: &str,
    index: &mut idealis_spec::SpecificationIndex,
) -> Result<(), String> {
    let path_label = path.to_string_lossy();
    let source = read_source(&path_label)?;
    let located = source.parse_model(&path_label)?;
    let site = |offset| {
        let fragment = source.fragment(offset);
        let lowered = byte_offset(&source.text[fragment.start..], offset - fragment.start_char);
        let original = fragment.original_byte(lowered);
        idealis_spec::symbol_site(
            &fragment.path,
            &fragment.original[..original],
            fragment.original[..original].chars().count(),
        )
    };
    index.add(
        "model",
        key.into(),
        idealis_spec::symbol_site(path, "", 0),
        true,
    );
    let model = &located.model;
    let qualified = |name: &str| format!("{key}::{name}");
    let declaration_kind = |name: &str| model.term_target_kind(name).unwrap_or("declaration");
    let declaration = qualified(&model.name);
    index.add(
        "model-declaration",
        declaration.clone(),
        site(located.model_offset),
        true,
    );
    index.link(("model", key), ("model-declaration", &declaration));
    for (name, &offset) in &located.declarations {
        let id = qualified(name);
        let kind = declaration_kind(name);
        let location = site(offset);
        index.add(kind, id.clone(), location.clone(), true);
        index.link(("model", key), (kind, &id));
        if kind != "declaration" && index.0.contains_key(&("declaration", id.clone())) {
            index.add("declaration", id.clone(), location.clone(), true);
            index.link(("declaration", &id), (kind, &id));
        }
        if let Some(states) = located.state_reads.get(&offset) {
            for state in states {
                let target = qualified(state);
                index.link((kind, &id), ("state", &target));
                index.add("state", target, location.clone(), false);
            }
        }
    }
    let mut index_members = |kind, owner: &str, declarations: &[(String, String)]| {
        let Some(&offset) = located.declarations.get(owner) else {
            return;
        };
        let parent = qualified(owner);
        for (name, sort) in declarations {
            let id = qualified(&format!("{owner}.{name}"));
            index.add(kind, id.clone(), site(offset), true);
            index.link((declaration_kind(owner), &parent), (kind, &id));
            if located.declarations.contains_key(sort) {
                let target = qualified(sort);
                let sort_kind = declaration_kind(sort);
                index.link((kind, &id), (sort_kind, &target));
                index.add(sort_kind, target, site(offset), false);
            }
        }
    };
    for record in &model.records {
        index_members("field", &record.name, &record.fields);
    }
    for action in &model.actions {
        index_members("parameter", &action.name, &action.params);
    }
    for check in &model.temporal {
        index_members("parameter", &check.name, &check.params);
    }
    let mut link_declarations = |owner: &str, target: &str| {
        if let Some(&offset) = located.declarations.get(owner)
            && located.declarations.contains_key(target)
        {
            let target_kind = declaration_kind(target);
            let id = qualified(target);
            index.link(
                (declaration_kind(owner), &qualified(owner)),
                (target_kind, &id),
            );
            index.add(target_kind, id, site(offset), false);
        }
    };
    for relation in &model.relations {
        match &relation.shape {
            idealis_model::Shape::Unary { sig, .. } => link_declarations(&relation.name, sig),
            idealis_model::Shape::Binary { from, to, .. } => {
                link_declarations(&relation.name, from);
                link_declarations(&relation.name, to);
            }
        }
    }
    for (owner, members) in model.enums.iter().chain(&model.sums) {
        for member in members {
            link_declarations(owner, member);
        }
    }
    for sequence in &model.sequences {
        link_declarations(&sequence.name, &sequence.element);
    }
    for variant in &model.variants {
        for case in &variant.cases {
            link_declarations(&variant.name, &case.tag);
            if let Some(payload) = &case.payload {
                link_declarations(&case.tag, payload);
            }
        }
    }
    for action in &model.actions {
        let id = qualified(&action.name);
        for (state, _) in &action.assignments {
            let target = qualified(state);
            index.link(("action", &id), ("state", &target));
            if let Some(&offset) = located.declarations.get(&action.name) {
                index.add("state", target, site(offset), false);
            }
        }
    }
    for (target, id) in &model.term_bindings {
        let kind = declaration_kind(target);
        let source = qualified(target);
        let location = site(located.term_locations[target]);
        index.link((kind, &source), ("term", id));
        index.add(kind, source, location.clone(), false);
        index.add("term", id.clone(), location, false);
    }
    for fragment in &source.fragments {
        let Some(instance) = &fragment.instance else {
            continue;
        };
        let id = qualified(&instance.namespace);
        index.add(
            "instance",
            id.clone(),
            idealis_spec::symbol_site(&fragment.path, "", 0),
            true,
        );
        index.link(("model", key), ("instance", &id));
        if let Some(membership) = source.context_memberships.get(&instance.namespace) {
            index.link(("context", &membership.context), ("instance", &id));
        }
        for port in instance.ports.values() {
            index.link(("instance", &id), ("state", &qualified(&port.state)));
        }
    }
    for (&offset, (domain, context)) in &located.context_memberships {
        let location = site(offset);
        if let Some(instance) = &source.fragment(offset).instance {
            let id = qualified(&instance.namespace);
            index.link(("instance", &id), ("domain", domain));
            index.link(("instance", &id), ("context", context));
        }
        index.add("domain", domain.clone(), location.clone(), false);
        index.add("context", context.clone(), location, false);
    }
    Ok(())
}

/// Export checked IR alongside source descriptions, domains, and state bindings.
pub fn source_view(path: &str) -> Result<serde_json::Value, String> {
    let source = read_source(path)?;
    let located = source.located_model(path)?;
    let descriptions: BTreeMap<_, _> = located
        .descriptions
        .iter()
        .map(|(&offset, text)| (&source.fragment(offset).path, text))
        .collect();
    let mut ports = BTreeMap::<&str, Vec<_>>::new();
    for instance in source.fragments.iter().filter_map(|f| f.instance.as_ref()) {
        for (name, port) in &instance.ports {
            ports
                .entry(&port.state)
                .or_default()
                .push(serde_json::json!({
                    "model": instance.namespace,
                    "port": name,
                    "access": match port.access {
                        Access::Read => "read",
                        Access::Write => "write",
                    },
                }));
        }
    }
    let state_declarations: Vec<_> = located
        .model
        .relations
        .iter()
        .filter(|relation| relation.var)
        .map(|relation| {
            let name = relation.name.as_str();
            let owner = located
                .declarations
                .get(name)
                .and_then(|&offset| source.fragment(offset).instance.as_ref())
                .map(|instance| instance.namespace.as_str());
            let local_name = owner
                .and_then(|namespace| name.strip_prefix(namespace))
                .and_then(|slot| slot.strip_prefix('_'))
                .unwrap_or(name);
            serde_json::json!({
                "name": name,
                "localName": local_name,
                "owner": owner,
                "shape": component::shape_text(&relation.shape),
                "ports": ports.get(name).map(Vec::as_slice).unwrap_or_default(),
            })
        })
        .collect();
    let owners: BTreeMap<_, _> = located
        .declarations
        .iter()
        .filter_map(|(name, &offset)| {
            source
                .fragment(offset)
                .instance
                .as_ref()
                .map(|instance| (name, &instance.namespace))
        })
        .collect();
    let memberships: BTreeMap<_, _> = source
        .context_memberships
        .iter()
        .map(|(namespace, membership)| {
            (
                namespace,
                serde_json::json!({
                    "domain": membership.domain,
                    "context": membership.context,
                    "source": source.context_sources.get(&membership.context).or(source.domain_source.as_ref()),
                }),
            )
        })
        .collect();
    let mut seen = BTreeSet::new();
    let warnings: Vec<_> = source
        .fragments
        .iter()
        .filter(|fragment| seen.insert(&fragment.path))
        .map(|fragment| text_warnings(&fragment.path, &fragment.original))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();
    Ok(serde_json::json!({
        "ir": crate::ir::to_ir(&located.model)?,
        "owners": owners,
        "dictionary": source.dictionary.as_ref().map(|dictionary| dictionary.report(&located.model)),
        "descriptions": descriptions,
        "domains": source.domains,
        "contextMemberships": memberships,
        "warnings": warnings,
        "localization": source.localization,
        "stateDeclarations": state_declarations,
    }))
}

/// Check data-value domains and locate each declaration in the original files.
pub fn check_refinements(
    path: &str,
    selected: Option<&str>,
    max_work: u32,
) -> Result<crate::refinements::Report, String> {
    let source = read_source(path)?;
    let located = source.located_model(path)?;
    let mut report = crate::refinements::check(&located.model, selected, max_work)?;
    for entry in &mut report.types {
        entry.location = located
            .declarations
            .get(&entry.name)
            .map(|&offset| source.position(offset));
    }
    Ok(report)
}

/// Export the dictionary with its bindings in this linked model.
pub fn dictionary_report(path: &str) -> Result<serde_json::Value, String> {
    let source = read_source(path)?;
    let dictionary = source
        .dictionary
        .as_ref()
        .ok_or_else(|| format!("{path}: no project dictionary"))?;
    let located = source.located_model(path)?;
    Ok(dictionary.report(&located.model))
}

/// Load the complete model with its checked list of exported actions.
pub fn load_public_binding_source(
    path: &str,
) -> Result<(idealis_model::Model, BTreeSet<String>), String> {
    let source = read_source(path)?;
    let located = source.located_model(path)?;
    let model = located.model.into_model();
    let exports = source
        .exports
        .ok_or_else(|| format!("{path}: public bindings require a manifest with exports"))?;
    // The model check rejected unknown exports; a missing one is a behavior
    // that another behavior includes, which is not a step (issue #247). A
    // behavior with alternatives (#275) exports each of its actions.
    let exports = exports
        .into_iter()
        .flat_map(|name| {
            located
                .alternatives
                .get(&name)
                .cloned()
                .unwrap_or_else(|| vec![name])
        })
        .filter(|name| model.actions.iter().any(|action| action.name == *name))
        .collect();
    Ok((model, exports))
}

/// For a behavior with `when … includes` alternatives (#275), which is not
/// a step itself, the message that names its alternatives' actions.
pub fn alternatives_message(path: &str, action: &str) -> Option<String> {
    if path.ends_with(".json") && !is_manifest(path) {
        return None;
    }
    let source = read_source(path).ok()?;
    let located = source.located_model_with_configs(path).ok()?;
    let alternatives = located.alternatives.get(action)?;
    Some(format!(
        "{action} has alternatives {}; name one",
        alternatives.join(", ")
    ))
}

pub(crate) fn load_update_branches(
    path: &str,
) -> Result<
    (
        idealis_model::LocatedModel<idealis_model::CheckedModel>,
        BTreeMap<usize, String>,
    ),
    String,
> {
    if path.ends_with(".json") && !is_manifest(path) {
        return Err("branches requires model source or a project manifest".into());
    }
    let source = read_source(path)?;
    let located = source.located_model(path)?;
    let positions = located
        .update_branches
        .values()
        .flatten()
        .map(|branch| (branch.offset, source.position(branch.offset)))
        .collect();
    Ok((located, positions))
}

/// The root model's closing brace at the end of the assembled text.
const ROOT_CLOSE: &str = "}\n";

#[derive(Default)]
struct Source {
    text: String,
    fragments: Vec<Fragment>,
    characters: usize,
    /// Whether `text` ends with the closing brace of the root model, moved
    /// there so that the fragments after the model's own sit inside it.
    closed: bool,
    exports: Option<Vec<String>>,
    domains: Vec<Domain>,
    dictionary: Option<dictionary::Dictionary>,
    domain_source: Option<PathBuf>,
    context_sources: BTreeMap<String, PathBuf>,
    context_memberships: BTreeMap<String, ContextMembership>,
    localization: Localization,
    port_shapes: BTreeMap<String, BTreeMap<String, component::Contract>>,
    contracts: BTreeMap<String, component::BehaviorContract>,
    /// Parameters a composition renamed, with their written names (#227).
    written_parameters: BTreeMap<String, BTreeMap<String, String>>,
}

struct Fragment {
    path: PathBuf,
    start: usize,
    start_char: usize,
    original: String,
    edits: Vec<NameEdit>,
    instance: Option<Instance>,
}

struct NameEdit {
    lowered: Range<usize>,
    original: Range<usize>,
}

impl Fragment {
    /// The stretches of the original text that the lowered text keeps.
    fn kept(&self) -> impl Iterator<Item = &str> {
        let starts = std::iter::once(0).chain(self.edits.iter().map(|edit| edit.original.end));
        let ends = (self.edits.iter().map(|edit| edit.original.start))
            .chain(std::iter::once(self.original.len()));
        starts
            .zip(ends)
            .map(|(start, end)| &self.original[start..end])
    }

    fn original_byte(&self, lowered: usize) -> usize {
        let i = self
            .edits
            .partition_point(|edit| edit.lowered.start <= lowered);
        let Some(last) = i.checked_sub(1).map(|i| &self.edits[i]) else {
            return lowered.min(self.original.len());
        };
        if lowered < last.lowered.end {
            last.original.start
        } else {
            (last.original.end + lowered - last.lowered.end).min(self.original.len())
        }
    }
}

impl Source {
    /// Writes an instance declaration's internal name `fc_read` in a
    /// message as the source names it, `fc.read`. A name that a source
    /// outside the instances writes itself is kept.
    fn source_names(&self, message: &str) -> String {
        let namespaces: BTreeSet<&str> = self
            .fragments
            .iter()
            .filter_map(|fragment| fragment.instance.as_ref())
            .map(|instance| instance.namespace.as_str())
            .collect();
        if namespaces.is_empty() {
            return message.to_owned();
        }
        // The names the files outside the instances write, as names: not in
        // comments, strings or longer names, and not in what the lowering
        // replaced, such as a model no instance uses.
        let outside: BTreeSet<String> = self
            .fragments
            .iter()
            .filter(|fragment| fragment.instance.is_none())
            .flat_map(Fragment::kept)
            .flat_map(composition::names)
            .collect();
        let written = |name: &str| outside.contains(name);
        let rename = |word: &str| {
            namespaces
                .iter()
                .find_map(|namespace| {
                    let rest = word.strip_prefix(namespace)?.strip_prefix('_')?;
                    (!rest.is_empty() && !written(word)).then(|| format!("{namespace}.{rest}"))
                })
                .unwrap_or_else(|| word.to_owned())
        };
        let mut out = String::with_capacity(message.len());
        let mut word = String::new();
        for character in message.chars() {
            if character.is_alphanumeric() || character == '_' {
                word.push(character);
            } else {
                out.push_str(&rename(&word));
                word.clear();
                out.push(character);
            }
        }
        out.push_str(&rename(&word));
        out
    }

    fn append(
        &mut self,
        path: PathBuf,
        original: String,
        instance: Option<Instance>,
        edits: Option<Vec<(Range<usize>, String)>>,
    ) -> Result<(), String> {
        if self.closed {
            self.text.truncate(self.text.len() - ROOT_CLOSE.len());
            self.characters -= ROOT_CLOSE.chars().count();
        }
        self.push(path, original, instance, edits)?;
        self.text.push('\n');
        self.characters += 1;
        let start = self.fragments.last().map_or(0, |fragment| fragment.start);
        // A space of the same width keeps every position of the fragment.
        if let Some(close) = composition::root_close(&self.text[start..]) {
            self.text
                .replace_range(start + close..start + close + 1, " ");
            self.closed = true;
        }
        if self.closed {
            self.text.push_str(ROOT_CLOSE);
            self.characters += ROOT_CLOSE.chars().count();
        }
        Ok(())
    }

    fn push(
        &mut self,
        path: PathBuf,
        original: String,
        instance: Option<Instance>,
        lowered: Option<Vec<(Range<usize>, String)>>,
    ) -> Result<(), String> {
        let start = self.text.len();
        let mut edits = Vec::new();
        if let Some(lowered) = lowered {
            // A composition fragment: replace each range of the original.
            let mut cursor = 0;
            for (span, replacement) in lowered {
                if span.start < cursor {
                    continue;
                }
                self.text.push_str(&original[cursor..span.start]);
                let at = self.text.len() - start;
                self.text.push_str(&replacement);
                cursor = span.end;
                edits.push(NameEdit {
                    lowered: at..self.text.len() - start,
                    original: span,
                });
            }
            self.text.push_str(&original[cursor..]);
        } else if let Some(instance) = &instance {
            let slots = idealis_model::component_slots(&original).map_err(|diagnostic| {
                let byte = byte_offset(&original, diagnostic.offset.unwrap_or_default());
                format!(
                    "{}: {}",
                    position(&path, &original[..byte]),
                    diagnostic.error
                )
            })?;
            let mut cursor = 0;
            for (span, name) in slots {
                self.text.push_str(&original[cursor..span.start]);
                let lowered = self.text.len() - start;
                if let Some(port) = instance.ports.get(&name) {
                    self.text.push_str(&port.state);
                } else {
                    self.text.push_str(&instance.namespace);
                    self.text.push('_');
                    self.text.push_str(&name);
                }
                cursor = span.end;
                edits.push(NameEdit {
                    lowered: lowered..self.text.len() - start,
                    original: span,
                });
            }
            self.text.push_str(&original[cursor..]);
        } else {
            self.text.push_str(&original);
        }
        self.fragments.push(Fragment {
            path,
            start,
            start_char: self.characters,
            original,
            edits,
            instance,
        });
        self.characters += self.text[start..].chars().count();
        Ok(())
    }

    fn fragment(&self, offset: usize) -> &Fragment {
        let index = self
            .fragments
            .partition_point(|fragment| fragment.start_char <= offset);
        &self.fragments[index - 1]
    }

    fn position(&self, offset: usize) -> String {
        let fragment = self.fragment(offset);
        let byte = byte_offset(&self.text[fragment.start..], offset - fragment.start_char);
        let original = fragment.original_byte(byte);
        position(&fragment.path, &fragment.original[..original])
    }

    fn model(&self, path: &str) -> Result<idealis_model::Model, String> {
        Ok(self.located_model(path)?.model.into_model())
    }

    /// The checked model, refusing one with configs (plan 0166): commands
    /// that take one configuration lower it with `load_configurable_model_source`.
    fn located_model(
        &self,
        path: &str,
    ) -> Result<idealis_model::LocatedModel<idealis_model::CheckedModel>, String> {
        let located = self.located_model_with_configs(path)?;
        if !located.model.configs.is_empty() {
            return Err(with_configs(path, &located.model));
        }
        Ok(located)
    }

    fn located_model_with_configs(
        &self,
        path: &str,
    ) -> Result<idealis_model::LocatedModel<idealis_model::CheckedModel>, String> {
        let located = self.parse_model(path)?;
        dictionary::Dictionary::check(self.dictionary.as_ref(), &located, |offset| {
            self.position(offset)
        })?;
        Ok(located)
    }

    fn parse_model(
        &self,
        path: &str,
    ) -> Result<idealis_model::LocatedModel<idealis_model::CheckedModel>, String> {
        let mut located =
            idealis_model::parse_located_checked(&self.text).map_err(|diagnostic| {
                let location = diagnostic
                    .offset
                    .map_or_else(|| path.to_owned(), |offset| self.position(offset));
                format!(
                    "{location}: {}",
                    self.source_names(&diagnostic.error.to_string())
                )
            })?;
        if let Some(name) = selected_model()
            && located.model.name != name
        {
            return Err(unknown_model(
                path,
                &name,
                std::slice::from_ref(&located.model.name),
            ));
        }
        // The actions of a behavior's `when … includes` alternatives (#275)
        // take the behavior's parameters, and with them their written names.
        let mut written = self.written_parameters.clone();
        for (behavior, actions) in &located.alternatives {
            if let Some(parameters) = written.get(behavior).cloned() {
                for action in actions {
                    written.insert(action.clone(), parameters.clone());
                }
            }
        }
        located.model = located.model.with_written_parameters(written);
        let mut described = BTreeSet::new();
        for &offset in located.descriptions.keys() {
            if !described.insert(self.fragment(offset).start_char) {
                return Err(format!(
                    "{}: expected one description per source fragment",
                    self.position(offset)
                ));
            }
        }
        let mut issues = Vec::new();
        for (&offset, description) in &located.descriptions {
            self.localization.check(
                &format!("{} description", self.position(offset)),
                description,
                &mut issues,
            );
        }
        for name in located.model.entity_definitions.keys().chain(
            located
                .model
                .entity_translations
                .keys()
                .filter(|name| !located.model.entity_definitions.contains_key(*name)),
        ) {
            let description = located
                .model
                .entity_translations
                .get(name)
                .cloned()
                .unwrap_or_default();
            self.localization.check(
                &format!("{path}: entity {name} description"),
                &description,
                &mut issues,
            );
        }
        if !issues.is_empty() {
            return Err(issues.join("\n"));
        }
        self.check_context_memberships(&located)?;
        self.check_ownership(&located)?;
        if let Some(exports) = &self.exports {
            let mut seen = BTreeSet::new();
            for name in exports {
                if !seen.insert(name) {
                    return Err(format!("{path}: duplicate export {name}"));
                }
                if !located.included.contains(name)
                    && !located.alternatives.contains_key(name)
                    && !located
                        .model
                        .actions
                        .iter()
                        .any(|action| action.name == *name)
                {
                    return Err(format!("{path}: export names unknown action {name}"));
                }
            }
        }
        Ok(located)
    }

    fn check_context_memberships(
        &self,
        located: &idealis_model::LocatedModel<idealis_model::CheckedModel>,
    ) -> Result<(), String> {
        let Some(domain_source) = &self.domain_source else {
            return Ok(());
        };
        let mut declared = BTreeSet::new();
        for (&offset, (domain, context)) in &located.context_memberships {
            let location = self.position(offset);
            let instance =
                self.fragment(offset).instance.as_ref().ok_or_else(|| {
                    format!("{location}: belongs_to requires a named model instance")
                })?;
            let namespace = &instance.namespace;
            if !declared.insert(namespace) {
                return Err(format!(
                    "{location}: model {namespace} declares belongs_to more than once"
                ));
            }
            let actual = self.context_memberships.get(namespace);
            if actual
                .is_some_and(|current| &current.domain == domain && &current.context == context)
            {
                continue;
            }
            let domain_source = actual
                .and_then(|current| self.context_sources.get(&current.context))
                .or_else(|| self.context_sources.get(context))
                .unwrap_or(domain_source);
            let actual = actual.map_or_else(
                || "has no assigned context".to_owned(),
                |current| format!("assigns it to {} / {}", current.domain, current.context),
            );
            return Err(format!(
                "{location}: membership drift for model {namespace}: belongs_to expects {domain} / {context}, but {} {actual}",
                domain_source.display(),
            ));
        }
        Ok(())
    }

    fn check_ownership(
        &self,
        located: &idealis_model::LocatedModel<idealis_model::CheckedModel>,
    ) -> Result<(), String> {
        let instances: BTreeMap<_, _> = self
            .fragments
            .iter()
            .filter_map(|f| {
                f.instance
                    .as_ref()
                    .map(|i| (i.namespace.as_str(), (i, &f.path)))
            })
            .collect();
        if instances.is_empty() {
            return Ok(());
        }
        let owner = |offset| {
            self.fragment(offset)
                .instance
                .as_ref()
                .map(|i| i.namespace.as_str())
        };
        for (name, &offset) in &located.declarations {
            let reserved = name
                .split_once('_')
                .map(|(prefix, _)| prefix)
                .filter(|prefix| instances.contains_key(prefix));
            if owner(offset) != reserved {
                return Err(format!(
                    "{}: {name} must be declared in its own namespace",
                    self.position(offset)
                ));
            }
        }

        let mut writers = BTreeMap::new();
        for (&namespace, &(instance, file)) in &instances {
            for (alias, port) in &instance.ports {
                // A read port may also follow another instance's state
                // (plan 0164) or a project `rel` that a config pins (plan
                // 0166); a write port binds a project state variable.
                let shared = located.model.relation(&port.state).filter(|r| {
                    (r.var || port.access == Access::Read)
                        && located
                            .declarations
                            .get(&port.state)
                            .is_some_and(|&offset| match owner(offset) {
                                None => true,
                                Some(other) => {
                                    r.var && port.access == Access::Read && other != namespace
                                }
                            })
                });
                let Some(shared) = shared else {
                    return Err(format!(
                        "{}: {namespace}.{alias} must bind a project state variable (or, for a read port, a project rel), got {}",
                        file.display(),
                        port.state
                    ));
                };
                if let Some(contract) = self
                    .port_shapes
                    .get(namespace)
                    .and_then(|ports| ports.get(alias))
                    && contract.shape != shared.shape
                {
                    return Err(format!(
                        "{}: {namespace}.{alias} requires {}, but {} has {}",
                        file.display(),
                        component::shape_text(&contract.shape),
                        port.state,
                        component::shape_text(&shared.shape)
                    ));
                }
                if port.access == Access::Write
                    && let Some(previous) = writers.insert(port.state.as_str(), namespace)
                {
                    return Err(format!(
                        "{}: {} has two write ports, {previous} and {namespace}",
                        file.display(),
                        port.state
                    ));
                }
            }
        }

        for action in &located.model.actions {
            let offset = located.declarations[&action.name];
            // An included update keeps the owner of the behavior that wrote
            // it (issue #247).
            let included = located.include_writers.get(&action.name);
            for (target, _) in &action.assignments {
                let writer = included
                    .and_then(|writers| writers.get(target))
                    .unwrap_or(&action.name);
                let source = owner(located.declarations[writer]);
                let target_owner = owner(located.declarations[target])
                    .or_else(|| writers.get(target.as_str()).copied());
                if source != target_owner {
                    return Err(format!(
                        "{}: {} cannot write {target}",
                        self.position(offset),
                        action.name
                    ));
                }
            }
        }
        for (&offset, states) in &located.state_reads {
            let Some(instance) = &self.fragment(offset).instance else {
                continue;
            };
            for state in states {
                let state_owner = owner(located.declarations[state]);
                if state_owner != Some(instance.namespace.as_str())
                    && !instance.ports.values().any(|port| port.state == *state)
                {
                    return Err(format!(
                        "{}: {} cannot read {state}",
                        self.position(offset),
                        instance.namespace
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Report source locations of overlong prose without affecting model validity.
pub fn text_warnings(path: &Path, source: &str) -> Result<Vec<String>, String> {
    let location = |offset| position(path, &source[..byte_offset(source, offset)]);
    let widths = idealis_model::text_width_warnings(source).map_err(|diagnostic| {
        format!(
            "{}: {}",
            location(diagnostic.offset.unwrap_or_default()),
            diagnostic.error
        )
    })?;
    Ok(widths
        .into_iter()
        .map(|(offset, count)| {
            format!(
                "{}: warning: text line has {count} characters; wrap it at 140 characters",
                location(offset)
            )
        })
        .collect())
}

fn byte_offset(text: &str, offset: usize) -> usize {
    text.char_indices()
        .nth(offset)
        .map_or(text.len(), |(byte, _)| byte)
}

fn position(path: &Path, prefix: &str) -> String {
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    format!("{}:{line}:{column}", path.display())
}

fn valid_identifier(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn validate_domains(
    path: &str,
    domains: &[Domain],
    namespaces: &BTreeSet<String>,
) -> Result<BTreeMap<String, ContextMembership>, String> {
    let valid_name = |name: &idealis_spec::Text| {
        !name.is_empty() && name.values().all(|value| !value.trim().is_empty())
    };
    let mut ids = BTreeSet::new();
    let mut context_ids = BTreeSet::new();
    let mut assigned = BTreeMap::new();
    for domain in domains {
        let id = &domain.id;
        if !idealis_model::valid_term_id(id) || !ids.insert(id) {
            return Err(format!("{path}: invalid or duplicate domain ID {id:?}"));
        }
        if !valid_name(&domain.name) {
            return Err(format!("{path}: domain {id} needs a nonempty name"));
        }
        let contexts: Vec<_> = match (domain.models.is_empty(), domain.contexts.is_empty()) {
            (false, true) => vec![(id, &domain.name, &domain.models)],
            (true, false) => domain
                .contexts
                .iter()
                .map(|context| (&context.id, &context.name, &context.models))
                .collect(),
            _ => {
                return Err(format!(
                    "{path}: domain {id} needs either models or contexts"
                ));
            }
        };
        for (context, name, models) in contexts {
            if !idealis_model::valid_term_id(context) || !context_ids.insert(context) {
                return Err(format!(
                    "{path}: invalid or duplicate context ID {context:?}"
                ));
            }
            if !valid_name(name) || models.is_empty() {
                return Err(format!(
                    "{path}: context {context} needs a nonempty name and at least one model"
                ));
            }
            for model in models {
                if !namespaces.contains(model) {
                    return Err(format!(
                        "{path}: context {context} names unknown model {model}"
                    ));
                }
                if assigned
                    .insert(
                        model.clone(),
                        ContextMembership {
                            domain: id.clone(),
                            context: context.clone(),
                        },
                    )
                    .is_some()
                {
                    return Err(format!(
                        "{path}: model {model} is assigned more than once; a model cannot be in more than one domain or context"
                    ));
                }
            }
        }
    }
    Ok(assigned)
}

thread_local! {
    /// The model that loading a file reads (issue #248), set by `--model`.
    static SELECTED_MODEL: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Select the model that every later load on this thread reads from a file
/// with several `model` blocks, and that a file with one must be (issue
/// #248). `None` reads the only model and refuses a file with several.
pub fn select_model(name: Option<&str>) {
    SELECTED_MODEL.with(|selected| *selected.borrow_mut() = name.map(str::to_owned));
}

/// The model `select_model` chose, if any.
pub fn selected_model() -> Option<String> {
    SELECTED_MODEL.with(|selected| selected.borrow().clone())
}

/// The names of the root models of a model source file, in order (issue
/// #248). A manifest or a JSON file has none here.
pub fn model_names(path: &str) -> Result<Vec<String>, String> {
    if is_manifest(path) || !is_model_source(Path::new(path)) {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    Ok(composition::model_headers(&text)
        .into_iter()
        .map(|(name, _)| name)
        .collect())
}

/// The text of the model file at `path` in the settled grammar: root models
/// written as `model NAME { … }` (see `composition::upgrade_headers`), and
/// `sig` and `record` declarations in their current spelling (see
/// `composition::upgrade_spellings`). This is how models recorded before
/// those changes are read.
pub fn upgrade(path: &str, indent: bool) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    Ok(upgrade_source(&text, indent))
}

/// `upgrade` of a model source in memory.
pub fn upgrade_source(source: &str, indent: bool) -> String {
    composition::upgrade_spellings(&composition::upgrade_headers(source, indent))
}

/// `source` indented by `idealis-check fmt` (see `format::format`).
pub fn format_source(source: &str) -> Result<String, String> {
    format::format(source)
}

/// The error for a model name that the loaded file does not declare.
pub fn unknown_model(path: &str, name: &str, models: &[String]) -> String {
    let plural = if models.len() == 1 { "" } else { "s" };
    format!(
        "{path}: no model {name}; the file has model{plural} {}",
        models.join(", ")
    )
}

/// The text of the selected model of a file (issue #248): the declarations
/// before the first `model` and the selected model's block. The other
/// blocks become spaces of the same length, keeping line breaks, so every
/// position is the position in the file.
fn selected_text(path: &str, text: String) -> Result<String, String> {
    let headers = composition::model_headers(&text);
    let names: Vec<String> = headers.iter().map(|(name, _)| name.clone()).collect();
    let index = match selected_model() {
        Some(name) => match names.iter().position(|model| *model == name) {
            Some(index) => index,
            None if names.is_empty() => return Ok(text),
            None => return Err(unknown_model(path, &name, &names)),
        },
        None if names.len() > 1 => {
            return Err(format!(
                "{path}: the file has models {}; choose one with --model NAME",
                names.join(", ")
            ));
        }
        None => return Ok(text),
    };
    for (at, (name, offset)) in headers.iter().enumerate() {
        if names[..at].contains(name) {
            return Err(format!(
                "{}: duplicate model {name}",
                position(Path::new(path), &text[..*offset])
            ));
        }
    }
    if headers.len() == 1 {
        return Ok(text);
    }
    // What precedes the first `model` is shared by every model, and an
    // instance brings a component's state, so it belongs inside a model.
    if let Some((word, offset)) = composition::wiring_before(&text, headers[0].1) {
        return Err(format!(
            "{}: {word} before the first model: write it inside the model that uses it",
            position(Path::new(path), &text[..offset])
        ));
    }
    let mut bytes = text.into_bytes();
    for (at, (_, start)) in headers.iter().enumerate() {
        if at == index {
            continue;
        }
        let end = headers.get(at + 1).map_or(bytes.len(), |(_, end)| *end);
        for byte in &mut bytes[*start..end] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    Ok(String::from_utf8(bytes).expect("spaces replace whole characters"))
}

fn read_source(path: &str) -> Result<Source, String> {
    let entry = Path::new(path);
    reject_old_extension(entry)?;
    let read = |file: &Path| {
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))
    };
    let mut source = Source::default();
    if !is_manifest(path) {
        if !is_model_source(entry) {
            source.push(entry.to_owned(), read(entry)?, None, None)?;
            return Ok(source);
        }
        let text = selected_text(path, read(entry)?)?;
        if let Some(project) = composition::lower(entry, &text)? {
            return assemble(path, project);
        }
        source.push(entry.to_owned(), text, None, None)?;
        return Ok(source);
    }
    let project: Project =
        serde_json::from_str(&read(entry)?).map_err(|error| format!("{path}: {error}"))?;
    assemble(path, project)
}

fn assemble(path: &str, mut project: Project) -> Result<Source, String> {
    let entry = Path::new(path);
    let read = |file: &Path| {
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))
    };
    let mut source = Source::default();
    if project.fragments.is_empty() {
        return Err(format!("{path}: expected at least one fragment"));
    }
    source.exports = project.exports;
    source.domain_source = Some(entry.to_owned());
    project.localization.normalize(path)?;
    source.localization = project.localization;
    let mut translation_issues = Vec::new();

    let directory = entry.parent().unwrap_or_else(|| Path::new("."));
    source.dictionary = if let Some(specification) = project.specification {
        if project.dictionary.is_some() || !project.domains.is_empty() {
            return Err(format!(
                "{path}: specification already provides the dictionary and domains"
            ));
        }
        let specification = directory.join(specification);
        source.domain_source = Some(specification.clone());
        let error = |message| format!("{}: {message}", specification.display());
        let compiled = idealis_spec::load_specification(&specification)?.document;
        project.domains = serde_json::from_value(compiled["domains"].clone())
            .map_err(|cause| error(cause.to_string()))?;
        if let Some(sources) = compiled["contextSources"].as_object() {
            source.context_sources = sources
                .iter()
                .filter_map(|(id, entry)| {
                    Some((id.clone(), PathBuf::from(entry["file"].as_str()?)))
                })
                .collect();
        }
        let spec = idealis_spec::from_json(&compiled.to_string()).map_err(error)?;
        source
            .localization
            .check_spec(&spec, &mut translation_issues);
        Some(dictionary::Dictionary::from_spec(&specification, spec)?)
    } else {
        let dictionary = project
            .dictionary
            .as_ref()
            .map(|file| dictionary::Dictionary::read(&directory.join(file)))
            .transpose()?;
        if let Some(dictionary) = &dictionary {
            dictionary.check_translations(&source.localization, &mut translation_issues);
        }
        dictionary
    };
    for domain in &mut project.domains {
        localization::normalize_text(path, &mut domain.name)?;
        source.localization.check(
            &format!("domain {} name", domain.id),
            &domain.name,
            &mut translation_issues,
        );
        for context in &mut domain.contexts {
            localization::normalize_text(path, &mut context.name)?;
            source.localization.check(
                &format!("context {} name", context.id),
                &context.name,
                &mut translation_issues,
            );
        }
    }
    if !translation_issues.is_empty() {
        return Err(format!("{path}: {}", translation_issues.join("\n")));
    }
    let mut files = BTreeMap::new();
    let mut namespaces = BTreeSet::new();
    let mut components = BTreeMap::<PathBuf, component::Checked>::new();
    let mut type_dependencies = Vec::new();
    for input in project.fragments {
        let mut edits = None;
        let (file, instance, text) = match input {
            FragmentInput::Plain(file) => (directory.join(file), None, None),
            FragmentInput::Edited(edited) => {
                if let Some(instance) = &edited.instance {
                    source
                        .port_shapes
                        .insert(instance.namespace.clone(), edited.ports);
                    if let Some(contract) = edited.contract {
                        source
                            .contracts
                            .insert(instance.namespace.clone(), contract);
                    }
                }
                edits = Some(edited.edits);
                for (declaration, lowered, written) in edited.written_parameters {
                    source
                        .written_parameters
                        .entry(declaration)
                        .or_default()
                        .insert(lowered, written);
                }
                (edited.path, edited.instance, Some(edited.original))
            }
            FragmentInput::Instance(instance) => {
                (directory.join(&instance.path), Some(instance), None)
            }
            FragmentInput::Component(input) => {
                let descriptor = directory.join(&input.component);
                let checked = match components.entry(descriptor.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let checked = component::load(entry.key())?;
                        entry.insert(checked)
                    }
                };
                let instance = checked
                    .bind(input.namespace, input.ports)
                    .map_err(|error| format!("{path}: {error}"))?;
                type_dependencies.push((instance.namespace.clone(), descriptor));
                source
                    .port_shapes
                    .insert(instance.namespace.clone(), checked.ports.clone());
                if let Some(contract) = &checked.contract {
                    source
                        .contracts
                        .insert(instance.namespace.clone(), contract.clone());
                }
                (
                    checked.body.clone(),
                    Some(instance),
                    Some(checked.text.clone()),
                )
            }
        };
        if let Some(instance) = &instance {
            let namespace = &instance.namespace;
            if !valid_identifier(namespace) || namespace.contains('_') {
                return Err(format!("{path}: invalid namespace {namespace:?}"));
            }
            if !namespaces.insert(namespace.clone()) {
                return Err(format!("{path}: duplicate namespace {namespace}"));
            }
            for (alias, port) in &instance.ports {
                if !valid_identifier(alias) || !valid_identifier(&port.state) {
                    return Err(format!(
                        "{path}: invalid port {namespace}.{alias} -> {:?}",
                        port.state
                    ));
                }
            }
        }
        reject_old_extension(&file)?;
        if !is_model_source(&file) {
            return Err(format!(
                "{path}: expected an .ideal fragment: {}",
                file.display()
            ));
        }
        let canonical = file
            .canonicalize()
            .map_err(|error| format!("{}: {error}", file.display()))?;
        if instance.is_none()
            && files
                .insert(canonical.clone(), source.fragments.len())
                .is_some()
        {
            return Err(format!("{path}: duplicate fragment {}", file.display()));
        }
        let text = match text {
            Some(text) => text,
            None => read(&canonical)?,
        };
        source.append(file, text, instance, edits)?;
    }
    source.context_memberships = validate_domains(path, &project.domains, &namespaces)?;
    source.domains = project.domains;
    for (namespace, descriptor) in type_dependencies {
        for (dependency, expected) in &components[&descriptor].types {
            let Some(&index) = files.get(dependency) else {
                return Err(format!(
                    "{path}: {namespace} requires a shared type fragment {}",
                    dependency.display()
                ));
            };
            if &source.fragments[index].original != expected {
                return Err(format!(
                    "{path}: {} changed while loading {namespace}",
                    dependency.display()
                ));
            }
        }
    }
    Ok(source)
}
