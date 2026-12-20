use crate::vocabulary::{describe_syntax_error, text_json, vocabulary_json};
use crate::{Spec, from_json};
use idealis_syntax::{Specification, parse_specification_module};
mod imports;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Compile a native specification into the same specification contract used by Pkl.
pub fn compile_specification(source: &str) -> Result<Value, String> {
    let spec = idealis_syntax::parse_specification(source)
        .map_err(|diagnostic| describe_syntax_error(source, diagnostic))?;
    Ok(lower(&spec))
}

fn lower(spec: &Specification) -> Value {
    let mut result = vocabulary_json(&spec.vocabulary);
    if let Some(facade) = &spec.facade {
        result["facade"] = json!(facade);
    }
    let claim = |claim: &idealis_syntax::SpecificationClaim| {
        let mut value = json!({"model": claim.model, "check": claim.check, "expect": claim.expect});
        if claim.integration {
            value["integration"] = json!(true);
        }
        value
    };
    result["domains"] = json!(spec.domains.iter().map(|domain| json!({
        "id": domain.id, "name": text_json(&domain.name),
        "contexts": domain.contexts.iter().map(|context|
            json!({"id": context.id, "name": text_json(&context.name), "models": context.models})
        ).collect::<Vec<_>>(),
    })).collect::<Vec<_>>());
    result["spec"]["rules"] = json!(spec.rules.iter().map(|rule| json!({
        "id": rule.id, "context": rule.context, "text": text_json(&rule.text), "terms": rule.terms,
        "claims": rule.claims.iter().map(claim).collect::<Vec<_>>(),
        "clauses": rule.clauses.iter().map(|clause| json!({
            "id": clause.id, "text": text_json(&clause.text),
            "claim": clause.claim.as_ref().map(claim), "reviewed": clause.reviewed,
        })).collect::<Vec<_>>(),
        "unformalized": rule.unformalized,
        "law": rule.law.as_ref().map(law_json),
    })).collect::<Vec<_>>());
    result["spec"]["groundings"] = json!(spec.groundings.iter().map(|grounding| {
        let mut entry = json!({
            "model": grounding.model, "context": grounding.context,
            "implementation": {"path": grounding.implementation.0, "symbol": grounding.implementation.1},
            "test": {"path": grounding.test.0, "symbol": grounding.test.1},
        });
        if let Some(id) = &grounding.id { entry["id"] = json!(id); }
        entry
    }).collect::<Vec<_>>());
    result
}

