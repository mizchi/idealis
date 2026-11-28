use super::vocabulary::{LocalizedText, Vocabulary, parse_document};
use super::{Error, Parser};
use crate::ParseDiagnostic;
use std::collections::BTreeSet;

pub struct Specification {
    pub vocabulary: Vocabulary,
    pub imports: Vec<Import>,
    pub model: String,
    pub facade: Option<String>,
    pub symbols: Vec<Symbol>,
    pub domains: Vec<Domain>,
    pub rules: Vec<Rule>,
    pub groundings: Vec<Grounding>,
}

pub struct Import {
    pub path: String,
    pub names: Vec<ImportName>,
}

pub struct ImportName {
    pub kind: Option<&'static str>,
    pub id: String,
    pub offset: usize,
}

pub struct Symbol {
    pub kind: &'static str,
    pub id: String,
    pub offset: usize,
    pub definition: bool,
    pub owner_offset: Option<usize>,
}

pub struct Domain {
    pub id: String,
    pub name: LocalizedText,
    pub contexts: Vec<Context>,
}

pub struct Context {
    pub id: String,
    pub name: LocalizedText,
    pub models: Vec<String>,
}

pub struct Rule {
    pub id: String,
    pub offset: usize,
    pub context: Option<String>,
    pub text: LocalizedText,
    pub terms: Vec<String>,
    pub claims: Vec<Claim>,
    pub clauses: Vec<Clause>,
    pub unformalized: Option<String>,
}

pub struct Claim {
    pub model: String,
    pub check: String,
    pub expect: String,
    pub integration: bool,
    pub offset: usize,
}

pub struct Clause {
    pub id: String,
    pub offset: usize,
    pub text: LocalizedText,
    pub claim: Option<Claim>,
    pub reviewed: Option<String>,
}

pub struct Grounding {
    pub id: Option<String>,
    pub offset: usize,
    pub model: String,
    pub context: Option<String>,
    pub implementation: (String, String),
    pub test: (String, String),
}

pub fn parse_specification(source: &str) -> Result<Specification, ParseDiagnostic> {
    let mut spec = parse_specification_module(source)?;
    if !spec.imports.is_empty() {
        return Err(ParseDiagnostic {
            error: Error::syntax("specification imports require a file loader"),
            offset: None,
        });
    }
    spec.link()?;
    Ok(spec)
}

pub fn parse_specification_module(source: &str) -> Result<Specification, ParseDiagnostic> {
    parse_document(source, Parser::specification)
}

impl Parser {
    fn spec_id(&mut self, kind: &'static str, definition: bool) -> Result<String, Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let id = self.term_id()?;
        self.locations.spec_symbols.push(Symbol {
            kind,
            id: id.clone(),
            offset,
            definition,
            owner_offset: None,
        });
        Ok(id)
    }

    fn specification(&mut self) -> Result<Specification, Error> {
        let mut imports = Vec::new();
        while self.take("import") {
            imports.push(self.spec_import()?);
        }
        self.expect("specification")?;
        let id = self.spec_id("specification", true)?;
        self.expect("{")?;
        let name = self.spec_name()?;
        self.expect("model")?;
        self.expect("=")?;
        let model = self.spec_model_path()?;
        let mut spec = Specification {
            vocabulary: Vocabulary {
                id,
                name,
                terms: Vec::new(),
            },
            imports,
            model: model.clone(),
            facade: None,
            domains: Vec::new(),
            rules: Vec::new(),
            groundings: Vec::new(),
            symbols: Vec::new(),
        };
        while !self.take("}") {
            if self.take("facade") {
                self.expect("=")?;
                let path = self.spec_model_path()?;
                if spec.facade.replace(path).is_some() {
                    return Err(Error::syntax("duplicate facade"));
                }
            } else if self.take("domain") {
                let domain = self.spec_domain(&model, &mut spec)?;
                spec.domains.push(domain);
            } else {
                self.spec_item(&model, &mut spec, None)?;
            }
        }
        if !self.peek().is_empty() {
            return Err(Error::syntax("expected end of specification"));
        }
        spec.symbols = std::mem::take(&mut self.locations.spec_symbols);
        Ok(spec)
    }

