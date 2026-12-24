use crate::library;
use crate::syntax::{
    Binary, Declaration, Expr, Field, MAX_HEIGHT, Module, Mult, Parent, Predicate, Quantifier,
    RawCommand, RawScope, Signature, Unary, too_high, uses_temporal,
};
use crate::{DeclarationCounts, Error, ErrorKind, Kind, Limits};
use std::collections::{BTreeMap, BTreeSet};

struct Parser {
    tokens: Vec<String>,
    position: usize,
    depth: usize,
    /// Set when a parameter list just read had a `set`, `lone` or `some`
    /// parameter.
    higher_order: bool,
    limits: Limits,
    /// Nodes `let` substitution has walked and copied so far.
    substituted: usize,
}

/// Parses a model whose `open`s name modules supplied by the host (by path)
/// or built in (`util/boolean`). Each opened module is merged once; its
/// commands are dropped and its declarations remember the module.
pub(crate) fn parse_with_modules(
    source: &str,
    modules: &BTreeMap<String, String>,
) -> Result<Module, Error> {
    parse_within(source, modules, Limits::ANALYSIS)
}

/// `parse_with_modules` under the given bounds on declarations.
pub(crate) fn parse_within(
    source: &str,
    modules: &BTreeMap<String, String>,
    limits: Limits,
) -> Result<Module, Error> {
    let mut loader = Loader {
        limits,
        modules,
        loaded: BTreeMap::new(),
        instances: BTreeMap::new(),
        enum_orderings: BTreeSet::new(),
        synthesized: 0,
        companions: BTreeMap::new(),
        overloads: Vec::new(),
        merged: Module::default(),
    };
    loader.load(None, source, &[], None)?;
    let companions = loader.companions;
    let overloads = loader.overloads;
    let mut module = loader.merged;
    module.enum_orderings = loader.enum_orderings;
    if limits.commands_required && module.commands.is_empty() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "at least one run/check is required",
        ));
    }
    crate::ranges::resolve_ranges(&mut module)?;
    // A signature fact, field declarations included, holds in every state
    // for the members of that state: Alloy's TranslateAlloyToKodkod wraps a
    // temporal one as `always (all this: S | ...)`.
    let varying = module.fields.iter().any(|field| field.var)
        || module.signatures.iter().any(|signature| signature.var);
    for (signature, body) in std::mem::take(&mut module.signature_facts) {
        if let Some(order) = total_order(&module, &signature, &body, limits) {
            module.total_orders.push(order);
        }
        let fact = signature_fact(&module, &signature, body);
        module.facts.push(if varying || uses_temporal(&fact) {
            Expr::Unary(Unary::Always, Box::new(fact))
        } else {
            fact
        });
    }
    resolve_calls(&mut module)?;
    unite(&mut module, &companions, &overloads)?;
    check_expanded_heights(&module)?;
    crate::ranges::expand_arrows(&mut module)?;
    crate::skolem::skolemize(&mut module);
    Ok(module)
}

struct Loader<'a> {
    limits: Limits,
    modules: &'a BTreeMap<String, String>,
    /// Modules without parameters already merged, by path, with the
    /// instances reachable through their opens.
    loaded: BTreeMap<String, Reachable>,
    /// Instances of parameterized modules: (path, arguments) to the prefix
    /// of their names and the instances reachable through them, themselves
    /// included.
    instances: BTreeMap<(String, Vec<String>), (String, Reachable)>,
    /// The instances that order an enum (`enum_ordering`).
    enum_orderings: BTreeSet<String>,
    /// Preds and funs of those instances, which the declaration limit does
    /// not count: at most 31 enums fit in 62 signatures.
    synthesized: usize,
    /// A relation of a module beside an enum's of the same name and arity,
    /// to the enum's (`unite`).
    companions: BTreeMap<String, Vec<String>>,
    /// Names several reachable modules declare, or a qualified name of a
    /// relation with companions: the name written and the declarations it
    /// may be. A use is the placeholder `overload` names, resolved once the
    /// scopes of local names are known (`unite`).
    overloads: Vec<(String, Vec<String>)>,
    merged: Module,
}

/// The token standing for `overloads[index]`, a name no source can write.
fn overload(token: &str, index: usize) -> String {
    format!("{token}$overload{index}")
}

/// The names a module declares, and the arity of each of its relations:
/// its fields and its funs of no parameters with a result of two columns or
/// more. A name several modules declare is resolved by `unite`.
#[derive(Clone, Default)]
struct Declared {
    names: BTreeSet<String>,
    relations: BTreeMap<String, usize>,
    /// The module is merged into the shared namespace: its names keep no
    /// prefix.
    shared: bool,
}

/// Instances reachable through a module's opens, at any depth: Alloy
/// resolves an unqualified name in every one of them.
type Reachable = BTreeMap<String, Declared>;
impl Loader<'_> {
    fn source(&self, path: &str) -> Result<String, Error> {
        match self.modules.get(path) {
            Some(text) => Ok(text.clone()),
            None => library::source(path).map(str::to_owned).ok_or_else(|| {
                Error::new(
                    ErrorKind::Unsupported,
                    format!("module {path} is neither supplied nor built in"),
                )
            }),
        }
    }
    /// Loads a module (the root when `path` is `None`) after the modules it
    /// opens and merges its declarations. A parameterized module is loaded
    /// once per list of `arguments`, its parameters replaced by them and its
    /// declarations renamed `prefix/name`. Returns the instances reachable
    /// through it, itself included when it is one.
    fn load(
        &mut self,
        path: Option<&str>,
        source: &str,
        arguments: &[String],
        prefix: Option<&str>,
    ) -> Result<Reachable, Error> {
        let mut tokens = tokenize(source)?;
        expand_total_order(&mut tokens)?;
        let mut parser = Parser {
            tokens,
            position: 0,
            depth: 0,
            higher_order: false,
            limits: self.limits,
            substituted: 0,
        };
        let here = path.unwrap_or("the model").to_owned();
        // A qualifier names a module: `None` for one merged into the shared
        // namespace, `Some(prefix)` for an instance with renamed names.
        let own = prefix.map(str::to_owned);
        let mut qualifiers: BTreeMap<String, Option<String>> =
            BTreeMap::from([("this".to_owned(), own.clone())]);
        let mut parameters: Vec<(String, bool)> = Vec::new();
        if parser.take("module") {
            qualifiers.insert(parser.name()?, own.clone());
            if parser.take("[") {
                loop {
                    let exact = parser.take("exactly");
                    parameters.push((parser.name()?, exact));
                    if !parser.take(",") {
                        break;
                    }
                }
                parser.expect("]")?;
            }
        }
        // The model's own parameters are new top-level signatures (Alloy).
        let own_parameters = path.is_none() && arguments.is_empty();
        let arguments: Vec<String> = if own_parameters {
            parameters.iter().map(|(name, _)| name.clone()).collect()
        } else {
            arguments.to_vec()
        };
        let arguments = arguments.as_slice();
        if parameters.len() != arguments.len() {
            return Err(Error::new(
                if arguments.is_empty() {
                    ErrorKind::Unsupported
                } else {
                    ErrorKind::Type
                },
                format!(
                    "module {here} takes {} signatures, opened with {}",
                    parameters.len(),
                    arguments.len()
                ),
            ));
        }
        let substitution: BTreeMap<String, String> = parameters
            .iter()
            .map(|(name, _)| name.clone())
            .zip(arguments.iter().cloned())
            .collect();
        for ((_, exact), argument) in parameters.iter().zip(arguments) {
            if *exact {
                self.merged.exact_signatures.insert(argument.clone());
            }
        }
        // Names of the instances opened here, for unqualified references.
        let mut visible = Reachable::new();
        while parser.take("open") {
            let opened = parser.name()?;
            let mut opened_arguments = Vec::new();
            if parser.take("[") {
                loop {
                    let argument = parser.name()?;
                    opened_arguments.push(qualify(&argument, &qualifiers, &substitution));
                    if !parser.take(",") {
                        break;
                    }
                }
                parser.expect("]")?;
            }
            let alias = if parser.take("as") {
                Some(parser.name()?)
            } else {
                None
            };
            let qualifier = if opened_arguments.is_empty() {
                let reachable = match self.loaded.get(&opened) {
                    Some(found) => found.clone(),
                    None => {
                        // Claimed before loading, so a cycle stops here.
                        self.loaded.insert(opened.clone(), Reachable::new());
                        let text = self.source(&opened)?;
                        let reachable = self.load(Some(&opened), &text, &[], None)?;
                        self.loaded.insert(opened.clone(), reachable.clone());
                        reachable
                    }
                };
                visible.extend(reachable);
                None
            } else {
                let key = (opened.clone(), opened_arguments.clone());
                let (instance, reachable) = match self.instances.get(&key) {
                    Some(found) => found.clone(),
                    None => {
                        let taken = |candidate: &str| {
                            self.instances.values().any(|(other, _)| other == candidate)
                        };
                        let mut instance = alias.clone().unwrap_or_else(|| opened.clone());
                        if taken(&instance) {
                            instance = format!("{opened}[{}]", opened_arguments.join(","));
                        }
                        let text = self.source(&opened)?;
                        let reachable =
                            self.load(Some(&opened), &text, &opened_arguments, Some(&instance))?;
                        self.instances
                            .insert(key, (instance.clone(), reachable.clone()));
                        (instance, reachable)
                    }
                };
                visible.extend(reachable);
                Some(instance)
            };
            qualifiers.insert(opened.clone(), qualifier.clone());
            if let Some(alias) = alias {
                qualifiers.insert(alias, qualifier);
            }
        }
        // First pass: qualified names and parameters. Parsing it tells the
        // names this module declares.
        let body_start = parser.position;
        if own_parameters {
            for (name, _) in parameters.iter().rev() {
                let declaration = ["sig", name, "{", "}"].map(str::to_owned);
                parser.tokens.splice(body_start..body_start, declaration);
            }
        }
        // What the first pass did to each token: an argument stands for a
        // name of the opening module and is not renamed again; a qualified
        // name selects its declaration alone.
        let mut substituted = Vec::new();
        let mut explicit = Vec::new();
        for token in &mut parser.tokens[body_start..] {
            let qualified = token
                .rsplit_once('/')
                .is_some_and(|(qualifier, _)| qualifiers.contains_key(qualifier));
            let bare = token
                .rsplit_once('/')
                .map_or(token.as_str(), |(_, name)| name);
            substituted.push(substitution.contains_key(bare));
            explicit.push(qualified);
            *token = qualify(token, &qualifiers, &substitution);
        }
        let declared = declared_names(
            &Parser {
                tokens: parser.tokens.clone(),
                position: body_start,
                depth: 0,
                higher_order: false,
                limits: self.limits,
                substituted: 0,
            }
            .module()?,
        );
        let renamed = |token: &str| match prefix {
            Some(prefix) => format!("{prefix}/{token}"),
            None => token.to_owned(),
        };
        // Alloy opens `util/ordering` over each enum, under an alias no model
        // can write; its atoms are ordered as the members are declared.
        for (name, members) in enums(&parser.tokens[body_start..]) {
            let instance = format!("{}$ordering", renamed(&name));
            // An enum declared twice is the type checker's duplicate.
            if self.enum_orderings.contains(&instance) {
                continue;
            }
            let arguments: Vec<String> = std::iter::once(&name)
                .chain(&members)
                .map(|token| renamed(token))
                .collect();
            self.synthesized += ENUM_ORDERING_DECLARATIONS;
            let reachable = self.load(
                Some("util/ordering"),
                &enum_ordering(members.len()),
                &arguments,
                Some(&instance),
            )?;
            self.enum_orderings.insert(instance);
            visible.extend(reachable);
        }
        // A relation here and an enum's of the same name and arity: Alloy
        // picks by type, and their union joins the same (`unite`). The union
        // replaces the uses once the module has parsed, where local names
        // can shadow it.
        for (name, arity) in &declared.relations {
            let enums: Vec<String> = visible
                .iter()
                .filter(|(owner, names)| {
                    self.enum_orderings.contains(*owner) && names.relations.get(name) == Some(arity)
                })
                .map(|(owner, _)| format!("{owner}/{name}"))
                .collect();
            if !enums.is_empty() {
                self.companions.insert(renamed(name), enums);
            }
        }
        // Second pass: an instance renames what it declares; an unqualified
        // name declared by one reachable module (and not here) is that one's,
        // and one several declare is an overload (`unite`).
        let body = parser.tokens.split_off(body_start);
        // One placeholder for each overloaded name here, so that a binder
        // and its uses stay one name.
        let mut placeholders: BTreeMap<(String, Vec<String>), String> = BTreeMap::new();
        let mut placeholder = |name: &str, candidates: Vec<String>| -> String {
            placeholders
                .entry((name.to_owned(), candidates.clone()))
                .or_insert_with(|| {
                    let token = overload(name, self.overloads.len());
                    self.overloads.push((name.to_owned(), candidates));
                    token
                })
                .clone()
        };
        // A command's label names the command, as `run first { ... }` or
        // `first: run { ... }`; `run first for 2` runs the pred `first`.
        let label = |index: usize| {
            let at = |offset: isize| {
                index
                    .checked_add_signed(offset)
                    .and_then(|at| body.get(at))
                    .map(String::as_str)
            };
            let command = |token: Option<&str>| matches!(token, Some("run" | "check"));
            (command(at(-1)) && at(1) == Some("{")) || (at(1) == Some(":") && command(at(2)))
        };
        let labels: Vec<bool> = (0..body.len()).map(label).collect();
        for (index, token) in body.into_iter().enumerate() {
            let resolved =
                if substituted[index] || explicit[index] || labels[index] || token.contains('/') {
                    token
                } else if declared.names.contains(token.as_str()) {
                    renamed(&token)
                } else {
                    let owners: Vec<String> = visible
                        .iter()
                        .filter(|(_, names)| names.names.contains(token.as_str()))
                        .map(|(owner, names)| {
                            if names.shared {
                                token.clone()
                            } else {
                                format!("{owner}/{token}")
                            }
                        })
                        .collect();
                    match owners.as_slice() {
                        [] => token,
                        [owner] => owner.clone(),
                        _ => {
                            let token = placeholder(&token, owners);
                            parser.tokens.push(token);
                            continue;
                        }
                    }
                };
            if explicit[index] && self.companions.contains_key(&resolved) {
                let name = resolved
                    .rsplit_once('/')
                    .map_or(resolved.as_str(), |(_, name)| name);
                let token = placeholder(name, vec![resolved.clone()]);
                parser.tokens.push(token);
            } else {
                parser.tokens.push(resolved);
            }
        }
        let module = parser.module()?;
        let origin = match prefix {
            Some(prefix) if Some(prefix) != path => format!("{here} as {prefix}"),
            _ => here,
        };
        self.merge(path.is_none(), &origin, module)?;
        match (prefix, path) {
            (Some(prefix), _) => {
                visible.insert(prefix.to_owned(), declared);
            }
            // A module opened into the shared namespace declares names
            // beside its opener's instances too.
            (None, Some(path)) => {
                visible.insert(
                    format!("{path} (shared)"),
                    Declared {
                        shared: true,
                        ..declared
                    },
                );
            }
            (None, None) => {}
        }
        Ok(visible)
    }
    fn merge(&mut self, root: bool, here: &str, module: Module) -> Result<(), Error> {
        let claim = |merged: &mut Module, name: &str| -> Result<(), Error> {
            // Duplicates within one module are the type checker's to report.
            if let Some(other) = merged.origins.get(name).filter(|other| *other != here) {
                return Err(Error::new(
                    ErrorKind::Type,
                    format!("{name} is declared in both {other} and {here}"),
                ));
            }
            merged.origins.insert(name.to_owned(), here.to_owned());
            Ok(())
        };
        let merged = &mut self.merged;
        for signature in &module.signatures {
            claim(merged, &signature.name)?;
        }
        for name in module.predicates.keys().chain(module.assertions.keys()) {
            claim(merged, name)?;
        }
        for field in &module.fields {
            claim(merged, &field.name)?;
        }
        merged.signatures.extend(module.signatures);
        merged.fields.extend(module.fields);
        merged.facts.extend(module.facts);
        merged.signature_facts.extend(module.signature_facts);
        merged.predicates.extend(module.predicates);
        merged.assertions.extend(module.assertions);
        merged.other_parents.extend(module.other_parents);
        if root {
            merged.commands = module.commands;
            // Only declarations of opened modules keep an origin.
            merged.origins.retain(|_, origin| origin != "the model");
        }
        DeclarationCounts {
            signatures: merged.signatures.len(),
            fields: merged.fields.len(),
            predicates_and_assertions: merged.predicates.len() + merged.assertions.len()
                - self.synthesized,
            commands: merged.commands.len(),
        }
        .check_within(self.limits)
    }
}