fn law_json(law: &idealis_syntax::LawRecord) -> Value {
    let values = |values: &idealis_syntax::SpecificationExampleValues| {
        values
            .iter()
            .map(|(name, tuples)| (name.clone(), json!(tuples)))
            .collect::<serde_json::Map<_, _>>()
    };
    let examples = law.examples.iter().map(|example| {
        let mut entry = json!({"name": example.name, "expect": example.expect});
        match &example.body {
            idealis_syntax::ExampleBody::State(state) => entry["state"] = json!(values(state)),
            idealis_syntax::ExampleBody::Step {
                action,
                args,
                before,
                after,
            } => {
                entry["step"] = json!({
                    "action": action,
                    "args": args.iter().cloned().collect::<BTreeMap<_, _>>(),
                    "before": values(before),
                    "after": values(after),
                });
            }
        }
        entry
    });
    json!({
        "authority": text_json(&law.authority),
        "assumes": law.assumes.as_ref().map(text_json),
        "limits": text_json(&law.limits),
        "examples": examples.collect::<Vec<_>>(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct SymbolSite {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct SymbolKey {
    kind: &'static str,
    id: String,
}

#[derive(Default, Serialize)]
pub struct SymbolEntry {
    pub definitions: BTreeSet<SymbolSite>,
    pub references: BTreeSet<SymbolSite>,
    outgoing: BTreeSet<SymbolKey>,
    incoming: BTreeSet<SymbolKey>,
}

#[derive(Default)]
pub struct SpecificationIndex(pub BTreeMap<(&'static str, String), SymbolEntry>);

impl SpecificationIndex {
    pub fn add(&mut self, kind: &'static str, id: String, site: SymbolSite, defined: bool) {
        let entry = self.0.entry((kind, id)).or_default();
        if defined {
            entry.definitions.insert(site);
        } else {
            entry.references.insert(site);
        }
    }

    pub fn link(&mut self, from: (&'static str, &str), to: (&'static str, &str)) {
        self.0
            .entry((from.0, from.1.into()))
            .or_default()
            .outgoing
            .insert(SymbolKey {
                kind: to.0,
                id: to.1.into(),
            });
        self.0
            .entry((to.0, to.1.into()))
            .or_default()
            .incoming
            .insert(SymbolKey {
                kind: from.0,
                id: from.1.into(),
            });
    }

    pub fn report(&self, filter: Option<&str>) -> Vec<Value> {
        self.0.iter().filter(|((_, id), _)| filter.is_none_or(|value|
            value == id || id.rsplit_once("::").is_some_and(|(_, name)| value == name)
        ))
            .map(|((kind, id), entry)| json!({
                "kind": kind, "id": id, "definitions": entry.definitions, "references": entry.references,
                "outgoing": entry.outgoing, "incoming": entry.incoming,
            })).collect()
    }
}

pub struct LoadedSpecification {
    pub document: Value,
    pub index: SpecificationIndex,
    pub models: BTreeSet<String>,
    pub files: BTreeMap<PathBuf, String>,
}

pub fn symbol_site(file: &Path, source: &str, offset: usize) -> SymbolSite {
    let (mut line, mut column) = (1, 1);
    for c in source.chars().take(offset) {
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    SymbolSite {
        file: file.to_owned(),
        line,
        column,
    }
}

struct Module {
    path: PathBuf,
    source: String,
    spec: Specification,
    dependencies: Vec<usize>,
}

#[derive(Default)]
struct Loader {
    loading: Vec<PathBuf>,
    seen: BTreeMap<PathBuf, usize>,
    modules: Vec<Module>,
    relative_to: Option<PathBuf>,
}

impl Loader {
    fn read(&mut self, path: &Path) -> Result<usize, String> {
        require_specification_file(path)?;
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let display = self
            .relative_to
            .as_ref()
            .and_then(|cwd| canonical.strip_prefix(cwd).ok())
            .unwrap_or(&canonical);
        if self.loading.contains(&canonical) {
            let cycle: Vec<_> = self
                .loading
                .iter()
                .chain(std::iter::once(&canonical))
                .map(|file| {
                    self.relative_to
                        .as_ref()
                        .and_then(|cwd| file.strip_prefix(cwd).ok())
                        .unwrap_or(file)
                        .display()
                        .to_string()
                })
                .collect();
            return Err(format!("import cycle: {}", cycle.join(" -> ")));
        }
        if let Some(&index) = self.seen.get(&canonical) {
            return Ok(index);
        }
        if self.loading.len() >= 64 || self.seen.len() >= 256 {
            return Err(format!(
                "{}: specification import limit exceeded",
                display.display()
            ));
        }
        let source = std::fs::read_to_string(&canonical)
            .map_err(|error| format!("{}: {error}", display.display()))?;
        let spec = parse_specification_module(&source).map_err(|error| {
            format!(
                "{}:{}",
                display.display(),
                describe_syntax_error(&source, error)
            )
        })?;
        let imports: Vec<_> = spec
            .imports
            .iter()
            .map(|import| import.path.clone())
            .collect();
        let index = self.modules.len();
        self.seen.insert(canonical.clone(), index);
        self.modules.push(Module {
            path: display.to_owned(),
            source,
            spec,
            dependencies: Vec::new(),
        });
        self.loading.push(canonical.clone());
        for import in imports {
            let import = Path::new(&import);
            if import.is_absolute() || !is_specification_file(import) {
                return Err(format!(
                    "{}: expected a relative .spec.ideal import, got {}",
                    path.display(),
                    import.display()
                ));
            }
            let dependency = self.read(
                &canonical
                    .parent()
                    .expect("canonical file parent")
                    .join(import),
            )?;
            self.modules[index].dependencies.push(dependency);
        }
        self.loading.pop();
        Ok(index)
    }
}

impl Loader {
    /// The `rule` blocks written inside the models the specification checks
    /// (plan 0164), each model's rules as one more module. Model paths are
    /// relative to `root`, as for every claim. A legacy
    /// project manifest holds no rules of its own.
    fn read_model_rules(&mut self, root: &Path) -> Result<(), String> {
        let mut paths = BTreeSet::new();
        for module in &self.modules {
            let spec = &module.spec;
            paths.insert(spec.model.clone());
            paths.extend(spec.facade.iter().cloned());
            for rule in &spec.rules {
                for claim in rule.claims.iter().chain(
                    rule.clauses
                        .iter()
                        .filter_map(|clause| clause.claim.as_ref()),
                ) {
                    if !claim.integration {
                        paths.insert(claim.model.clone());
                    }
                }
            }
        }
        for model in paths {
            let path = root.join(&model);
            if !path
                .extension()
                .is_some_and(|extension| extension == "ideal")
            {
                continue;
            }
            let Ok(canonical) = path.canonicalize() else {
                // A missing model is reported where its checks run.
                continue;
            };
            if self.seen.contains_key(&canonical) {
                continue;
            }
            let source =
                std::fs::read_to_string(&canonical).map_err(|error| format!("{model}: {error}"))?;
            let spec = idealis_syntax::embedded_specification(&source, &model)
                .map_err(|error| format!("{model}:{}", describe_syntax_error(&source, error)))?;
            if spec.rules.is_empty() {
                continue;
            }
            self.seen.insert(canonical, self.modules.len());
            self.modules.push(Module {
                path: PathBuf::from(&model),
                source,
                spec,
                dependencies: Vec::new(),
            });
        }
        Ok(())
    }
}

/// Discover direct imports so a caller can snapshot a specification graph before loading it.
pub fn specification_imports(source: &str) -> Result<Vec<String>, String> {
    parse_specification_module(source)
        .map(|spec| spec.imports.into_iter().map(|import| import.path).collect())
        .map_err(|error| describe_syntax_error(source, error))
}

/// Load declarations transitively, retaining the original source of indexed references.
pub fn load_specification(path: &Path) -> Result<LoadedSpecification, String> {
    load_specification_at(path, Path::new(""))
}

/// Like [`load_specification`], resolving the model paths the specification
/// names against `root`, as the checks of its claims do.
pub fn load_specification_at(path: &Path, root: &Path) -> Result<LoadedSpecification, String> {
    let mut loader = Loader {
        relative_to: (!path.is_absolute())
            .then(std::env::current_dir)
            .transpose()
            .map_err(|e| e.to_string())?,
        ..Loader::default()
    };
    loader.read(path)?;
    let mut index = SpecificationIndex::default();
    imports::select(&mut loader.modules, &mut index)?;
    loader.read_model_rules(root)?;
    let mut modules = loader.modules.into_iter();
    let mut root = modules.next().expect("loaded root");
    let modules: Vec<_> = modules.collect();
    let mut files = BTreeMap::new();
    let mut models = BTreeSet::new();
    let facade = root.spec.facade.clone();
    for module in std::iter::once(&root).chain(modules.iter()) {
        index_module(module, facade.as_deref(), &mut index, &mut models)?;
    }
    // Drain imports in traversal order, after collecting their original positions.
    for module in modules {
        if module.spec.facade.is_some() {
            return Err(format!(
                "{}: only the root specification can declare a facade",
                module.path.display()
            ));
        }
        root.spec
            .vocabulary
            .terms
            .extend(module.spec.vocabulary.terms);
        root.spec.domains.extend(module.spec.domains);
        root.spec.rules.extend(module.spec.rules);
        root.spec.groundings.extend(module.spec.groundings);
        files.insert(module.path, module.source);
    }
    root.spec
        .link()
        .map_err(|error| format!("{}: {}", root.path.display(), error.error))?;
    files.insert(root.path, root.source);
    let mut document = lower(&root.spec);
    if files.len() > 1 {
        for (kind, field) in [("rule", "ruleSources"), ("context", "contextSources")] {
            let sources: BTreeMap<_, _> = index
                .0
                .iter()
                .filter(|((entry_kind, _), _)| *entry_kind == kind)
                .filter_map(|((_, id), entry)| entry.definitions.first().map(|site| (id, site)))
                .collect();
            document[field] = json!(sources);
        }
    }
    Ok(LoadedSpecification {
        document,
        index,
        models,
        files,
    })
}

fn index_module(
    module: &Module,
    facade: Option<&str>,
    index: &mut SpecificationIndex,
    models: &mut BTreeSet<String>,
) -> Result<(), String> {
    models.extend(module.spec.facade.iter().cloned());
    let mut line_starts = vec![0];
    line_starts.extend(
        module
            .source
            .chars()
            .enumerate()
            .filter_map(|(offset, c)| (c == '\n').then_some(offset + 1)),
    );
    let site_at = |offset| {
        let line = line_starts.partition_point(|&start| start <= offset);
        SymbolSite {
            file: module.path.clone(),
            line,
            column: offset - line_starts[line - 1] + 1,
        }
    };
    for symbol in &module.spec.symbols {
        let site = site_at(symbol.offset);
        if symbol.definition
            && let Some(first) = index
                .0
                .get(&(symbol.kind, symbol.id.clone()))
                .and_then(|entry| entry.definitions.first())
        {
            return Err(format!(
                "{}:{}:{}: duplicate {} {}, first defined at {}:{}:{}",
                site.file.display(),
                site.line,
                site.column,
                symbol.kind,
                symbol.id,
                first.file.display(),
                first.line,
                first.column
            ));
        }
        if symbol.kind == "model" {
            models.insert(symbol.id.clone());
        }
        index.add(symbol.kind, symbol.id.clone(), site, symbol.definition);
    }
    let definition = |kind, id: &str| {
        module
            .spec
            .symbols
            .iter()
            .find(|symbol| symbol.definition && symbol.kind == kind && symbol.id == id)
            .map(|symbol| site_at(symbol.offset))
    };
    for domain in &module.spec.domains {
        for context in &domain.contexts {
            index.link(("domain", &domain.id), ("context", &context.id));
        }
    }
    for term in &module.spec.vocabulary.terms {
        let key = ("term", term.id.as_str());
        if let Some(context) = &term.context {
            index.link(key, ("context", context));
        }
        for dependency in term
            .input
            .iter()
            .chain(&term.output)
            .chain(&term.compared_with)
        {
            index.link(key, ("term", dependency));
        }
        for (path, name) in &term.model {
            models.insert(path.clone());
            let target = format!("{path}::{name}");
            index.link(key, ("declaration", &target));
            if let Some(site) = definition("term", &term.id) {
                index.add("declaration", target, site, false);
            }
        }
        for (path, symbol) in term.code.iter().chain(&term.additional_code) {
            let target = format!("{path}::{symbol}");
            index.link(key, ("code", &target));
            if let Some(site) = definition("term", &term.id) {
                index.add("code", target, site, false);
            }
        }
    }
    for grounding in &module.spec.groundings {
        let site = site_at(grounding.offset);
        models.insert(grounding.model.clone());
        index.add("model", grounding.model.clone(), site.clone(), false);
        let key = grounding.id.as_deref().map(|id| ("grounding", id));
        if let Some(key) = key {
            if let Some(context) = &grounding.context {
                index.link(key, ("context", context));
            }
            index.link(key, ("model", &grounding.model));
        }
        for (kind, (path, symbol)) in [
            ("code", &grounding.implementation),
            ("test", &grounding.test),
        ] {
            let target = format!("{path}::{symbol}");
            if let Some(key) = key {
                index.link(key, (kind, &target));
            }
            index.add(kind, target, site.clone(), false);
        }
    }
    for rule in &module.spec.rules {
        let key = ("rule", rule.id.as_str());
        if let Some(context) = &rule.context {
            index.link(key, ("context", context));
        }
        for term in &rule.terms {
            index.link(key, ("term", term));
        }
        for clause in &rule.clauses {
            let id = format!("{}::{}", rule.id, clause.id);
            index.add("clause", id.clone(), site_at(clause.offset), true);
            index.link(key, ("clause", &id));
        }
        for (claim, clause) in rule.claims.iter().map(|claim| (claim, None)).chain(
            rule.clauses
                .iter()
                .filter_map(|clause| clause.claim.as_ref().map(|claim| (claim, Some(clause)))),
        ) {
            let target = if claim.integration {
                facade.unwrap_or_default()
            } else {
                &claim.model
            };
            if target.is_empty() {
                continue;
            }
            models.insert(target.to_owned());
            let site = site_at(claim.offset);
            index.add("model", target.into(), site.clone(), false);
            let check = format!("{target}::{}", claim.check);
            index.link(key, ("check", &check));
            if let Some(clause) = clause {
                let id = format!("{}::{}", rule.id, clause.id);
                index.link(("clause", &id), ("check", &check));
            }
            index.add("check", check, site, false);
        }
    }
    Ok(())
}

/// A specification or vocabulary file: `NAME.spec.ideal` (#326). Models
/// are the other `.ideal` files, so the file name says which grammar it is.
pub fn is_specification_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".spec.ideal"))
}

/// The error for a specification read from a model file name, or a model
/// read as a specification.
pub fn require_specification_file(path: &Path) -> Result<(), String> {
    if is_specification_file(path) {
        return Ok(());
    }
    Err(format!(
        "{}: a specification or vocabulary is a .spec.ideal file; rename it",
        path.display()
    ))
}

/// Read native `.spec.ideal` source or legacy specification JSON.
pub fn read_spec(path: &Path) -> Result<Spec, String> {
    read_spec_at(path, Path::new(""))
}

/// Like [`read_spec`], resolving model paths against `root`.
pub fn read_spec_at(path: &Path, root: &Path) -> Result<Spec, String> {
    let message = |error| format!("{}: {error}", path.display());
    if path
        .extension()
        .is_some_and(|extension| extension == "ideal")
    {
        require_specification_file(path)?;
        let document = load_specification_at(path, root)?.document;
        from_json(&document.to_string()).map_err(message)
    } else {
        let source = std::fs::read_to_string(path).map_err(|error| message(error.to_string()))?;
        from_json(&source).map_err(message)
    }
}
