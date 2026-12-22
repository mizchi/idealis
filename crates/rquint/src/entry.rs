#[path = "entry_instances.rs"]
mod instances;
use crate::{Error, Options, Result, identifier, unsupported};
use instances::{Instance, InstanceTarget, Literal};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Linked {
    pub(super) main: String,
    pub(super) declarations: Vec<Value>,
    pub(super) options: Options,
    pub(super) order: Vec<String>,
}

pub(super) fn link(ir: &Value, options: &Options) -> Result<Linked> {
    let (mut linker, main) = Linker::new(ir)?;
    linker.run(main, options)
}

type Id = u64;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Binding {
    namespace: usize,
    id: Id,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Traversal {
    Emit,
    Footprint,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeclarationKind<'ir> {
    Def(&'ir str),
    Var,
    LiteralConstant,
    Typedef,
}

impl DeclarationKind<'_> {
    fn as_str(self) -> &'static str {
        match self {
            Self::Def(_) => "def",
            Self::Var => "var",
            Self::LiteralConstant => "const",
            Self::Typedef => "typedef",
        }
    }
}

#[derive(Clone, Copy)]
struct Declaration<'ir> {
    name: &'ir str,
    kind: DeclarationKind<'ir>,
    position: usize,
    value: &'ir Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportMode<'ir> {
    Qualified(&'ir str),
    Instance(&'ir str),
    Named(&'ir str),
    Wildcard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Import<'ir> {
    module: &'ir str,
    qualified_name: Option<&'ir str>,
    from_source: Option<&'ir str>,
    mode: ImportMode<'ir>,
}

impl<'ir> Import<'ir> {
    fn read(value: &'ir Value) -> Result<Self> {
        if value["kind"] != "import" || value.get("overrides").is_some() {
            return unsupported(
                "an import other than a direct qualified, named or wildcard import",
            );
        }
        let module = name(value, "protoName")?;
        let qualified_name = value.get("qualifiedName").map(checked_name).transpose()?;
        let mode = match value.get("defName") {
            None => ImportMode::Qualified(qualified_name.unwrap_or(module)),
            Some(def) if def == "*" && qualified_name.is_none() => ImportMode::Wildcard,
            Some(def) if qualified_name.is_none() => ImportMode::Named(checked_name(def)?),
            Some(_) => {
                return unsupported(
                    "an import other than a direct qualified, named or wildcard import",
                );
            }
        };
        Ok(Self {
            module,
            qualified_name,
            from_source: value
                .get("fromSource")
                .map(|source| {
                    source
                        .as_str()
                        .ok_or_else(|| Error("invalid import fromSource".into()))
                })
                .transpose()?,
            mode,
        })
    }
}

#[derive(Clone, Copy)]
struct ImportEdge<'ir> {
    id: Id,
    declaration: Import<'ir>,
    source: Id,
}

impl ImportEdge<'_> {
    fn shares_namespace(self, other: Self) -> bool {
        use ImportMode::{Named, Wildcard};
        let (a, b) = (self.declaration.mode, other.declaration.mode);
        self.source == other.source
            && (a == b || matches!((a, b), (Named(_), Wildcard) | (Wildcard, Named(_))))
    }
}

#[derive(Clone, Copy)]
struct Visible<'ir> {
    id: Id,
    import: Option<ImportEdge<'ir>>,
}

#[derive(Default)]
struct Headers<'ir> {
    by_id: BTreeMap<Id, Declaration<'ir>>,
    by_name: BTreeMap<&'ir str, Id>,
    imports: Vec<ImportEdge<'ir>>,
    reexports: BTreeMap<Id, (Id, &'ir Value)>,
    variables: Vec<Id>,
    visible: Option<BTreeMap<String, Visible<'ir>>>,
}

struct Namespace {
    module: Id,
    prefix: String,
    qualification: usize,
    variables: BTreeMap<usize, usize>,
}

impl Namespace {
    fn new(module: Id, prefix: String, qualification: usize) -> Self {
        Self {
            module,
            prefix,
            qualification,
            variables: BTreeMap::new(),
        }
    }
}

struct Node<'ir> {
    binding: Binding,
    declaration: Declaration<'ir>,
    name: String,
    dependencies: BTreeSet<usize>,
    rewritten: Option<Value>,
}

struct Linker<'ir> {
    instance: Option<Instance<'ir>>,
    table: &'ir Map<String, Value>,
    modules: BTreeMap<Id, &'ir Value>,
    module_names: BTreeMap<&'ir str, Id>,
    alias_owners: BTreeMap<&'ir str, BTreeSet<Id>>,
    header_ids: BTreeSet<Id>,
    headers: BTreeMap<Id, Headers<'ir>>,
    namespaces: Vec<Namespace>,
    qualified_namespaces: BTreeMap<(usize, &'ir str, Id), usize>,
    wildcard_namespaces: BTreeMap<(usize, Id), usize>,
    named_dependencies: BTreeSet<(usize, Id)>,
    next_wildcard_scope: usize,
    scheduled: BTreeMap<Binding, usize>,
    nodes: Vec<Node<'ir>>,
    lowered: BTreeMap<String, usize>,
    #[cfg(test)]
    visits: Vec<Binding>,
}

impl<'ir> Linker<'ir> {
    fn new(ir: &'ir Value) -> Result<(Self, &'ir str)> {
        let errors = array(ir, "errors")?;
        if !errors.is_empty() {
            return Err(Error(format!("Quint reported {} errors", errors.len())));
        }
        let main = name(ir, "main")?;
        let table = ir["table"]
            .as_object()
            .ok_or_else(|| Error("invalid Quint lookup table".into()))?;
        let mut modules = BTreeMap::new();
        let mut alias_owners: BTreeMap<&str, BTreeSet<Id>> = BTreeMap::new();
        let mut module_names = BTreeMap::new();
        let input = array(ir, "modules")?;
        for module in input {
            let id = id(module)?;
            let module_name = name(module, "name")?;
            for decl in module["declarations"].as_array().into_iter().flatten() {
                let Some(alias) = decl.get("qualifiedName").and_then(Value::as_str) else {
                    continue;
                };
                if Import::read(decl).is_ok_and(|import| import.module == alias) {
                    continue;
                }
                alias_owners.entry(alias).or_default().insert(id);
            }
            if modules.insert(id, module).is_some()
                || module_names.insert(module_name, id).is_some()
            {
                return Err(Error(format!(
                    "duplicate module header {module_name} ({id})"
                )));
            }
        }
        let main_id = *module_names
            .get(main)
            .ok_or_else(|| Error(format!("main module {main} not in the IR")))?;
        let instance = Instance::read(input, main_id, table)?;
        let header_ids = modules.keys().copied().collect();
        Ok((
            Self {
                table,
                instance,
                modules,
                module_names,
                alias_owners,
                header_ids,
                headers: BTreeMap::new(),
                namespaces: vec![Namespace::new(main_id, String::new(), 0)],
                qualified_namespaces: BTreeMap::new(),
                wildcard_namespaces: BTreeMap::new(),
                named_dependencies: BTreeSet::new(),
                next_wildcard_scope: 0,
                scheduled: BTreeMap::new(),
                nodes: Vec::new(),
                lowered: BTreeMap::new(),
                #[cfg(test)]
                visits: Vec::new(),
            },
            main,
        ))
    }

