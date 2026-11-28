use super::{Parser, tokens, valid_definition, valid_language_tag};
use crate::{Error, ParseDiagnostic};
use std::collections::{BTreeMap, BTreeSet};

pub struct Vocabulary {
    pub id: String,
    pub name: LocalizedText,
    pub terms: Vec<VocabularyTerm>,
}

pub type LocalizedText = BTreeMap<String, String>;

pub struct VocabularyTerm {
    pub id: String,
    pub context: Option<String>,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub role: VocabularyRole,
    pub input: Vec<String>,
    pub output: Vec<String>,
    pub compared_with: Vec<String>,
    pub code: Option<(String, String)>,
    pub additional_code: Vec<(String, String)>,
    pub model: Vec<(String, String)>,
    pub group: Option<String>,
    pub aliases: Vec<String>,
    pub avoid: Vec<String>,
    offset: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VocabularyRole {
    Entity,
    State,
    Relation,
    Action,
    Check,
    Concept,
    Verdict,
    Result,
    Logic,
    Language,
    Artifact,
    Parser,
    Compiler,
    Checker,
}

impl VocabularyRole {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "entity" => Self::Entity,
            "state" => Self::State,
            "relation" => Self::Relation,
            "action" => Self::Action,
            "check" => Self::Check,
            "concept" => Self::Concept,
            "verdict" => Self::Verdict,
            "result" => Self::Result,
            "logic" => Self::Logic,
            "language" => Self::Language,
            "artifact" => Self::Artifact,
            "parser" => Self::Parser,
            "compiler" => Self::Compiler,
            "checker" => Self::Checker,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::State => "state",
            Self::Relation => "relation",
            Self::Action => "action",
            Self::Check => "check",
            Self::Concept => "concept",
            Self::Verdict => "verdict",
            Self::Result => "result",
            Self::Logic => "logic",
            Self::Language => "language",
            Self::Artifact => "artifact",
            Self::Parser => "parser",
            Self::Compiler => "compiler",
            Self::Checker => "checker",
        }
    }

    pub fn domain_kind(self) -> Option<&'static str> {
        matches!(
            self,
            Self::Entity
                | Self::State
                | Self::Relation
                | Self::Action
                | Self::Check
                | Self::Concept
                | Self::Verdict
                | Self::Result
        )
        .then(|| self.as_str())
    }

    fn is_tool(self) -> bool {
        matches!(self, Self::Parser | Self::Compiler | Self::Checker)
    }
}

pub fn parse_vocabulary(source: &str) -> Result<Vocabulary, ParseDiagnostic> {
    let vocabulary = parse_document(source, Parser::vocabulary)?;
    vocabulary.check_links()?;
    Ok(vocabulary)
}

pub(super) fn parse_document<T>(
    source: &str,
    parse: impl FnOnce(&mut Parser) -> Result<T, Error>,
) -> Result<T, ParseDiagnostic> {
    if source.len() > 1 << 20 {
        return Err(ParseDiagnostic {
            error: Error::syntax("source exceeds 1 MiB"),
            offset: None,
        });
    }
    let (tokens, offsets) = tokens(source)?;
    let mut parser = Parser {
        tokens,
        offsets,
        ..Parser::default()
    };
    parse(&mut parser).map_err(|error| ParseDiagnostic {
        error,
        offset: Some(
            parser
                .offsets
                .get(parser.position)
                .copied()
                .unwrap_or_else(|| source.chars().count()),
        ),
    })
}

impl Parser {
    fn vocabulary(&mut self) -> Result<Vocabulary, Error> {
        self.expect("vocabulary")?;
        let id = self.term_id()?;
        self.expect("{")?;
        self.expect("name")?;
        self.expect("=")?;
        let name = self.localized_text()?;
        let mut terms = Vec::new();
        while !self.take("}") {
            let offset = self.offsets.get(self.position).copied();
            self.expect("term")?;
            terms.push(self.vocabulary_term(offset.expect("term has an offset"))?);
        }
        if !self.peek().is_empty() {
            return Err(Error::syntax("expected end of vocabulary"));
        }
        if terms.is_empty() {
            return Err(Error::syntax("vocabulary needs at least one term"));
        }
        Ok(Vocabulary { id, name, terms })
    }