    fn spec_import(&mut self) -> Result<Import, Error> {
        self.expect("{")?;
        let mut names = Vec::new();
        while !self.take("}") {
            let kind = ["domain", "context", "term", "rule", "grounding"]
                .into_iter()
                .find(|kind| self.take(kind));
            let offset = self.offsets.get(self.position).copied().unwrap_or_default();
            let id = if self.peek() == "#" {
                self.hash_id()?
            } else if self.peek().starts_with('"') {
                self.vocabulary_text()?
            } else {
                self.name()?
            };
            names.push(ImportName { kind, id, offset });
            if self.take("}") {
                break;
            }
            self.expect(",")?;
        }
        if names.is_empty() {
            return Err(Error::syntax("an import needs at least one name"));
        }
        self.expect("from")?;
        let path = self.vocabulary_text()?;
        Ok(Import { path, names })
    }

    fn spec_item(
        &mut self,
        model: &str,
        spec: &mut Specification,
        owner: Option<&str>,
    ) -> Result<(), Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let start = self.locations.spec_symbols.len();
        match self.name()?.as_str() {
            "term" => {
                let mut term = self.vocabulary_term(offset)?;
                term.context = owner.map(str::to_owned);
                self.locations.spec_symbols.push(Symbol {
                    kind: "term",
                    id: term.id.clone(),
                    offset,
                    definition: true,
                    owner_offset: None,
                });
                spec.vocabulary.terms.push(term);
            }
            "rule" => {
                let mut rule = self.spec_rule(model)?;
                inherit_context(&mut rule.context, owner)?;
                spec.rules.push(rule);
            }
            "grounding" => {
                let mut grounding = self.spec_grounding(model)?;
                inherit_context(&mut grounding.context, owner)?;
                spec.groundings.push(grounding);
            }
            field => {
                return Err(Error::syntax(format!(
                    "unknown specification declaration {field}"
                )));
            }
        }
        for symbol in &mut self.locations.spec_symbols[start..] {
            if !symbol.definition {
                symbol.owner_offset = Some(offset);
            }
        }
        Ok(())
    }

    fn spec_model_path(&mut self) -> Result<String, Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let path = self.vocabulary_text()?;
        self.locations.spec_symbols.push(Symbol {
            kind: "model",
            id: path.clone(),
            offset,
            definition: false,
            owner_offset: None,
        });
        Ok(path)
    }

    fn spec_name(&mut self) -> Result<LocalizedText, Error> {
        self.expect("name")?;
        self.expect("=")?;
        self.localized_text()
    }

    fn spec_domain(&mut self, model: &str, spec: &mut Specification) -> Result<Domain, Error> {
        let id = self.spec_id("domain", true)?;
        self.expect("{")?;
        let name = self.spec_name()?;
        let mut contexts = Vec::new();
        while !self.take("}") {
            self.expect("context")?;
            let id = self.spec_id("context", true)?;
            self.expect("{")?;
            let name = self.spec_name()?;
            self.expect("models")?;
            self.expect("=")?;
            let models = self.spec_list(Self::symbol_name)?;
            while !self.take("}") {
                self.spec_item(model, spec, Some(&id))?;
            }
            if models.is_empty() {
                return Err(Error::syntax(format!(
                    "context {id} needs at least one model"
                )));
            }
            contexts.push(Context { id, name, models });
        }
        if contexts.is_empty() {
            return Err(Error::syntax(format!(
                "domain {id} needs at least one context"
            )));
        }
        Ok(Domain { id, name, contexts })
    }

    fn spec_rule(&mut self, model: &str) -> Result<Rule, Error> {
        let owner_offset = self.offsets[self.position - 1];
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let marked = self.peek() == "#";
        let id = if marked {
            self.hash_id()?
        } else {
            self.vocabulary_text()?
        };
        let legacy_id = id.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            && id.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            });
        if !(legacy_id || (marked && crate::valid_term_id(&id))) {
            return Err(Error::syntax(format!("invalid rule ID {id:?}")));
        }
        self.locations.spec_symbols.push(Symbol {
            kind: "rule",
            id: id.clone(),
            offset,
            definition: true,
            owner_offset: None,
        });
        self.expect("{")?;
        let mut fields = BTreeSet::new();
        let (mut context, mut text, mut terms, mut unformalized) = (None, None, None, None);
        let (mut claims, mut clauses) = (Vec::new(), Vec::new());
        while !self.take("}") {
            if self.peek() == "claim" || self.peek() == "integration" {
                let integration = self.take("integration");
                if !integration {
                    self.expect("claim")?;
                }
                claims.push(self.spec_claim(model, integration)?);
            } else if self.take("clause") {
                clauses.push(self.spec_clause(model)?);
            } else {
                match self.spec_field(&mut fields)?.as_str() {
                    "context" => context = Some(self.spec_id("context", false)?),
                    "text" => text = Some(self.localized_text()?),
                    "terms" => {
                        terms = Some(self.spec_list(|parser| parser.spec_id("term", false))?)
                    }
                    "unformalized" => unformalized = Some(self.vocabulary_text()?),
                    field => {
                        return Err(Error::syntax(format!("{id}: unknown rule field {field}")));
                    }
                }
            }
        }
        if claims.is_empty()
            && clauses.iter().all(|clause| clause.claim.is_none())
            && unformalized.is_none()
        {
            return Err(Error::syntax(format!(
                "{id}: expected a claim or unformalized reason"
            )));
        }
        let text = text.ok_or_else(|| Error::syntax(format!("{id}: missing text")))?;
        let terms = terms
            .filter(|terms| !terms.is_empty())
            .ok_or_else(|| Error::syntax(format!("{id}: expected at least one term")))?;
        Ok(Rule {
            id,
            offset: owner_offset,
            context,
            text,
            terms,
            claims,
            clauses,
            unformalized,
        })
    }

    fn spec_claim(&mut self, default_model: &str, integration: bool) -> Result<Claim, Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let model = if integration {
            String::new()
        } else if self.peek().starts_with('"') {
            self.vocabulary_text()?
        } else {
            default_model.to_owned()
        };
        let check = self.symbol_name()?;
        let expect = self.peek().to_owned();
        if !matches!(
            expect.as_str(),
            "holds" | "violated" | "reachable" | "unreachable"
        ) {
            return Err(Error::syntax(format!("invalid expectation {expect:?}")));
        }
        self.position += 1;
        Ok(Claim {
            model,
            check,
            expect,
            integration,
            offset,
        })
    }

    fn spec_clause(&mut self, model: &str) -> Result<Clause, Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let id = self.term_id()?;
        self.expect("{")?;
        let mut fields = BTreeSet::new();
        let (mut text, mut claim, mut reviewed) = (None, None, None);
        while !self.take("}") {
            if self.peek() == "claim" || self.peek() == "integration" {
                let integration = self.take("integration");
                if !integration {
                    self.expect("claim")?;
                }
                if claim.is_some() {
                    return Err(Error::syntax(format!("{id}: duplicate claim")));
                }
                claim = Some(self.spec_claim(model, integration)?);
                continue;
            }
            match self.spec_field(&mut fields)?.as_str() {
                "text" => text = Some(self.localized_text()?),
                "reviewed" => reviewed = Some(self.vocabulary_text()?),
                field => return Err(Error::syntax(format!("{id}: unknown clause field {field}"))),
            }
        }
        let text = text.ok_or_else(|| Error::syntax(format!("{id}: missing text")))?;
        Ok(Clause {
            id,
            offset,
            text,
            claim,
            reviewed,
        })
    }

    fn spec_grounding(&mut self, default_model: &str) -> Result<Grounding, Error> {
        let offset = self.offsets[self.position - 1];
        let id = if self.peek() == "#" {
            Some(self.spec_id("grounding", true)?)
        } else {
            None
        };
        self.expect("{")?;
        let mut fields = BTreeSet::new();
        let (mut model, mut context, mut implementation, mut test) =
            (default_model.to_owned(), None, None, None);
        while !self.take("}") {
            match self.spec_field(&mut fields)?.as_str() {
                "model" => model = self.vocabulary_text()?,
                "context" => context = Some(self.spec_id("context", false)?),
                "implementation" => implementation = Some(self.reference("symbol")?),
                "test" => test = Some(self.reference("symbol")?),
                field => return Err(Error::syntax(format!("unknown grounding field {field}"))),
            }
        }
        let implementation =
            implementation.ok_or_else(|| Error::syntax("grounding missing implementation"))?;
        let test = test.ok_or_else(|| Error::syntax("grounding missing test"))?;
        Ok(Grounding {
            id,
            offset,
            model,
            context,
            implementation,
            test,
        })
    }

    fn spec_field(&mut self, fields: &mut BTreeSet<String>) -> Result<String, Error> {
        let field = if self.take("model") {
            "model".to_owned()
        } else {
            self.name()?
        };
        if !fields.insert(field.clone()) {
            return Err(Error::syntax(format!("duplicate field {field}")));
        }
        self.expect("=")?;
        Ok(field)
    }
}