    fn inspect(&mut self, module: Id) -> Result<()> {
        if self.headers.contains_key(&module) {
            return Ok(());
        }
        let origin = self.modules[&module];
        let mut headers = Headers::default();
        let mut aliases = BTreeMap::new();
        for (position, value) in array(origin, "declarations")?.iter().enumerate() {
            let declaration_id = id(value)?;
            if !self.header_ids.insert(declaration_id) {
                return Err(Error(format!("duplicate declaration id {declaration_id}")));
            }
            let kind = string(value, "kind")?;
            let kind = match kind {
                "def" => DeclarationKind::Def(qualifier(value)?),
                "var" => DeclarationKind::Var,
                "typedef" => DeclarationKind::Typedef,
                "const"
                    if self
                        .instance
                        .as_ref()
                        .is_some_and(|i| i.supplies(module, declaration_id)) =>
                {
                    DeclarationKind::LiteralConstant
                }
                "instance" | "import" => {
                    let import = if kind == "instance" {
                        if self.instance.as_ref().is_none_or(|instance| {
                            instance.owner != module || instance.declaration != value
                        }) {
                            return unsupported(format!(
                                "declaration instance in {}",
                                origin["name"]
                            ));
                        }
                        let source = name(value, "protoName")?;
                        Import {
                            module: source,
                            qualified_name: None,
                            from_source: value.get("fromSource").and_then(Value::as_str),
                            mode: ImportMode::Instance(source),
                        }
                    } else {
                        Import::read(value)?
                    };
                    let source = self.resolve_module(module, import.module, &aliases)?;
                    if let Some(instance) = &self.instance {
                        match import.mode {
                            ImportMode::Instance(_) if source != instance.prototype => {
                                return Err(Error("inconsistent instance prototype".into()));
                            }
                            ImportMode::Instance(_) => {}
                            _ => instance.check_coexisting_import(source, import.qualified_name)?,
                        }
                    }
                    if let Some(alias) = import.qualified_name {
                        aliases.insert(alias, source);
                    }
                    headers.imports.push(ImportEdge {
                        id: declaration_id,
                        declaration: import,
                        source,
                    });
                    continue;
                }
                "export"
                    if module == self.namespaces[0].module
                        && value["defName"] == "*"
                        && value.get("doc").is_none_or(Value::is_string)
                        && value.as_object().is_some_and(|fields| {
                            fields.keys().all(|field| {
                                matches!(
                                    field.as_str(),
                                    "id" | "kind" | "protoName" | "defName" | "doc"
                                )
                            })
                        }) =>
                {
                    let module_name = name(value, "protoName")?;
                    if aliases.contains_key(module_name) {
                        return unsupported("main reexport of a masked wildcard import");
                    }
                    let source = self.resolve_module(module, module_name, &aliases)?;
                    let mut sources = headers.imports.iter().filter(|edge| {
                        edge.source == source
                            && edge.declaration.module == module_name
                            && edge.declaration.mode == ImportMode::Wildcard
                    });
                    let Some(edge) = sources.next() else {
                        return unsupported("main reexport without preceding wildcard import");
                    };
                    if sources.next().is_some() {
                        return unsupported("main reexport without a unique wildcard import");
                    }
                    headers.reexports.insert(declaration_id, (edge.id, value));
                    continue;
                }
                other => return unsupported(format!("declaration {other} in {}", origin["name"])),
            };
            let name = name(value, "name")?;
            if headers.by_name.insert(name, declaration_id).is_some() {
                return Err(Error(format!(
                    "duplicate declaration {name} in {}",
                    origin["name"]
                )));
            }
            headers.by_id.insert(
                declaration_id,
                Declaration {
                    name,
                    kind,
                    position,
                    value,
                },
            );
            if kind == DeclarationKind::Var {
                headers.variables.push(declaration_id);
            }
        }
        self.headers.insert(module, headers);
        Ok(())
    }

    fn resolve_module(&self, owner: Id, module: &str, aliases: &BTreeMap<&str, Id>) -> Result<Id> {
        if let Some(&source) = aliases.get(module) {
            return Ok(source);
        }
        if self
            .alias_owners
            .get(module)
            .is_some_and(|owners| owners.iter().any(|&other| other != owner))
        {
            return unsupported(format!("module {module} may be masked by a foreign import"));
        }
        self.module_names
            .get(module)
            .copied()
            .ok_or_else(|| Error(format!("imported module {module} not in the IR")))
    }

    fn inspect_import_graph(&mut self, main: Id) -> Result<()> {
        let mut active = BTreeSet::new();
        let mut checked = BTreeSet::new();
        let mut pending = vec![(main, false)];
        while let Some((module, leaving)) = pending.pop() {
            if leaving {
                self.prepare_scope(module)?;
                active.remove(&module);
                checked.insert(module);
            } else if !checked.contains(&module) {
                if !active.insert(module) {
                    return unsupported(format!(
                        "recursive import of {}",
                        self.modules[&module]["name"]
                    ));
                }
                self.inspect(module)?;
                pending.push((module, true));
                pending.extend(
                    self.headers[&module]
                        .imports
                        .iter()
                        .rev()
                        .map(|edge| (edge.source, false)),
                );
            }
        }
        Ok(())
    }

    fn prepare_scope(&mut self, module: Id) -> Result<()> {
        let headers = &self.headers[&module];
        let mut visible: BTreeMap<_, _> = headers
            .by_name
            .iter()
            .map(|(&name, &id)| (name.to_owned(), Visible { id, import: None }))
            .collect();
        for &edge in &headers.imports {
            let source = &self.headers[&edge.source];
            let mut publish = |spelling: String, id: Id| -> Result<()> {
                if let Some(previous) = visible.get(&spelling)
                    && (previous.id != id
                        || !previous
                            .import
                            .is_some_and(|prior| prior.shares_namespace(edge)))
                {
                    return unsupported(format!("ambiguous Quint binding for {spelling}"));
                }
                visible.insert(
                    spelling,
                    Visible {
                        id,
                        import: Some(edge),
                    },
                );
                Ok(())
            };
            if let ImportMode::Named(selected) = edge.declaration.mode {
                let Some(&id) = source.by_name.get(selected) else {
                    return Err(Error(format!("missing import of {selected}")));
                };
                if !source.variables.is_empty()
                    && source.by_id[&id].kind != DeclarationKind::Typedef
                {
                    return unsupported("named value from a stateful module");
                }
                publish(selected.to_owned(), id)?;
                continue;
            }
            for (&name, &id) in &source.by_name {
                let spelling = if let ImportMode::Qualified(alias) = edge.declaration.mode {
                    format!("{alias}::{name}")
                } else {
                    name.to_owned()
                };
                publish(spelling, id)?;
            }
        }
        self.headers
            .get_mut(&module)
            .expect("inspected module")
            .visible = Some(visible);
        Ok(())
    }