    pub(super) fn vocabulary_term(&mut self, offset: usize) -> Result<VocabularyTerm, Error> {
        let id = self.term_id()?;
        self.expect("{")?;
        let mut fields = BTreeSet::new();
        let (mut name, mut description, mut role, mut group) = (None, None, None, None);
        let (mut input, mut output, mut compared_with) = (Vec::new(), Vec::new(), Vec::new());
        let (mut codes, mut model, mut aliases, mut avoid) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        while !self.take("}") {
            let field = if self.take("model") {
                "model".to_owned()
            } else {
                self.name()?
            };
            if !fields.insert(field.clone()) {
                return Err(Error::syntax(format!("{id}: duplicate field {field}")));
            }
            self.expect("=")?;
            match field.as_str() {
                "name" => name = Some(self.localized_text()?),
                "description" => description = Some(self.localized_text()?),
                "kind" => {
                    let kind = self.peek();
                    role =
                        Some(VocabularyRole::from_name(kind).ok_or_else(|| {
                            Error::syntax(format!("{id}: unknown term kind {kind}"))
                        })?);
                    self.position += 1;
                }
                "input" => input = self.term_id_list()?,
                "output" => output = self.term_id_list()?,
                "compared_with" => compared_with = self.term_id_list()?,
                "code" => {
                    codes = if self.peek() == "[" {
                        self.spec_list(|p| p.reference("symbol"))?
                    } else {
                        vec![self.reference("symbol")?]
                    };
                }
                "model" => model = self.spec_list(|p| p.reference("name"))?,
                "group" => group = Some(self.vocabulary_text()?),
                "aliases" => aliases = self.spec_list(Self::vocabulary_text)?,
                "avoid" => avoid = self.spec_list(Self::vocabulary_text)?,
                _ => return Err(Error::syntax(format!("{id}: unknown field {field}"))),
            }
        }
        let missing = |field| Error::syntax(format!("{id}: missing {field}"));
        let name = name.ok_or_else(|| missing("name"))?;
        let description = description.ok_or_else(|| missing("description"))?;
        let role = role.ok_or_else(|| missing("kind"))?;
        let mut codes = codes.into_iter();
        Ok(VocabularyTerm {
            id,
            context: None,
            name,
            description,
            role,
            input,
            output,
            compared_with,
            code: codes.next(),
            additional_code: codes.collect(),
            model,
            group,
            aliases,
            avoid,
            offset,
        })
    }

    pub(super) fn vocabulary_text(&mut self) -> Result<String, Error> {
        let text = self.description_text()?;
        if !valid_definition(&text) {
            return Err(Error::syntax("expected nonempty printable text"));
        }
        Ok(text)
    }

    pub(super) fn localized_text(&mut self) -> Result<LocalizedText, Error> {
        let entries = if self.take("{") {
            self.description_entries()?
        } else {
            [("default".into(), self.vocabulary_text()?)].into()
        };
        for (tag, value) in &entries {
            if !valid_language_tag(tag) || !valid_definition(value) {
                return Err(Error::syntax(format!("invalid localized text for {tag:?}")));
            }
        }
        Ok(entries)
    }

    pub(super) fn reference(&mut self, identifier: &str) -> Result<(String, String), Error> {
        self.expect("{")?;
        self.expect("path")?;
        self.expect(":")?;
        let path = self.vocabulary_text()?;
        self.expect(",")?;
        self.expect(identifier)?;
        self.expect(":")?;
        let name = if self.peek() == "#" {
            self.hash_id()?
        } else {
            self.vocabulary_text()?
        };
        self.take(",");
        self.expect("}")?;
        Ok((path, name))
    }

    pub(super) fn spec_list<T>(
        &mut self,
        read: impl Fn(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        self.expect("[")?;
        let mut items = Vec::new();
        while !self.take("]") {
            items.push(read(self)?);
            if self.take("]") {
                break;
            }
            self.expect(",")?;
        }
        Ok(items)
    }

    pub(super) fn term_id_list(&mut self) -> Result<Vec<String>, Error> {
        self.spec_list(Self::term_id)
    }
}

impl Vocabulary {
    pub(super) fn check_links(&self) -> Result<(), ParseDiagnostic> {
        let mut roles = BTreeMap::new();
        for term in &self.terms {
            if roles.insert(term.id.as_str(), term.role).is_some() {
                return Err(term.error("duplicate term ID"));
            }
        }
        for term in &self.terms {
            for (field, refs) in [
                ("input", &term.input),
                ("output", &term.output),
                ("compared_with", &term.compared_with),
            ] {
                if !refs.is_empty() && !term.role.is_tool() {
                    return Err(term.error(format!("{field} applies only to tools")));
                }
                let mut seen = BTreeSet::new();
                for id in refs {
                    if !seen.insert(id) {
                        return Err(term.error(format!("duplicate {field} reference {id}")));
                    }
                    let role = *roles
                        .get(id.as_str())
                        .ok_or_else(|| term.error(format!("unknown term {id}")))?;
                    let expected = match field {
                        "input"
                            if !matches!(
                                role,
                                VocabularyRole::Language | VocabularyRole::Artifact
                            ) =>
                        {
                            Some("a language or artifact")
                        }
                        "output" if role != VocabularyRole::Artifact => Some("an artifact"),
                        "compared_with" if role != term.role || id == &term.id => {
                            Some(match term.role {
                                VocabularyRole::Parser => "a parser other than this term",
                                VocabularyRole::Compiler => "a compiler other than this term",
                                _ => "a checker other than this term",
                            })
                        }
                        _ => None,
                    };
                    if let Some(expected) = expected {
                        return Err(term.error(format!("{field} requires {expected}, got {id}")));
                    }
                }
            }
        }
        Ok(())
    }
}

impl VocabularyTerm {
    fn error(&self, message: impl std::fmt::Display) -> ParseDiagnostic {
        ParseDiagnostic {
            error: Error::kind(format!("{}: {message}", self.id)),
            offset: Some(self.offset),
        }
    }
}
