use super::vocabulary::{LocalizedText, Vocabulary, parse_document};
use super::{Error, Expectation, Parser};
use crate::ParseDiagnostic;
use std::collections::{BTreeMap, BTreeSet};

/// The property declarations a `rule` in a model can hold (plan 0164).
pub(super) const RULE_PROPERTIES: &[&str] = &[
    "invariant",
    "reachable",
    "deadlock",
    "transition",
    "eventually",
    "leads_to",
    "until",
    "unless",
];

/// The marker of a property checked only where a config selects it (#304).
pub(super) const UNCHECKED: &str = "unchecked";

/// A `rule` written in a model, with the properties declared inside it.
#[derive(Clone, Debug)]
pub struct ModelRule {
    pub id: String,
    /// Character offset of the `rule` keyword.
    pub offset: usize,
    pub context: Option<String>,
    pub text: LocalizedText,
    pub terms: Vec<String>,
    pub checks: Vec<RuleCheck>,
}

/// A property declared inside a model's `rule`, with its expected verdict.
#[derive(Clone, Debug)]
pub struct RuleCheck {
    pub name: String,
    /// Character offset of the property's keyword.
    pub offset: usize,
    pub expect: Expectation,
}

/// A rule while its block is open: fields may still follow.
pub(super) struct OpenRule {
    id: String,
    offset: usize,
    context: Option<String>,
    text: Option<LocalizedText>,
    terms: Option<Vec<String>>,
    pub(super) checks: Vec<RuleCheck>,
}

impl OpenRule {
    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

/// The rules of a model or composition root as a specification module whose
/// claims check the model at `model`, the path the specification names it by.
pub fn embedded_specification(source: &str, model: &str) -> Result<Specification, ParseDiagnostic> {
    let (rules, symbols) = model_rules(source)?;
    let rules = rules
        .into_iter()
        .map(|rule| Rule {
            id: rule.id,
            offset: rule.offset,
            context: rule.context,
            text: rule.text,
            terms: rule.terms,
            claims: rule
                .checks
                .into_iter()
                .map(|check| Claim {
                    model: model.to_owned(),
                    check: check.name,
                    expect: check.expect.as_str().to_owned(),
                    integration: false,
                    offset: check.offset,
                })
                .collect(),
            clauses: Vec::new(),
            unformalized: None,
            law: None,
        })
        .collect();
    Ok(Specification {
        vocabulary: Vocabulary {
            id: String::new(),
            name: LocalizedText::new(),
            terms: Vec::new(),
        },
        imports: Vec::new(),
        model: model.to_owned(),
        facade: None,
        symbols,
        domains: Vec::new(),
        rules,
        groundings: Vec::new(),
    })
}

/// The error for a declaration inside a rule, or a rule left open.
pub(super) fn rule_misplaced(id: &str, kind: &str) -> String {
    if kind.is_empty() {
        format!("{id}: rule is not closed")
    } else {
        format!("{id}: a rule holds only properties, not {kind:?} (is the rule not closed?)")
    }
}

/// Read the `rule` blocks of a model or composition root without checking
/// the model: the rules, then the specification symbols they define and use.
pub fn model_rules(source: &str) -> Result<(Vec<ModelRule>, Vec<Symbol>), ParseDiagnostic> {
    parse_document(source, |parser| {
        let rules = parser.embedded_rules()?;
        Ok((rules, std::mem::take(&mut parser.locations.spec_symbols)))
    })
}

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
    /// Present when the rule was declared as a `law` (plan 0145).
    pub law: Option<LawRecord>,
}

/// What a `law` adds to a rule: where it comes from, what it does not
/// establish, and examples its claim must reject or admit (plan 0145).
pub struct LawRecord {
    pub authority: LocalizedText,
    pub assumes: Option<LocalizedText>,
    pub limits: LocalizedText,
    pub examples: Vec<LawExample>,
}

/// Relation values by name, each a list of tuples of atom names.
pub type ExampleValues = Vec<(String, Vec<Vec<String>>)>;

pub struct LawExample {
    pub name: String,
    /// `rejects` or `admits`.
    pub expect: &'static str,
    pub body: ExampleBody,
    pub offset: usize,
}

pub enum ExampleBody {
    State(ExampleValues),
    Step {
        action: String,
        args: Vec<(String, String)>,
        before: ExampleValues,
        after: ExampleValues,
    },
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

