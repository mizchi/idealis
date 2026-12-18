//! The names a generated Rust module resolves in its own scope (#342), read
//! from its tokens. The bindings rename a sort whose type would collide
//! with one of them, so the decision follows what the module emits.
use std::collections::BTreeSet;

/// The names of a module: `used` holds every name it defines, imports or
/// refers to in its own scope; `types` those of them it defines, imports or
/// uses as a path in the type namespace.
#[derive(Debug, Default)]
pub(super) struct Names {
    pub(super) used: BTreeSet<String>,
    pub(super) types: BTreeSet<String>,
}

/// The types and traits of the Rust prelude and the primitive types, which
/// a module item of the same name would shadow.
const PRELUDE_TYPES: &[&str] = &[
    "AsMut",
    "AsRef",
    "Box",
    "Clone",
    "Copy",
    "Default",
    "DoubleEndedIterator",
    "Drop",
    "Eq",
    "ExactSizeIterator",
    "Extend",
    "Fn",
    "FnMut",
    "FnOnce",
    "From",
    "FromIterator",
    "Into",
    "IntoIterator",
    "Iterator",
    "Option",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "Result",
    "Send",
    "Sized",
    "String",
    "Sync",
    "ToOwned",
    "ToString",
    "TryFrom",
    "TryInto",
    "Unpin",
    "Vec",
    "bool",
    "char",
    "f32",
    "f64",
    "i128",
    "i16",
    "i32",
    "i64",
    "i8",
    "isize",
    "str",
    "u128",
    "u16",
    "u32",
    "u64",
    "u8",
    "usize",
];

const KEYWORDS: &[&str] = &[
    "_", "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
    "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
    "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true",
    "type", "union", "unsafe", "use", "where", "while",
];