    fn visible(&self, namespace: usize, spelling: &str) -> Option<Visible<'ir>> {
        let module = self.namespaces[namespace].module;
        self.headers[&module]
            .visible
            .as_ref()
            .expect("prepared scope")
            .get(spelling)
            .copied()
    }

    fn imported_namespace(&self, parent: usize, edge: ImportEdge<'ir>) -> Option<usize> {
        let qualification = self.namespaces[parent].qualification;
        match edge.declaration.mode {
            ImportMode::Qualified(alias) | ImportMode::Instance(alias) => self
                .qualified_namespaces
                .get(&(qualification, alias, edge.source))
                .copied(),
            ImportMode::Wildcard | ImportMode::Named(_) => self
                .wildcard_namespaces
                .get(&(qualification, edge.source))
                .copied(),
        }
    }

    fn follow(
        &mut self,
        parent: usize,
        edge: ImportEdge<'ir>,
        traversal: Traversal,
    ) -> Result<usize> {
        if traversal == Traversal::Footprint {
            return self.imported_namespace(parent, edge).ok_or_else(|| {
                Error(format!(
                    "unlinked import of {} in footprint proof",
                    edge.declaration.module
                ))
            });
        }
        let child = self.enter_import(parent, edge);
        self.expose_wildcards()?;
        Ok(child)
    }

    fn enter_import(&mut self, parent: usize, edge: ImportEdge<'ir>) -> usize {
        if let Some(child) = self.imported_namespace(parent, edge) {
            return child;
        }
        let ImportEdge {
            declaration: import,
            source: module,
            ..
        } = edge;
        let child = self.namespaces.len();
        let scope = &self.namespaces[parent];
        let (prefix, qualification) = match import.mode {
            ImportMode::Qualified(alias) | ImportMode::Instance(alias) => {
                self.qualified_namespaces
                    .insert((scope.qualification, alias, module), child);
                (format!("{}{alias}::", scope.prefix), child)
            }
            ImportMode::Wildcard | ImportMode::Named(_) => {
                self.wildcard_namespaces
                    .insert((scope.qualification, module), child);
                (scope.prefix.clone(), scope.qualification)
            }
        };
        self.namespaces
            .push(Namespace::new(module, prefix, qualification));
        child
    }

    fn collect_named_dependencies(&mut self, qualification: usize, source: Id) {
        let mut pending = vec![source];
        while let Some(module) = pending.pop() {
            if !self.named_dependencies.insert((qualification, module)) {
                continue;
            }
            for edge in &self.headers[&module].imports {
                if matches!(
                    edge.declaration.mode,
                    ImportMode::Named(_) | ImportMode::Wildcard
                ) {
                    pending.push(edge.source);
                }
            }
        }
    }

    fn expose_wildcards(&mut self) -> Result<()> {
        while self.next_wildcard_scope < self.namespaces.len() {
            let parent = self.next_wildcard_scope;
            self.next_wildcard_scope += 1;
            let module = self.namespaces[parent].module;
            for index in 0..self.headers[&module].imports.len() {
                let edge = self.headers[&module].imports[index];
                if matches!(edge.declaration.mode, ImportMode::Named(_)) {
                    self.collect_named_dependencies(
                        self.namespaces[parent].qualification,
                        edge.source,
                    );
                } else if edge.declaration.mode == ImportMode::Wildcard {
                    let namespace = self.enter_import(parent, edge);
                    for id in self.headers[&edge.source].variables.clone() {
                        self.schedule(Binding { namespace, id }, Traversal::Emit)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn init_alias(&self) -> String {
        let wildcard_names: BTreeSet<_> = self.namespaces[1..]
            .iter()
            .filter(|scope| scope.qualification == 0)
            .flat_map(|scope| self.headers[&scope.module].by_name.keys().copied())
            .filter(|name| name.starts_with("qentry"))
            .collect();
        (0..)
            .map(|index| format!("qentry{index}"))
            .find(|name| !wildcard_names.contains(name.as_str()) && self.visible(0, name).is_none())
            .expect("finite set of Quint declarations")
    }

    fn schedule(&mut self, binding: Binding, traversal: Traversal) -> Result<usize> {
        if let Some(&index) = self.scheduled.get(&binding) {
            return Ok(index);
        }
        let namespace = &self.namespaces[binding.namespace];
        let declaration = self.headers[&namespace.module].by_id[&binding.id];
        let main_definition =
            binding.namespace == 0 && matches!(declaration.kind, DeclarationKind::Def(_));
        let name =
            if traversal == Traversal::Emit && main_definition && declaration.name == "q::init" {
                self.init_alias()
            } else {
                format!("{}{}", namespace.prefix, declaration.name)
            };
        let lowered = identifier(&name);
        let command_alias =
            main_definition && matches!(declaration.name, "q::init" | "q::inv" | "q::step");
        if (!command_alias && lowered.starts_with("q_"))
            || builtin_constant(&name)
            || builtin_arity(&name).is_some()
        {
            return unsupported(format!("entry binding {name} uses a reserved name"));
        }
        let index = self.nodes.len();
        let (name, lowered) = if self
            .named_dependencies
            .contains(&(namespace.qualification, namespace.module))
            && matches!(declaration.kind, DeclarationKind::Def(_))
            && self
                .visible(namespace.qualification, declaration.name)
                .is_none_or(|visible| visible.id != binding.id)
        {
            let private = format!("q::named{index}");
            let lowered = identifier(&private);
            (private, lowered)
        } else {
            (name, lowered)
        };
        if traversal == Traversal::Emit {
            if let Some(&other) = self.lowered.get(&lowered) {
                return unsupported(format!(
                    "names {} and {name} collide as {lowered}",
                    self.nodes[other].name
                ));
            }
            self.lowered.insert(lowered, index);
        }
        self.scheduled.insert(binding, index);
        let rewritten = if traversal == Traversal::Emit && declaration.kind == DeclarationKind::Var
        {
            self.namespaces[binding.namespace]
                .variables
                .insert(declaration.position, index);
            Some(replace(
                declaration.value,
                [("name", Value::from(name.as_str()))],
            ))
        } else {
            None
        };
        self.nodes.push(Node {
            binding,
            declaration,
            name,
            dependencies: BTreeSet::new(),
            rewritten,
        });
        Ok(index)
    }

    fn root(&mut self, name: &str) -> Result<String> {
        let missing = || Error(format!("definition {name} not found in the main module"));
        let Visible { id, import } = self.visible(0, name).ok_or_else(missing)?;
        let namespace = match import {
            Some(edge) => self.follow(0, edge, Traversal::Emit)?,
            None => 0,
        };
        let origin = self.namespaces[namespace].module;
        let declaration = self.headers[&origin].by_id[&id];
        if !matches!(declaration.kind, DeclarationKind::Def(_)) {
            return Err(missing());
        }
        let expr = &declaration.value["expr"];
        if expr["kind"] == "lambda" && !array(expr, "params")?.is_empty() {
            return unsupported(format!("command root {name} requires arguments"));
        }
        let index = self.schedule(Binding { namespace, id }, Traversal::Emit)?;
        Ok(self.nodes[index].name.clone())
    }

    fn run(&mut self, main: &str, options: &Options) -> Result<Linked> {
        let main_id = self.namespaces[0].module;
        self.inspect_import_graph(main_id)?;
        for id in self.headers[&main_id].variables.clone() {
            self.schedule(Binding { namespace: 0, id }, Traversal::Emit)?;
        }
        self.expose_wildcards()?;
        let options = Options {
            init: self.root(&options.init)?,
            step: self.root(&options.step)?,
            invariants: options
                .invariants
                .iter()
                .map(|name| self.root(name))
                .collect::<Result<_>>()?,
        };
        self.expand_from(0, Traversal::Emit)?;
        self.link_leaf_types();
        self.certify_omitted_imports()?;
        let selected = self.topological_order()?;
        self.certify_state_vectors()?;
        let mut declarations = Vec::new();
        for namespace in &self.namespaces {
            for &index in namespace.variables.values() {
                declarations.push(self.nodes[index].rewritten.take().expect("linked variable"));
            }
        }
        let mut order = Vec::new();
        for index in selected {
            let node = &mut self.nodes[index];
            order.push(node.name.clone());
            declarations.push(node.rewritten.take().expect("linked definition"));
        }
        Ok(Linked {
            main: main.into(),
            declarations,
            options,
            order,
        })
    }

    fn expand_from(&mut self, mut index: usize, traversal: Traversal) -> Result<()> {
        while index < self.nodes.len() {
            if matches!(self.nodes[index].declaration.kind, DeclarationKind::Def(_)) {
                self.rewrite(index, traversal)?;
            }
            index += 1;
        }
        Ok(())
    }

    fn certify_state_vectors(&mut self) -> Result<()> {
        let Some((index, namespace)) = self
            .namespaces
            .iter()
            .enumerate()
            .find(|(_, ns)| ns.variables.len() != self.headers[&ns.module].variables.len())
        else {
            return Ok(());
        };
        let leaf = namespace.module;
        let expected = self.headers[&leaf].variables.len();
        let referred = namespace.variables.len();
        if referred == 0 && (self.is_sole_qualified_leaf(index) || self.is_shared_leaf(leaf)) {
            let start = self.nodes.len();
            for namespace in 0..self.namespaces.len() {
                let module = self.namespaces[namespace].module;
                if module == leaf {
                    continue;
                }
                let roots: Vec<_> = self.headers[&module]
                    .by_id
                    .iter()
                    .filter_map(|(&id, decl)| {
                        matches!(decl.kind, DeclarationKind::Def(_)).then_some(id)
                    })
                    .collect();
                for id in roots {
                    self.schedule(Binding { namespace, id }, Traversal::Footprint)?;
                }
            }
            self.expand_from(start, Traversal::Footprint)?;
            if self.nodes[start..]
                .iter()
                .all(|node| node.declaration.kind != DeclarationKind::Var)
            {
                return Ok(());
            }
        }
        unsupported(format!(
            "namespace {} refers to {referred} of {expected} declared variables",
            self.namespaces[index].prefix.trim_end_matches("::")
        ))
    }

    fn link_leaf_types(&mut self) {
        for parent in 0..self.namespaces.len() {
            let module = self.namespaces[parent].module;
            for index in 0..self.headers[&module].imports.len() {
                let imports = &self.headers[&module].imports;
                let edge = imports[index];
                if matches!(edge.declaration.mode, ImportMode::Qualified(_))
                    && self.imported_namespace(parent, edge).is_none()
                    && !self.headers[&edge.source].variables.is_empty()
                    && self.namespaces.iter().any(|ns| ns.module == edge.source)
                    && imports
                        .iter()
                        .any(|&other| other.source == edge.source && self.leaf_type(other))
                {
                    self.enter_import(parent, edge);
                }
            }
        }
    }

    fn leaf_type(&self, edge: ImportEdge<'ir>) -> bool {
        let ImportMode::Named(name) = edge.declaration.mode else {
            return false;
        };
        let source = &self.headers[&edge.source];
        source.imports.is_empty()
            && source.reexports.is_empty()
            && source
                .by_name
                .get(name)
                .is_some_and(|id| source.by_id[id].kind == DeclarationKind::Typedef)
    }

    fn paired_type(&self, parent: usize, edge: ImportEdge<'ir>) -> bool {
        self.leaf_type(edge)
            && self.headers[&self.namespaces[parent].module]
                .imports
                .iter()
                .any(|&other| {
                    other.source == edge.source
                        && matches!(other.declaration.mode, ImportMode::Qualified(_))
                        && self.imported_namespace(parent, other).is_some()
                })
    }

    fn is_shared_leaf(&self, leaf: Id) -> bool {
        let mut paired = false;
        for (index, ns) in self.namespaces.iter().enumerate() {
            let module = &self.headers[&ns.module];
            if !module.reexports.is_empty() {
                return false;
            }
            if ns.module == leaf {
                if index == 0 || !ns.variables.is_empty() || !module.imports.is_empty() {
                    return false;
                }
            } else if ns.variables.len() != module.variables.len()
                || (index != 0 && !module.variables.is_empty())
            {
                return false;
            }
            for &edge in &module.imports {
                if edge.source == leaf && self.paired_type(index, edge) {
                    paired = true;
                } else if !matches!(edge.declaration.mode, ImportMode::Qualified(_))
                    || self.imported_namespace(index, edge).is_none()
                {
                    return false;
                }
            }
        }
        paired
    }

    fn is_sole_qualified_leaf(&self, index: usize) -> bool {
        let [main, leaf] = self.namespaces.as_slice() else {
            return false;
        };
        let headers = &self.headers[&main.module];
        let [edge] = headers.imports.as_slice() else {
            return false;
        };
        index == 1
            && self.modules.len() == 2
            && edge.source == leaf.module
            && matches!(edge.declaration.mode, ImportMode::Qualified(_))
            && headers.reexports.is_empty()
            && self.headers[&leaf.module].imports.is_empty()
    }

    fn certify_omitted_imports(&self) -> Result<()> {
        let mut pending = Vec::new();
        for (index, namespace) in self.namespaces.iter().enumerate() {
            for &edge in &self.headers[&namespace.module].imports {
                if self.imported_namespace(index, edge).is_none() && !self.paired_type(index, edge)
                {
                    pending.push(edge.source);
                }
            }
        }
        let mut checked = BTreeSet::new();
        while let Some(module) = pending.pop() {
            if !checked.insert(module) {
                continue;
            }
            let headers = &self.headers[&module];
            if !headers.variables.is_empty() {
                return unsupported(format!(
                    "omitted import of stateful module {}",
                    self.modules[&module]["name"]
                ));
            }
            pending.extend(headers.imports.iter().map(|edge| edge.source));
        }
        Ok(())
    }

    fn rewrite(&mut self, index: usize, traversal: Traversal) -> Result<()> {
        let node = &self.nodes[index];
        let canonical = node.declaration.value;
        let binding = node.binding;
        if let DeclarationKind::Def(qualifier @ ("run" | "temporal")) = node.declaration.kind {
            return unsupported(format!("{qualifier} definition {}", node.declaration.name));
        }
        #[cfg(test)]
        self.visits.push(binding);
        let mut body = Body {
            linker: self,
            namespace: binding.namespace,
            traversal,
            locals: Vec::new(),
            next_local: 0,
            dependencies: BTreeSet::new(),
        };
        let expr = body.expression(&canonical["expr"], 0)?;
        if traversal == Traversal::Emit {
            let dependencies = body.dependencies;
            let node = &mut self.nodes[index];
            node.dependencies = dependencies;
            node.rewritten = Some(replace(
                canonical,
                [("name", Value::from(node.name.as_str())), ("expr", expr)],
            ));
        }
        Ok(())
    }

    fn topological_order(&self) -> Result<Vec<usize>> {
        let mut ready = BTreeSet::new();
        let mut remaining = vec![0; self.nodes.len()];
        let mut dependents = vec![Vec::new(); self.nodes.len()];
        let mut definitions = 0;
        for (index, node) in self.nodes.iter().enumerate() {
            if node.declaration.kind == DeclarationKind::Var {
                continue;
            }
            definitions += 1;
            remaining[index] = node.dependencies.len();
            if remaining[index] == 0 {
                ready.insert((node.name.as_str(), index));
            }
            for &dependency in &node.dependencies {
                dependents[dependency].push(index);
            }
        }
        let mut order = Vec::with_capacity(definitions);
        while let Some((_, index)) = ready.pop_first() {
            order.push(index);
            for &dependent in &dependents[index] {
                remaining[dependent] -= 1;
                if remaining[dependent] == 0 {
                    ready.insert((self.nodes[dependent].name.as_str(), dependent));
                }
            }
        }
        if order.len() != definitions {
            return unsupported("recursive definitions");
        }
        Ok(order)
    }
}

fn id(value: &Value) -> Result<Id> {
    value["id"]
        .as_u64()
        .ok_or_else(|| Error("missing or invalid Quint id".into()))
}

fn string<'ir>(value: &'ir Value, field: &str) -> Result<&'ir str> {
    value[field]
        .as_str()
        .ok_or_else(|| Error(format!("missing or invalid Quint {field}")))
}

fn array<'ir>(value: &'ir Value, field: &str) -> Result<&'ir [Value]> {
    value[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Error(format!("missing or invalid Quint {field}")))
}