/// `alias/Name`, `path/Name` and `this/Name` name `Name` in a module merged
/// into the shared namespace and `prefix/Name` in an instance; a parameter
/// names its argument.
fn qualify(
    token: &str,
    qualifiers: &BTreeMap<String, Option<String>>,
    substitution: &BTreeMap<String, String>,
) -> String {
    if let Some((qualifier, name)) = token.rsplit_once('/')
        && let Some(prefix) = qualifiers.get(qualifier)
    {
        return match prefix {
            Some(prefix) => format!("{prefix}/{name}"),
            None => substitution
                .get(name)
                .cloned()
                .unwrap_or_else(|| name.to_owned()),
        };
    }
    substitution
        .get(token)
        .cloned()
        .unwrap_or_else(|| token.to_owned())
}

/// The signature, field, pred/fun and assertion names a module declares.
fn declared_names(module: &Module) -> Declared {
    Declared {
        names: module
            .signatures
            .iter()
            .map(|signature| signature.name.clone())
            .chain(module.fields.iter().map(|field| field.name.clone()))
            .chain(module.predicates.keys().cloned())
            .chain(module.assertions.keys().cloned())
            .collect(),
        relations: module
            .fields
            .iter()
            .map(|field| {
                let columns = field
                    .range
                    .as_ref()
                    .map_or(field.columns.len(), |(_, range)| {
                        crate::ranges::declared_columns(range)
                    });
                (field.name.clone(), columns + 1)
            })
            .chain(
                module
                    .predicates
                    .iter()
                    .filter(|(_, predicate)| {
                        predicate.function
                            && predicate.params.is_empty()
                            && predicate.result_columns > 1
                    })
                    .map(|(name, predicate)| (name.clone(), predicate.result_columns)),
            )
            .collect(),
        shared: false,
    }
}