    /// A rule ID after `rule`: `#dotted.id`, a quoted legacy ID, or `#LEGACY-ID`.
    fn rule_id(&mut self, offset: usize) -> Result<String, Error> {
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
        Ok(id)
    }

    /// `rule #id {` in a model, and the fields before its first property.
    pub(super) fn rule_open(&mut self) -> Result<OpenRule, Error> {
        let offset = self.offsets[self.position];
        self.expect("rule")?;
        let id_offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let id = self.rule_id(id_offset)?;
        self.expect("{")?;
        let mut rule = OpenRule {
            id,
            offset,
            context: None,
            text: None,
            terms: None,
            checks: Vec::new(),
        };
        self.rule_fields(&mut rule)?;
        Ok(rule)
    }

    /// `context = …`, `text = …` and `terms = […]` inside an open rule.
    pub(super) fn rule_fields(&mut self, rule: &mut OpenRule) -> Result<(), Error> {
        while matches!(self.peek(), "context" | "text" | "terms")
            && self
                .tokens
                .get(self.position + 1)
                .is_some_and(|token| token == "=")
        {
            let field = self.peek().to_owned();
            self.position += 2;
            let duplicate = match field.as_str() {
                "context" => rule
                    .context
                    .replace(self.spec_id("context", false)?)
                    .is_some(),
                "text" => rule.text.replace(self.localized_text()?).is_some(),
                _ => rule
                    .terms
                    .replace(self.spec_list(|parser| parser.spec_id("term", false))?)
                    .is_some(),
            };
            if duplicate {
                return Err(Error::syntax(format!("{}: duplicate {field}", rule.id)));
            }
        }
        Ok(())
    }

    /// The `}` that ends a rule: it must name what it claims.
    pub(super) fn rule_close(rule: OpenRule) -> Result<ModelRule, Error> {
        let id = rule.id;
        if rule.checks.is_empty() {
            return Err(Error::syntax(format!(
                "{id}: a rule in a model holds at least one property"
            )));
        }
        let text = rule
            .text
            .ok_or_else(|| Error::syntax(format!("{id}: missing text")))?;
        let terms = rule
            .terms
            .filter(|terms| !terms.is_empty())
            .ok_or_else(|| Error::syntax(format!("{id}: expected at least one term")))?;
        Ok(ModelRule {
            id,
            offset: rule.offset,
            context: rule.context,
            text,
            terms,
            checks: rule.checks,
        })
    }

    /// Whether a property declaration starts here, with or without the
    /// `unchecked` marker (#304).
    pub(super) fn property_starts(&self) -> bool {
        self.property_starts_at(0)
    }
    fn property_starts_at(&self, ahead: usize) -> bool {
        let (keyword, at) = match self.peek_at(ahead) {
            UNCHECKED => (self.peek_at(ahead + 1), ahead + 1),
            keyword => (keyword, ahead),
        };
        // `deadlock D unless { … }` continues a property; `unless U` starts
        // one (#323).
        RULE_PROPERTIES.contains(&keyword) && !(keyword == "unless" && self.peek_at(at + 1) == "{")
    }

    /// Whether `unchecked` here marks the property that follows it on the
    /// same line (#304). After a list's trailing `|`, that makes it the
    /// marker; a member named `unchecked` ends its line.
    pub(super) fn marker_on_line(&self) -> bool {
        self.marker_on_line_at(0)
    }
    /// `marker_on_line` for the token `ahead` tokens after this one.
    pub(super) fn marker_on_line_at(&self, ahead: usize) -> bool {
        if self.peek_at(ahead) != UNCHECKED || !self.property_starts_at(ahead) {
            return false;
        }
        let (Some(&at), Some(&next)) = (
            self.offsets.get(self.position + ahead),
            self.offsets.get(self.position + ahead + 1),
        ) else {
            return false;
        };
        let first_break = self.newlines.partition_point(|&line| line < at);
        at < next
            && self
                .newlines
                .get(first_break)
                .is_none_or(|&line| line > next)
    }

    /// Reads the `unchecked` marker (#304) when it is here: whether it was.
    /// A marker before anything but a property is an error at the marker.
    pub(super) fn unchecked_marker(&mut self) -> Result<bool, Error> {
        if self.peek() != UNCHECKED {
            return Ok(false);
        }
        let marked = self.peek_at(1);
        if !RULE_PROPERTIES.contains(&marked) {
            return Err(Error::syntax(format!(
                "unchecked marks a property (invariant, reachable, transition, eventually, leads_to or deadlock), not {marked:?}"
            )));
        }
        self.position += 1;
        Ok(true)
    }

