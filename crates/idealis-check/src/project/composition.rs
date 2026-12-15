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
enum Kind {
    Name,
    Text,
    Symbol,
}

#[derive(Clone)]
struct Token {
    kind: Kind,
    text: String,
    span: Range<usize>,
}

fn scan(source: &str) -> Vec<Token> {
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

const DECLARATIONS: &[&str] = &[
    "var",
    "rel",
    "behavior",
    "action",
    "invariant",
    "reachable",
    "deadlock",
    "transition",
    "eventually",
    "leads_to",
    "derive",
];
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
}

/// `instance NAME = MODEL [steps none | steps a, b]` (issue #270).
struct InstanceDeclaration {
    namespace: String,
    model: String,
    at: usize,
    /// The behaviors that stay steps with their offsets; `None` keeps every
    /// behavior of the component.
    steps: Option<Vec<(String, usize)>>,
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
    specification: Option<PathBuf>,
    dictionary: Option<PathBuf>,
    localization: Option<serde_json::Value>,
    fields: BTreeSet<String>,
    /// Names declared outside components: relations, types and their
    /// members, and derived names.
    globals: BTreeSet<String>,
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
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let end = |i: usize| tokens.get(i).map_or(0, |token| token.span.end);
        while index < tokens.len() {
            let start = tokens[index].span.start;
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
                    let mut name_at = index + 2;
                    if text(name_at) == "#" {
                        name_at += 1;
                    }
                    let keyword = text(index + 1);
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
                    self.instances.push(InstanceDeclaration {
                        namespace: text(index + 1).to_owned(),
                        model: text(index + 3).to_owned(),
                        at: start,
                        steps,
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
                "specification" | "dictionary"
                    if root
                        && text(index + 1) == "="
                        && tokens.get(index + 2).is_some_and(|t| t.kind == Kind::Text) =>
                {
                    // Relative to the composition, as in a manifest: the
                    // project joins it to the composition's directory.
                    let value = Some(PathBuf::from(unquote(text(index + 2))));
                    if text(index) == "specification" {
                        self.specification = value;
                    } else {
                        self.dictionary = value;
                    }
                    edits.push((start..end(index + 2), String::new()));
                    index += 3;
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
                            if text(cursor) != "," {
                                tags.push(serde_json::Value::String(text(cursor).to_owned()));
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

    /// Record the names that a top-level declaration at `keyword` declares.
    fn declared(&mut self, tokens: &[Token], keyword: usize) {
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let word = text(keyword);
        let at = keyword + 1 + usize::from(text(keyword + 1) == "#");
        if tokens.get(at).is_none_or(|token| token.kind != Kind::Name) {
            return;
        }
        if matches!(word, "var" | "rel" | "derive") {
            self.states.insert(text(at).to_owned());
        } else if !TYPES.contains(&word) {
            return;
        }
        self.globals.insert(text(at).to_owned());
        // A member may be written `#H1`, as the parser reads it.
        let hash = |i: usize| i + usize::from(text(i) == "#");
        let is_name = |i: usize| tokens.get(i).is_some_and(|token| token.kind == Kind::Name);
        // Named members of a sig, `sig Handler { H1, H2 }` (#276), after an
        // entity's description.
        if matches!(word, "sig" | "entity") {
            let mut open = at + 1;
            if word == "entity" {
                if tokens
                    .get(open)
                    .is_some_and(|token| token.kind == Kind::Text)
                {
                    open += 1;
                } else if text(open) == "description" && text(open + 1) == "=" {
                    open += 2;
                    open = if text(open) == "{" {
                        matching(tokens, open).map_or(open, |close| close + 1)
                    } else {
                        open + 1
                    };
                }
            }
            if text(open) != "{" {
                return;
            }
            let mut member = hash(open + 1);
            while is_name(member) {
                self.globals.insert(text(member).to_owned());
                if text(member + 1) != "," {
                    break;
                }
                member = hash(member + 2);
            }
            return;
        }
        if !matches!(word, "enum" | "variant") || text(at + 1) != "=" {
            return;
        }
        let mut member = hash(at + 2 + usize::from(text(at + 2) == "|"));
        while is_name(member) {
            self.globals.insert(text(member).to_owned());
            if text(member + 1) == "(" {
                member += 3;
            }
            if text(member + 1) != "|" {
                break;
            }
            member = hash(member + 2);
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
                        self.error(file, start, format!("port {name}: expected a shape"))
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
                    let mut name_at = index + 2;
                    if text(name_at) == "#" {
                        name_at += 1;
                    }
                    if matches!(text(index + 1), "behavior" | "action") {
                        component.exports.push(text(name_at).to_owned());
                    } else if !DECLARATIONS.contains(&text(index + 1)) {
                        return Err(self.error(
                            file,
                            start,
                            format!("cannot export {:?}", text(index + 1)),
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
                word if TYPES.contains(&word) && self.starts_line(file, start) => {
                    return Err(self.error(
                        file,
                        start,
                        format!(
                            "{word} is not allowed inside export model; declare it at the top level with export {word}"
                        ),
                    ));
                }
                word => {
                    if DECLARATIONS.contains(&word) {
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

    /// The tokens of a component's binders whose name is also declared
    /// outside components, with their uses in scope (issue #227): parameters,
    /// `all`/`some` variables, `select`/`sum` variables and `let` names. The
    /// flattened model puts the composition's declarations next to the
    /// component's, and the parser refuses a binder that shadows one, so
    /// these take a fresh internal name. A binder's scope is what the parser
    /// binds it in: the rest of its declaration for a parameter, with the
    /// `transition … on` properties of that behavior; the body after `|` for
    /// a quantifier, `select` or `sum`; the rest of the block for `let`. A
    /// parameter's type and a quantifier's own domain are outside it. Also
    /// returns each renamed parameter as `(declaration, parameter)` as the
    /// component writes them: every output shows the written name of a
    /// parameter (review of #291).
    fn clashing_binders(&self, component: &Component) -> (BTreeSet<usize>, Vec<(String, String)>) {
        let tokens = &self.files[component.file].tokens;
        let text = |i: usize| tokens.get(i).map_or("", |token| token.text.as_str());
        let name = |i: usize| tokens.get(i).is_some_and(|token| token.kind == Kind::Name);
        let hash = |i: usize| i + usize::from(text(i) == "#");
        let first = tokens.partition_point(|token| token.span.start < component.body.start);
        let end = tokens.partition_point(|token| token.span.end <= component.body.end);
        // Where each statement of the component starts, and the close of
        // each bracket.
        let mut statements = vec![first];
        let mut closes = BTreeMap::new();
        let mut opens = Vec::new();
        for index in first..end {
            let word = text(index);
            if opens.is_empty()
                && index > first
                && [DECLARATIONS, TYPES, STATEMENTS]
                    .iter()
                    .any(|words| words.contains(&word))
            {
                statements.push(index);
            }
            match word {
                "{" | "(" | "[" => opens.push(index),
                "}" | ")" | "]" => {
                    if let Some(open) = opens.pop() {
                        closes.insert(open, index);
                    }
                }
                _ => {}
            }
        }
        statements.push(end);
        let statement_end = |i: usize| statements[statements.partition_point(|&s| s <= i)];
        let clashes = |i: usize| {
            name(i)
                && self.globals.contains(text(i))
                && !component.locals.contains(text(i))
                && !component.ports.contains_key(text(i))
        };
        // The `|` that ends the head starting at `from`, at its depth.
        let bar = |from: usize| {
            let mut depth = 0usize;
            (from..end).find(|&i| {
                match text(i) {
                    "{" | "(" | "[" => depth += 1,
                    "}" | ")" | "]" => depth = depth.saturating_sub(1),
                    _ => {}
                }
                depth == 0 && text(i) == "|"
            })
        };
        let mut scopes: Vec<(usize, Range<usize>)> = Vec::new();
        // `(declaration, binder)` of each clashing parameter.
        let mut parameters: Vec<(String, usize)> = Vec::new();
        let mut opens: Vec<usize> = Vec::new();
        for index in first..end {
            let word = text(index);
            let enclosing = opens
                .last()
                .and_then(|open| closes.get(open).copied())
                .unwrap_or_else(|| statement_end(index));
            match word {
                "all" | "some" => {
                    let mut binders = Vec::new();
                    let mut at = hash(index + 1);
                    while name(at) {
                        binders.push(at);
                        if text(at + 1) != "," {
                            break;
                        }
                        at = hash(at + 2);
                    }
                    if !binders.is_empty()
                        && text(binders[binders.len() - 1] + 1) == ":"
                        && let Some(bar) = bar(binders[binders.len() - 1] + 2)
                    {
                        scopes.extend(
                            binders
                                .into_iter()
                                .filter(|&b| clashes(b))
                                .map(|b| (b, bar + 1..enclosing)),
                        );
                    }
                }
                "let" if name(index + 1) && text(index + 2) == "=" && clashes(index + 1) => {
                    scopes.push((index + 1, index + 2..enclosing));
                }
                "(" if opens.is_empty() => {
                    // A declaration's own parameters: `behavior b(x: T, …)`.
                    let start = statements[statements.partition_point(|&s| s <= index) - 1];
                    let mut declaration = start + 1;
                    if text(start) == "eventually"
                        && text(declaration) == "always"
                        && !matches!(text(declaration + 1), "" | "(" | "{" | "with" | "expect")
                    {
                        declaration += 1;
                    }
                    let declaration = text(hash(declaration)).to_owned();
                    let close = closes.get(&index).copied().unwrap_or(end);
                    let mut at = index + 1;
                    while at < close {
                        let binder = hash(at);
                        if text(binder + 1) != ":" {
                            break;
                        }
                        if clashes(binder) {
                            scopes.push((binder, close + 1..statement_end(index)));
                            parameters.push((declaration.clone(), binder));
                        }
                        // The type, up to the next parameter.
                        let mut depth = 0usize;
                        at = binder + 2;
                        while at < close && !(depth == 0 && text(at) == ",") {
                            match text(at) {
                                "{" | "(" | "[" => depth += 1,
                                "}" | ")" | "]" => depth = depth.saturating_sub(1),
                                _ => {}
                            }
                            at += 1;
                        }
                        at += 1;
                    }
                }
                "(" => {
                    // `select(x: D | e)` and `sum(x: D | e)`.
                    let binder = hash(index + 1);
                    if clashes(binder)
                        && text(binder + 1) == ":"
                        && let Some(bar) = bar(binder + 2)
                    {
                        let close = closes.get(&index).copied().unwrap_or(end);
                        scopes.push((binder, bar + 1..close));
                    }
                }
                _ => {}
            }
            match word {
                "{" | "(" | "[" => opens.push(index),
                "}" | ")" | "]" => {
                    opens.pop();
                }
                _ => {}
            }
        }
        // `transition Name on b, c { … }` reads the parameters of b and c.
        for &start in &statements[..statements.len() - 1] {
            if text(start) != "transition" {
                continue;
            }
            let mut at = hash(start + 1) + 1;
            if text(at) != "on" {
                continue;
            }
            let mut actions = BTreeSet::new();
            at += 1;
            while name(at) {
                actions.insert(text(at));
                if text(at + 1) != "," {
                    break;
                }
                at += 2;
            }
            for (declaration, binder) in &parameters {
                if actions.contains(declaration.as_str()) {
                    scopes.push((*binder, at..statement_end(start)));
                }
            }
        }
        let mut renamed = BTreeSet::new();
        for (binder, scope) in scopes {
            renamed.insert(binder);
            renamed.extend(scope.filter(|&index| {
                // A use right of `.` is the binder too (`owner.p`); a
                // record constructor's `p:` is a field.
                tokens[index].text == tokens[binder].text && name(index) && text(index + 1) != ":"
            }));
        }
        let parameters = parameters
            .into_iter()
            .map(|(declaration, binder)| (declaration, text(binder).to_owned()))
            .collect();
        (renamed, parameters)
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
        let (bound, parameters) = self.clashing_binders(component);
        // A renamed binder takes `ns_name` unless the component writes that
        // name or the composition declares it (`b(p: T, a_p: T)`).
        let taken: BTreeSet<&str> = tokens
            .iter()
            .filter(|token| token.kind == Kind::Name)
            .map(|token| token.text.as_str())
            .chain(self.globals.iter().map(String::as_str))
            .collect();
        let fresh = |name: &str| {
            let lowered = format!("{namespace}_{name}");
            if !taken.contains(lowered.as_str()) {
                return lowered;
            }
            (1..)
                .map(|n| format!("{lowered}_{n}"))
                .find(|candidate| !taken.contains(candidate.as_str()))
                .expect("a free name")
        };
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
            let replacement = if bound.contains(&index) {
                fresh(&token.text)
            } else if let Some(target) = bindings.get(&token.text) {
                target.clone()
            } else if component.locals.contains(&token.text) {
                format!("{namespace}_{}", token.text)
            } else {
                continue;
            };
            // A binder's own `p:` declares it; only its uses right of `.`
            // read like a field.
            let declares =
                !bound.contains(&index) && tokens.get(index + 1).is_some_and(|t| t.text == ":");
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
            .map(|(name, (access, shape))| {
                (
                    name.clone(),
                    Contract {
                        shape: shape.clone(),
                        access: *access,
                    },
                )
            })
            .collect();
        let instance = Instance {
            path: file.path.clone(),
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
        Ok(FragmentInput::Edited(Edited {
            path: file.path.clone(),
            original: file.text.clone(),
            edits,
            instance: Some(instance),
            ports,
            contract: component.has_contract.then(|| component.contract.clone()),
            written_parameters: parameters
                .into_iter()
                .map(|(declaration, parameter)| {
                    (
                        format!("{namespace}_{declaration}"),
                        fresh(&parameter),
                        parameter,
                    )
                })
                .collect(),
        }))
    }
}

fn unquote(text: &str) -> &str {
    let path = text.trim_matches('"');
    path.strip_prefix("./").unwrap_or(path)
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
    let from = tokens.get(at).filter(|t| t.kind == Kind::Name)?;
    if word(at + 1) != Some("->") {
        return Some((
            idealis_model::Shape::Unary {
                sig: from.text.clone(),
                mult: idealis_model::Mult::One,
            },
            at,
        ));
    }
    let (mult, to_at) = match word(at + 2).and_then(multiplicity) {
        Some(mult) => (mult, at + 3),
        None => (idealis_model::Mult::One, at + 2),
    };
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
    let mut exports = composition.exports.clone();
    for file in &composition.files {
        if !file.plain {
            continue;
        }
        let mut edits = file.edits.clone();
        edits.sort_by_key(|(range, _)| range.start);
        fragments.push(FragmentInput::Edited(Edited {
            path: file.path.clone(),
            original: file.text.clone(),
            edits,
            instance: None,
            ports: BTreeMap::new(),
            contract: None,
            written_parameters: Vec::new(),
        }));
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
        if let FragmentInput::Edited(edited) = &mut fragment {
            edited.edits.sort_by_key(|(range, _)| range.start);
        }
        ports.clear();
        fragments.push(fragment);
    }
    let localization = match composition.localization.take() {
        Some(value) => serde_json::from_value(value)
            .map_err(|error| format!("{}: localization: {error}", path.display()))?,
        None => Default::default(),
    };
    Ok(Some(Project {
        fragments,
        exports: (!exports.is_empty()).then_some(exports),
        dictionary: composition.dictionary,
        specification: composition.specification,
        localization,
        domains: Vec::new(),
    }))
}