/// Resolves the names whose declaration depends on the scopes of local
/// names. A placeholder of `overloads` bound by a quantifier or a parameter
/// is that variable again; elsewhere it is the one declaration it may be,
/// or the union of several (`united`). Each other use of a relation that
/// has `companions`, outside the scope of a variable of its name, is its
/// union with them.
fn unite(
    module: &mut Module,
    companions: &BTreeMap<String, Vec<String>>,
    overloads: &[(String, Vec<String>)],
) -> Result<(), Error> {
    // Fields of one name in several signatures are told apart by owner;
    // each use picks one by the type it joins (`fields`).
    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for field in &module.fields {
        owners
            .entry(field.name.clone())
            .or_default()
            .push(field.owner.clone());
    }
    owners.retain(|_, owners| {
        owners.len() > 1 && owners.iter().collect::<BTreeSet<_>>().len() == owners.len()
    });
    let mut fields: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for field in &mut module.fields {
        if owners.contains_key(&field.name) {
            let renamed = format!("{}.{}", field.owner, field.name);
            fields
                .entry(std::mem::replace(&mut field.name, renamed.clone()))
                .or_default()
                .push((field.owner.clone(), renamed));
        }
    }
    if companions.is_empty() && overloads.is_empty() && fields.is_empty() {
        return Ok(());
    }
    let placeholders: BTreeMap<String, usize> = overloads
        .iter()
        .enumerate()
        .map(|(index, (name, _))| (overload(name, index), index))
        .collect();
    struct Names<'a> {
        companions: &'a BTreeMap<String, Vec<String>>,
        overloads: &'a [(String, Vec<String>)],
        placeholders: &'a BTreeMap<String, usize>,
        fields: BTreeMap<String, (String, usize)>,
        funs: BTreeMap<String, (Option<String>, usize)>,
        signatures: BTreeMap<String, Option<(Parent, String)>>,
        /// Per pred or fun: the signature each parameter ranges over, when
        /// its domain is one.
        params: BTreeMap<String, Vec<Option<String>>>,
        /// Per fun of a one-column result: the signature it is declared as.
        results: BTreeMap<String, String>,
        /// Per field, and fun of no parameters and several columns: its last
        /// column.
        ranges: BTreeMap<String, String>,
        /// Per name of fields in several signatures: each owner and the
        /// field's name there.
        overloaded: BTreeMap<String, Vec<(String, String)>>,
    }
    /// Where a name is used: a side of a join, a place whose type is a
    /// signature, or neither.
    enum Context {
        Free,
        /// A side of a join; the right side's knows the left's signature,
        /// when it is one.
        Joined(Option<String>),
        Typed(Option<String>),
    }
    /// A local name with the signature its domain is, if it is one.
    type Bound = Vec<(String, Option<String>)>;
    let names = Names {
        companions,
        overloads,
        placeholders: &placeholders,
        fields: module
            .fields
            .iter()
            .map(|field| {
                (
                    field.name.clone(),
                    (field.owner.clone(), field.columns.len() + 1),
                )
            })
            .collect(),
        funs: module
            .predicates
            .iter()
            .filter(|(_, predicate)| predicate.function && predicate.params.is_empty())
            .map(|(name, predicate)| {
                (
                    name.clone(),
                    (predicate.result_domain.clone(), predicate.result_columns),
                )
            })
            .collect(),
        signatures: module
            .signatures
            .iter()
            .map(|signature| (signature.name.clone(), signature.parent.clone()))
            .collect(),
        params: BTreeMap::new(),
        results: module
            .predicates
            .iter()
            .filter(|(_, predicate)| predicate.function && predicate.result_columns == 1)
            .filter_map(|(name, predicate)| Some((name.clone(), predicate.result_domain.clone()?)))
            .collect(),
        ranges: module
            .fields
            .iter()
            .filter_map(|field| Some((field.name.clone(), field.columns.last()?.clone())))
            .chain(
                module
                    .predicates
                    .iter()
                    .filter(|(_, predicate)| {
                        predicate.function
                            && predicate.params.is_empty()
                            && predicate.result_columns > 1
                    })
                    .filter_map(|(name, predicate)| {
                        Some((name.clone(), predicate.result_range.clone()?))
                    }),
            )
            .collect(),
        overloaded: fields,
    };
    let params = module
        .predicates
        .iter()
        .map(|(name, predicate)| {
            let types = predicate
                .params
                .iter()
                .flat_map(|param| {
                    let kind = signature_of(&param.domain, &names, &Vec::new());
                    param.names.iter().map(move |_| kind.clone())
                })
                .collect();
            (name.clone(), types)
        })
        .collect();
    let names = Names { params, ..names };
    /// The signature of a relation's last column: a field or fun, a join
    /// ending in one, or a domain restriction of one.
    fn last_column(relation: &Expr, names: &Names, bound: &Bound) -> Option<String> {
        match relation {
            Expr::Name(field) if !bound.iter().any(|(local, _)| local == field) => {
                names.ranges.get(field).cloned()
            }
            Expr::Binary(Binary::Join, ..) => signature_of(relation, names, bound),
            Expr::Binary(Binary::Domain, _, relation) => last_column(relation, names, bound),
            _ => None,
        }
    }
    /// Whether an expression is a set of atoms: a signature, a local name,
    /// a fun of one column, or a set joined with a relation of two columns.
    fn is_set(expression: &Expr, names: &Names, bound: &Bound) -> bool {
        match expression {
            Expr::Name(name) => {
                names.signatures.contains_key(name) || bound.iter().any(|(local, _)| local == name)
            }
            Expr::Apply(name, _) => names.results.contains_key(name),
            Expr::Binary(Binary::Join, left, right) => {
                // A relation of two columns, or a name several modules
                // declare that is one in each.
                let binary = |name: &str| {
                    names.fields.get(name).is_some_and(|(_, arity)| *arity == 2)
                        || names.funs.get(name).is_some_and(|(_, arity)| *arity == 2)
                };
                is_set(left, names, bound)
                    && matches!(right.as_ref(), Expr::Name(name)
                    if binary(name)
                        || names.placeholders.get(name).is_some_and(|&index| {
                            names.overloads[index].1.iter().all(|candidate| binary(candidate))
                        }))
            }
            _ => false,
        }
    }
    /// The signature of the atoms in an expression's last column, when it
    /// is one: a signature, a local name of one, a field, a join ending in
    /// a field, a fun of one column, or a difference, intersection or union
    /// of these.
    fn signature_of(expression: &Expr, names: &Names, bound: &Bound) -> Option<String> {
        match expression {
            Expr::Name(name) => match bound.iter().rev().find(|(local, _)| local == name) {
                Some((_, kind)) => kind.clone(),
                None if names.signatures.contains_key(name) => Some(name.clone()),
                None => names.ranges.get(name).cloned(),
            },
            Expr::Apply(name, _) => names.results.get(name).cloned(),
            // The last column of a join is its right side's.
            Expr::Binary(Binary::Join, _, right) => last_column(right, names, bound),
            Expr::Binary(Binary::Difference, left, _) => signature_of(left, names, bound),
            // The nearest signature both sides extend.
            Expr::Binary(Binary::Union, left, right) => {
                let right = signature_of(right, names, bound)?;
                let mut current = signature_of(left, names, bound);
                while let Some(name) = current {
                    let mut other = Some(right.clone());
                    while let Some(candidate) = other {
                        if candidate == name {
                            return Some(name);
                        }
                        other = names
                            .signatures
                            .get(&candidate)
                            .cloned()
                            .flatten()
                            .map(|(_, parent)| parent);
                    }
                    current = names
                        .signatures
                        .get(&name)
                        .cloned()
                        .flatten()
                        .map(|(_, parent)| parent);
                }
                None
            }
            Expr::Binary(Binary::Intersection, left, right) => {
                signature_of(left, names, bound).or_else(|| signature_of(right, names, bound))
            }
            _ => None,
        }
    }
    /// A binder's name: a placeholder is the name written again.
    fn bind(name: &mut String, kind: Option<String>, names: &Names, bound: &mut Bound) {
        bound.push((name.clone(), kind));
        if let Some(&index) = names.placeholders.get(name.as_str()) {
            *name = names.overloads[index].0.clone();
        }
    }
    /// `joined` when the expression is a side of a join, or the transpose
    /// or closure of one: only there does the union of several candidates
    /// pick the one Alloy picks by type.
    fn walk(
        expression: &mut Expr,
        names: &Names,
        bound: &mut Bound,
        context: &Context,
    ) -> Result<(), Error> {
        // A name, or a call of a fun of no parameters (`next[x]` once
        // `resolve_calls` made it a join).
        let used = match expression {
            Expr::Name(name) => Some(name.clone()),
            Expr::Apply(name, arguments) if arguments.is_empty() => Some(name.clone()),
            _ => None,
        };
        // `x.f` or `f[x]` of an overloaded pred or fun of one parameter, left
        // a join by `resolve_calls`: the type of `x` picks the one whose
        // parameter shares its atoms, as Alloy does.
        if let Expr::Binary(Binary::Join, argument, callee) = expression
            && let Expr::Name(name) = callee.as_ref()
            && let Some(&index) = names.placeholders.get(name)
            && !bound.iter().any(|(local, _)| local == name)
            && names.overloads[index].1.iter().all(|candidate| {
                names
                    .params
                    .get(candidate)
                    .is_some_and(|params| params.len() == 1)
            })
        {
            walk(argument, names, bound, &Context::Free)?;
            let (written, candidates) = &names.overloads[index];
            let refused = || {
                Error::new(
                    ErrorKind::Unsupported,
                    format!(
                        "{written} is declared by several opened modules; qualify it (Alloy picks by type)"
                    ),
                )
            };
            let kind = signature_of(argument, names, bound).ok_or_else(refused)?;
            let mut picked = candidates.iter().filter(|candidate| {
                names.params[candidate.as_str()][0]
                    .as_ref()
                    .is_some_and(|domain| !disjoint(&names.signatures, domain, &kind))
            });
            let (Some(candidate), None) = (picked.next(), picked.next()) else {
                return Err(refused());
            };
            let argument = std::mem::replace(argument.as_mut(), Expr::Block(Vec::new()));
            *expression = Expr::Apply(candidate.clone(), vec![argument]);
            return Ok(());
        }
        // A field several signatures declare, joined with an expression
        // whose type picks one, as Alloy does: `x.f`, `S <: f`, `x.^f` and
        // `x.*f` by the owner, `x.~f` and `f.y` (`y` a set) by the last
        // column.
        if let Expr::Binary(op @ (Binary::Join | Binary::Domain), left, right) = expression {
            let join = *op == Binary::Join;
            let slot = match right.as_ref() {
                Expr::Name(_) if overloaded_field(right, &names.overloaded, bound).is_some() => {
                    Some((true, false))
                }
                Expr::Unary(Unary::Closure | Unary::Reflexive, inner)
                    if join && overloaded_field(inner, &names.overloaded, bound).is_some() =>
                {
                    Some((true, false))
                }
                Expr::Unary(Unary::Transpose, inner)
                    if join && overloaded_field(inner, &names.overloaded, bound).is_some() =>
                {
                    Some((true, true))
                }
                _ if join
                    && is_set(right, names, bound)
                    && overloaded_field(left, &names.overloaded, bound).is_some() =>
                {
                    Some((false, true))
                }
                _ => None,
            };
            if let Some((on_right, by_last)) = slot {
                let (other, slot) = if on_right {
                    (left, right)
                } else {
                    (right, left)
                };
                walk(other, names, bound, &Context::Free)?;
                let kind = signature_of(other, names, bound);
                let field = match slot.as_mut() {
                    Expr::Unary(_, inner) => inner.as_mut(),
                    field => field,
                };
                let Expr::Name(name) = field else {
                    unreachable!("an overloaded field");
                };
                let mut picked =
                    names.overloaded[name.as_str()]
                        .iter()
                        .filter(|(owner, renamed)| {
                            let column = if by_last {
                                names.ranges.get(renamed)
                            } else {
                                Some(owner)
                            };
                            kind.as_ref().zip(column).is_some_and(|(kind, column)| {
                                !disjoint(&names.signatures, column, kind)
                            })
                        });
                let (Some((_, renamed)), None) = (picked.next(), picked.next()) else {
                    return Err(ambiguous_field(name));
                };
                *field = Expr::Name(renamed.clone());
                return Ok(());
            }
        }
        if let Some(name) = &used
            && names.overloaded.contains_key(name)
            && !bound.iter().any(|(local, _)| local == name)
        {
            return Err(ambiguous_field(name));
        }
        if let Some(name) = used {
            if let Some(&index) = names.placeholders.get(&name) {
                let (written, candidates) = &names.overloads[index];
                *expression = if bound.iter().any(|(local, _)| *local == name) {
                    Expr::Name(written.clone())
                } else {
                    united(names, written, candidates, context)?
                };
            } else if !bound.iter().any(|(local, _)| *local == name)
                && let Some(others) = names.companions.get(&name)
            {
                let candidates: Vec<String> = std::iter::once(name.clone())
                    .chain(others.iter().cloned())
                    .collect();
                *expression = united(names, &name, &candidates, context)?;
            }
            return Ok(());
        }
        match expression {
            Expr::Name(_) | Expr::Number(_) => {}
            Expr::Apply(name, arguments) => {
                let types = names.params.get(name.as_str());
                for (index, argument) in arguments.iter_mut().enumerate() {
                    let kind = types.and_then(|types| types.get(index)).cloned().flatten();
                    walk(argument, names, bound, &Context::Typed(kind))?;
                }
            }
            Expr::Block(arguments) => {
                for argument in arguments {
                    walk(argument, names, bound, &Context::Free)?;
                }
            }
            // `x.*(~next)` joins the order's `next` as `x.next` does: these
            // keep each candidate's atoms apart.
            Expr::Unary(op, child) => {
                let kept = matches!(op, Unary::Transpose | Unary::Closure | Unary::Reflexive);
                // A closure starts from the left as the relation does; a
                // transpose starts from its last column.
                let context = match context {
                    Context::Joined(left) if kept => {
                        Context::Joined(left.clone().filter(|_| !matches!(op, Unary::Transpose)))
                    }
                    _ => Context::Free,
                };
                walk(child, names, bound, &context)?
            }
            Expr::Binary(op, left, right) => {
                // A comparison or set operation other than union has a
                // type where both sides share atoms; a union has any.
                let (for_left, for_right) = match op {
                    Binary::Join => (
                        Context::Joined(None),
                        Context::Joined(signature_of(left, names, bound)),
                    ),
                    Binary::Equal
                    | Binary::NotEqual
                    | Binary::In
                    | Binary::NotIn
                    | Binary::Difference
                    | Binary::Intersection => (
                        Context::Typed(signature_of(right, names, bound)),
                        Context::Typed(signature_of(left, names, bound)),
                    ),
                    _ => (Context::Free, Context::Free),
                };
                walk(left, names, bound, &for_left)?;
                walk(right, names, bound, &for_right)?;
            }
            Expr::Conditional(test, yes, no) => {
                walk(test, names, bound, &Context::Free)?;
                walk(yes, names, bound, &Context::Free)?;
                walk(no, names, bound, &Context::Free)?;
            }
            Expr::Quantified(_, declarations, body) => {
                let depth = bound.len();
                for declaration in declarations.iter_mut() {
                    walk(&mut declaration.domain, names, bound, &Context::Free)?;
                    let kind = signature_of(&declaration.domain, names, bound);
                    for name in &mut declaration.names {
                        bind(name, kind.clone(), names, bound);
                    }
                }
                walk(body, names, bound, &Context::Free)?;
                bound.truncate(depth);
            }
        }
        Ok(())
    }
    /// The union of `candidates`, each a field or a fun of no parameters
    /// restricted to its declared domain, when they have one arity and
    /// their domains are disjoint signatures. A join then picks the
    /// candidate Alloy picks by type: the others relate other atoms.
    /// Outside a join nothing picks one, and Alloy refuses the name as
    /// ambiguous.
    fn united(
        names: &Names,
        written: &str,
        candidates: &[String],
        context: &Context,
    ) -> Result<Expr, Error> {
        if let [candidate] = candidates {
            return Ok(Expr::Name(candidate.clone()));
        }
        let refused = || {
            Error::new(
                ErrorKind::Unsupported,
                format!(
                    "{written} is declared by several opened modules; qualify it (Alloy picks by type)"
                ),
            )
        };
        let mut terms = Vec::new();
        let mut domains: Vec<&str> = Vec::new();
        let mut arities = BTreeSet::new();
        for candidate in candidates {
            let (domain, arity, term) = if let Some((owner, arity)) = names.fields.get(candidate) {
                (owner.as_str(), *arity, Expr::Name(candidate.clone()))
            } else if let Some((Some(domain), 1)) = names.funs.get(candidate) {
                (domain.as_str(), 1, Expr::Name(candidate.clone()))
            } else if let Some((Some(domain), arity)) = names.funs.get(candidate)
                && *arity > 1
            {
                let term = Expr::Binary(
                    Binary::Domain,
                    Box::new(Expr::Name(domain.clone())),
                    Box::new(Expr::Name(candidate.clone())),
                );
                (domain.as_str(), *arity, term)
            } else {
                return Err(refused());
            };
            if domains
                .iter()
                .any(|other| !disjoint(&names.signatures, other, domain))
            {
                return Err(refused());
            }
            domains.push(domain);
            arities.insert(arity);
            terms.push(term);
        }
        if arities.len() != 1 {
            return Err(refused());
        }
        // A set of one signature's atoms: the place's type picks the
        // candidate of that signature, as Alloy does.
        if arities.contains(&1) && !matches!(context, Context::Joined(_)) {
            let Context::Typed(Some(kind)) = context else {
                return Err(refused());
            };
            let mut picked = domains
                .iter()
                .zip(terms)
                .filter(|(domain, _)| !disjoint(&names.signatures, domain, kind));
            return match (picked.next(), picked.next()) {
                (Some((_, term)), None) => Ok(term),
                _ => Err(refused()),
            };
        }
        // Where the left of the join has a signature, it picks the relation
        // that starts there; the union would join the same.
        if let Context::Joined(Some(kind)) = context {
            let mut picked: Vec<_> = domains
                .iter()
                .zip(&terms)
                .filter(|(domain, _)| !disjoint(&names.signatures, domain, kind))
                .collect();
            if let [(_, term)] = picked.as_mut_slice() {
                return Ok(term.clone());
            }
        }
        if !matches!(context, Context::Joined(_)) {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("{written} is ambiguous outside a join; qualify it (Alloy picks by type)"),
            ));
        }
        Ok(terms
            .into_iter()
            .reduce(|union, term| Expr::Binary(Binary::Union, Box::new(union), Box::new(term)))
            .expect("two candidates"))
    }
    let mut bound = Vec::new();
    for fact in &mut module.facts {
        walk(fact, &names, &mut bound, &Context::Free)?;
    }
    for body in module.assertions.values_mut() {
        walk(body, &names, &mut bound, &Context::Free)?;
    }
    for command in &mut module.commands {
        walk(&mut command.body, &names, &mut bound, &Context::Free)?;
    }
    for predicate in module.predicates.values_mut() {
        for param in &mut predicate.params {
            walk(&mut param.domain, &names, &mut bound, &Context::Free)?;
            let kind = signature_of(&param.domain, &names, &bound);
            for name in &mut param.names {
                bind(name, kind.clone(), &names, &mut bound);
            }
        }
        walk(&mut predicate.body, &names, &mut bound, &Context::Free)?;
        bound.clear();
    }
    Ok(())
}

