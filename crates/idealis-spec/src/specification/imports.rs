use super::{Module, SpecificationIndex, SymbolSite, symbol_site};
use idealis_syntax::Specification;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Key = (&'static str, String);
type Scope = BTreeMap<Key, usize>;

struct ImportSite {
    target: usize,
    key: Key,
    site: SymbolSite,
}

pub(super) fn select(modules: &mut [Module], index: &mut SpecificationIndex) -> Result<(), String> {
    let mut imports = Vec::new();
    let scopes = scopes(modules, &mut imports)?;
    for (module, scope) in modules.iter().zip(&scopes) {
        validate_references(module, scope)?;
    }
    let mut active = vec![BTreeMap::new(); modules.len()];
    let mut queue: VecDeque<_> = scopes[0]
        .iter()
        .map(|(key, &module)| (module, key.clone(), true))
        .collect();
    while let Some((module, key, expand)) = queue.pop_front() {
        match active[module].get(&key) {
            Some(true) => continue,
            Some(false) if !expand => continue,
            _ => {
                active[module].insert(key.clone(), expand);
            }
        }
        for (kind, id, expand) in dependencies(&modules[module].spec, &key, expand) {
            let key = (kind, id);
            let binding = scopes[module][&key];
            queue.push_back((binding, key, expand));
        }
    }
    for import in imports {
        if active[import.target].contains_key(&import.key) {
            index.add(import.key.0, import.key.1, import.site, false);
        }
    }
    for (id, (module, names)) in modules.iter_mut().zip(&active).enumerate() {
        let scope = &scopes[id];
        let has = |kind, name: &String| names.contains_key(&(kind, name.clone()));
        module.spec.domains.retain_mut(|domain| {
            domain
                .contexts
                .retain(|context| has("context", &context.id));
            has("domain", &domain.id)
        });
        module
            .spec
            .vocabulary
            .terms
            .retain(|term| has("term", &term.id));
        module.spec.rules.retain(|rule| has("rule", &rule.id));
        module.spec.groundings.retain(|grounding| {
            if let Some(name) = &grounding.id {
                return has("grounding", name);
            }
            id == 0
                || grounding
                    .context
                    .as_ref()
                    .is_some_and(|context| names.get(&("context", context.clone())) == Some(&true))
        });
        let retained_owners: BTreeSet<_> = module
            .spec
            .rules
            .iter()
            .map(|rule| rule.offset)
            .chain(
                module
                    .spec
                    .groundings
                    .iter()
                    .map(|grounding| grounding.offset),
            )
            .collect();
        let default_model = &module.spec.model;
        let uses_default_model = module.spec.rules.iter().any(|rule| {
            rule.claims
                .iter()
                .chain(
                    rule.clauses
                        .iter()
                        .filter_map(|clause| clause.claim.as_ref()),
                )
                .any(|claim| &claim.model == default_model)
        }) || module
            .spec
            .groundings
            .iter()
            .any(|grounding| &grounding.model == default_model);
        module.spec.symbols.retain(|symbol| {
            if symbol
                .owner_offset
                .is_some_and(|offset| !retained_owners.contains(&offset))
            {
                return false;
            }
            if id != 0
                && symbol.kind == "model"
                && &symbol.id == default_model
                && !uses_default_model
            {
                return false;
            }
            let key = (symbol.kind, symbol.id.clone());
            if is_declaration(symbol.kind) {
                if symbol.definition {
                    names.contains_key(&key)
                } else {
                    scope
                        .get(&key)
                        .is_some_and(|&owner| active[owner].contains_key(&key))
                }
            } else {
                id == 0 || !names.is_empty()
            }
        });
    }
    Ok(())
}

fn is_declaration(kind: &str) -> bool {
    matches!(kind, "domain" | "context" | "term" | "rule" | "grounding")
}

fn scopes(modules: &[Module], imports: &mut Vec<ImportSite>) -> Result<Vec<Scope>, String> {
    let locals: Vec<Scope> = modules
        .iter()
        .enumerate()
        .map(|(id, module)| {
            module
                .spec
                .symbols
                .iter()
                .filter(|symbol| symbol.definition && is_declaration(symbol.kind))
                .map(|symbol| ((symbol.kind, symbol.id.clone()), id))
                .collect()
        })
        .collect();
    modules
        .iter()
        .enumerate()
        .map(|(id, module)| {
            let mut scope = locals[id].clone();
            for (import, &target) in module.spec.imports.iter().zip(&module.dependencies) {
                for name in &import.names {
                    let site = symbol_site(&module.path, &module.source, name.offset);
                    let location =
                        || format!("{}:{}:{}", site.file.display(), site.line, site.column);
                    let mut matches = locals[target].keys().filter(|(kind, candidate)| {
                        name.id == *candidate
                            && name.kind.is_none_or(|requested| requested == *kind)
                    });
                    let Some(key) = matches.next() else {
                        return Err(format!(
                            "{}: {} does not define {}",
                            location(),
                            import.path,
                            name.id
                        ));
                    };
                    if matches.next().is_some() {
                        return Err(format!(
                            "{}: ambiguous import {}; specify its kind",
                            location(),
                            name.id
                        ));
                    }
                    if scope.insert(key.clone(), target).is_some() {
                        return Err(format!(
                            "{}: duplicate binding {} {}",
                            location(),
                            key.0,
                            key.1
                        ));
                    }
                    imports.push(ImportSite {
                        target,
                        key: key.clone(),
                        site,
                    });
                }
            }
            Ok(scope)
        })
        .collect()
}

fn validate_references(module: &Module, scope: &Scope) -> Result<(), String> {
    let check = |kind, id: &String, offset| {
        if scope.contains_key(&(kind, id.clone())) {
            Ok(())
        } else {
            let site = symbol_site(&module.path, &module.source, offset);
            Err(format!(
                "{}:{}:{}: {kind} {id} is not in scope",
                site.file.display(),
                site.line,
                site.column,
            ))
        }
    };
    for symbol in &module.spec.symbols {
        if !symbol.definition && is_declaration(symbol.kind) {
            check(symbol.kind, &symbol.id, symbol.offset)?;
        }
    }
    for term in &module.spec.vocabulary.terms {
        let offset = module
            .spec
            .symbols
            .iter()
            .find(|symbol| symbol.kind == "term" && symbol.definition && symbol.id == term.id)
            .map_or(0, |symbol| symbol.offset);
        for id in term
            .input
            .iter()
            .chain(&term.output)
            .chain(&term.compared_with)
        {
            check("term", id, offset)?;
        }
    }
    Ok(())
}

fn dependencies(
    spec: &Specification,
    key: &Key,
    expand: bool,
) -> Vec<(&'static str, String, bool)> {
    let mut links = Vec::new();
    let id = &key.1;
    match key.0 {
        "domain" if expand => {
            let domain = spec
                .domains
                .iter()
                .find(|domain| &domain.id == id)
                .expect("local domain");
            links.extend(
                domain
                    .contexts
                    .iter()
                    .map(|context| ("context", context.id.clone(), true)),
            );
        }
        "context" => {
            let owner = spec
                .domains
                .iter()
                .find(|domain| domain.contexts.iter().any(|context| &context.id == id))
                .expect("context owner");
            links.push(("domain", owner.id.clone(), false));
            if expand {
                links.extend(
                    spec.vocabulary
                        .terms
                        .iter()
                        .filter(|term| term.context.as_ref() == Some(id))
                        .map(|term| ("term", term.id.clone(), true)),
                );
                links.extend(
                    spec.rules
                        .iter()
                        .filter(|rule| rule.context.as_ref() == Some(id))
                        .map(|rule| ("rule", rule.id.clone(), true)),
                );
                links.extend(
                    spec.groundings
                        .iter()
                        .filter(|grounding| grounding.context.as_ref() == Some(id))
                        .filter_map(|grounding| grounding.id.as_ref())
                        .map(|id| ("grounding", id.clone(), true)),
                );
            }
        }
        "term" => {
            let term = spec
                .vocabulary
                .terms
                .iter()
                .find(|term| &term.id == id)
                .expect("local term");
            links.extend(
                term.context
                    .iter()
                    .map(|context| ("context", context.clone(), false)),
            );
            links.extend(
                term.input
                    .iter()
                    .chain(&term.output)
                    .chain(&term.compared_with)
                    .map(|id| ("term", id.clone(), true)),
            );
        }
        "rule" => {
            let rule = spec
                .rules
                .iter()
                .find(|rule| &rule.id == id)
                .expect("local rule");
            links.extend(
                rule.context
                    .iter()
                    .map(|context| ("context", context.clone(), false)),
            );
            links.extend(rule.terms.iter().map(|id| ("term", id.clone(), true)));
        }
        "grounding" => {
            let grounding = spec
                .groundings
                .iter()
                .find(|grounding| grounding.id.as_ref() == Some(id))
                .expect("local grounding");
            links.extend(
                grounding
                    .context
                    .iter()
                    .map(|context| ("context", context.clone(), false)),
            );
        }
        _ => {}
    }
    links
}