fn inherit_context(context: &mut Option<String>, owner: Option<&str>) -> Result<(), Error> {
    if let Some(owner) = owner {
        if context
            .as_deref()
            .is_some_and(|specified| specified != owner)
        {
            return Err(Error::syntax(format!(
                "nested declaration belongs to context {owner}"
            )));
        }
        *context = Some(owner.to_owned());
    }
    Ok(())
}

impl Specification {
    /// Validate links after all imported declarations have been assembled.
    pub fn link(&mut self) -> Result<(), ParseDiagnostic> {
        let diagnostic = |error| ParseDiagnostic {
            error,
            offset: None,
        };
        self.check_references().map_err(diagnostic)?;
        self.vocabulary.check_links()?;
        for rule in &mut self.rules {
            for claim in rule.claims.iter_mut().chain(
                rule.clauses
                    .iter_mut()
                    .filter_map(|clause| clause.claim.as_mut()),
            ) {
                if claim.integration {
                    claim.model = self
                        .facade
                        .clone()
                        .ok_or_else(|| {
                            Error::syntax(format!(
                                "{}: integration requires a facade in the root specification",
                                rule.id
                            ))
                        })
                        .map_err(diagnostic)?;
                }
            }
        }
        Ok(())
    }

    fn check_references(&self) -> Result<(), Error> {
        let mut domains = BTreeSet::new();
        let mut contexts = BTreeSet::new();
        let mut models = BTreeSet::new();
        for domain in &self.domains {
            if !domains.insert(&domain.id) {
                return Err(Error::syntax(format!("duplicate domain {}", domain.id)));
            }
            for context in &domain.contexts {
                if !contexts.insert(&context.id) {
                    return Err(Error::syntax(format!("duplicate context {}", context.id)));
                }
                for model in &context.models {
                    if !models.insert(model) {
                        return Err(Error::syntax(format!(
                            "model {model} is assigned more than once"
                        )));
                    }
                }
            }
        }
        let terms: BTreeSet<_> = self.vocabulary.terms.iter().map(|term| &term.id).collect();
        let mut rules = BTreeSet::new();
        for rule in &self.rules {
            if !rules.insert(&rule.id) {
                return Err(Error::syntax(format!("duplicate rule {}", rule.id)));
            }
            for term in &rule.terms {
                if !terms.contains(term) {
                    return Err(Error::syntax(format!("{}: unknown term {term}", rule.id)));
                }
            }
            let mut clauses = BTreeSet::new();
            for clause in &rule.clauses {
                if !clauses.insert(&clause.id) {
                    return Err(Error::syntax(format!(
                        "{}: duplicate clause {}",
                        rule.id, clause.id
                    )));
                }
            }
        }
        let mut groundings = BTreeSet::new();
        for id in self.groundings.iter().filter_map(|item| item.id.as_ref()) {
            if !groundings.insert(id) {
                return Err(Error::syntax(format!("duplicate grounding {id}")));
            }
        }
        for id in self
            .rules
            .iter()
            .filter_map(|r| r.context.as_ref())
            .chain(self.groundings.iter().filter_map(|g| g.context.as_ref()))
        {
            if !contexts.contains(id) {
                return Err(Error::syntax(format!("unknown context {id}")));
            }
        }
        Ok(())
    }
}