/// The name of a field several signatures declare, when `expression` is
/// one and no local name hides it.
fn overloaded_field<'e>(
    expression: &'e Expr,
    names_overloaded: &BTreeMap<String, Vec<(String, String)>>,
    bound: &[(String, Option<String>)],
) -> Option<&'e str> {
    match expression {
        Expr::Name(name)
            if names_overloaded.contains_key(name)
                && !bound.iter().any(|(local, _)| local == name) =>
        {
            Some(name)
        }
        _ => None,
    }
}

fn ambiguous_field(name: &str) -> Error {
    Error::new(
        ErrorKind::Unsupported,
        format!(
            "the field {name} of several signatures, outside a join with one of them (Alloy picks by type)"
        ),
    )
}

/// Whether two signatures can share no atom: neither is the other or its
/// ancestor, and both descend from the top by `extends` alone.
fn disjoint(signatures: &BTreeMap<String, Option<(Parent, String)>>, a: &str, b: &str) -> bool {
    let chain = |name: &str| -> Option<Vec<String>> {
        let mut chain = vec![name.to_owned()];
        let mut current = signatures.get(name)?;
        while let Some((parent, name)) = current {
            if *parent != Parent::Extends {
                return None;
            }
            chain.push(name.clone());
            current = signatures.get(name)?;
        }
        Some(chain)
    };
    match (chain(a), chain(b)) {
        (Some(left), Some(right)) => {
            !left.iter().any(|name| name == b) && !right.iter().any(|name| name == a)
        }
        _ => false,
    }
}

/// `enum E { A, B }` declarations among a module's tokens: each enum's name
/// and members, in order. The module has parsed already, so they are well
/// formed.
fn enums(tokens: &[String]) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    let mut position = 0;
    while position + 2 < tokens.len() {
        if tokens[position] == "enum" && tokens[position + 2] == "{" {
            let name = tokens[position + 1].clone();
            let mut members = Vec::new();
            position += 3;
            while position < tokens.len() && tokens[position] != "}" {
                if tokens[position] != "," {
                    members.push(tokens[position].clone());
                }
                position += 1;
            }
            found.push((name, members));
        }
        position += 1;
    }
    found
}

/// The preds and funs `enum_ordering` declares.
const ENUM_ORDERING_DECLARATIONS: usize = 14;

/// `util/ordering`'s preds and funs over an enum of `members` atoms, given as
/// parameters after the enum: `next` takes each member to the one declared
/// after it, as Alloy orders an enum's atoms.
fn enum_ordering(members: usize) -> String {
    let parameters: Vec<String> = (0..members).map(|index| format!("m{index}")).collect();
    let next = if members < 2 {
        "none -> none".to_owned()
    } else {
        parameters
            .windows(2)
            .map(|pair| format!("{} -> {}", pair[0], pair[1]))
            .collect::<Vec<_>>()
            .join(" + ")
    };
    format!(
        "module util/ordering[elem, {parameters}]
fun first: one elem {{ {first} }}
fun last: one elem {{ {last} }}
fun next: elem -> elem {{ {next} }}
fun prev: elem -> elem {{ ~next }}
fun prevs[e: elem]: set elem {{ e.^(~next) }}
fun nexts[e: elem]: set elem {{ e.^next }}
pred lt[e1, e2: elem] {{ e1 in prevs[e2] }}
pred gt[e1, e2: elem] {{ e1 in nexts[e2] }}
pred lte[e1, e2: elem] {{ e1 = e2 or lt[e1, e2] }}
pred gte[e1, e2: elem] {{ e1 = e2 or gt[e1, e2] }}
fun larger[e1, e2: elem]: elem {{ lt[e1, e2] implies e2 else e1 }}
fun smaller[e1, e2: elem]: elem {{ lt[e1, e2] implies e1 else e2 }}
fun max[es: set elem]: lone elem {{ es - es.^(~next) }}
fun min[es: set elem]: lone elem {{ es - es.^next }}
",
        parameters = parameters.join(", "),
        first = parameters[0],
        last = parameters[members - 1],
    )
}

/// Alloy's built-in `pred/totalOrder[elem, first, next]`, expanded where it
/// is called: `next` orders `elem` in one chain from `first`.
fn expand_total_order(tokens: &mut Vec<String>) -> Result<(), Error> {
    while let Some(start) = tokens.iter().position(|token| token == "pred/totalOrder") {
        let arguments = tokens.get(start + 1..start + 8);
        let Some([open, elem, comma, first, comma2, next, close]) = arguments else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "pred/totalOrder needs three names",
            ));
        };
        if open != "[" || comma != "," || comma2 != "," || close != "]" {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "pred/totalOrder needs three names",
            ));
        }
        let (e, f, n) = (elem, first, next);
        let expansion = tokenize(&format!(
            "((no {e} and no {f} and no {n}) or (one {f} and {f} in {e} and {n} in {e} -> {e} \
             and no {n}.{f} and (all totalOrder_x: {e} - {f} | one {n}.totalOrder_x) \
             and (all totalOrder_x: {e} | lone totalOrder_x.{n} and totalOrder_x not in totalOrder_x.^{n}) \
             and {e} in {f}.*{n}))"
        ))?;
        tokens.splice(start..start + 8, expansion);
    }
    Ok(())
}

fn tokenize(source: &str) -> Result<Vec<String>, Error> {
    if source.len() > 1_048_576 {
        return Err(Error::new(ErrorKind::Resource, "source exceeds 1 MiB"));
    }
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut position = 0;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    while position < bytes.len() {
        if bytes[position].is_ascii_whitespace() {
            position += 1;
            continue;
        }
        if source[position..].starts_with("//") || source[position..].starts_with("--") {
            while position < bytes.len() && bytes[position] != b'\n' {
                position += 1;
            }
            continue;
        }
        if source[position..].starts_with("/*") {
            let Some(end) = source[position + 2..].find("*/") else {
                return Err(Error::new(ErrorKind::Syntax, "unterminated comment"));
            };
            position += end + 4;
            continue;
        }
        let start = position;
        if word(bytes[position]) {
            // A qualified name `a/b/Name` is one token. After the first
            // character a name may hold `"` (Alloy's `b"`).
            loop {
                while position < bytes.len() && (word(bytes[position]) || bytes[position] == b'"') {
                    position += 1;
                }
                if position + 1 < bytes.len()
                    && bytes[position] == b'/'
                    && (bytes[position + 1].is_ascii_alphabetic() || bytes[position + 1] == b'_')
                {
                    position += 1;
                } else {
                    break;
                }
            }
        } else if let Some(operator) = [
            "<=>", "=>", "=<", "<=", ">=", "->", "<:", ":>", "&&", "||", "!=", "!in", "++",
        ]
        .into_iter()
        .find(|operator| source[position..].starts_with(operator))
        {
            position += operator.len();
        } else if b"{}()[],:|.+-&=~^*!;<>#'".contains(&bytes[position]) {
            position += 1;
        } else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("token at byte {position}"),
            ));
        }
        if position - start > 256 {
            return Err(Error::new(ErrorKind::Resource, "token exceeds 256 bytes"));
        }
        tokens.push(source[start..position].to_owned());
        if tokens.len() > 100_000 {
            return Err(Error::new(ErrorKind::Resource, "too many tokens"));
        }
    }
    Ok(tokens)
}