    /// Top-level `rule` blocks, skipping everything else by bracket depth.
    fn embedded_rules(&mut self) -> Result<Vec<ModelRule>, Error> {
        let mut rules = Vec::new();
        let mut depth = 0usize;
        // The depth of a root model's body, `model NAME { … }`, whose rules
        // are the model's.
        let mut top = 0usize;
        while !self.peek().is_empty() {
            if depth == top && self.peek() == "model" {
                let name = self.position + if self.peek_at(1) == "#" { 2 } else { 1 };
                if self.tokens.get(name + 1).is_some_and(|token| token == "{") {
                    self.position = name + 2;
                    depth += 1;
                    top = depth;
                    continue;
                }
            }
            if depth > top || self.peek() != "rule" {
                match self.peek() {
                    "{" | "(" | "[" => depth += 1,
                    "}" | ")" | "]" => {
                        depth = depth.saturating_sub(1);
                        top = top.min(depth);
                    }
                    _ => {}
                }
                self.position += 1;
                continue;
            }
            let mut rule = self.rule_open()?;
            loop {
                self.rule_fields(&mut rule)?;
                if self.take("}") {
                    break;
                }
                if !self.property_starts() {
                    return Err(Error::syntax(rule_misplaced(&rule.id, self.peek())));
                }
                self.unchecked_marker()?;
                let offset = self.offsets.get(self.position).copied().unwrap_or_default();
                let kind = self.peek().to_owned();
                self.position += 1;
                if kind == "eventually" {
                    self.take_always();
                }
                let name = self.symbol_name()?;
                if self.peek() == "(" {
                    self.skip_group();
                }
                let reachable = kind == "reachable";
                let mut expectations = BTreeMap::new();
                self.expectation(&name, reachable, &mut expectations)?;
                let expect = expectations.remove(&name).unwrap_or(if reachable {
                    Expectation::Reachable
                } else {
                    Expectation::Holds
                });
                rule.checks.push(RuleCheck {
                    name,
                    offset,
                    expect,
                });
                while !self.peek().is_empty() && self.peek() != "}" && !self.property_starts() {
                    self.skip_group();
                }
            }
            rules.push(Self::rule_close(rule)?);
        }
        Ok(rules)
    }

