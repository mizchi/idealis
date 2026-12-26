//! Composition written in `.ideal` (plan 0164): `import`, `export model`,
//! `port read|write`, `instance`, `connect`, and the contract and
//! specification attributes. A composition is lowered to the same `Project`
//! as a `.project.json` manifest, so linking, ownership, port shapes and
//! contracts are checked by the same code. Every fragment keeps its file's
//! original text and a list of edits, so positions point at the source.

use super::component::{BehaviorContract, Contract};
use super::{Access, FragmentInput, Instance, Port, Project};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A fragment given as the original file text and the edits that lower it.
pub(super) struct Edited {
    pub path: PathBuf,
    pub original: String,
    pub edits: Vec<(Range<usize>, String)>,
    pub instance: Option<Instance>,
    pub ports: BTreeMap<String, Contract>,
    pub contract: Option<BehaviorContract>,
    /// Parameters renamed into the instance's namespace, as `(declaration,
    /// parameter)` lowered names with the parameter's written name.
    pub written_parameters: Vec<(String, String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Name,
    Text,
    Symbol,
}

#[derive(Clone)]
pub(super) struct Token {
    pub(super) kind: Kind,
    pub(super) text: String,
    pub(super) span: Range<usize>,
}

pub(super) fn scan(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte.is_ascii_whitespace() {
            at += 1;
        } else if source[at..].starts_with("//") || source[at..].starts_with("#|") {
            at = source[at..].find('\n').map_or(bytes.len(), |end| at + end);
        } else if source[at..].starts_with("\"\"\"") {
            let end = source[at + 3..]
                .find("\"\"\"")
                .map_or(bytes.len(), |end| at + 3 + end + 3);
            tokens.push(token(Kind::Text, source, at..end));
            at = end;
        } else if byte == b'"' {
            let mut end = at + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            let end = (end + 1).min(bytes.len());
            tokens.push(token(Kind::Text, source, at..end));
            at = end;
        } else if byte.is_ascii_alphanumeric() || byte == b'_' {
            let end = source[at..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(bytes.len(), |end| at + end);
            tokens.push(token(Kind::Name, source, at..end));
            at = end;
        } else {
            let width = ["<-", "->", "..", "++"]
                .iter()
                .find(|symbol| source[at..].starts_with(**symbol))
                .map_or_else(
                    || source[at..].chars().next().map_or(1, char::len_utf8),
                    |s| s.len(),
                );
            tokens.push(token(Kind::Symbol, source, at..at + width));
            at += width;
        }
    }
    tokens
}

fn token(kind: Kind, source: &str, span: Range<usize>) -> Token {
    Token {
        kind,
        text: source[span.clone()].to_owned(),
        span,
    }
}

/// The names a source writes, outside comments and strings.
pub(super) fn names(source: &str) -> impl Iterator<Item = String> {
    scan(source)
        .into_iter()
        .filter(|token| token.kind == Kind::Name)
        .map(|token| token.text)
}

/// Whether a model source uses the composition syntax.
pub(super) fn is_composition(source: &str) -> bool {
    let tokens = scan(source);
    let roots = root_brace_tokens(&tokens);
    let mut depth = 0usize;
    // Older models may use these words as names (`behavior connect(…)`,
    // `enum Kind = instance | …`), so only the statement shapes count.
    let at = |index: usize| tokens.get(index).map_or("", |token| token.text.as_str());
    let name = |index: usize| {
        tokens
            .get(index)
            .is_some_and(|token| token.kind == Kind::Name)
    };
    for (index, token) in tokens.iter().enumerate() {
        if roots.contains(&index) {
            continue;
        }
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            "instance" if depth == 0 && name(index + 1) && at(index + 2) == "=" => return true,
            "connect"
                if depth == 0
                    && name(index + 1)
                    && at(index + 2) == "."
                    && name(index + 3)
                    && at(index + 4) == "<-" =>
            {
                return true;
            }
            "export"
                if depth == 0
                    && (at(index + 1) == "model"
                        || at(index + 1) == ORDERED
                        || at(index + 1) == ALWAYS && at(index + 2) == "reachable"
                        || TYPES.contains(&at(index + 1))
                        || DECLARATIONS.contains(&at(index + 1))) =>
            {
                return true;
            }
            "import" if depth == 0 => {
                let rest = &tokens[index + 1..];
                match rest.first() {
                    Some(next) if next.kind == Kind::Text => return true,
                    Some(next) if next.text == "{" => {
                        let spec = rest
                            .iter()
                            .take_while(|token| token.text != "}")
                            .any(|token| token.text == "#");
                        if !spec {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    false
}

/// The root `model NAME` headers of a file, with the byte offset of each
/// `model` (issue #248). `export model NAME { … }` declares a component, not
/// a root model.
pub(super) fn model_headers(source: &str) -> Vec<(String, usize)> {
    let tokens = scan(source);
    let mut depth = 0usize;
    let mut headers = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            "model"
                if depth == 0
                    && token.kind == Kind::Name
                    && (index == 0 || tokens[index - 1].text != "export") =>
            {
                let mut name = index + 1;
                if tokens.get(name).is_some_and(|token| token.text == "#") {
                    name += 1;
                }
                if let Some(name) = tokens.get(name).filter(|token| token.kind == Kind::Name) {
                    headers.push((name.text.clone(), token.span.start));
                }
            }
            _ => {}
        }
    }
    headers
}

/// An imported file as a named import reads it (issue #261): what precedes
/// its first root model at `start`, the part that every model of the file
/// shares. The root models become spaces of the same length, keeping line
/// breaks, so positions still point at the file. They are checked when the
/// file itself is, as TLA+ checks a module with its own cfgs, not as part of
/// an importer.
fn blank_from(text: String, start: usize) -> String {
    let mut bytes = text.into_bytes();
    for byte in &mut bytes[start..] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
    String::from_utf8(bytes).expect("spaces replace whole characters")
}

/// The first `instance` or `connect` statement that starts before `end`
/// (issue #248), with its byte offset.
pub(super) fn wiring_before(source: &str, end: usize) -> Option<(String, usize)> {
    let tokens = scan(source);
    let at = |index: usize| tokens.get(index).map_or("", |token| token.text.as_str());
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        if token.span.start >= end {
            break;
        }
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            "instance" if depth == 0 && at(index + 2) == "=" => {
                return Some((token.text.clone(), token.span.start));
            }
            "connect" if depth == 0 && at(index + 2) == "." && at(index + 4) == "<-" => {
                return Some((token.text.clone(), token.span.start));
            }
            _ => {}
        }
    }
    None
}

pub(super) const DECLARATIONS: &[&str] = &[
    "var",
    "rel",
    "const",
    "behavior",
    "action",
    "invariant",
    "reachable",
    "deadlock",
    "transition",
    "eventually",
    "leads_to",
    "until",
    "unless",
    "derive",
];
/// The declarations that may carry `expect`.
const PROPERTIES: &[&str] = &[
    "invariant",
    "reachable",
    "deadlock",
    "transition",
    "eventually",
    "leads_to",
    "until",
    "unless",
];
/// The word before `enum` that gives its members their order (#388).
const ORDERED: &str = "ordered";
/// The word before `reachable` that asks it of every state (#441). A name
/// anywhere else.
const ALWAYS: &str = "always";
const TYPES: &[&str] = &[
    "enum", "variant", "data", "record", "sequence", "type", "sig", "entity",
];
/// Words other than declarations and types that start a statement; any of
/// them ends a `steps` list.
const STATEMENTS: &[&str] = &[
    "init",
    "fact",
    "fairness",
    "scope",
    "config",
    "model",
    "instance",
    "connect",
    "import",
    "export",
    "description",
    "belongs_to",
    "rule",
    "term",
    "specification",
    "dictionary",
    "localization",
    "port",
    "guarantee",
    "assume",
    "exercise",
];

struct Component {
    file: usize,
    body: Range<usize>,
    ports: BTreeMap<String, (Access, idealis_model::Shape)>,
    contract: BehaviorContract,
    has_contract: bool,
    exports: Vec<String>,
    behaviors: BTreeSet<String>,
    locals: BTreeSet<String>,
    edits: Vec<(Range<usize>, String)>,
    /// Each property: where `expect` would follow its name and parameters,
    /// and whether the component writes one there.
    properties: BTreeMap<String, (usize, bool)>,
}

/// `instance NAME = MODEL [steps none | steps a, b] [expect { P verdict, … }]`
/// (issue #270, plan 0172).
struct InstanceDeclaration {
    namespace: String,
    model: String,
    at: usize,
    /// The behaviors that stay steps with their offsets; `None` keeps every
    /// behavior of the component.
    steps: Option<Vec<(String, usize)>>,
    /// The verdicts this wiring gives the component's properties: the
    /// property, the verdict and its offset.
    expectations: Vec<(String, String, usize)>,
}

struct File {
    path: PathBuf,
    text: String,
    tokens: Vec<Token>,
    /// Edits that leave the declarations outside components.
    edits: Vec<(Range<usize>, String)>,
    exports: BTreeSet<String>,
    plain: bool,
    /// Where the root models start when only a named import has read the
    /// file: they are spaces in `text` until a bare import asks for them.
    masked_from: Option<usize>,
}

struct Connect {
    at: usize,
    instance: String,
    port: String,
    target: String,
}

#[derive(Default)]
struct Composition {
    files: Vec<File>,
    by_path: BTreeMap<PathBuf, usize>,
    /// Components by file and name: files may export models of the same
    /// name (issue #227).
    components: BTreeMap<(usize, String), Component>,
    /// The models the root file declares or imports, which its instances
    /// may name.
    visible: BTreeMap<String, (usize, String)>,
    instances: Vec<InstanceDeclaration>,
    connects: Vec<Connect>,
    exports: Vec<String>,
    localization: Option<serde_json::Value>,
    fields: BTreeSet<String>,
    /// The relations and derived names among them, which a port may bind.
    states: BTreeSet<String>,
}

fn location(path: &Path, text: &str, at: usize) -> String {
    super::position(path, &text[..at.min(text.len())])
}

impl Composition {
    fn error(&self, file: usize, at: usize, message: impl std::fmt::Display) -> String {
        let file = &self.files[file];
        format!("{}: {message}", location(&file.path, &file.text, at))
    }

    /// Load a file, or the root from `text` when given: the text of the
    /// model that `--model` selects (issue #248). `import { names } from`
    /// reads only the part before the file's root models (issue #261); a
    /// bare `import "path"` adds the whole file, which may carry the
    /// `model` line of the composed model.
    fn load(
        &mut self,
        path: &Path,
        text: Option<String>,
        stack: &mut Vec<PathBuf>,
        root: bool,
        exports_only: bool,
    ) -> Result<usize, String> {
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if stack.contains(&canonical) {
            return Err(format!("{}: import cycle", path.display()));
        }
        if let Some(&index) = self.by_path.get(&canonical) {
            // A bare import after a named one adds the root models the
            // named import left out. Only that part is read now, so the
            // components of the shared part are not registered twice.
            if !exports_only && let Some(start) = self.files[index].masked_from.take() {
                let full = std::fs::read_to_string(path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                self.files[index].tokens = scan(&full);
                self.files[index].text = full;
                stack.push(canonical);
                self.top_level(index, stack, false, start)?;
                stack.pop();
            }
            return Ok(index);
        }
        let text = match text {
            Some(text) => text,
            None => std::fs::read_to_string(path)
                .map_err(|error| format!("{}: {error}", path.display()))?,
        };
        let masked_from = exports_only
            .then(|| model_headers(&text).first().map(|&(_, start)| start))
            .flatten();
        let text = match masked_from {
            Some(start) => blank_from(text, start),
            None => text,
        };
        let index = self.files.len();
        self.files.push(File {
            path: path.to_owned(),
            tokens: scan(&text),
            text,
            edits: Vec::new(),
            exports: BTreeSet::new(),
            plain: false,
            masked_from,
        });
        self.by_path.insert(canonical.clone(), index);
        stack.push(canonical);
        self.top_level(index, stack, root, 0)?;
        stack.pop();
        Ok(index)
    }

    /// Read the top-level statements of a file from byte `from` on.
    fn top_level(
        &mut self,
        file: usize,
        stack: &mut Vec<PathBuf>,
        root: bool,
        from: usize,
    ) -> Result<(), String> {
        let tokens = self.files[file].tokens.clone();
        let directory = self.files[file]
            .path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        let mut edits = Vec::new();
        let mut kept = 0usize;
        let mut index = tokens
            .iter()
            .position(|token| token.span.start >= from)
            .unwrap_or(tokens.len());
        let mut depth = 0usize;
        let roots = root_brace_tokens(&tokens);
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let end = |i: usize| tokens.get(i).map_or(0, |token| token.span.end);
        while index < tokens.len() {
            let start = tokens[index].span.start;
            if roots.contains(&index) {
                kept += 1;
                index += 1;
                continue;
            }
            if depth > 0 {
                match text(index) {
                    "{" => depth += 1,
                    "}" => depth -= 1,
                    _ => {}
                }
                kept += 1;
                index += 1;
                continue;
            }
            match text(index) {
                "import" => {
                    if tokens.get(index + 1).is_some_and(|t| t.kind == Kind::Text) {
                        let target = directory.join(unquote(text(index + 1)));
                        let loaded = self.load(&target, None, stack, false, false)?;
                        if root {
                            self.show(file, start, loaded, None)?;
                        }
                        edits.push((start..end(index + 1), String::new()));
                        index += 2;
                        continue;
                    }
                    if text(index + 1) != "{" {
                        return Err(self.error(
                            file,
                            start,
                            "expected a path or { names } after import",
                        ));
                    }
                    let mut names = Vec::new();
                    let mut cursor = index + 2;
                    while text(cursor) != "}" {
                        if tokens.get(cursor).is_none_or(|t| t.kind != Kind::Name) {
                            return Err(self.error(file, start, "expected names in import { … }"));
                        }
                        names.push(text(cursor).to_owned());
                        cursor += 1;
                        if text(cursor) == "," {
                            cursor += 1;
                        }
                    }
                    if text(cursor + 1) != "from"
                        || tokens.get(cursor + 2).is_none_or(|t| t.kind != Kind::Text)
                    {
                        return Err(self.error(
                            file,
                            start,
                            "expected from \"path\" after import { … }",
                        ));
                    }
                    let target = directory.join(unquote(text(cursor + 2)));
                    let loaded = self.load(&target, None, stack, false, true)?;
                    for name in names {
                        if !self.files[loaded].exports.contains(&name) {
                            return Err(self.error(
                                file,
                                start,
                                format!(
                                    "{} does not export {name}",
                                    self.files[loaded].path.display()
                                ),
                            ));
                        }
                        if root {
                            self.show(file, start, loaded, Some(&name))?;
                        }
                    }
                    edits.push((start..end(cursor + 2), String::new()));
                    index = cursor + 3;
                }
                "export" if text(index + 1) == "model" => {
                    let name = text(index + 2).to_owned();
                    if text(index + 3) != "{" {
                        return Err(self.error(file, start, "expected { after export model NAME"));
                    }
                    let close = matching(&tokens, index + 3).ok_or_else(|| {
                        self.error(file, start, format!("model {name} is not closed"))
                    })?;
                    let component = self.component(file, &tokens, index + 3, close)?;
                    let key = (file, name.clone());
                    if self.components.insert(key.clone(), component).is_some() {
                        return Err(self.error(file, start, format!("duplicate model {name}")));
                    }
                    if root && self.visible.insert(name.clone(), key).is_some() {
                        return Err(self.error(file, start, format!("duplicate model {name}")));
                    }
                    self.files[file].exports.insert(name);
                    edits.push((start..end(close), String::new()));
                    index = close + 1;
                }
                "export" => {
                    // `export ordered enum …` (#388) exports the enum.
                    let mut keyword = index + 1 + usize::from(text(index + 1) == ORDERED);
                    if text(keyword) == ALWAYS && text(keyword + 1) == "reachable" {
                        keyword += 1;
                    }
                    let mut name_at = keyword + 1;
                    if text(name_at) == "#" {
                        name_at += 1;
                    }
                    let keyword = text(keyword);
                    if TYPES.contains(&keyword) {
                        self.files[file].exports.insert(text(name_at).to_owned());
                    } else if matches!(keyword, "behavior" | "action") {
                        self.exports.push(text(name_at).to_owned());
                    } else if !DECLARATIONS.contains(&keyword) {
                        return Err(self.error(file, start, format!("cannot export {keyword:?}")));
                    }
                    edits.push((start..tokens[index + 1].span.start, String::new()));
                    index += 1;
                }
                "instance" if root => {
                    if text(index + 2) != "=" {
                        return Err(self.error(file, start, "expected instance NAME = MODEL"));
                    }
                    let mut last = index + 3;
                    let steps = if text(last + 1) == "steps" {
                        let (steps, at) = self.steps(file, last + 2)?;
                        last = at;
                        Some(steps)
                    } else {
                        None
                    };
                    let mut expectations = Vec::new();
                    if text(last + 1) == "expect" {
                        if text(last + 2) != "{" {
                            return Err(self.error(
                                file,
                                tokens[last + 1].span.start,
                                "expected expect { Property verdict, … } after instance NAME = MODEL",
                            ));
                        }
                        last += 3;
                        while text(last) != "}" {
                            let verdict = text(last + 1);
                            if !matches!(
                                verdict,
                                "holds" | "violated" | "reachable" | "unreachable"
                            ) {
                                return Err(self.error(
                                    file,
                                    tokens.get(last).map_or(start, |token| token.span.start),
                                    "expected Property holds, violated, reachable or unreachable in instance … expect { … }",
                                ));
                            }
                            expectations.push((
                                text(last).to_owned(),
                                verdict.to_owned(),
                                tokens[last].span.start,
                            ));
                            last += 2;
                            if text(last) == "," {
                                last += 1;
                            }
                        }
                    }
                    self.instances.push(InstanceDeclaration {
                        namespace: text(index + 1).to_owned(),
                        model: text(index + 3).to_owned(),
                        at: start,
                        steps,
                        expectations,
                    });
                    edits.push((start..end(last), String::new()));
                    index = last + 1;
                }
                "connect" if root => {
                    if text(index + 2) != "." || text(index + 4) != "<-" {
                        return Err(self.error(
                            file,
                            start,
                            "expected connect INSTANCE.PORT <- STATE",
                        ));
                    }
                    let mut last = index + 5;
                    let mut target = text(last).to_owned();
                    if text(last + 1) == "." {
                        target = format!("{target}.{}", text(last + 2));
                        last += 2;
                    }
                    self.connects.push(Connect {
                        at: start,
                        instance: text(index + 1).to_owned(),
                        port: text(index + 3).to_owned(),
                        target,
                    });
                    edits.push((start..end(last), String::new()));
                    index = last + 1;
                }
                // The specification names the model with `model = "…"`
                // and the model never names it back (#326).
                "specification" | "dictionary" if root && text(index + 1) == "=" => {
                    return Err(self.error(
                        file,
                        start,
                        format!(
                            "a composition does not name its {}: the .spec.ideal file names the model, and commands take it with --spec",
                            text(index)
                        ),
                    ));
                }
                "localization" if root && text(index + 1) == "{" => {
                    let close = matching(&tokens, index + 1)
                        .ok_or_else(|| self.error(file, start, "localization is not closed"))?;
                    let mut value = serde_json::Map::new();
                    let mut cursor = index + 2;
                    while cursor < close {
                        let key = text(cursor).to_owned();
                        if text(cursor + 1) != "=" || text(cursor + 2) != "[" {
                            return Err(self.error(
                                file,
                                start,
                                "expected localization { key = [tags] }",
                            ));
                        }
                        cursor += 3;
                        let mut tags = Vec::new();
                        while text(cursor) != "]" && cursor < close {
                            // A tag with a region, such as "pt-BR", is not a
                            // name, so it is written as a string.
                            match tokens.get(cursor) {
                                Some(token) if token.kind == Kind::Text => tags.push(
                                    serde_json::Value::String(unquote(&token.text).to_owned()),
                                ),
                                _ if text(cursor) != "," => {
                                    tags.push(serde_json::Value::String(text(cursor).to_owned()))
                                }
                                _ => {}
                            }
                            cursor += 1;
                        }
                        value.insert(key, serde_json::Value::Array(tags));
                        cursor += 1;
                    }
                    self.localization = Some(serde_json::Value::Object(value));
                    edits.push((start..end(close), String::new()));
                    index = close + 1;
                }
                word => {
                    if matches!(word, "data" | "record") {
                        self.record_fields(&tokens, index);
                    }
                    self.declared(&tokens, index);
                    if word == "{" {
                        depth += 1;
                    }
                    kept += 1;
                    index += 1;
                }
            }
        }
        let file_entry = &mut self.files[file];
        file_entry.edits.extend(edits);
        file_entry.plain |= kept > 0;
        Ok(())
    }

    /// Make the root file's instances able to name the models of `loaded`:
    /// `name` alone, or every model when `None` (a bare import).
    fn show(
        &mut self,
        file: usize,
        at: usize,
        loaded: usize,
        name: Option<&str>,
    ) -> Result<(), String> {
        let keys: Vec<(usize, String)> = self
            .components
            .keys()
            .filter(|(owner, model)| *owner == loaded && name.is_none_or(|name| name == model))
            .cloned()
            .collect();
        for key in keys {
            if let Some(other) = self.visible.insert(key.1.clone(), key.clone())
                && other != key
            {
                return Err(self.error(file, at, format!("duplicate model {}", key.1)));
            }
        }
        Ok(())
    }

    /// Record the state that a top-level `var`, `rel`, `const` or `derive`
    /// at `keyword` declares, which a port may bind.
    fn declared(&mut self, tokens: &[Token], keyword: usize) {
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let at = keyword + 1 + usize::from(text(keyword + 1) == "#");
        if matches!(text(keyword), "var" | "rel" | "const" | "derive")
            && tokens.get(at).is_some_and(|token| token.kind == Kind::Name)
        {
            self.states.insert(text(at).to_owned());
        }
    }

    /// The fields of `record NAME { … }`, `data NAME = { … }`, and the
    /// `value` of a newtype `data NAME = Sort`, read as the parser reads them
    /// (issue #227): only the braces right after the header hold fields.
    fn record_fields(&mut self, tokens: &[Token], keyword: usize) {
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let mut open = keyword + 2 + usize::from(text(keyword + 1) == "#");
        if text(keyword) == "data" {
            if text(open) != "=" {
                return;
            }
            open += 1;
            if text(open) != "{" {
                self.fields.insert("value".to_owned());
                return;
            }
        }
        if text(open) != "{" {
            return;
        }
        let mut index = open + 1;
        while !matches!(text(index), "}" | "{" | "") {
            if text(index + 1) == ":" {
                self.fields.insert(text(index).to_owned());
            }
            index += 1;
        }
    }

    fn component(
        &self,
        file: usize,
        tokens: &[Token],
        open: usize,
        close: usize,
    ) -> Result<Component, String> {
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let mut component = Component {
            file,
            body: tokens[open].span.end..tokens[close].span.start,
            ports: BTreeMap::new(),
            contract: BehaviorContract {
                assumptions: Vec::new(),
                guarantees: Vec::new(),
                exercises: Vec::new(),
            },
            has_contract: false,
            exports: Vec::new(),
            behaviors: BTreeSet::new(),
            locals: BTreeSet::new(),
            edits: Vec::new(),
            properties: BTreeMap::new(),
        };
        let mut index = open + 1;
        let mut depth = 0usize;
        while index < close {
            let start = tokens[index].span.start;
            if depth > 0 {
                match text(index) {
                    "{" => depth += 1,
                    "}" => depth -= 1,
                    _ => {}
                }
                index += 1;
                continue;
            }
            match text(index) {
                "port" => {
                    let access = match text(index + 1) {
                        "read" => Access::Read,
                        "write" => Access::Write,
                        _ => {
                            return Err(self.error(
                                file,
                                start,
                                "expected port read|write NAME: SHAPE",
                            ));
                        }
                    };
                    let name = text(index + 2).to_owned();
                    if text(index + 3) != ":" {
                        return Err(self.error(
                            file,
                            start,
                            "expected port read|write NAME: SHAPE",
                        ));
                    }
                    let (shape, last) = shape(tokens, index + 4).ok_or_else(|| {
                        self.error(
                            file,
                            start,
                            format!(
                                "port {name}: expected a shape with its multiplicity, \
                                 such as set T, one T or A -> lone T"
                            ),
                        )
                    })?;
                    component.ports.insert(name, (access, shape));
                    component
                        .edits
                        .push((start..tokens[last].span.end, String::new()));
                    index = last + 1;
                }
                word @ ("guarantee" | "assume" | "exercise") => {
                    let mut cursor = index + 1;
                    let list = match word {
                        "guarantee" => &mut component.contract.guarantees,
                        "assume" => &mut component.contract.assumptions,
                        _ => &mut component.contract.exercises,
                    };
                    loop {
                        list.push(text(cursor).to_owned());
                        if text(cursor + 1) != "," {
                            break;
                        }
                        cursor += 2;
                    }
                    component.has_contract = true;
                    component
                        .edits
                        .push((start..tokens[cursor].span.end, String::new()));
                    index = cursor + 1;
                }
                "export" => {
                    // `export unchecked invariant …` (#304) exports the property.
                    let mut keyword = index + 1 + usize::from(text(index + 1) == "unchecked");
                    if text(keyword) == ALWAYS && text(keyword + 1) == "reachable" {
                        keyword += 1;
                    }
                    let mut name_at = keyword + 1;
                    if text(name_at) == "#" {
                        name_at += 1;
                    }
                    if matches!(text(keyword), "behavior" | "action") {
                        component.exports.push(text(name_at).to_owned());
                    } else if !DECLARATIONS.contains(&text(keyword)) {
                        return Err(self.error(
                            file,
                            start,
                            format!("cannot export {:?}", text(keyword)),
                        ));
                    }
                    component
                        .edits
                        .push((start..tokens[index + 1].span.start, String::new()));
                    index += 1;
                }
                "model" | "scope" | "config" | "instance" | "connect" | "import" => {
                    return Err(self.error(
                        file,
                        start,
                        format!("{} is not allowed inside export model", text(index)),
                    ));
                }
                // A type declared inside a component would be declared again
                // by every instance, and its name and members are not put in
                // the instance's namespace (#276). Types are shared through
                // `export` at the top level instead.
                word if (TYPES.contains(&word) || word == ORDERED && text(index + 1) == "enum")
                    && self.starts_line(file, start) =>
                {
                    let word = if word == ORDERED {
                        "ordered enum"
                    } else {
                        word
                    };
                    return Err(self.error(
                        file,
                        start,
                        format!(
                            "{word} is not allowed inside export model; declare it at the top level with export {word}"
                        ),
                    ));
                }
                word => {
                    // `deadlock D unless { … }` continues a declaration (#323).
                    if DECLARATIONS.contains(&word) && !(word == "unless" && text(index + 1) == "{")
                    {
                        let mut name_at = index + 1;
                        // `eventually always Name`, as the parser reads it
                        // (plan 0166).
                        if word == "eventually"
                            && text(name_at) == "always"
                            && !matches!(text(name_at + 1), "" | "(" | "{" | "with" | "expect")
                        {
                            name_at += 1;
                        }
                        if text(name_at) == "#" {
                            name_at += 1;
                        }
                        component.locals.insert(text(name_at).to_owned());
                        if PROPERTIES.contains(&word) {
                            let mut last = name_at;
                            if text(last + 1) == "(" {
                                let mut depth = 0;
                                loop {
                                    last += 1;
                                    match text(last) {
                                        "(" => depth += 1,
                                        ")" => depth -= 1,
                                        "" => break,
                                        _ => {}
                                    }
                                    if depth == 0 {
                                        break;
                                    }
                                }
                            }
                            if let Some(token) = tokens.get(last) {
                                component.properties.insert(
                                    text(name_at).to_owned(),
                                    (token.span.end, text(last + 1) == "expect"),
                                );
                            }
                        }
                        if matches!(word, "behavior" | "action") {
                            component.behaviors.insert(text(name_at).to_owned());
                        }
                    }
                    if word == "{" {
                        depth += 1;
                    }
                    index += 1;
                }
            }
        }
        for name in component.ports.keys() {
            if component.locals.contains(name) {
                return Err(self.error(
                    file,
                    tokens[open].span.start,
                    format!("{name} is both a port and a declaration"),
                ));
            }
        }
        Ok(component)
    }

    /// Whether only spaces precede `at` on its line.
    fn starts_line(&self, file: usize, at: usize) -> bool {
        let text = &self.files[file].text[..at];
        text[text.rfind('\n').map_or(0, |end| end + 1)..]
            .chars()
            .all(|c| c == ' ' || c == '\t')
    }

    /// The list after `steps`, from token `at`: `none`, or behavior names
    /// separated by commas. Returns the names that stay steps and the index
    /// of the list's last token.
    fn steps(&self, file: usize, at: usize) -> Result<(Vec<(String, usize)>, usize), String> {
        let tokens = &self.files[file].tokens;
        let mut steps: Vec<(String, usize)> = Vec::new();
        let mut none = false;
        let mut index = at;
        loop {
            let Some(token) = tokens.get(index).filter(|token| {
                token.kind == Kind::Name
                    && ![DECLARATIONS, TYPES, STATEMENTS]
                        .iter()
                        .any(|words| words.contains(&token.text.as_str()))
            }) else {
                return Err(self.error(
                    file,
                    tokens[at - 1].span.start,
                    "expected steps none or behavior names",
                ));
            };
            let name = token.text.as_str();
            if (name == "none" && index > at) || (none && name != "none") {
                return Err(self.error(
                    file,
                    token.span.start,
                    "steps none cannot be combined with behavior names",
                ));
            }
            if name == "none" {
                none = true;
            } else if steps.iter().any(|(step, _)| step == name) {
                return Err(self.error(
                    file,
                    token.span.start,
                    format!("steps names {name} twice"),
                ));
            } else {
                steps.push((name.to_owned(), token.span.start));
            }
            if tokens.get(index + 1).is_none_or(|token| token.text != ",") {
                return Ok((steps, index));
            }
            index += 2;
        }
    }

    /// The fragment of one instance: the component body with its names in
    /// the namespace and its ports replaced by the connected state. The
    /// behaviors in `not_steps` run only through `includes` (issue #270):
    /// the fragment starts with `not step` naming them.
    fn instance(
        &self,
        namespace: &str,
        model: &(usize, String),
        bindings: &BTreeMap<String, String>,
        not_steps: &[&String],
    ) -> Result<FragmentInput, String> {
        let component = &self.components[model];
        let file = &self.files[component.file];
        let header = if not_steps.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = not_steps
                .iter()
                .map(|name| format!("{namespace}_{name}"))
                .collect();
            format!("not step {}\n", names.join(", "))
        };
        let mut edits = vec![(0..component.body.start, header)];
        edits.extend(component.edits.iter().cloned());
        let removed: Vec<Range<usize>> = component
            .edits
            .iter()
            .map(|(range, _)| range.clone())
            .collect();
        let tokens = &file.tokens;
        for (index, token) in tokens.iter().enumerate() {
            if token.kind != Kind::Name
                || token.span.start < component.body.start
                || token.span.end > component.body.end
                || removed
                    .iter()
                    .any(|range| range.contains(&token.span.start))
            {
                continue;
            }
            let after_dot = index > 0 && tokens[index - 1].text == ".";
            let replacement = if let Some(target) = bindings.get(&token.text) {
                target.clone()
            } else if component.locals.contains(&token.text) {
                format!("{namespace}_{}", token.text)
            } else {
                continue;
            };
            let declares = tokens.get(index + 1).is_some_and(|t| t.text == ":");
            if self.fields.contains(&token.text) && (after_dot || declares) {
                return Err(self.error(
                    component.file,
                    token.span.start,
                    format!(
                        "{} is both a record field and a name of {}; rename one",
                        token.text, model.1
                    ),
                ));
            }
            edits.push((token.span.clone(), replacement));
        }
        edits.push((component.body.end..file.text.len(), String::new()));
        let ports = component
            .ports
            .iter()
            .map(|(name, (_, shape))| {
                (
                    name.clone(),
                    Contract {
                        shape: shape.clone(),
                    },
                )
            })
            .collect();
        let instance = Instance {
            namespace: namespace.to_owned(),
            ports: bindings
                .iter()
                .map(|(port, state)| {
                    (
                        port.clone(),
                        Port {
                            state: state.clone(),
                            access: component.ports[port].0,
                        },
                    )
                })
                .collect(),
        };
        Ok(Edited {
            path: file.path.clone(),
            original: file.text.clone(),
            edits,
            instance: Some(instance),
            ports,
            contract: component.has_contract.then(|| component.contract.clone()),
            written_parameters: Vec::new(),
        })
    }

    /// Rename the binders of the instances whose name a declaration of the
    /// flattened model also has (issue #227): parameters, quantifier,
    /// `select` and `sum` variables and `let` names. The parser refuses a
    /// binder that shadows a declaration, and the composition puts its
    /// declarations next to the component's, so such a binder and the names
    /// it binds take a fresh internal name; a parameter keeps its written
    /// name for every output. The binders, their scopes and their uses are
    /// the parser's, read from the flattened model before type checking.
    fn rename_binders(
        &self,
        fragments: &mut [FragmentInput],
        instances: &BTreeMap<usize, (&str, &Component)>,
    ) -> Result<(), String> {
        let lowered: Vec<Option<Lowered>> = fragments
            .iter()
            .map(|edited| Some(Lowered::new(edited)))
            .collect();
        let mut flat = String::new();
        // The start of each lowered fragment in `flat`, with its index.
        let mut starts = Vec::new();
        let mut closed = false;
        for (index, text) in lowered.iter().enumerate() {
            if let Some(text) = text {
                starts.push((flat.len(), index));
                let start = flat.len();
                flat.push_str(&text.text);
                flat.push('\n');
                // The root model's braces hold the fragments after its own,
                // as `Source::append` assembles them.
                if let Some(close) = root_close(&flat[start..]) {
                    flat.replace_range(start + close..start + close + 1, " ");
                    closed = true;
                }
            }
        }
        if closed {
            flat.push('}');
        }
        // A model the parser cannot read keeps its error for the checker.
        let Ok(binders) = idealis_model::binders_within(&flat, &super::limits()) else {
            return Ok(());
        };
        let bytes: Vec<usize> = flat.char_indices().map(|(byte, _)| byte).collect();
        // The fragment and original byte of a character of `flat`, unless
        // an edit wrote it.
        let original = |offset: usize| {
            let byte = *bytes.get(offset)?;
            let slot = starts.partition_point(|&(start, _)| start <= byte);
            let (start, index) = starts[slot.checked_sub(1)?];
            lowered[index]
                .as_ref()?
                .original(byte - start)
                .map(|at| (index, at))
        };
        // A fresh name also avoids the names the checker gives shared enum
        // members, which no source writes.
        let mut taken: BTreeSet<String> = names(&flat).collect();
        taken.extend(
            idealis_model::internal_names_within(&flat, &super::limits()).unwrap_or_default(),
        );
        // The name each written binder of an instance takes. Binders of one
        // written name in separate scopes share it, so a lowered name does
        // not depend on how many scopes write that name.
        let mut chosen: BTreeMap<(&str, String), String> = BTreeMap::new();
        let mut renames: BTreeMap<usize, BTreeMap<usize, (usize, String)>> = BTreeMap::new();
        let mut written: BTreeMap<usize, Vec<(String, String, String)>> = BTreeMap::new();
        for binder in binders {
            let Some((index, at)) = original(binder.offset) else {
                continue;
            };
            let Some(&(namespace, component)) = instances.get(&index) else {
                continue;
            };
            let name = &binder.name;
            if !binder.shadows
                || component.locals.contains(name)
                || component.ports.contains_key(name)
            {
                continue;
            }
            // `ns_name`, unless a source writes that name (`b(p: T, a_p: T)`)
            // or another binder took it (`p` and `p_1` beside `a_p`).
            let fresh = chosen
                .entry((namespace, name.clone()))
                .or_insert_with(|| {
                    let lowered_name = format!("{namespace}_{name}");
                    let fresh = std::iter::once(lowered_name.clone())
                        .chain((1..).map(|n| format!("{lowered_name}_{n}")))
                        .find(|candidate| !taken.contains(candidate))
                        .expect("a free name");
                    taken.insert(fresh.clone());
                    fresh
                })
                .clone();
            renames
                .entry(index)
                .or_default()
                .insert(at, (name.len(), fresh.clone()));
            // A parameter is also read by a `transition … on` its behavior,
            // which the composition may write (`on a.b`); every other binder
            // is read only inside its own declaration.
            let reads_here = |used: usize| used == index || binder.parameter_of.is_some();
            // Only the type of its left side tells whether `x.p` reads the
            // binder or the record field `p`.
            if let Some((used, at)) = binder
                .ambiguous
                .iter()
                .filter_map(|&offset| original(offset))
                .find(|&(used, _)| reads_here(used))
            {
                let message =
                    format!("{name} is both a record field and a name of {namespace}; rename one");
                let edited = &fragments[used];
                return Err(format!(
                    "{}: {message}",
                    location(&edited.path, &edited.original, at)
                ));
            }
            for (used, at) in binder.uses.iter().filter_map(|&offset| original(offset)) {
                if reads_here(used) {
                    renames
                        .entry(used)
                        .or_default()
                        .insert(at, (name.len(), fresh.clone()));
                }
            }
            if let Some(declaration) = binder.parameter_of {
                written
                    .entry(index)
                    .or_default()
                    .push((declaration, fresh, name.clone()));
            }
        }
        for (index, renames) in renames {
            let edited = &mut fragments[index];
            edited.edits.extend(
                renames
                    .into_iter()
                    .map(|(at, (length, fresh))| (at..at + length, fresh)),
            );
            edited.edits.sort_by_key(|(range, _)| range.start);
            edited.written_parameters = written.remove(&index).unwrap_or_default();
        }
        Ok(())
    }
}

/// A fragment's text after its edits, with the stretches of the original
/// text it keeps.
struct Lowered {
    text: String,
    /// `(lowered start, original range)` of each kept stretch.
    kept: Vec<(usize, Range<usize>)>,
}

impl Lowered {
    /// Apply the edits as `Source::push` does: an edit that starts inside
    /// an earlier one is skipped.
    fn new(edited: &Edited) -> Self {
        let mut text = String::new();
        let mut kept = Vec::new();
        let mut cursor = 0;
        for (span, replacement) in &edited.edits {
            if span.start < cursor {
                continue;
            }
            kept.push((text.len(), cursor..span.start));
            text.push_str(&edited.original[cursor..span.start]);
            text.push_str(replacement);
            cursor = span.end;
        }
        kept.push((text.len(), cursor..edited.original.len()));
        text.push_str(&edited.original[cursor..]);
        Self { text, kept }
    }

    /// The original byte of a lowered byte that no edit wrote.
    fn original(&self, lowered: usize) -> Option<usize> {
        let slot = self.kept.partition_point(|(start, _)| *start <= lowered);
        let (start, range) = self.kept.get(slot.checked_sub(1)?)?;
        let at = range.start + (lowered - start);
        (at < range.end).then_some(at)
    }
}

fn unquote(text: &str) -> &str {
    let path = text.trim_matches('"');
    path.strip_prefix("./").unwrap_or(path)
}

/// The braces of the root models, `model NAME { … }`, as token indices of
/// each `{` and its matching `}`. Their bodies are the file's top level.
fn root_braces(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut closes = BTreeSet::new();
    let mut depth = 0usize;
    let mut index = 0;
    while index < tokens.len() {
        if closes.contains(&index) {
            index += 1;
            continue;
        }
        match tokens[index].text.as_str() {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            "model"
                if depth == 0
                    && tokens[index].kind == Kind::Name
                    && (index == 0 || tokens[index - 1].text != "export") =>
            {
                let mut open = index + 1;
                if tokens.get(open).is_some_and(|token| token.text == "#") {
                    open += 1;
                }
                open += 1;
                if tokens.get(open).is_some_and(|token| token.text == "{")
                    && let Some(close) = matching(tokens, open)
                {
                    pairs.push((open, close));
                    closes.insert(close);
                    index = open + 1;
                    continue;
                }
            }
            _ => {}
        }
        index += 1;
    }
    pairs
}

/// The token indices of the root models' braces, which do not nest the
/// statements inside them.
fn root_brace_tokens(tokens: &[Token]) -> BTreeSet<usize> {
    root_braces(tokens)
        .into_iter()
        .flat_map(|(open, close)| [open, close])
        .collect()
}

/// `source` with each root model written before braces were required,
/// `model NAME` and its declarations up to the next root model or the end,
/// as `model NAME { … }`. Without `indent` every position of the old text
/// stays where it was: the braces go at the end of the header's line and in
/// front of the next header or at the end. With `indent` the declarations
/// move two spaces right and the closing brace takes a line of its own.
/// A model that already has its braces is kept.
pub(super) fn upgrade_headers(source: &str, indent: bool) -> String {
    let tokens = scan(source);
    let braced: BTreeSet<usize> = root_braces(&tokens)
        .into_iter()
        .map(|(open, _)| tokens[open].span.start)
        .collect();
    let headers = model_headers(source);
    let mut out = String::new();
    let mut cursor = 0;
    for (position, (_, start)) in headers.iter().enumerate() {
        let header = tokens
            .iter()
            .position(|token| token.span.start == *start)
            .expect("a header is a token");
        let name = header + if tokens[header + 1].text == "#" { 2 } else { 1 };
        let name_end = tokens[name].span.end;
        let end = headers
            .get(position + 1)
            .map_or(source.len(), |&(_, next)| next);
        out.push_str(&source[cursor..name_end]);
        cursor = name_end;
        if tokens
            .get(name + 1)
            .is_some_and(|token| braced.contains(&token.span.start))
        {
            continue;
        }
        let body = &source[name_end..end];
        let last = position + 1 == headers.len();
        if indent {
            let (line, rest) = body.split_once('\n').unwrap_or((body, ""));
            out.push_str(" {");
            out.push_str(line);
            out.push('\n');
            for line in rest.trim_end().lines() {
                if !line.is_empty() {
                    out.push_str("  ");
                }
                out.push_str(line);
                out.push('\n');
            }
            out.push_str(if last { "}\n" } else { "}\n\n" });
        } else {
            out.push_str(" {");
            out.push_str(body);
            if last {
                if !body.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str("}\n");
            } else {
                out.push_str("} ");
            }
        }
        cursor = end;
    }
    out.push_str(&source[cursor..]);
    out
}

/// `source` with the declarations spelled before the grammar was settled
/// (#326) in their current spelling: `sig X` becomes `entity X`, and
/// `record X { … }` becomes `data X = { … }`, which has the same width.
/// Comments and strings are kept.
pub(super) fn upgrade_spellings(source: &str) -> String {
    let tokens = scan(source);
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Name {
            continue;
        }
        let replacement = match token.text.as_str() {
            "sig" => "entity".to_owned(),
            "record" => {
                let name = index
                    + if tokens.get(index + 1).is_some_and(|next| next.text == "#") {
                        2
                    } else {
                        1
                    };
                match (tokens.get(name), tokens.get(name + 1)) {
                    (Some(name), Some(open)) if open.text == "{" => {
                        out.push_str(&source[cursor..token.span.start]);
                        out.push_str("data");
                        out.push_str(&source[token.span.end..name.span.end]);
                        out.push_str(" =");
                        cursor = name.span.end;
                        continue;
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        out.push_str(&source[cursor..token.span.start]);
        out.push_str(&replacement);
        cursor = token.span.end;
    }
    out.push_str(&source[cursor..]);
    out
}

/// The byte offset of the closing brace of the last root model of `source`.
pub(super) fn root_close(source: &str) -> Option<usize> {
    let tokens = scan(source);
    root_braces(&tokens)
        .last()
        .map(|&(_, close)| tokens[close].span.start)
}

fn matching(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn multiplicity(word: &str) -> Option<idealis_model::Mult> {
    Some(match word {
        "set" => idealis_model::Mult::Set,
        "lone" => idealis_model::Mult::Lone,
        "one" => idealis_model::Mult::One,
        "some" => idealis_model::Mult::Some,
        _ => return None,
    })
}

/// `[mult] Sig` or `Sig -> [mult] Sig`; the index of its last token.
fn shape(tokens: &[Token], at: usize) -> Option<(idealis_model::Shape, usize)> {
    let word = |i: usize| tokens.get(i).map(|t| t.text.as_str());
    if let Some(mult) = word(at).and_then(multiplicity) {
        let sig = tokens.get(at + 1).filter(|t| t.kind == Kind::Name)?;
        return Some((
            idealis_model::Shape::Unary {
                sig: sig.text.clone(),
                mult,
            },
            at + 1,
        ));
    }
    // A shape names every multiplicity, as a `var` does (plan 0172, the
    // user's decision): an omitted one read as `one`.
    let from = tokens.get(at).filter(|t| t.kind == Kind::Name)?;
    if word(at + 1) != Some("->") {
        return None;
    }
    let mult = word(at + 2).and_then(multiplicity)?;
    let to_at = at + 3;
    let to = tokens.get(to_at).filter(|t| t.kind == Kind::Name)?;
    Some((
        idealis_model::Shape::Binary {
            from: from.text.clone(),
            to: to.text.clone(),
            mult,
        },
        to_at,
    ))
}

/// Lower a composition, given the text of its root file, to a project, or
/// `None` for an ordinary model file.
pub(super) fn lower(path: &Path, text: &str) -> Result<Option<Project>, String> {
    if !is_composition(text) {
        return Ok(None);
    }
    let mut composition = Composition::default();
    composition.load(path, Some(text.to_owned()), &mut Vec::new(), true, false)?;
    let mut namespaces = BTreeMap::new();
    for instance in &composition.instances {
        let (namespace, model, at) = (&instance.namespace, &instance.model, instance.at);
        let Some(key) = composition.visible.get(model) else {
            return Err(composition.error(0, at, format!("unknown model {model}")));
        };
        let component = &composition.components[key];
        if namespaces.insert(namespace.clone(), key.clone()).is_some() {
            return Err(composition.error(0, at, format!("duplicate instance {namespace}")));
        }
        for (name, at) in instance.steps.iter().flatten() {
            if !component.behaviors.contains(name) {
                return Err(composition.error(0, *at, format!("{model} has no behavior {name}")));
            }
        }
    }
    let mut bindings: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for connect in &composition.connects {
        let Some(model) = namespaces.get(&connect.instance) else {
            return Err(composition.error(
                0,
                connect.at,
                format!("unknown instance {}", connect.instance),
            ));
        };
        if !composition.components[model]
            .ports
            .contains_key(&connect.port)
        {
            return Err(composition.error(
                0,
                connect.at,
                format!("{} has no port {}", connect.instance, connect.port),
            ));
        }
        let access = composition.components[model].ports[&connect.port].0;
        let target = match connect.target.split_once('.') {
            Some(_) if access == Access::Write => {
                return Err(composition.error(
                    0,
                    connect.at,
                    format!(
                        "{}.{} is a write port; connect it to a state variable of the composition",
                        connect.instance, connect.port
                    ),
                ));
            }
            Some((instance, name)) => {
                let Some(other) = namespaces.get(instance) else {
                    return Err(composition.error(
                        0,
                        connect.at,
                        format!("unknown instance {instance}"),
                    ));
                };
                if !composition.components[other].locals.contains(name) {
                    return Err(composition.error(
                        0,
                        connect.at,
                        format!("{} has no state {name}", other.1),
                    ));
                }
                format!("{instance}_{name}")
            }
            None if !composition.states.contains(&connect.target) => {
                return Err(composition.error(
                    0,
                    connect.at,
                    format!("unknown state {}", connect.target),
                ));
            }
            None => connect.target.clone(),
        };
        if bindings
            .entry(connect.instance.clone())
            .or_default()
            .insert(connect.port.clone(), target)
            .is_some()
        {
            return Err(composition.error(
                0,
                connect.at,
                format!("{}.{} is connected twice", connect.instance, connect.port),
            ));
        }
    }
    // Root references to instance state: `east.head` is `east_head`.
    let root_tokens = composition.files[0].tokens.clone();
    // The flattened name is the name in results; the source writes the dot
    // (plan 0172, the user's decision), so one member has one spelling.
    // A name the root file declares itself, in another model, is its own.
    let declared: BTreeSet<&str> = root_tokens
        .windows(2)
        .filter(|pair| DECLARATIONS.contains(&pair[0].text.as_str()))
        .map(|pair| pair[1].text.as_str())
        .collect();
    for token in &root_tokens {
        if token.kind != Kind::Name || declared.contains(token.text.as_str()) {
            continue;
        }
        for (instance, model) in &namespaces {
            let Some(member) = token
                .text
                .strip_prefix(instance.as_str())
                .and_then(|rest| rest.strip_prefix('_'))
            else {
                continue;
            };
            if composition.components[model].locals.contains(member) {
                return Err(composition.error(
                    0,
                    token.span.start,
                    format!(
                        "write {instance}.{member} in the source; {} is its name in results",
                        token.text
                    ),
                ));
            }
        }
    }
    for (index, token) in root_tokens.iter().enumerate() {
        if token.kind != Kind::Name
            || (index > 0 && root_tokens[index - 1].text == ".")
            || root_tokens.get(index + 1).is_none_or(|t| t.text != ".")
        {
            continue;
        }
        let Some(model) = namespaces.get(&token.text) else {
            continue;
        };
        let Some(member) = root_tokens.get(index + 2) else {
            continue;
        };
        let component = &composition.components[model];
        let replacement = if component.locals.contains(&member.text) {
            format!("{}_{}", token.text, member.text)
        } else if let Some(target) = bindings
            .get(&token.text)
            .and_then(|ports| ports.get(&member.text))
        {
            target.clone()
        } else {
            return Err(composition.error(
                0,
                token.span.start,
                format!("{} has no {}", token.text, member.text),
            ));
        };
        let removed = composition.files[0]
            .edits
            .iter()
            .any(|(range, _)| range.contains(&token.span.start));
        if !removed {
            composition.files[0]
                .edits
                .push((token.span.start..member.span.end, replacement));
        }
    }
    let mut fragments = Vec::new();
    let mut instances = BTreeMap::new();
    let mut exports = composition.exports.clone();
    for file in &composition.files {
        if !file.plain {
            continue;
        }
        let mut edits = file.edits.clone();
        edits.sort_by_key(|(range, _)| range.start);
        fragments.push(Edited {
            path: file.path.clone(),
            original: file.text.clone(),
            edits,
            instance: None,
            ports: BTreeMap::new(),
            contract: None,
            written_parameters: Vec::new(),
        });
    }
    for instance in &composition.instances {
        let (namespace, at) = (&instance.namespace, instance.at);
        let model = &namespaces[namespace];
        let mut ports = bindings.remove(namespace).unwrap_or_default();
        for port in composition.components[model].ports.keys() {
            if !ports.contains_key(port) {
                return Err(composition.error(
                    0,
                    at,
                    format!("{namespace} is missing port {port}"),
                ));
            }
        }
        exports.extend(
            composition.components[model]
                .exports
                .iter()
                .map(|name| format!("{namespace}_{name}")),
        );
        let not_steps: Vec<&String> = match &instance.steps {
            None => Vec::new(),
            Some(steps) => composition.components[model]
                .behaviors
                .iter()
                .filter(|behavior| steps.iter().all(|(step, _)| step != *behavior))
                .collect(),
        };
        let mut fragment = composition.instance(namespace, model, &ports, &not_steps)?;
        let component = &composition.components[model];
        for (property, verdict, at) in &instance.expectations {
            let Some(&(after, written)) = component.properties.get(property) else {
                return Err(composition.error(
                    0,
                    *at,
                    format!("{} has no property {property}", model.1),
                ));
            };
            if written {
                return Err(composition.error(
                    0,
                    *at,
                    format!(
                        "{} writes expect for {property}; write it in one place",
                        model.1
                    ),
                ));
            }
            fragment
                .edits
                .push((after..after, format!(" expect {verdict}")));
        }
        fragment.edits.sort_by_key(|(range, _)| range.start);
        ports.clear();
        instances.insert(
            fragments.len(),
            (namespace.as_str(), &composition.components[model]),
        );
        fragments.push(fragment);
    }
    composition.rename_binders(&mut fragments, &instances)?;
    let localization = match composition.localization.take() {
        Some(value) => serde_json::from_value(value)
            .map_err(|error| format!("{}: localization: {error}", path.display()))?,
        None => Default::default(),
    };
    Ok(Some(Project {
        fragments,
        exports: (!exports.is_empty()).then_some(exports),
        localization,
    }))
}

#[cfg(test)]
mod grammar_document {
    /// The normative grammar names every word a composition reads as the
    /// start of a statement (#326).
    #[test]
    fn the_grammar_names_every_composition_statement() {
        let grammar = include_str!("../../../../docs/grammar.md");
        let missing: Vec<_> = super::DECLARATIONS
            .iter()
            .chain(super::TYPES)
            .chain(super::STATEMENTS)
            .filter(|word| !grammar.contains(&format!("\"{word}\"")))
            .collect();
        assert!(missing.is_empty(), "docs/grammar.md lacks {missing:?}");
    }
}