/// Resolves `name[...]`, receiver calls and runs of parameterized preds
/// (plan 0081). A call of a pred/fun stays `Apply`; `e[a, b]` of anything
/// else is the box join `b.(a.e)`; `a.P[b]` is `P[a, b]` and `p.f` is `f[p]`
/// for a pred/fun with parameters; `run P` with parameters is
/// `some params | P[params]`.
fn resolve_calls(module: &mut Module) -> Result<(), Error> {
    let arities: std::collections::BTreeMap<String, usize> = module
        .predicates
        .iter()
        .map(|(name, predicate)| (name.clone(), predicate.arity()))
        .collect();
    // `s.name`, where `name` is both a pred of one parameter and a fun of
    // none: Alloy picks by type. A signature `s` outside the pred's
    // parameter signature can only be the fun's operand.
    let within = |signature: &str, target: &str| {
        let mut current = Some(signature.to_owned());
        while let Some(name) = current {
            if name == target {
                return true;
            }
            current = module
                .signatures
                .iter()
                .find(|candidate| candidate.name == name)
                .and_then(|candidate| candidate.parent.as_ref().map(|(_, parent)| parent.clone()));
        }
        false
    };
    let mut joins = BTreeSet::new();
    for (name, predicate) in &module.predicates {
        if predicate.arity() != 1 || !arities.contains_key(&format!("{name}#0")) {
            continue;
        }
        let Expr::Name(domain) = &predicate.params[0].domain else {
            continue;
        };
        for signature in &module.signatures {
            if module.signatures.iter().any(|s| s.name == *domain)
                && !within(&signature.name, domain)
                && !within(domain, &signature.name)
            {
                joins.insert(format!("{}.{name}", signature.name));
            }
        }
    }
    let resolve = |expression: Expr| resolve(expression, &arities, &joins);
    for fact in &mut module.facts {
        *fact = resolve(std::mem::replace(fact, Expr::Block(vec![])));
    }
    for body in module.assertions.values_mut() {
        *body = resolve(std::mem::replace(body, Expr::Block(vec![])));
    }
    for predicate in module.predicates.values_mut() {
        predicate.body = resolve(std::mem::replace(&mut predicate.body, Expr::Block(vec![])));
        for param in &mut predicate.params {
            param.domain = resolve(std::mem::replace(&mut param.domain, Expr::Block(vec![])));
        }
    }
    for command in &mut module.commands {
        let body = std::mem::replace(&mut command.body, Expr::Block(vec![]));
        command.body = match body {
            Expr::Name(name)
                if command.kind == Kind::Run
                    && module.predicates.get(&name).is_some_and(|p| p.higher_order) =>
            {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!("run of {name}, whose set, lone or some parameters it would quantify"),
                ));
            }
            Expr::Name(name)
                if command.kind == Kind::Run
                    && arities.get(&name).is_some_and(|arity| *arity > 0) =>
            {
                let params = module.predicates[&name].params.clone();
                let arguments = params
                    .iter()
                    .flat_map(|param| param.names.iter().cloned().map(Expr::Name))
                    .collect();
                Expr::Quantified(
                    Quantifier::Some,
                    params,
                    Box::new(Expr::Apply(name, arguments)),
                )
            }
            body => resolve(body),
        };
    }
    Ok(())
}
/// Replaces the free occurrences of `name` with `value`. A binder of the
/// same name shadows it; `name[args]` becomes the box join on `value`.
pub(crate) fn substitute(expression: Expr, name: &str, value: &Expr) -> Expr {
    let go = |expression: Expr| substitute(expression, name, value);
    match expression {
        Expr::Name(found) if found == name => value.clone(),
        Expr::Name(_) | Expr::Number(_) => expression,
        Expr::Apply(found, arguments) if found == name => arguments
            .into_iter()
            .map(go)
            .fold(value.clone(), |joined, argument| {
                Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
            }),
        Expr::Apply(found, arguments) => {
            Expr::Apply(found, arguments.into_iter().map(go).collect())
        }
        Expr::Block(expressions) => Expr::Block(expressions.into_iter().map(go).collect()),
        Expr::Unary(operator, child) => Expr::Unary(operator, Box::new(go(*child))),
        Expr::Binary(operator, left, right) => {
            Expr::Binary(operator, Box::new(go(*left)), Box::new(go(*right)))
        }
        Expr::Conditional(test, yes, no) => {
            Expr::Conditional(Box::new(go(*test)), Box::new(go(*yes)), Box::new(go(*no)))
        }
        Expr::Quantified(quantifier, declarations, body) => {
            let mut shadowed = false;
            let declarations = declarations
                .into_iter()
                .map(|declaration| {
                    let domain = if shadowed {
                        declaration.domain
                    } else {
                        go(declaration.domain)
                    };
                    shadowed |= declaration.names.iter().any(|bound| bound == name);
                    Declaration {
                        domain,
                        ..declaration
                    }
                })
                .collect();
            let body = if shadowed { *body } else { go(*body) };
            Expr::Quantified(quantifier, declarations, Box::new(body))
        }
    }
}
/// Integer functions that are calls rather than box joins (plan 0082).
pub(crate) const BUILTINS: [&str; 6] = ["plus", "minus", "mul", "div", "rem", "negate"];
/// The callee of `e[x]` where `e` is not a name: its first argument is
/// `e`. `resolve` turns it into joins; no name can be written so.
const BOX: &str = "$box";

fn resolve(
    expression: Expr,
    arities: &std::collections::BTreeMap<String, usize>,
    joins: &BTreeSet<String>,
) -> Expr {
    let go = |expression: Expr| resolve(expression, arities, joins);
    match expression {
        Expr::Apply(name, arguments) if name == BOX => {
            let mut arguments = arguments.into_iter().map(go);
            let head = arguments.next().expect("boxed expression");
            arguments.fold(head, |joined, argument| {
                Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
            })
        }
        // The definition of an overloaded name with as many parameters as
        // the call has arguments.
        Expr::Apply(name, arguments)
            if arities.get(&name) != Some(&arguments.len())
                && arities.contains_key(&format!("{name}#{}", arguments.len())) =>
        {
            let name = format!("{name}#{}", arguments.len());
            Expr::Apply(name, arguments.into_iter().map(go).collect())
        }
        Expr::Name(name)
            if arities.get(&name).is_some_and(|arity| *arity > 0)
                && arities.contains_key(&format!("{name}#0")) =>
        {
            Expr::Name(format!("{name}#0"))
        }
        Expr::Apply(name, arguments) => {
            let mut arguments: Vec<Expr> = arguments.into_iter().map(go).collect();
            if let Some(&arity) = arities.get(&name)
                && arguments.len() > arity
            {
                // `f[a, b]` with a one-parameter fun is `f[a][b]`: the rest
                // box-join the fun's value.
                let rest = arguments.split_off(arity);
                rest.into_iter()
                    .fold(Expr::Apply(name, arguments), |joined, argument| {
                        Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                    })
            } else if arities.contains_key(&name) || BUILTINS.contains(&name.as_str()) {
                Expr::Apply(name, arguments)
            } else {
                arguments
                    .into_iter()
                    .fold(Expr::Name(name), |joined, argument| {
                        Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                    })
            }
        }
        Expr::Binary(Binary::Join, left, right) => {
            let left = go(*left);
            match *right {
                Expr::Apply(name, arguments) if arities.contains_key(&name) => {
                    let mut all = vec![left];
                    all.extend(arguments.into_iter().map(go));
                    Expr::Apply(name, all)
                }
                Expr::Name(name)
                    if matches!(&left, Expr::Name(signature)
                        if joins.contains(&format!("{signature}.{name}"))) =>
                {
                    Expr::Binary(
                        Binary::Join,
                        Box::new(left),
                        Box::new(Expr::Name(format!("{name}#0"))),
                    )
                }
                Expr::Name(name) if arities.get(&name).is_some_and(|arity| *arity > 0) => {
                    Expr::Apply(name, vec![left])
                }
                Expr::Apply(name, arguments) if name == BOX => {
                    let mut arguments = arguments.into_iter().map(go);
                    let head = arguments.next().expect("boxed expression");
                    arguments.fold(
                        Expr::Binary(Binary::Join, Box::new(left), Box::new(head)),
                        |joined, argument| {
                            Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                        },
                    )
                }
                // `a.r[x]` is the box join `(a.r)[x]`: the dot binds tighter
                // than the box (Alloy's precedence), unless `r` is a call.
                Expr::Apply(name, arguments) if !BUILTINS.contains(&name.as_str()) => {
                    arguments.into_iter().map(go).fold(
                        Expr::Binary(Binary::Join, Box::new(left), Box::new(Expr::Name(name))),
                        |joined, argument| {
                            Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                        },
                    )
                }
                right => Expr::Binary(Binary::Join, Box::new(left), Box::new(go(right))),
            }
        }
        Expr::Name(_) | Expr::Number(_) => expression,
        Expr::Block(expressions) => Expr::Block(expressions.into_iter().map(go).collect()),
        Expr::Unary(operator, child) => Expr::Unary(operator, Box::new(go(*child))),
        Expr::Binary(operator, left, right) => {
            Expr::Binary(operator, Box::new(go(*left)), Box::new(go(*right)))
        }
        Expr::Conditional(test, yes, no) => {
            Expr::Conditional(Box::new(go(*test)), Box::new(go(*yes)), Box::new(go(*no)))
        }
        Expr::Quantified(quantifier, declarations, body) => Expr::Quantified(
            quantifier,
            declarations
                .into_iter()
                .map(|declaration| Declaration {
                    domain: go(declaration.domain),
                    ..declaration
                })
                .collect(),
            Box::new(go(*body)),
        ),
    }
}

/// `(elem, first, next)` when `body`, the signature fact of `owner`, is
/// exactly `pred/totalOrder[elem, first, next]` over two static fields of
/// `owner`, a static top-level `one sig`: the order then holds in every
/// instance (plan 0183).
fn total_order(
    module: &Module,
    owner: &str,
    body: &Expr,
    limits: Limits,
) -> Option<(String, String, String)> {
    let signature = module
        .signatures
        .iter()
        .find(|signature| signature.name == owner)?;
    if signature.mult != Mult::One || signature.var || signature.parent.is_some() {
        return None;
    }
    // The expansion names only elem, first, next and `totalOrder_x`: a fact
    // naming more is no order, and only the fields it names can be ordered.
    let mut names = BTreeSet::new();
    collect_names(body, &mut names);
    if names.len() > 4 {
        return None;
    }
    let owned: Vec<&Field> = module
        .fields
        .iter()
        .filter(|field| field.owner == owner && !field.var && names.contains(field.name.as_str()))
        .collect();
    for first in &owned {
        let [elem] = first.columns.as_slice() else {
            continue;
        };
        if !names.contains(elem.as_str()) {
            continue;
        }
        for next in &owned {
            if next.columns != [elem.clone(), elem.clone()] {
                continue;
            }
            let Ok(mut tokens) = tokenize(&format!(
                "{{ pred/totalOrder[{elem}, {}, {}] }}",
                first.name, next.name
            )) else {
                continue;
            };
            if expand_total_order(&mut tokens).is_err() {
                continue;
            }
            let expected = Parser {
                tokens,
                position: 0,
                depth: 0,
                higher_order: false,
                limits,
                substituted: 0,
            }
            .block();
            if expected.is_ok_and(|expected| expected == *body) {
                return Some((elem.clone(), first.name.clone(), next.name.clone()));
            }
        }
    }
    None
}
fn collect_names<'a>(expression: &'a Expr, names: &mut BTreeSet<&'a str>) {
    match expression {
        Expr::Number(_) => {}
        Expr::Name(name) => {
            names.insert(name);
        }
        Expr::Apply(name, arguments) => {
            names.insert(name);
            for argument in arguments {
                collect_names(argument, names);
            }
        }
        Expr::Block(expressions) => {
            for expression in expressions {
                collect_names(expression, names);
            }
        }
        Expr::Unary(_, child) => collect_names(child, names),
        Expr::Binary(_, left, right) => {
            collect_names(left, names);
            collect_names(right, names);
        }
        Expr::Conditional(test, yes, no) => {
            for part in [test, yes, no] {
                collect_names(part, names);
            }
        }
        Expr::Quantified(_, declarations, body) => {
            for declaration in declarations {
                names.extend(declaration.names.iter().map(String::as_str));
                collect_names(&declaration.domain, names);
            }
            collect_names(body, names);
        }
    }
}
/// `sig A {...} { body }` is `all this: A | body`, where the fields of A and
/// of the signatures it extends mean `this.field` unless a quantifier inside
/// rebinds the name.
fn signature_fact(module: &Module, signature: &str, body: Expr) -> Expr {
    let mut owners = vec![signature.to_owned()];
    while let Some((Parent::Extends, parent)) = module
        .signatures
        .iter()
        .find(|candidate| candidate.name == *owners.last().unwrap())
        .and_then(|candidate| candidate.parent.clone())
    {
        if owners.contains(&parent) {
            break;
        }
        owners.push(parent);
    }
    let fields: BTreeSet<String> = module
        .fields
        .iter()
        .filter(|field| owners.contains(&field.owner))
        .map(|field| field.name.clone())
        .collect();
    Expr::Quantified(
        Quantifier::All,
        vec![Declaration {
            names: vec!["this".into()],
            domain: Expr::Name(signature.to_owned()),
            disjoint: false,
        }],
        Box::new(implicit_this(body, &fields)),
    )
}
fn implicit_this(expression: Expr, fields: &BTreeSet<String>) -> Expr {
    match expression {
        Expr::Name(name) if fields.contains(&name) => Expr::Binary(
            Binary::Join,
            Box::new(Expr::Name("this".into())),
            Box::new(Expr::Name(name)),
        ),
        Expr::Name(_) | Expr::Number(_) => expression,
        // `f[x]` of a field is the box join `(this.f)[x]`.
        Expr::Apply(name, arguments) if fields.contains(&name) => Expr::Apply(
            BOX.to_owned(),
            std::iter::once(implicit_this(Expr::Name(name), fields))
                .chain(
                    arguments
                        .into_iter()
                        .map(|argument| implicit_this(argument, fields)),
                )
                .collect(),
        ),
        Expr::Apply(name, arguments) => Expr::Apply(
            name,
            arguments
                .into_iter()
                .map(|argument| implicit_this(argument, fields))
                .collect(),
        ),
        Expr::Block(expressions) => Expr::Block(
            expressions
                .into_iter()
                .map(|expression| implicit_this(expression, fields))
                .collect(),
        ),
        Expr::Unary(operator, child) => {
            Expr::Unary(operator, Box::new(implicit_this(*child, fields)))
        }
        Expr::Binary(operator, left, right) => Expr::Binary(
            operator,
            Box::new(implicit_this(*left, fields)),
            Box::new(implicit_this(*right, fields)),
        ),
        Expr::Conditional(test, yes, no) => Expr::Conditional(
            Box::new(implicit_this(*test, fields)),
            Box::new(implicit_this(*yes, fields)),
            Box::new(implicit_this(*no, fields)),
        ),
        Expr::Quantified(quantifier, declarations, body) => {
            let mut inner = fields.clone();
            let declarations = declarations
                .into_iter()
                .map(|declaration| {
                    let domain = implicit_this(declaration.domain, &inner);
                    for name in &declaration.names {
                        inner.remove(name);
                    }
                    Declaration {
                        domain,
                        ..declaration
                    }
                })
                .collect();
            Expr::Quantified(
                quantifier,
                declarations,
                Box::new(implicit_this(*body, &inner)),
            )
        }
    }
}