fn name<'ir>(value: &'ir Value, field: &str) -> Result<&'ir str> {
    checked_name(&value[field])
}

fn checked_name(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|name| {
            name.split("::").all(|segment| {
                let mut bytes = segment.bytes();
                bytes
                    .next()
                    .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                    && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            })
        })
        .ok_or_else(|| Error("missing or invalid Quint identifier".into()))
}

fn qualifier(value: &Value) -> Result<&str> {
    match string(value, "qualifier")? {
        qualifier @ ("pureval" | "puredef" | "val" | "def" | "nondet" | "action" | "run"
        | "temporal") => Ok(qualifier),
        other => Err(Error(format!("invalid Quint qualifier {other}"))),
    }
}

fn reject_unsupported_qualifier(value: &Value) -> Result<&str> {
    match qualifier(value)? {
        qualifier @ ("run" | "temporal") => {
            unsupported(format!("{qualifier} definition {}", value["name"]))
        }
        qualifier => Ok(qualifier),
    }
}

fn replace<const N: usize>(value: &Value, replacements: [(&str, Value); N]) -> Value {
    let mut object: Map<String, Value> = value
        .as_object()
        .expect("validated Quint object")
        .iter()
        .filter(|(key, _)| !replacements.iter().any(|(field, _)| key == field))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    object.extend(replacements.map(|(key, value)| (key.to_owned(), value)));
    Value::Object(object)
}

struct Local<'ir> {
    name: &'ir str,
    rewritten: String,
    id: Id,
    kind: &'static str,
    depth: u64,
    pending: bool,
}

enum Target<'ir> {
    Literal(Literal<'ir>),
    Builtin,
    Local(String),
    Global(usize),
}

struct Body<'link, 'ir> {
    linker: &'link mut Linker<'ir>,
    namespace: usize,
    traversal: Traversal,
    locals: Vec<Local<'ir>>,
    next_local: usize,
    dependencies: BTreeSet<usize>,
}