    /// One token, or a whole bracketed group.
    fn skip_group(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                "" => return,
                "{" | "(" | "[" => depth += 1,
                "}" | ")" | "]" => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.position += 1;
            if depth == 0 {
                return;
            }
        }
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
                .find(|kind| self.take(kind))
                .or_else(|| self.take("law").then_some("rule"));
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
            kind @ ("rule" | "law") => {
                let mut rule = self.spec_rule(model, kind == "law")?;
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

    fn spec_rule(&mut self, model: &str, law: bool) -> Result<Rule, Error> {
        let owner_offset = self.offsets[self.position - 1];
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let id = self.rule_id(offset)?;
        self.expect("{")?;
        let mut fields = BTreeSet::new();
        let (mut context, mut text, mut terms, mut unformalized) = (None, None, None, None);
        let (mut claims, mut clauses) = (Vec::new(), Vec::new());
        let (mut authority, mut assumes, mut limits) = (None, None, None);
        let mut examples: Vec<LawExample> = Vec::new();
        while !self.take("}") {
            if self.peek() == "claim" || self.peek() == "integration" {
                let integration = self.take("integration");
                if !integration {
                    self.expect("claim")?;
                }
                if law && (integration || !claims.is_empty()) {
                    return Err(Error::syntax(format!(
                        "{id}: a law has exactly one claim, not an integration"
                    )));
                }
                claims.push(self.spec_claim(model, integration)?);
            } else if !law && self.take("clause") {
                clauses.push(self.spec_clause(model)?);
            } else if law && matches!(self.peek(), "rejects" | "admits") {
                let example = self.law_example()?;
                if examples.iter().any(|other| other.name == example.name) {
                    return Err(Error::syntax(format!(
                        "{id}: duplicate example {:?}",
                        example.name
                    )));
                }
                examples.push(example);
            } else {
                match self.spec_field(&mut fields)?.as_str() {
                    "context" => context = Some(self.spec_id("context", false)?),
                    "text" => text = Some(self.localized_text()?),
                    "terms" => {
                        terms = Some(self.spec_list(|parser| parser.spec_id("term", false))?)
                    }
                    "unformalized" => unformalized = Some(self.vocabulary_text()?),
                    "authority" if law => authority = Some(self.localized_text()?),
                    "assumes" if law => assumes = Some(self.localized_text()?),
                    "limits" if law => limits = Some(self.localized_text()?),
                    field => {
                        let kind = if law { "law" } else { "rule" };
                        return Err(Error::syntax(format!("{id}: unknown {kind} field {field}")));
                    }
                }
            }
        }
        let law = if law {
            if !examples.is_empty() && claims.is_empty() {
                return Err(Error::syntax(format!("{id}: examples need a claim")));
            }
            Some(LawRecord {
                authority: authority
                    .ok_or_else(|| Error::syntax(format!("{id}: a law needs an authority")))?,
                assumes,
                limits: limits
                    .ok_or_else(|| Error::syntax(format!("{id}: a law needs its limits")))?,
                examples,
            })
        } else {
            None
        };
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
            law,
        })
    }

    /// `rejects "name" { state { ... } }` or
    /// `admits "name" { step action(arg = atom, ...) { before { ... } after { ... } } }`.
    fn law_example(&mut self) -> Result<LawExample, Error> {
        let offset = self.offsets.get(self.position).copied().unwrap_or_default();
        let expect = if self.take("rejects") {
            "rejects"
        } else {
            self.expect("admits")?;
            "admits"
        };
        let name = self.vocabulary_text()?;
        self.expect("{")?;
        let body = if self.take("state") {
            ExampleBody::State(self.example_values()?)
        } else if self.take("step") {
            let action = self.symbol_name()?;
            self.expect("(")?;
            let mut args: Vec<(String, String)> = Vec::new();
            while !self.take(")") {
                let param = self.name()?;
                self.expect("=")?;
                let atom = self.example_atom()?;
                if args.iter().any(|(other, _)| *other == param) {
                    return Err(Error::syntax(format!("duplicate argument {param}")));
                }
                args.push((param, atom));
                if self.take(")") {
                    break;
                }
                self.expect(",")?;
            }
            self.expect("{")?;
            self.expect("before")?;
            let before = self.example_values()?;
            self.expect("after")?;
            let after = self.example_values()?;
            self.expect("}")?;
            ExampleBody::Step {
                action,
                args,
                before,
                after,
            }
        } else {
            return Err(Error::syntax(format!(
                "example {name:?}: expected state or step"
            )));
        };
        self.expect("}")?;
        Ok(LawExample {
            name,
            expect,
            body,
            offset,
        })
    }

    /// `{ var = value, ... }`: at least one relation, each given once.
    fn example_values(&mut self) -> Result<ExampleValues, Error> {
        self.expect("{")?;
        let mut values: ExampleValues = Vec::new();
        while !self.take("}") {
            let relation = self.symbol_name()?;
            self.expect("=")?;
            let tuples = self.example_value()?;
            if values.iter().any(|(other, _)| *other == relation) {
                return Err(Error::syntax(format!("{relation} is given twice")));
            }
            values.push((relation, tuples));
            self.take(",");
        }
        if values.is_empty() {
            return Err(Error::syntax(
                "an example state gives at least one relation",
            ));
        }
        Ok(values)
    }

    /// `none`, or tuples `a` / `a -> b` joined by `+`.
    fn example_value(&mut self) -> Result<Vec<Vec<String>>, Error> {
        if self.take("none") {
            return Ok(Vec::new());
        }
        let mut tuples = Vec::new();
        loop {
            let mut tuple = vec![self.example_atom()?];
            if self.take("->") {
                tuple.push(self.example_atom()?);
                if self.peek() == "->" {
                    return Err(Error::syntax("an example tuple has at most two atoms"));
                }
            }
            tuples.push(tuple);
            if !self.take("+") {
                return Ok(tuples);
            }
        }
    }

    fn example_atom(&mut self) -> Result<String, Error> {
        if self.peek() == "-" || self.peek().parse::<i64>().is_ok() {
            return Ok(self.signed()?.to_string());
        }
        self.name()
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