impl Parser {
    fn peek(&self) -> &str {
        self.tokens
            .get(self.position)
            .map(String::as_str)
            .unwrap_or("")
    }
    fn take(&mut self, token: &str) -> bool {
        if self.peek() != token {
            return false;
        }
        self.position += 1;
        true
    }
    fn expect(&mut self, token: &str) -> Result<(), Error> {
        if self.take(token) {
            Ok(())
        } else {
            Err(Error::new(
                ErrorKind::Syntax,
                format!(
                    "expected {token}, got {} at token {}",
                    self.peek(),
                    self.position
                ),
            ))
        }
    }
    fn name(&mut self) -> Result<String, Error> {
        let token = self.peek();
        let keywords = [
            "abstract",
            "after",
            "all",
            "always",
            "and",
            "as",
            "assert",
            "before",
            "but",
            "check",
            "disj",
            "else",
            "eventually",
            "exactly",
            "extends",
            "fact",
            "for",
            "fun",
            "historically",
            "iden",
            "iff",
            "implies",
            "in",
            "Int",
            "let",
            "lone",
            "module",
            "no",
            "none",
            "not",
            "once",
            "one",
            "open",
            "or",
            "pred",
            "private",
            "releases",
            "seq",
            "set",
            "sig",
            "since",
            "some",
            "String",
            "sum",
            "triggered",
            "univ",
            "until",
            "var",
        ];
        if token.is_empty()
            || !token.as_bytes()[0].is_ascii_alphabetic() && !token.starts_with('_')
            || keywords.contains(&token)
        {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("expected supported identifier, got {token}"),
            ));
        }
        let name = token.to_owned();
        self.position += 1;
        Ok(name)
    }
    fn number(&mut self) -> Result<usize, Error> {
        let result = self
            .peek()
            .parse()
            .map_err(|_| Error::new(ErrorKind::Syntax, "expected nonnegative scope"))?;
        self.position += 1;
        Ok(result)
    }
    /// A signature name in a field type, including the builtin Int and String.
    fn mult(&mut self, default: Mult) -> Mult {
        if self.take("one") {
            Mult::One
        } else if self.take("lone") {
            Mult::Lone
        } else if self.take("some") {
            Mult::Some
        } else if self.take("set") {
            Mult::Set
        } else {
            default
        }
    }
    fn module(mut self) -> Result<Module, Error> {
        let mut module = Module::default();
        while !self.peek().is_empty() {
            if self.take(";") {
                continue;
            }
            // `private` only hides a name from other modules; opened modules
            // share one namespace or are renamed whole, so it changes nothing.
            if self.take("private") {
                continue;
            }
            if ["sig", "one", "lone", "some", "abstract", "var"].contains(&self.peek()) {
                // Qualifiers in any order: `var one sig`, `one var sig`.
                let (mut abstract_, mut var, mut mult) = (false, false, Mult::Set);
                loop {
                    if self.take("abstract") {
                        abstract_ = true;
                    } else if self.take("var") {
                        var = true;
                    } else if ["one", "lone", "some"].contains(&self.peek()) {
                        mult = self.mult(Mult::Set);
                    } else {
                        break;
                    }
                }
                self.expect("sig")?;
                let mut owners = vec![self.name()?];
                while self.take(",") {
                    owners.push(self.name()?);
                }
                let parent = if self.take("extends") {
                    Some((Parent::Extends, self.name()?))
                } else if self.take("in") {
                    let parent = self.name()?;
                    let mut others = Vec::new();
                    while self.take("+") {
                        others.push(self.name()?);
                    }
                    if !others.is_empty() {
                        for owner in &owners {
                            module.other_parents.insert(owner.clone(), others.clone());
                        }
                    }
                    Some((Parent::In, parent))
                } else {
                    None
                };
                if abstract_ && matches!(parent, Some((Parent::In, _))) {
                    return Err(Error::new(ErrorKind::Syntax, "abstract subset signature"));
                }
                self.expect("{")?;
                let first = module.fields.len();
                while !self.take("}") {
                    self.take("private");
                    let var = self.take("var");
                    let mut names = vec![self.name()?];
                    while self.take(",") {
                        names.push(self.name()?);
                    }
                    self.expect(":")?;
                    let explicit = ["one", "lone", "some", "set"]
                        .contains(&self.peek())
                        .then(|| self.mult(Mult::Set));
                    // A union binds looser than an arrow; a comparison ends
                    // the range.
                    let range = self.expression(8)?;
                    for name in names {
                        module.fields.push(Field {
                            name,
                            owner: owners[0].clone(),
                            columns: Vec::new(),
                            mult: Mult::Set,
                            arrow: None,
                            var,
                            range: Some((explicit, range.clone())),
                            skolem: None,
                        });
                    }
                    if self.take(",") {
                        continue;
                    }
                    if self.peek() != "}" {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            format!("expected , or }} after a field range, got {}", self.peek()),
                        ));
                    }
                }
                // Fields were declared once for the first name; repeat them for
                // the others of a multiple declaration.
                let declared: Vec<_> = module.fields[first..]
                    .iter()
                    .map(|field| (field.name.clone(), field.var, field.range.clone()))
                    .collect();
                for owner in &owners[1..] {
                    for (name, var, range) in &declared {
                        module.fields.push(Field {
                            name: name.clone(),
                            owner: owner.clone(),
                            columns: Vec::new(),
                            mult: Mult::Set,
                            arrow: None,
                            var: *var,
                            range: range.clone(),
                            skolem: None,
                        });
                    }
                }
                let fact = if self.peek() == "{" {
                    Some(self.block()?)
                } else {
                    None
                };
                for owner in owners {
                    if let Some(fact) = &fact {
                        module.signature_facts.push((owner.clone(), fact.clone()));
                    }
                    module.signatures.push(Signature {
                        name: owner,
                        mult,
                        abstract_,
                        parent: parent.clone(),
                        var,
                    });
                }
            } else if self.take("enum") {
                // `enum E { A, B }`: an abstract signature whose atoms are the
                // one signatures `A` and `B`.
                let name = self.name()?;
                self.expect("{")?;
                let mut members = vec![self.name()?];
                while self.take(",") {
                    members.push(self.name()?);
                }
                self.expect("}")?;
                module.signatures.push(Signature {
                    name: name.clone(),
                    mult: Mult::Set,
                    abstract_: true,
                    parent: None,
                    var: false,
                });
                for member in members {
                    module.signatures.push(Signature {
                        name: member,
                        mult: Mult::One,
                        abstract_: false,
                        parent: Some((Parent::Extends, name.clone())),
                        var: false,
                    });
                }
            } else if self.take("fact") {
                if self.peek() != "{" {
                    self.name()?;
                }
                module.facts.push(self.block()?);
            } else if self.peek() == "pred" || self.peek() == "fun" {
                let function = self.take("fun");
                if !function {
                    self.expect("pred")?;
                }
                let name = self.name()?;
                self.higher_order = false;
                let params = if self.take("[") {
                    if self.take("]") {
                        Vec::new()
                    } else {
                        let params = self.declarations(true)?;
                        self.expect("]")?;
                        params
                    }
                } else {
                    Vec::new()
                };
                // The result type is read but not used for evaluation; its
                // columns tell names of several modules apart (`Declared`).
                let (result_columns, result_domain, result_range) = if function {
                    self.expect(":")?;
                    self.mult(Mult::One);
                    let result = self.expression(0)?;
                    let mut first = &result;
                    while let Expr::Binary(Binary::Product | Binary::Arrow(..), left, _) = first {
                        first = left;
                    }
                    let domain = match first {
                        Expr::Name(name) => Some(name.clone()),
                        _ => None,
                    };
                    let mut last = &result;
                    while let Expr::Binary(Binary::Product | Binary::Arrow(..), _, right) = last {
                        last = right;
                    }
                    let range = match last {
                        Expr::Name(name) => Some(name.clone()),
                        _ => None,
                    };
                    (crate::ranges::declared_columns(&result), domain, range)
                } else {
                    (0, None, None)
                };
                let body = if function {
                    self.expect("{")?;
                    let body = self.expression(0)?;
                    self.expect("}")?;
                    body
                } else {
                    self.block()?
                };
                let predicate = Predicate {
                    params,
                    body,
                    function,
                    higher_order: self.higher_order,
                    result_columns,
                    result_domain,
                    result_range,
                };
                // A second pred or fun of the name with another number of
                // parameters is kept as `name#arity`; calls pick it by their
                // number of arguments (`resolve`).
                let key = match module.predicates.get(&name) {
                    Some(first) if first.arity() != predicate.arity() => {
                        format!("{name}#{}", predicate.arity())
                    }
                    _ => name,
                };
                if module.predicates.insert(key, predicate).is_some() {
                    return Err(Error::new(ErrorKind::Type, "duplicate predicate"));
                }
            } else if self.take("assert") {
                let name = self.name()?;
                let body = self.block()?;
                if module.assertions.insert(name, body).is_some() {
                    return Err(Error::new(ErrorKind::Type, "duplicate assertion"));
                }
            } else {
                let mut label = if self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == ":")
                {
                    let label = self.name()?;
                    self.expect(":")?;
                    label
                } else {
                    format!("command-{}", module.commands.len())
                };
                let kind = if self.take("run") {
                    Kind::Run
                } else if self.take("check") {
                    Kind::Check
                } else {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!("paragraph {}", self.peek()),
                    ));
                };
                let body = if self.peek() == "{" {
                    self.block()?
                } else {
                    let name = self.name()?;
                    if self.peek() == "{" {
                        // `run name { body }`: the name labels the command.
                        label = name;
                        self.block()?
                    } else {
                        Expr::Name(name)
                    }
                };
                let scope = self.scope()?;
                let expect = if self.take("expect") {
                    Some(u32::try_from(self.number()?).map_err(|_| {
                        Error::new(ErrorKind::Syntax, "expect takes a small number")
                    })?)
                } else {
                    None
                };
                module.commands.push(RawCommand {
                    label,
                    kind,
                    body,
                    scope,
                    expect,
                    target: None,
                });
            }
            DeclarationCounts {
                signatures: module.signatures.len(),
                fields: module.fields.len(),
                predicates_and_assertions: module.predicates.len() + module.assertions.len(),
                commands: module.commands.len(),
            }
            .check_within(self.limits)?;
        }
        Ok(module)
    }
    fn scope(&mut self) -> Result<RawScope, Error> {
        let mut scope = RawScope {
            overall: Some(3),
            entries: Vec::new(),
            bitwidth: 4,
            steps: None,
        };
        if !self.take("for") {
            return Ok(scope);
        }
        scope.overall = None;
        if !self.take("exactly") {
            let number = self.number()?;
            if self.take("but") {
                scope.overall = Some(number);
            } else if self.peek().is_empty()
                || [
                    "sig", "fact", "pred", "assert", "run", "check", "one", "lone", "some", ";",
                    "abstract", "expect", "var", "enum",
                ]
                .contains(&self.peek())
                || self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == ":")
            {
                scope.overall = Some(number);
                return Ok(scope);
            } else {
                self.position -= 1;
            }
        } else {
            self.position -= 1;
        }
        let mut seen_int = false;
        loop {
            let exact = self.take("exactly");
            let number = self.number()?;
            // `L..N`, `L..` (no end) and an increment `:i` (Alloy.cup's
            // `TypeNumber`).
            let range = if self.peek() == "."
                && self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == ".")
            {
                self.position += 2;
                let end = self
                    .peek()
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_digit())
                    .then(|| self.number())
                    .transpose()?;
                Some(end)
            } else {
                None
            };
            if self.peek() == ":" {
                return Err(Error::new(ErrorKind::Unsupported, "a scope increment"));
            }
            if self.take("Int") {
                if seen_int || exact {
                    return Err(Error::new(
                        ErrorKind::Scope,
                        "duplicate or exact integer bitwidth",
                    ));
                }
                if range.is_some() {
                    return Err(Error::new(ErrorKind::Unsupported, "a range of bitwidths"));
                }
                scope.bitwidth = number;
                seen_int = true;
            } else if self.take("steps") {
                if scope.steps.is_some() {
                    return Err(Error::new(ErrorKind::Scope, "duplicate steps"));
                }
                scope.steps = Some(steps(exact, number, range)?);
            } else {
                if range.is_some() {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        "a range of scopes for a signature",
                    ));
                }
                scope.entries.push((self.name()?, number, exact));
            }
            if !self.take(",") {
                break;
            }
        }
        // Only steps or Int given: Alloy keeps the default scope of 3
        // (review of #102).
        if scope.overall.is_none() && scope.entries.is_empty() {
            scope.overall = Some(3);
        }
        Ok(scope)
    }
    fn block(&mut self) -> Result<Expr, Error> {
        self.expect("{")?;
        let mut expressions = Vec::new();
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::new(ErrorKind::Syntax, "unterminated block"));
            }
            expressions.push(self.sequence()?);
        }
        Ok(Expr::Block(expressions))
    }
    /// `[disj] names: domain, ...`. Parameters take only the default `one`
    /// multiplicity; quantifier domains are plain expressions.
    fn declarations(&mut self, parameters: bool) -> Result<Vec<Declaration>, Error> {
        let mut declarations = Vec::new();
        loop {
            let disjoint = self.take("disj");
            let mut names = vec![self.name()?];
            while self.take(",") {
                names.push(self.name()?);
            }
            self.expect(":")?;
            if parameters {
                // Calls bind the argument's value whatever the multiplicity;
                // only `run P` cares, and refuses such a pred.
                if ["set", "lone", "some"].contains(&self.peek()) {
                    self.position += 1;
                    self.higher_order = true;
                } else {
                    self.take("one");
                }
            }
            let domain = self.expression(0)?;
            declarations.push(Declaration {
                names,
                domain,
                disjoint,
            });
            if !self.take(",") {
                break;
            }
        }
        Ok(declarations)
    }
    /// `{` followed by a declaration: a set comprehension, not a block.
    fn comprehension_ahead(&mut self) -> bool {
        self.position += 1;
        let ahead = self.declaration_ahead();
        self.position -= 1;
        ahead
    }
    fn declaration_ahead(&self) -> bool {
        let mut position = self.position;
        if self
            .tokens
            .get(position)
            .is_some_and(|token| token == "disj")
        {
            position += 1;
        }
        loop {
            let Some(name) = self.tokens.get(position) else {
                return false;
            };
            if !name.as_bytes()[0].is_ascii_alphabetic() && !name.starts_with('_') {
                return false;
            }
            position += 1;
            match self.tokens.get(position).map(String::as_str) {
                Some(":") => return true,
                Some(",") => position += 1,
                _ => return false,
            }
        }
    }
    /// Alloy's `Expr`: formulas joined by `;`, `a ; b` being `a and after
    /// b` (`TRCSEQ` in Alloy.cup, issue #204). It is the lowest operator and
    /// groups to the right; only parentheses and the formulas of a block take
    /// it, so a quantifier's or `let`'s bar body ends before it and `p ; q`
    /// in a block joins `p` and `q` alone.
    fn sequence(&mut self) -> Result<Expr, Error> {
        let mut operands = vec![self.expression(0)?];
        while self.take(";") {
            // Each operand adds two levels; stop before building a tree
            // whose own drop would recurse too deep.
            if operands.len() > MAX_HEIGHT / 2 {
                return Err(too_high());
            }
            operands.push(self.expression(0)?);
        }
        let mut sequence = operands.pop().expect("one operand");
        while let Some(previous) = operands.pop() {
            sequence = Expr::Binary(
                Binary::And,
                Box::new(previous),
                Box::new(Expr::Unary(Unary::After, Box::new(sequence))),
            );
        }
        check_height(&sequence)?;
        Ok(sequence)
    }
    fn expression(&mut self, minimum: u8) -> Result<Expr, Error> {
        self.depth += 1;
        if self.depth > 48 {
            return Err(Error::new(
                ErrorKind::Resource,
                "expression nesting exceeds 48",
            ));
        }
        let mut left = if self.take("(") {
            let inner = self.sequence()?;
            self.expect(")")?;
            inner
        } else if self.peek() == "{" && self.comprehension_ahead() {
            self.expect("{")?;
            let declarations = self.declarations(false)?;
            self.expect("|")?;
            let body = self.expression(0)?;
            self.expect("}")?;
            Expr::Quantified(Quantifier::Comprehension, declarations, Box::new(body))
        } else if self.peek() == "{" {
            self.block()?
        } else if ["all", "no", "some", "one", "lone"].contains(&self.peek()) {
            let word = self.peek().to_owned();
            self.position += 1;
            if self.declaration_ahead() {
                let quantifier = match word.as_str() {
                    "all" => Quantifier::All,
                    "no" => Quantifier::No,
                    "some" => Quantifier::Some,
                    "one" => Quantifier::One,
                    _ => Quantifier::Lone,
                };
                let declarations = self.declarations(false)?;
                let body = if self.peek() == "{" {
                    self.block()?
                } else {
                    self.expect("|")?;
                    self.expression(0)?
                };
                Expr::Quantified(quantifier, declarations, Box::new(body))
            } else {
                let operator = match word.as_str() {
                    "no" => Unary::No,
                    "some" => Unary::Some,
                    "one" => Unary::One,
                    "lone" => Unary::Lone,
                    _ => return Err(Error::new(ErrorKind::Syntax, "all needs a declaration")),
                };
                Expr::Unary(operator, Box::new(self.expression(7)?))
            }
        } else if self.take("let") {
            // `let a = e, b = f | body` (or `{ body }`) is substitution:
            // later bindings and the body see earlier ones.
            let mut bindings: Vec<(String, Expr)> = Vec::new();
            loop {
                let name = self.name()?;
                self.expect("=")?;
                let mut value = self.expression(1)?;
                for (bound, earlier) in &bindings {
                    value = self.substitute(value, bound, earlier)?;
                }
                bindings.push((name, value));
                if !self.take(",") {
                    break;
                }
            }
            let mut body = if self.peek() == "{" {
                self.block()?
            } else {
                self.expect("|")?;
                self.expression(0)?
            };
            for (name, value) in bindings.iter().rev() {
                body = self.substitute(body, name, value)?;
            }
            body
        } else if self.take("not") || self.take("!") {
            Expr::Unary(Unary::Not, Box::new(self.expression(6)?))
        } else if [
            "always",
            "eventually",
            "after",
            "once",
            "historically",
            "before",
        ]
        .contains(&self.peek())
        {
            let operator = match self.peek() {
                "always" => Unary::Always,
                "eventually" => Unary::Eventually,
                "after" => Unary::After,
                "once" => Unary::Once,
                "historically" => Unary::Historically,
                _ => Unary::Before,
            };
            self.position += 1;
            Expr::Unary(operator, Box::new(self.expression(6)?))
        } else if ["~", "^", "*"].contains(&self.peek()) {
            let operator = match self.peek() {
                "~" => Unary::Transpose,
                "^" => Unary::Closure,
                _ => Unary::Reflexive,
            };
            self.position += 1;
            Expr::Unary(operator, Box::new(self.expression(15)?))
        } else if self.peek().bytes().all(|byte| byte.is_ascii_digit()) && !self.peek().is_empty()
            || self.peek() == "-"
                && self.tokens.get(self.position + 1).is_some_and(|token| {
                    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
                })
        {
            let negative = self.take("-");
            let value: i64 = self
                .peek()
                .parse()
                .map_err(|_| Error::new(ErrorKind::Resource, "integer literal too large"))?;
            self.position += 1;
            Expr::Number(if negative { -value } else { value })
        } else if self.take("#") {
            Expr::Unary(Unary::Cardinality, Box::new(self.expression(14)?))
        } else if ["none", "univ", "iden", "Int", "String"].contains(&self.peek()) {
            let name = self.peek().to_owned();
            self.position += 1;
            Expr::Name(name)
        } else {
            Expr::Name(self.name()?)
        };
        // Each pass of the loop wraps `left` once more; stop a chain before
        // building a tree whose own drop would recurse too deep.
        let mut links = 0;
        loop {
            links += 1;
            if links > MAX_HEIGHT {
                return Err(too_high());
            }
            if self.take("'") {
                left = Expr::Unary(Unary::Prime, Box::new(left));
                continue;
            }
            if self.take("[") {
                let (name, mut arguments) = match left {
                    Expr::Name(name) => (name, Vec::new()),
                    compound => (BOX.to_owned(), vec![compound]),
                };
                if !self.take("]") {
                    loop {
                        arguments.push(self.expression(0)?);
                        if !self.take(",") {
                            break;
                        }
                    }
                    self.expect("]")?;
                }
                left = Expr::Apply(name, arguments);
                continue;
            }
            // `A m -> n B`: a multiplicity word before `->`, or right after
            // it, belongs to the arrow (Alloy's arrow multiplicities).
            let mult_word = |token: Option<&String>| {
                token.is_some_and(|token| ["one", "lone", "some", "set"].contains(&token.as_str()))
            };
            if self.peek() == "->"
                || mult_word(self.tokens.get(self.position))
                    && self
                        .tokens
                        .get(self.position + 1)
                        .is_some_and(|token| token == "->")
            {
                if 11 < minimum {
                    break;
                }
                let left_mult = self.mult(Mult::Set);
                self.expect("->")?;
                let right_mult = self.mult(Mult::Set);
                let right = self.expression(11)?;
                let operator = if left_mult == Mult::Set && right_mult == Mult::Set {
                    Binary::Product
                } else {
                    Binary::Arrow(left_mult, right_mult)
                };
                left = Expr::Binary(operator, Box::new(left), Box::new(right));
                continue;
            }
            let Some((operator, precedence, right_associative)) = self.binary_operator() else {
                break;
            };
            if precedence < minimum {
                break;
            }
            if self.take("not") {
                self.expect("in")?;
            } else {
                self.position += 1;
            }
            let right = self.expression(if right_associative {
                precedence
            } else {
                precedence + 1
            })?;
            if associative(operator) {
                // `a or b or c …`: a left-nested chain would be as deep as
                // it is long, and every pass recurses on the tree.
                let mut operands = vec![left, right];
                while self
                    .binary_operator()
                    .is_some_and(|(next, _, _)| next == operator)
                {
                    self.position += 1;
                    operands.push(self.expression(precedence + 1)?);
                }
                left = balanced(operator, operands);
                continue;
            }
            left = if matches!(operator, Binary::Implies) && self.take("else") {
                Expr::Conditional(
                    Box::new(left),
                    Box::new(right),
                    Box::new(self.expression(precedence)?),
                )
            } else {
                Expr::Binary(operator, Box::new(left), Box::new(right))
            };
        }
        self.depth -= 1;
        check_height(&left)?;
        Ok(left)
    }
    /// `substitute` for a `let` binding. Substitution makes the tree higher
    /// than the expressions written (a binding sees the earlier ones), and a
    /// binding used twice doubles its size each time it is bound again, so
    /// both are bounded before the tree is built.
    fn substitute(&mut self, expression: Expr, name: &str, value: &Expr) -> Result<Expr, Error> {
        let (size, uses) = size_and_uses(&expression, name);
        let copied = if uses == 0 {
            0
        } else {
            uses.saturating_mul(size_and_uses(value, name).0)
        };
        self.substituted = self.substituted.saturating_add(size).saturating_add(copied);
        if self.substituted > MAX_SUBSTITUTED {
            return Err(Error::new(
                ErrorKind::Resource,
                format!("let substitution exceeds {MAX_SUBSTITUTED} nodes"),
            ));
        }
        if uses == 0 {
            return Ok(expression);
        }
        let substituted = substitute(expression, name, value);
        check_height(&substituted)?;
        Ok(substituted)
    }
    /// The binary operator at the cursor, its precedence and whether it
    /// associates to the right.
    fn binary_operator(&self) -> Option<(Binary, u8, bool)> {
        let operator = match self.peek() {
            "or" | "||" => (Binary::Or, 1, false),
            "iff" | "<=>" => (Binary::Iff, 2, false),
            "implies" | "=>" => (Binary::Implies, 3, true),
            "and" | "&&" => (Binary::And, 4, false),
            // Alloy: `&&` < `until releases since triggered` < `!` and
            // the unary temporal operators < comparisons.
            "until" => (Binary::Until, 5, true),
            "releases" => (Binary::Releases, 5, true),
            "since" => (Binary::Since, 5, true),
            "triggered" => (Binary::Triggered, 5, true),
            "=" => (Binary::Equal, 6, false),
            "!=" => (Binary::NotEqual, 6, false),
            "in" => (Binary::In, 6, false),
            "<" => (Binary::Less, 6, false),
            ">" => (Binary::Greater, 6, false),
            "<=" | "=<" => (Binary::LessEqual, 6, false),
            ">=" => (Binary::GreaterEqual, 6, false),
            "!in" => (Binary::NotIn, 6, false),
            "not"
                if self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == "in") =>
            {
                (Binary::NotIn, 6, false)
            }
            "+" => (Binary::Union, 8, false),
            "-" => (Binary::Difference, 8, false),
            // Alloy: `+ -` < `++` < `&` < `->` < `<:` < `:>` < `.`.
            "++" => (Binary::Override, 9, false),
            "&" => (Binary::Intersection, 10, false),
            "<:" => (Binary::Domain, 12, false),
            ":>" => (Binary::Range, 13, false),
            "." => (Binary::Join, 14, false),
            _ => return None,
        };
        Some(operator)
    }
}