impl<'ir> Body<'_, 'ir> {
    fn expression(&mut self, value: &'ir Value, depth: u64) -> Result<Value> {
        let occurrence = id(value)?;
        match string(value, "kind")? {
            "name" => self.name_use(value, occurrence, false),
            "app" => self.application(value, occurrence, depth, false),
            "lambda" => self.lambda(value, depth + 1),
            "let" => self.let_expression(value, depth + 1),
            "bool" if value["value"].is_boolean() => Ok(value.clone()),
            "str" if value["value"].is_string() => Ok(value.clone()),
            "int" if is_integer(&value["value"]) => Ok(value.clone()),
            kind @ ("bool" | "str" | "int") => {
                Err(Error(format!("invalid {kind} literal {occurrence}")))
            }
            other => unsupported(format!("expression {other}")),
        }
    }

    fn push_local(
        &mut self,
        value: &'ir Value,
        kind: &'static str,
        depth: u64,
        pending: bool,
    ) -> Result<&str> {
        let name = name(value, "name")?;
        let id = id(value)?;
        let rewritten = format!("q_local{}", self.next_local);
        self.next_local += 1;
        self.locals.push(Local {
            name,
            rewritten,
            id,
            kind,
            depth,
            pending,
        });
        Ok(&self.locals.last().expect("pushed local").rewritten)
    }

    fn lambda(&mut self, value: &'ir Value, depth: u64) -> Result<Value> {
        reject_unsupported_qualifier(value)?;
        let mark = self.locals.len();
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut params = Vec::new();
        for param in array(value, "params")? {
            let name = name(param, "name")?;
            if !ids.insert(id(param)?) || (name != "_" && !names.insert(name)) {
                return Err(Error(format!("duplicate lambda parameter {name}")));
            }
            let rewritten = self.push_local(param, "param", depth, false)?;
            params.push(replace(param, [("name", Value::from(rewritten))]));
        }
        let expr = self.expression(&value["expr"], depth)?;
        self.locals.truncate(mark);
        Ok(replace(
            value,
            [("params", Value::Array(params)), ("expr", expr)],
        ))
    }

    fn let_expression(&mut self, value: &'ir Value, depth: u64) -> Result<Value> {
        let opdef = &value["opdef"];
        if opdef["kind"] != "def" {
            return Err(Error("invalid Quint let definition".into()));
        }
        let qualifier = reject_unsupported_qualifier(opdef)?;
        let mark = self.locals.len();
        self.push_local(opdef, "def", depth + 1, true)?;
        let rhs = &opdef["expr"];
        let rhs = if qualifier == "nondet" {
            if rhs["kind"] != "app" || rhs["opcode"] != "oneOf" {
                return unsupported("nondet without oneOf");
            }
            self.application(rhs, id(rhs)?, depth + 1, true)?
        } else {
            self.expression(rhs, depth + 1)?
        };
        let local = &mut self.locals[mark];
        local.pending = false;
        let opdef = replace(
            opdef,
            [
                ("name", Value::from(local.rewritten.as_str())),
                ("expr", rhs),
            ],
        );
        let expr = self.expression(&value["expr"], depth)?;
        self.locals.truncate(mark);
        Ok(replace(value, [("opdef", opdef), ("expr", expr)]))
    }

    fn target(&mut self, occurrence: Id, spelling: &str, builtin: bool) -> Result<Target<'ir>> {
        let malformed = || {
            Error(format!(
                "inconsistent Quint binding for {spelling} at {occurrence}"
            ))
        };
        let local = self
            .locals
            .iter()
            .rev()
            .find(|local| local.name != "_" && local.name == spelling);
        let Some(row) = self.linker.table.get(&occurrence.to_string()) else {
            return if builtin && local.is_none() {
                Ok(Target::Builtin)
            } else {
                Err(Error(format!(
                    "missing Quint binding for {spelling} at {occurrence}"
                )))
            };
        };
        if builtin {
            return Err(malformed());
        }
        let target_id = id(row)?;
        let raw_name = name(row, "name")?;
        let kind = string(row, "kind")?;
        let depth = row["depth"].as_u64().ok_or_else(malformed)?;
        let import_metadata = row.get("importedFrom");
        let namespaces = row.get("namespaces");
        if row
            .get("hidden")
            .is_some_and(|hidden| hidden.as_bool() != Some(import_metadata.is_some()))
        {
            return Err(malformed());
        }
        let unqualified = import_metadata.is_none()
            && namespaces.is_none_or(|namespaces| namespaces.as_array().is_some_and(Vec::is_empty));
        if let Some(local) = local {
            if !unqualified
                || target_id != local.id
                || raw_name != local.name
                || kind != local.kind
                || depth != local.depth
            {
                return Err(malformed());
            }
            if local.pending {
                return unsupported(format!("recursive local definition {spelling}"));
            }
            return Ok(Target::Local(local.rewritten.clone()));
        }
        if depth != 0 || !matches!(kind, "def" | "var" | "const") {
            return Err(malformed());
        }
        let origin = self.linker.namespaces[self.namespace].module;
        if import_metadata.is_some_and(|h| h["kind"] == "instance")
            && self
                .linker
                .instance
                .as_ref()
                .is_none_or(|i| i.owner != origin)
        {
            return Err(Error(format!(
                "inconsistent instance binding for {spelling}"
            )));
        }
        let visible = self
            .linker
            .visible(self.namespace, spelling)
            .filter(|visible| visible.id == target_id)
            .ok_or_else(malformed)?;
        let namespace = match (visible.import, import_metadata) {
            (Some(edge), _) if matches!(edge.declaration.mode, ImportMode::Instance(_)) => {
                let instance = self.linker.instance.as_ref().ok_or_else(malformed)?;
                if id(instance.declaration)? != edge.id || instance.prototype != edge.source {
                    return Err(malformed());
                }
                let target = instance.imported_target(origin, row, spelling)?;
                let namespace = self.linker.follow(self.namespace, edge, self.traversal)?;
                match target {
                    InstanceTarget::Literal(literal) => return Ok(Target::Literal(literal)),
                    InstanceTarget::Declaration(id) if id == target_id => namespace,
                    _ => return Err(malformed()),
                }
            }
            (None, None) if kind == "const" => {
                let instance = self.linker.instance.as_ref().ok_or_else(malformed)?;
                return Ok(Target::Literal(
                    instance.prototype_literal(origin, row, spelling)?,
                ));
            }
            (Some(edge), Some(metadata)) => {
                let header_id = id(metadata)?;
                let origin = self.linker.namespaces[self.namespace].module;
                let linked = match metadata["kind"].as_str() {
                    Some("export") => self.linker.headers[&origin]
                        .reexports
                        .get(&header_id)
                        .is_some_and(|&(source, header)| source == edge.id && header == metadata),
                    Some("import") => {
                        header_id == edge.id
                            && Import::read(metadata).ok() == Some(edge.declaration)
                    }
                    _ => false,
                };
                if !linked || !import_namespaces_match(edge.declaration.mode, raw_name, namespaces)
                {
                    return Err(malformed());
                }
                self.linker.follow(self.namespace, edge, self.traversal)?
            }
            (None, None) if unqualified && raw_name == spelling => self.namespace,
            _ => return Err(malformed()),
        };
        let module = self.linker.namespaces[namespace].module;
        let declaration = self.linker.headers[&module]
            .by_id
            .get(&target_id)
            .ok_or_else(malformed)?;
        if declaration.name != raw_name || declaration.kind.as_str() != kind {
            return Err(malformed());
        }
        let index = self.linker.schedule(
            Binding {
                namespace,
                id: target_id,
            },
            self.traversal,
        )?;
        if kind == "def" {
            self.dependencies.insert(index);
        }
        Ok(Target::Global(index))
    }

    fn name_use(&mut self, value: &Value, occurrence: Id, assignment: bool) -> Result<Value> {
        let spelling = name(value, "name")?;
        let target = self.target(occurrence, spelling, builtin_constant(spelling))?;
        if assignment
            && !matches!(target, Target::Global(index) if self.linker.nodes[index].declaration.kind == DeclarationKind::Var)
        {
            return unsupported(format!("assign target {spelling} is not a variable"));
        }
        match target {
            Target::Literal(literal) => Ok(literal.expression(occurrence)),
            _ => Ok(replace(
                value,
                [("name", self.rewritten_target(target, spelling)?)],
            )),
        }
    }

    fn rewritten_target(&self, target: Target<'ir>, spelling: &str) -> Result<Value> {
        Ok(match target {
            Target::Literal(_) => {
                return unsupported(format!(
                    "instance constant {spelling} applied as an operator"
                ));
            }
            Target::Builtin => Value::from(spelling),
            Target::Local(name) => Value::from(name),
            Target::Global(index) => Value::from(self.linker.nodes[index].name.as_str()),
        })
    }

    fn application(
        &mut self,
        value: &'ir Value,
        occurrence: Id,
        depth: u64,
        nondet: bool,
    ) -> Result<Value> {
        let opcode = name(value, "opcode")?;
        let arguments = array(value, "args")?;
        let arity = builtin_arity(opcode);
        let target = self.target(occurrence, opcode, arity.is_some())?;
        if let Some(arity) = arity {
            arity.validate(opcode, arguments)?;
        }
        if opcode == "oneOf" && !nondet {
            return unsupported("oneOf outside a nondet let");
        }
        let mut rewritten = Vec::with_capacity(arguments.len());
        for (position, argument) in arguments.iter().enumerate() {
            if opcode == "assign" && position == 0 {
                if argument["kind"] != "name" {
                    return unsupported("assign target is not a variable name");
                }
                rewritten.push(self.name_use(argument, id(argument)?, true)?);
            } else {
                rewritten.push(self.expression(argument, depth)?);
            }
        }
        Ok(replace(
            value,
            [
                ("opcode", self.rewritten_target(target, opcode)?),
                ("args", Value::Array(rewritten)),
            ],
        ))
    }
}