impl Names {
    /// Whether a name is in the type namespace of the module.
    pub(super) fn is_type(&self, name: &str) -> bool {
        self.types.contains(name) || PRELUDE_TYPES.contains(&name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    Ident(&'a str),
    Punct(&'a str),
    Literal,
}

/// The tokens of generated Rust, without comments and attributes.
fn tokens(source: &str) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let ident_char = |c: char| c.is_alphanumeric() || c == '_';
    while i < bytes.len() {
        let rest = &source[i..];
        let c = rest.chars().next().expect("a character");
        if c.is_whitespace() {
            i += c.len_utf8();
        } else if rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            let mut depth = 0;
            let mut j = 0;
            while j < rest.len() {
                if rest[j..].starts_with("/*") {
                    depth += 1;
                    j += 2;
                } else if rest[j..].starts_with("*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += rest[j..].chars().next().map_or(1, char::len_utf8);
                }
            }
            i += j;
        } else if let Some(length) = raw_string(rest) {
            out.push(Token::Literal);
            i += length;
        } else if c == '"' || rest.starts_with("b\"") {
            let start = usize::from(c == 'b') + 1;
            let mut j = start;
            while j < rest.len() {
                match rest.as_bytes()[j] {
                    b'\\' => j += 2,
                    b'"' => break,
                    _ => j += 1,
                }
            }
            out.push(Token::Literal);
            i += (j + 1).min(rest.len());
        } else if c == '\'' {
            // A char literal, or a lifetime, which names nothing in scope.
            let after: Vec<char> = rest.chars().skip(1).take(2).collect();
            let length = if after.first() == Some(&'\\') {
                rest.get(3..)
                    .and_then(|tail| tail.find('\''))
                    .map_or(rest.len(), |j| j + 4)
            } else if after.get(1) == Some(&'\'') {
                1 + after[0].len_utf8() + 1
            } else {
                1 + rest[1..]
                    .find(|c: char| !ident_char(c))
                    .unwrap_or(rest.len() - 1)
            };
            out.push(Token::Literal);
            i += length;
        } else if c.is_ascii_digit() {
            let length = rest.find(|c: char| !ident_char(c)).unwrap_or(rest.len());
            out.push(Token::Literal);
            i += length;
        } else if ident_char(c) {
            let start = if rest.starts_with("r#") { 2 } else { 0 };
            let length = start
                + rest[start..]
                    .find(|c: char| !ident_char(c))
                    .unwrap_or(rest.len() - start);
            out.push(Token::Ident(&rest[..length]));
            i += length;
        } else {
            let length = ["::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", ".."]
                .iter()
                .find(|p| rest.starts_with(**p))
                .map_or(c.len_utf8(), |p| p.len());
            out.push(Token::Punct(&rest[..length]));
            i += length;
        }
    }
    without_attributes(out)
}

/// The length of a raw string literal at the start of `rest`.
fn raw_string(rest: &str) -> Option<usize> {
    let body = rest.strip_prefix("br").or_else(|| rest.strip_prefix('r'))?;
    let hashes = body.len() - body.trim_start_matches('#').len();
    let open = body[hashes..].strip_prefix('"')?;
    let close = format!("\"{}", "#".repeat(hashes));
    let end = open.find(&close)?;
    Some(rest.len() - open.len() + end + close.len())
}

fn without_attributes(tokens: Vec<Token<'_>>) -> Vec<Token<'_>> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i] == Token::Punct("#") {
            let open = if tokens.get(i + 1) == Some(&Token::Punct("!")) {
                i + 2
            } else {
                i + 1
            };
            if tokens.get(open) == Some(&Token::Punct("[")) {
                let mut depth = 0;
                let mut j = open;
                while j < tokens.len() {
                    match tokens[j] {
                        Token::Punct("[") => depth += 1,
                        Token::Punct("]") => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                i = j + 1;
                continue;
            }
        }
        out.push(tokens[i]);
        i += 1;
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Paren,
    Bracket,
    Brace,
    /// The body of an enum, whose variants have a namespace of their own.
    Variants,
}

/// The names `source`, a generated Rust module, uses in its own scope.
/// Names after `.` or `::`, macro names, methods, fields, enum variants and
/// the generic parameters of an item are not in the module's scope.
pub(super) fn names(source: &str) -> Names {
    let tokens = tokens(source);
    let mut names = Names::default();
    let mut open: Vec<Open> = Vec::new();
    // The generic parameters of the current top-level item.
    let mut generics: BTreeSet<&str> = BTreeSet::new();
    let mut i = 0;
    while i < tokens.len() {
        let prev = i.checked_sub(1).map(|j| tokens[j]);
        let next = tokens.get(i + 1).copied();
        match tokens[i] {
            Token::Punct(p @ ("(" | "[" | "{")) => {
                open.push(match p {
                    "(" => Open::Paren,
                    "[" => Open::Bracket,
                    _ if enum_body(&tokens[..i]) => Open::Variants,
                    _ => Open::Brace,
                });
            }
            Token::Punct(")" | "]" | "}") => {
                open.pop();
                if open.is_empty() && tokens[i] == Token::Punct("}") {
                    generics.clear();
                }
            }
            Token::Punct(";") if open.is_empty() => generics.clear(),
            Token::Punct("<") if declares_generics(prev, i.checked_sub(2).map(|j| tokens[j])) => {
                generics.extend(generic_parameters(&tokens[i..]));
            }
            Token::Ident("use") if open.is_empty() => {
                let end = tokens[i..]
                    .iter()
                    .position(|t| *t == Token::Punct(";"))
                    .map_or(tokens.len(), |j| i + j);
                for name in imported(&tokens[i + 1..end]) {
                    names.used.insert(name.to_owned());
                    names.types.insert(name.to_owned());
                }
                i = end;
                continue;
            }
            Token::Ident(name) => {
                let skipped = KEYWORDS.contains(&name)
                    || generics.contains(name)
                    || matches!(prev, Some(Token::Punct("." | "::")))
                    || next == Some(Token::Punct("!"))
                    || (prev == Some(Token::Ident("fn")) && !open.is_empty())
                    || (open.last() == Some(&Open::Variants)
                        && matches!(prev, Some(Token::Punct("{" | ","))))
                    || (matches!(open.last(), Some(Open::Brace | Open::Variants))
                        && next == Some(Token::Punct(":"))
                        && !matches!(prev, Some(Token::Ident("let" | "mut" | "ref"))));
                if !skipped {
                    names.used.insert(name.to_owned());
                    let defines_type = matches!(
                        prev,
                        Some(Token::Ident("struct" | "enum" | "trait" | "type" | "union"))
                    );
                    if defines_type || next == Some(Token::Punct("::")) {
                        names.types.insert(name.to_owned());
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    names
}

/// Whether the `{` after `before` opens the body of an enum:
/// `enum Name {` or `enum Name<...> {`.
fn enum_body(before: &[Token<'_>]) -> bool {
    let mut j = before.len();
    if j >= 1 && before[j - 1] == Token::Punct(">") {
        let mut depth = 0;
        while j > 0 {
            j -= 1;
            match before[j] {
                Token::Punct(">") => depth += 1,
                Token::Punct("<") => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    j >= 2 && matches!(before[j - 1], Token::Ident(_)) && before[j - 2] == Token::Ident("enum")
}

/// Whether a `<` after `prev` (and `before` it) opens the generic
/// parameters of an item: `impl<`, `fn name<`, `struct Name<`, ...
fn declares_generics(prev: Option<Token<'_>>, before: Option<Token<'_>>) -> bool {
    prev == Some(Token::Ident("impl"))
        || (matches!(prev, Some(Token::Ident(_)))
            && matches!(
                before,
                Some(Token::Ident(
                    "fn" | "struct" | "enum" | "trait" | "type" | "union"
                ))
            ))
}

/// The parameters a generic list starting at `tokens[0]`, a `<`, declares.
fn generic_parameters<'a>(tokens: &[Token<'a>]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut depth = 0;
    for (j, token) in tokens.iter().enumerate() {
        match token {
            Token::Punct("<") => depth += 1,
            Token::Punct(">") => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Token::Ident(name) if depth == 1 && !KEYWORDS.contains(name) => {
                let prev = tokens[j - 1];
                if matches!(prev, Token::Punct("<" | ",") | Token::Ident("const")) {
                    out.push(*name);
                }
            }
            _ => {}
        }
    }
    out
}

/// The names a `use` tree brings into scope, and the crate or module it
/// starts from, which a module item of the same name would make ambiguous.
fn imported<'a>(tree: &[Token<'a>]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for (j, token) in tree.iter().enumerate() {
        let Token::Ident(name) = *token else { continue };
        if KEYWORDS.contains(&name) {
            continue;
        }
        let next = tree.get(j + 1).copied();
        let prev = j.checked_sub(1).map(|k| tree[k]);
        let root = j == 0 || (j == 1 && prev == Some(Token::Punct("::")));
        let leaf = matches!(next, None | Some(Token::Punct("," | "}")));
        let alias = prev == Some(Token::Ident("as"));
        let renamed = next == Some(Token::Ident("as"));
        if (root || leaf || alias) && !renamed {
            out.push(name);
        }
    }
    out
}