/// Operators whose grouping does not change the value: a chain of one of
/// them may be regrouped.
fn associative(operator: Binary) -> bool {
    matches!(
        operator,
        Binary::And | Binary::Or | Binary::Union | Binary::Intersection
    )
}

/// A chain this long or shorter stays left-nested, as Alloy groups it. The
/// SAT encoding builds its circuit in the shape of the tree, and the solver's
/// search depends on that circuit: regrouping every chain, all of them 8
/// operands or shorter there, made the SAT check of one corpus model
/// (subscriptions/replay-window) take 1.5 times the CPU time, with the same
/// answers.
const LEFT_NESTED: usize = 16;

/// The operands, left to right: left-nested up to `LEFT_NESTED` of them,
/// otherwise split in halves, so the height grows with the logarithm of
/// their number.
fn balanced(operator: Binary, mut operands: Vec<Expr>) -> Expr {
    if operands.len() <= LEFT_NESTED {
        let mut operands = operands.into_iter();
        let first = operands.next().expect("an operand");
        return operands.fold(first, |left, right| {
            Expr::Binary(operator, Box::new(left), Box::new(right))
        });
    }
    let right = operands.split_off(operands.len() / 2);
    Expr::Binary(
        operator,
        Box::new(balanced(operator, operands)),
        Box::new(balanced(operator, right)),
    )
}