fn import_namespaces_match(mode: ImportMode<'_>, name: &str, namespaces: Option<&Value>) -> bool {
    let recorded = namespaces.and_then(Value::as_array).map(Vec::as_slice);
    match mode {
        ImportMode::Instance(_) => false,
        ImportMode::Named(selected) => {
            selected == name && (namespaces.is_none() || recorded == Some(&[]))
        }
        ImportMode::Wildcard => namespaces.is_none() || recorded == Some(&[]),
        ImportMode::Qualified(alias) => {
            matches!(recorded, Some([namespace]) if namespace.as_str() == Some(alias))
                || (namespaces.is_none()
                    && name
                        .strip_prefix(alias)
                        .is_some_and(|rest| rest.starts_with("::")))
        }
    }
}

fn is_integer(value: &Value) -> bool {
    if value.is_i64() || value.is_u64() {
        return true;
    }
    value.as_str().is_some_and(|value| {
        let digits = value.strip_prefix('-').unwrap_or(value);
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn builtin_constant(name: &str) -> bool {
    matches!(name, "Bool" | "Int" | "Nat")
}

enum Arity {
    Any,
    Exact(usize),
    Product,
    Record,
    Variants,
}

impl Arity {
    fn validate(self, opcode: &str, args: &[Value]) -> Result<()> {
        let valid = match self {
            Self::Any => true,
            Self::Exact(count) => args.len() == count,
            Self::Product if args.len() < 2 => {
                return unsupported("tuples requires at least two factors");
            }
            Self::Product => true,
            Self::Record => {
                args.len().is_multiple_of(2)
                    && args.iter().step_by(2).all(|arg| arg["kind"] == "str")
            }
            Self::Variants => {
                args.len() >= 3
                    && !args.len().is_multiple_of(2)
                    && args[1..].iter().step_by(2).all(|arg| arg["kind"] == "str")
            }
        };
        let label = match opcode {
            "variant" => Some(0),
            "field" | "with" => Some(1),
            _ => None,
        };
        if !valid || label.is_some_and(|index| args[index]["kind"] != "str") {
            return Err(Error(format!("malformed arguments to {opcode}")));
        }
        Ok(())
    }
}

fn builtin_arity(opcode: &str) -> Option<Arity> {
    use Arity::*;
    Some(match opcode {
        "and" | "or" | "actionAll" | "actionAny" | "Set" | "Map" | "List" | "Tup" => Any,
        "tuples" => Product,
        "not" | "iuminus" | "size" | "powerset" | "flatten" | "length" | "head" | "tail"
        | "keys" | "indices" | "oneOf" => Exact(1),
        "implies" | "iff" | "eq" | "neq" | "iadd" | "isub" | "imul" | "idiv" | "imod" | "ipow"
        | "ilt" | "ilte" | "igt" | "igte" | "assign" | "contains" | "in" | "union"
        | "intersect" | "exclude" | "subseteq" | "to" | "map" | "filter" | "select" | "exists"
        | "forall" | "nth" | "item" | "append" | "concat" | "field" | "get" | "mapBy" | "range"
        | "variant" => Exact(2),
        "ite" | "fold" | "foldl" | "with" | "set" | "put" | "slice" | "replaceAt" => Exact(3),
        "Rec" => Record,
        "matchVariant" => Variants,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition(id: Id, name: &str, expr: Value) -> Value {
        json!({"id": id, "kind": "def", "name": name, "qualifier": "val", "expr": expr})
    }

    fn reference(id: Id, name: &str) -> Value {
        json!({"id": id, "kind": "name", "name": name})
    }

    fn row(id: Id, name: &str, kind: &str, depth: u64) -> Value {
        json!({"id": id, "kind": kind, "name": name, "depth": depth})
    }

    fn bundle(declarations: Vec<Value>, table: Map<String, Value>) -> Value {
        json!({"main": "Entry", "errors": [], "modules": [{"id": 1, "name": "Entry", "declarations": declarations}], "table": table})
    }

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/entry.json")).unwrap()
    }

    fn safe() -> Options {
        Options {
            invariants: vec!["safe".into()],
            ..Options::default()
        }
    }

    fn refusal(bundle: &Value, options: &Options) -> String {
        link(bundle, options)
            .err()
            .expect("bundle must be refused")
            .0
    }

    #[test]
    fn shared_diamonds_rewrite_each_body_once_in_all_graph_sizes() {
        for layers in [1, 8, 64] {
            let mut table = Map::new();
            let mut occurrence = 1000;
            let mut use_def = |id: Id, name: &str| {
                occurrence += 1;
                let mut binding = row(id, name, "def", 0);
                binding["expr"] = json!({"kind": "invalid table copy"});
                table.insert(occurrence.to_string(), binding);
                reference(occurrence, name)
            };
            let mut declarations = vec![definition(
                10,
                "base",
                json!({"id": 2, "kind": "bool", "value": true}),
            )];
            let mut expected = vec!["base".to_owned()];
            let mut previous = (10, "base".to_owned());
            for layer in 0..layers {
                let left = format!("left{layer}");
                let right = format!("right{layer}");
                let join = format!("join{layer}");
                let first = 11 + 3 * layer;
                declarations.push(definition(first, &left, use_def(previous.0, &previous.1)));
                declarations.push(definition(
                    first + 1,
                    &right,
                    use_def(previous.0, &previous.1),
                ));
                declarations.push(definition(first + 2, &join, json!({
                    "id": first + 500, "kind": "app", "opcode": "and",
                    "args": [use_def(first, &left), use_def(first + 1, &right), use_def(first, &left)]
                })));
                expected.extend([left, right, join.clone()]);
                previous = (first + 2, join);
            }
            let options = Options {
                init: previous.1.clone(),
                step: previous.1,
                invariants: Vec::new(),
            };
            let ir = bundle(declarations, table);
            let (mut linker, main) = Linker::new(&ir).unwrap();
            let linked = linker.run(main, &options).unwrap();
            assert_eq!(linked.order, expected);
            assert_eq!(
                link(&ir, &options).unwrap().declarations,
                linked.declarations
            );
            let visited: BTreeSet<_> = linker.visits.iter().copied().collect();
            assert_eq!(linker.visits.len(), (1 + 3 * layers) as usize);
            assert_eq!(
                visited,
                (10..=10 + 3 * layers)
                    .map(|id| Binding { namespace: 0, id })
                    .collect()
            );
        }
    }

    #[test]
    fn recursive_definitions_and_growing_import_paths_are_refused() {
        for (name, id) in [("init", 10), ("step", 11)] {
            let ir = bundle(
                vec![
                    definition(10, "init", reference(100, name)),
                    definition(11, "step", reference(101, "init")),
                ],
                [
                    ("100".into(), row(id, name, "def", 0)),
                    ("101".into(), row(10, "init", "def", 0)),
                ]
                .into_iter()
                .collect(),
            );
            assert!(refusal(&ir, &Options::default()).contains("recursive definitions"));
        }

        let to_child =
            json!({"id": 2, "kind": "import", "protoName": "Child", "qualifiedName": "C"});
        let to_entry =
            json!({"id": 4, "kind": "import", "protoName": "Entry", "qualifiedName": "Again"});
        let mut ir = bundle(
            vec![
                to_child.clone(),
                definition(10, "init", reference(100, "C::member")),
                definition(
                    11,
                    "step",
                    json!({"id": 101, "kind": "bool", "value": true}),
                ),
            ],
            Map::new(),
        );
        ir["modules"].as_array_mut().unwrap().push(json!({"id": 3, "name": "Child", "declarations": [to_entry, definition(20, "member", reference(200, "Again::init"))]}));
        ir["table"]["100"] = json!({"id": 20, "name": "member", "kind": "def", "depth": 0, "importedFrom": to_child, "namespaces": ["C"]});
        ir["table"]["200"] = json!({"id": 10, "name": "init", "kind": "def", "depth": 0, "importedFrom": to_entry, "namespaces": ["Again"]});
        assert!(refusal(&ir, &Options::default()).contains("recursive import"));
    }

    #[test]
    fn main_and_nested_namespaces_stay_separate_and_binders_cannot_capture_them() {
        let mut ir = fixture();
        ir["modules"][0]["declarations"][1]["expr"]["params"][0]["name"] = json!("M::L::unit");
        ir["modules"][0]["declarations"][1]["expr"]["expr"]["args"][0]["name"] =
            json!("M::L::unit");
        ir["table"]["6"]["name"] = json!("M::L::unit");
        let options = Options {
            invariants: vec!["safe".into(), "unit".into()],
            ..Options::default()
        };
        let (mut linker, main) = Linker::new(&ir).unwrap();
        let linked = linker.run(main, &options).unwrap();
        let declaration = linked
            .declarations
            .iter()
            .find(|decl| decl["name"] == "M::L::add")
            .unwrap();
        let lambda = &declaration["expr"];
        assert_eq!(
            lambda["params"][0]["name"],
            lambda["expr"]["args"][0]["name"]
        );
        assert_ne!(lambda["params"][0]["name"], "M::L::unit");
        assert_eq!(lambda["expr"]["args"][1]["name"], "M::L::unit");
        let count = |id| {
            linker
                .visits
                .iter()
                .filter(|binding| binding.id == id)
                .count()
        };
        assert_eq!(count(2), 2);
        assert_eq!(count(10), 2);
        assert_eq!(count(27), 1);
        assert!(linked.order.contains(&"Other::unit".into()));
        assert!(!linked.order.contains(&"ignored".into()));
        assert_eq!(linked.options.invariants, options.invariants);
    }

    #[test]
    fn local_let_identity_respects_shadowing_and_refuses_recursion_or_escape() {
        let mut ir = bundle(
            vec![
                definition(
                    10,
                    "init",
                    json!({"id": 100, "kind": "let",
                        "opdef": definition(20, "value", json!({"id": 102, "kind": "lambda", "qualifier": "def",
                            "params": [{"id": 23, "name": "value"}], "expr": reference(101, "value")})),
                        "expr": {"id": 103, "kind": "app", "opcode": "value", "args": [{"id": 104, "kind": "int", "value": 1}]}
                    }),
                ),
                definition(
                    11,
                    "step",
                    json!({"id": 105, "kind": "bool", "value": true}),
                ),
                definition(
                    12,
                    "value",
                    json!({"id": 106, "kind": "str", "value": "global"}),
                ),
            ],
            [
                ("101".into(), row(23, "value", "param", 3)),
                ("103".into(), row(20, "value", "def", 2)),
            ]
            .into_iter()
            .collect(),
        );
        let options = Options::default();
        let linked = link(&ir, &options).unwrap();
        let expr = &linked.declarations[0]["expr"];
        assert_eq!(expr["opdef"]["name"], expr["expr"]["opcode"]);
        assert_ne!(
            expr["opdef"]["name"],
            expr["opdef"]["expr"]["params"][0]["name"]
        );
        ir["modules"][0]["declarations"][1]["expr"] = reference(105, "value");
        ir["table"]["105"] = row(20, "value", "def", 2);
        assert!(refusal(&ir, &options).contains("inconsistent Quint binding for value at 105"));
        ir["modules"][0]["declarations"][1]["expr"] =
            json!({"id": 105, "kind": "bool", "value": true});
        ir["table"]["103"] = row(12, "value", "def", 0);
        assert!(refusal(&ir, &options).contains("inconsistent Quint binding for value at 103"));
        ir["table"]["103"] = row(20, "value", "def", 2);
        ir["modules"][0]["declarations"][0]["expr"]["opdef"]["expr"] = reference(101, "value");
        ir["table"]["101"] = row(20, "value", "def", 2);
        assert!(refusal(&ir, &options).contains("recursive local definition value"));
    }

    #[test]
    fn default_source_imports_and_generated_entry_aliases_rewrite_exactly() {
        let mut ir = fixture();
        let middle = &mut ir["modules"][2]["declarations"];
        let import = json!({"id": 12, "kind": "import", "protoName": "Leaf", "fromSource": "leaf"});
        middle[0] = import.clone();
        middle[1]["expr"]["opcode"] = json!("Leaf::add");
        ir["table"]["14"]["importedFrom"] = import;
        ir["table"]["14"]["namespaces"] = json!(["Leaf"]);
        ir["modules"][3]["declarations"]
            .as_array_mut()
            .unwrap()
            .push(definition(999, "qentry0", Value::Null));

        let options = Options {
            init: "q::init".into(),
            step: "q::step".into(),
            invariants: vec!["q::inv".into()],
        };
        let linked = link(&ir, &options).unwrap();
        assert!(linked.order.contains(&"M::Leaf::add".into()));
        assert!(
            !linked
                .order
                .iter()
                .any(|name| name == "q::init" || name == "qentry0")
        );
        for (alias, target) in [
            (&linked.options.init, "init"),
            (&linked.options.step, "step"),
            (&linked.options.invariants[0], "safe"),
        ] {
            let position = |name: &str| linked.order.iter().position(|item| item == name).unwrap();
            assert!(position(target) < position(alias));
        }
        ir["table"]["14"]["importedFrom"]["fromSource"] = json!("other");
        assert!(refusal(&ir, &options).contains("inconsistent Quint binding for Leaf::add"));
    }

    #[test]
    fn reached_variable_sets_must_be_complete_in_each_namespace() {
        let mut ir: Value =
            serde_json::from_str(include_str!("../tests/fixtures/stateful.json")).unwrap();
        let modules = ir["modules"].as_array_mut().unwrap();
        let declaration = json!({"id": 400, "kind": "var", "name": "z", "typeAnnotation": {"kind": "int", "id": 401}});
        modules[1]["declarations"]
            .as_array_mut()
            .unwrap()
            .insert(0, declaration.clone());
        let linked = link(&ir, &safe()).unwrap();
        let variable_names = |linked: Linked| {
            linked
                .declarations
                .into_iter()
                .filter(|decl| decl["kind"] == "var")
                .map(|decl| decl["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(variable_names(linked), ["z", "y", "Left::x"]);
        let mut imported_var = declaration;
        imported_var["id"] = json!(402);
        ir["modules"][0]["declarations"]
            .as_array_mut()
            .unwrap()
            .insert(0, imported_var);
        assert!(refusal(&ir, &safe()).contains("namespace Left refers to 1 of 2"));
        let extra =
            json!({"id": 403, "kind": "import", "protoName": "Slot", "qualifiedName": "Right"});
        let right = json!({"id": 404, "kind": "app", "opcode": "and", "args": [reference(405, "Right::one"), reference(406, "Left::one"), reference(407, "Left::z")]});
        let main = ir["modules"][1]["declarations"].as_array_mut().unwrap();
        main.push(extra.clone());
        main.iter_mut().find(|def| def["name"] == "safe").unwrap()["expr"] = right;
        let left = main
            .iter()
            .find(|decl| decl["kind"] == "import")
            .unwrap()
            .clone();
        let one_id = ir["modules"][0]["declarations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|decl| decl["name"] == "one")
            .unwrap()["id"]
            .clone();
        ir["table"]["405"] = json!({"id": one_id, "name": "one", "kind": "def", "depth": 0, "importedFrom": extra, "namespaces": ["Right"]});
        ir["table"]["406"] = json!({"id": one_id, "name": "one", "kind": "def", "depth": 0, "importedFrom": left, "namespaces": ["Left"]});
        ir["table"]["407"] = json!({"id": 402, "name": "z", "kind": "var", "depth": 0, "importedFrom": left, "namespaces": ["Left"]});
        assert!(refusal(&ir, &safe()).contains("namespace Right refers to 1 of 2"));
        ir["modules"][1]["declarations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|def| def["name"] == "safe")
            .unwrap()["expr"]["args"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        assert!(refusal(&ir, &safe()).contains("omitted import of stateful module"));
    }

    #[test]
    fn missing_malformed_or_misbound_reached_input_fails_closed() {
        let original = fixture();
        for field in ["errors", "main", "modules", "table"] {
            let mut ir = original.clone();
            ir.as_object_mut().unwrap().remove(field);
            assert!(link(&ir, &safe()).is_err(), "missing {field}");
        }
        for (pointer, change) in [
            ("/errors", json!([{"message": "diagnostic"}])),
            ("/modules/3/declarations/4/expr/args", Value::Null),
            ("/modules/0/declarations/1/expr/params", json!({})),
            (
                "/modules/0/declarations/0/expr",
                json!({"id": 1, "kind": "bool"}),
            ),
            ("/modules/0/declarations/0/expr/value", json!(1.5)),
            (
                "/modules/3/declarations/4/expr/args/0",
                json!({"id": 42, "kind": "str", "name": "x", "value": "x"}),
            ),
            ("/table/42", row(27, "unit", "def", 0)),
            ("/table/36/id", json!(27)),
            ("/table/36/kind", json!("var")),
            ("/table/36/depth", json!(1)),
            ("/table/36/namespaces", json!(["Other", "Leaf"])),
            ("/table/36/importedFrom/qualifiedName", json!("M")),
            ("/table/35", row(27, "unit", "def", 0)),
        ] {
            let mut ir = original.clone();
            *ir.pointer_mut(pointer).unwrap() = change;
            assert!(link(&ir, &safe()).is_err(), "malformed {pointer}");
        }
        let mut ir = original.clone();
        ir["modules"][2]["declarations"][1]["expr"]["opcode"] = json!("unit");
        ir["table"].as_object_mut().unwrap().remove("14");
        let options = Options {
            invariants: vec!["safe".into(), "unit".into()],
            ..Options::default()
        };
        assert!(refusal(&ir, &options).contains("missing Quint binding for unit at 14"));
        let mut ir = original.clone();
        ir["modules"][3]["declarations"][4]["expr"]["args"][0] = reference(42, "unit");
        ir["table"]["42"] = row(27, "unit", "def", 0);
        assert!(refusal(&ir, &safe()).contains("assign target unit is not a variable"));
        let missing = Options {
            init: "Entry::init".into(),
            ..safe()
        };
        assert!(refusal(&original, &missing).contains("not found in the main module"));
    }

    #[test]
    fn unused_modules_stay_uninspected_but_reached_module_wide_constructs_fail() {
        let mut ir = fixture();
        ir["modules"][1]["declarations"] = Value::Null;
        let unused = json!({"id": 901, "kind": "import", "protoName": "Outside"});
        ir["modules"][3]["declarations"]
            .as_array_mut()
            .unwrap()
            .push(unused);
        assert!(link(&ir, &safe()).is_err());
        ir["modules"][3]["declarations"]
            .as_array_mut()
            .unwrap()
            .pop();
        for kind in ["assume", "const", "instance", "export"] {
            ir["modules"][2]["declarations"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": 902, "kind": kind}));
            assert!(refusal(&ir, &safe()).contains(kind));
            ir["modules"][2]["declarations"]
                .as_array_mut()
                .unwrap()
                .pop();
        }
    }

    #[test]
    fn lowered_names_cannot_collide_with_each_other_or_emitter_names() {
        let mut ir = fixture();
        ir["modules"][3]["declarations"]
            .as_array_mut()
            .unwrap()
            .push(definition(
                903,
                "Other_add",
                json!({"id": 904, "kind": "bool", "value": true}),
            ));
        let options = Options {
            invariants: vec!["Other_add".into()],
            ..Options::default()
        };
        assert!(refusal(&ir, &options).contains("collide as Other_add"));

        ir["modules"][3]["declarations"][3]["qualifiedName"] = json!("q");
        ir["modules"][3]["declarations"][8]["expr"]["expr"]["args"][0]["opcode"] = json!("q::add");
        ir["table"]["36"]["importedFrom"]["qualifiedName"] = json!("q");
        ir["table"]["36"]["namespaces"] = json!(["q"]);
        assert!(refusal(&ir, &options).contains("q::add uses a reserved name"));
    }

    #[test]
    fn imports_using_the_same_alias_keep_their_declared_origins() {
        let first = json!({"id": 7, "kind": "import", "protoName": "One", "qualifiedName": "Both"});
        let second =
            json!({"id": 8, "kind": "import", "protoName": "Two", "qualifiedName": "Both"});
        let mut ir = bundle(
            vec![
                first.clone(),
                second.clone(),
                definition(10, "init", reference(9, "Both::first")),
                definition(12, "step", reference(11, "Both::second")),
            ],
            Map::new(),
        );
        ir["modules"].as_array_mut().unwrap().extend([
            json!({"id": 3, "name": "One", "declarations": [definition(2, "first", json!({"id": 100, "kind": "int", "value": 1}))]}),
            json!({"id": 6, "name": "Two", "declarations": [definition(5, "second", json!({"id": 101, "kind": "int", "value": 2}))]}),
        ]);
        ir["table"]["9"] = json!({"id": 2, "name": "first", "kind": "def", "depth": 0, "importedFrom": first, "namespaces": ["Both"]});
        ir["table"]["11"] = json!({"id": 5, "name": "second", "kind": "def", "depth": 0, "importedFrom": second, "namespaces": ["Both"]});
        let linked = link(&ir, &Options::default()).unwrap();
        assert_eq!(
            linked.order,
            ["Both::first", "Both::second", "init", "step"]
        );
        ir["table"]["9"]["importedFrom"] = second;
        assert!(
            refusal(&ir, &Options::default())
                .contains("inconsistent Quint binding for Both::first")
        );
    }

    #[test]
    fn builtin_constants_and_nondeterministic_let_have_no_lookup_rows() {
        let mut ir = bundle(
            vec![
                definition(
                    10,
                    "init",
                    json!({"id": 100, "kind": "let",
                        "opdef": {"id": 20, "kind": "def", "name": "x", "qualifier": "nondet", "expr": {
                            "id": 101, "kind": "app", "opcode": "oneOf", "args": [reference(102, "Bool")]
                        }}, "expr": reference(103, "x")
                    }),
                ),
                definition(
                    11,
                    "step",
                    json!({"id": 104, "kind": "bool", "value": true}),
                ),
            ],
            [("103".into(), row(20, "x", "def", 2))]
                .into_iter()
                .collect(),
        );
        let linked = link(&ir, &Options::default()).unwrap();
        let expr = &linked.declarations[0]["expr"];
        assert_eq!(expr["opdef"]["expr"]["args"][0]["name"], "Bool");
        assert_eq!(expr["opdef"]["name"], expr["expr"]["name"]);
        ir["modules"][0]["declarations"][0]["expr"]["opdef"]["expr"]["args"] = json!([]);
        assert!(refusal(&ir, &Options::default()).contains("malformed arguments to oneOf"));
    }
}