/// The height a parsed expression may reach, counting the body of each pred
/// or fun it calls at the call. The passes over the tree recurse once per
/// level, and both backends expand a pred at each call. A chain of an
/// operator that is not regrouped (`a - b - c …`) is as high as it is long.
/// Type checking refuses a tree higher than 64, so a higher bound here
/// refuses no model that was answered; 128 keeps the passes within a 1 MiB
/// stack in a debug build, which a tree of 200 levels overflows.
/// The trace length of `[exactly] L[..[N]] steps`. Alloy searches lengths
/// L to N, and a lasso of fewer states is one of N states unrolled (its loop
/// entered one state later), so `L..N` and `exactly N` answer as `N` does;
/// the trace has N states.
fn steps(exact: bool, start: usize, range: Option<Option<usize>>) -> Result<usize, Error> {
    match range {
        None => Ok(start),
        // Alloy reads `exactly L..N` as `exactly L` (`Alloy.cup`).
        Some(_) if exact => Err(Error::new(
            ErrorKind::Unsupported,
            "exactly with a range of steps",
        )),
        Some(None) if start == 1 => Err(Error::new(
            ErrorKind::Unsupported,
            "unbounded steps need complete model checking",
        )),
        Some(None) => Err(Error::new(
            ErrorKind::Scope,
            "unbounded steps must start at 1",
        )),
        Some(Some(_)) if start == 0 => Err(Error::new(
            ErrorKind::Scope,
            "a trace must have at least one step",
        )),
        Some(Some(end)) if end < start => Err(Error::new(
            ErrorKind::Scope,
            format!("steps end ({end}) below their start ({start})"),
        )),
        Some(Some(end)) => Ok(end),
    }
}

/// The nodes `let` substitution may walk and copy in one source. A binding
/// used twice doubles its tree each time it is bound again, so 60 bindings
/// would need 2^60 nodes; type checking visits at most 100000.
const MAX_SUBSTITUTED: usize = 1 << 20;

/// Refuses an expression higher than `MAX_HEIGHT`, calls not counted.
fn check_height(expression: &Expr) -> Result<(), Error> {
    height(expression, &mut |_| Ok(0)).map(|_| ())
}

/// The height of an expression, when it is at most `MAX_HEIGHT`. A name or
/// call adds `called(name)` levels below itself. Each argument of a call
/// counts at the level it reaches once `name[a, b]` is the box join
/// `b.(a.name)`, and in `x.name[a, b]` so does `x`. Walks with an explicit
/// stack, so that measuring the height is not itself the deep recursion.
fn height(
    expression: &Expr,
    called: &mut dyn FnMut(&str) -> Result<usize, Error>,
) -> Result<usize, Error> {
    let mut highest = 0;
    let mut pending = vec![(expression, 1)];
    while let Some((expression, height)) = pending.pop() {
        let reached = match expression {
            Expr::Name(name) | Expr::Apply(name, _) => height + called(name)?,
            _ => height,
        };
        if reached > MAX_HEIGHT {
            return Err(too_high());
        }
        highest = highest.max(reached);
        let below = height + 1;
        match expression {
            Expr::Name(_) | Expr::Number(_) => {}
            Expr::Apply(_, arguments) => {
                let count = arguments.len();
                pending.extend(
                    arguments
                        .iter()
                        .enumerate()
                        .map(|(index, argument)| (argument, below + count - 1 - index)),
                );
            }
            Expr::Block(children) => {
                pending.extend(children.iter().map(|child| (child, below)));
            }
            Expr::Unary(_, child) => pending.push((child, below)),
            Expr::Binary(operator, left, right) => {
                let under = match (operator, &**right) {
                    (Binary::Join, Expr::Apply(_, arguments)) => arguments.len(),
                    _ => 0,
                };
                pending.push((left, below + under));
                pending.push((right, below));
            }
            Expr::Conditional(test, yes, no) => {
                pending.extend([test, yes, no].map(|child| (&**child, below)));
            }
            Expr::Quantified(_, declarations, body) => {
                pending.extend(
                    declarations
                        .iter()
                        .map(|declaration| (&declaration.domain, below)),
                );
                pending.push((body, below));
            }
        }
    }
    Ok(highest)
}

/// The number of nodes of an expression and of the occurrences of `name`
/// in it, shadowed ones included.
fn size_and_uses(expression: &Expr, name: &str) -> (usize, usize) {
    let (mut size, mut uses) = (0, 0);
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        size += 1;
        match expression {
            Expr::Name(found) | Expr::Apply(found, _) if found == name => uses += 1,
            _ => {}
        }
        match expression {
            Expr::Name(_) | Expr::Number(_) => {}
            Expr::Apply(_, children) | Expr::Block(children) => pending.extend(children),
            Expr::Unary(_, child) => pending.push(child),
            Expr::Binary(_, left, right) => pending.extend([&**left, &**right]),
            Expr::Conditional(test, yes, no) => pending.extend([&**test, &**yes, &**no]),
            Expr::Quantified(_, declarations, body) => {
                pending.extend(declarations.iter().map(|declaration| &declaration.domain));
                pending.push(body);
            }
        }
    }
    (size, uses)
}

/// Refuses a fact, pred, fun, assertion or command higher than `MAX_HEIGHT`
/// once calls are resolved, the body of each pred or fun counted at its
/// calls. Resolution turns `name[a, b]` into box joins and signature facts
/// add `this.`, so the trees parsing bounded can have grown.
fn check_expanded_heights(module: &Module) -> Result<(), Error> {
    let mut heights = BTreeMap::new();
    let mut visiting = BTreeSet::new();
    for name in module.predicates.keys() {
        expanded_height(module, name, &mut heights, &mut visiting)?;
    }
    let mut called = |name: &str| match heights.get(name) {
        Some(height) => Ok(*height),
        None => Ok(0),
    };
    let roots = module
        .facts
        .iter()
        .chain(module.assertions.values())
        .chain(module.commands.iter().map(|command| &command.body));
    for root in roots {
        height(root, &mut called)?;
    }
    Ok(())
}

/// The height of a pred or fun with the bodies of the ones it calls counted
/// at their calls. A recursive call counts nothing: type checking refuses
/// it. Each call along the chain adds a level, so a chain longer than
/// `MAX_HEIGHT` is refused before this recursion grows with it.
fn expanded_height(
    module: &Module,
    name: &str,
    heights: &mut BTreeMap<String, usize>,
    visiting: &mut BTreeSet<String>,
) -> Result<usize, Error> {
    let Some(predicate) = module.predicates.get(name) else {
        return Ok(0);
    };
    if let Some(height) = heights.get(name) {
        return Ok(*height);
    }
    if visiting.len() >= MAX_HEIGHT {
        return Err(too_high());
    }
    if !visiting.insert(name.to_owned()) {
        return Ok(0);
    }
    let mut called = |callee: &str| expanded_height(module, callee, heights, visiting);
    let mut highest = 0;
    for root in predicate
        .params
        .iter()
        .map(|param| &param.domain)
        .chain([&predicate.body])
    {
        highest = highest.max(height(root, &mut called)?);
    }
    visiting.remove(name);
    heights.insert(name.to_owned(), highest);
    Ok(highest)
}
