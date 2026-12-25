//! `explain`: one structured account of why a model does not load or does
//! not stay inside its declarations (plan 0163). The same `Explanation` is
//! rendered as text for people and serialized as JSON for agents.
//!
//! Syntax and type errors come from the loader's `path:line:column: Kind:
//! message`. Rules below recognise mistakes recorded in the evaluation
//! corpus and otherwise fall back to the grammar of the enclosing block.
//! Runtime errors come from a breadth-first search of the reference machine
//! that stops at the first step leaving the integer scope or breaking a
//! declaration.

use idealis_model::reference::{Data, Fault, FaultKind, Machine, Next, Snapshot};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Syntax,
    Type,
    Runtime,
}

/// What the explanation is about: the var, its declaration, the behavior.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Subject {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub var: Option<String>,
    /// `lone`/`one`/`some`, a type whose `where` broke, or a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declaration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behavior: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<(String, String)>,
}

/// A proposed edit: the line to put in place of the excerpt's line, when
/// the edit is local to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fix {
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TraceStep {
    pub behavior: String,
    pub arguments: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Explanation {
    pub code: &'static str,
    pub phase: Phase,
    pub summary: String,
    pub rule: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trace: Vec<TraceStep>,
    pub fixes: Vec<Fix>,
    /// The checker's own message, unchanged.
    pub message: String,
}

/// Explain why the model at `path` fails to load, or the first step that
/// leaves its scope or breaks a declaration. Empty when there is neither.
pub fn explain_file(path: &str, max_states: usize) -> Vec<Explanation> {
    explain_search(path, max_states).explanations
}

/// The explanations, and why the search could not show there are none.
pub struct Search {
    pub explanations: Vec<Explanation>,
    /// Set when no error was found but the search did not cover the model,
    /// so the model is not shown to be clear.
    pub incomplete: Option<String>,
}

pub fn explain_search(path: &str, max_states: usize) -> Search {
    match crate::project::load_checked_model_written(path) {
        Err(error) => Search {
            explanations: vec![from_load_error(path, &error)],
            incomplete: None,
        },
        Ok((model, source, written)) => {
            let file = if path.ends_with(".json") {
                None
            } else {
                Some(source.as_str())
            };
            // A property the model does not check takes no part in the
            // search (#304).
            let model = model.asking(idealis_model::DECLARATIONS);
            match runtime(&model, path, file, &written, max_states) {
                Ok(found) => Search {
                    explanations: found.into_iter().collect(),
                    incomplete: None,
                },
                Err(reason) => Search {
                    explanations: Vec::new(),
                    incomplete: Some(reason),
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Loader errors

struct Located<'a> {
    file: String,
    line: usize,
    column: usize,
    kind: &'a str,
    message: &'a str,
}

fn locate(error: &str) -> Option<Located<'_>> {
    // `path:line:column: Kind: message`; the path may itself hold colons.
    let bytes: Vec<(usize, char)> = error.char_indices().collect();
    for (index, &(at, character)) in bytes.iter().enumerate() {
        if character != ':' {
            continue;
        }
        let rest = &error[at + 1..];
        let mut parts = rest.splitn(3, ':');
        let (Some(line), Some(column), Some(tail)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(line), Ok(column)) = (line.parse::<usize>(), column.parse::<usize>()) else {
            continue;
        };
        let tail = tail.trim_start();
        let (kind, message) = tail.split_once(": ").unwrap_or(("Error", tail));
        let _ = index;
        return Some(Located {
            file: error[..at].to_string(),
            line,
            column,
            kind,
            message,
        });
    }
    None
}

fn from_load_error(path: &str, error: &str) -> Explanation {
    let Some(located) = locate(error) else {
        return Explanation {
            code: "load-error",
            phase: Phase::Syntax,
            summary: error.lines().next().unwrap_or(error).to_string(),
            rule: "The model or project could not be read.".into(),
            file: path.into(),
            line: 0,
            column: 0,
            excerpt: String::new(),
            found: None,
            expected: None,
            subject: None,
            value: None,
            before: None,
            range: None,
            trace: Vec::new(),
            fixes: Vec::new(),
            message: error.into(),
        };
    };
    let source = std::fs::read_to_string(&located.file).unwrap_or_default();
    let text = Source::new(&source);
    let mut explanation = Explanation {
        code: "",
        phase: if located.kind == "Syntax" {
            Phase::Syntax
        } else {
            Phase::Type
        },
        summary: String::new(),
        rule: String::new(),
        file: located.file.clone(),
        line: located.line,
        column: located.column,
        excerpt: text.line(located.line).to_string(),
        found: None,
        expected: None,
        subject: None,
        value: None,
        before: None,
        range: None,
        trace: Vec::new(),
        fixes: Vec::new(),
        message: located.message.to_string(),
    };
    if explanation.phase == Phase::Syntax {
        syntax(&text, &located, &mut explanation);
    } else {
        types(&text, &located, &mut explanation);
    }
    explanation
}

struct Source<'a> {
    lines: Vec<&'a str>,
}

impl<'a> Source<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            lines: source.split('\n').collect(),
        }
    }
    fn line(&self, line: usize) -> &'a str {
        line.checked_sub(1)
            .and_then(|index| self.lines.get(index))
            .copied()
            .unwrap_or_default()
    }
    /// The byte offset of the first non-blank character of a 1-based line.
    fn offset(&self, line: usize) -> Option<usize> {
        let current = self.lines.get(line.checked_sub(1)?)?;
        let start: usize = self.lines[..line - 1]
            .iter()
            .map(|line| line.len() + 1)
            .sum();
        Some(start + current.len() - current.trim_start().len())
    }
    /// The characters before a 1-based position, across lines.
    fn before(&self, line: usize, column: usize) -> String {
        let mut text = String::new();
        for (index, current) in self.lines.iter().enumerate().take(line) {
            if index + 1 == line {
                text.extend(current.chars().take(column.saturating_sub(1)));
            } else {
                text.push_str(current);
                text.push('\n');
            }
        }
        text
    }
    /// The last character before a position that is not blank or in a comment.
    fn previous(&self, line: usize, column: usize) -> Option<(usize, usize, char)> {
        let mut line_number = line;
        let mut limit = column.saturating_sub(1);
        loop {
            let current = self.line(line_number);
            let code = current.split("//").next().unwrap_or_default();
            let characters: Vec<char> = code.chars().take(limit).collect();
            if let Some(index) = characters.iter().rposition(|c| !c.is_whitespace()) {
                return Some((line_number, index + 1, characters[index]));
            }
            if line_number <= 1 {
                return None;
            }
            line_number -= 1;
            limit = usize::MAX;
        }
    }
    /// The word in front of the innermost `{` still open at a position.
    fn block(&self, line: usize, column: usize) -> String {
        let before = self.before(line, column);
        let mut depth = 0usize;
        let characters: Vec<char> = before.chars().collect();
        for index in (0..characters.len()).rev() {
            match characters[index] {
                '}' => depth += 1,
                '{' if depth > 0 => depth -= 1,
                '{' => {
                    let head: String = characters[..index].iter().collect();
                    let head = head.trim_end();
                    let first = head
                        .rsplit('\n')
                        .next()
                        .unwrap_or_default()
                        .split_whitespace()
                        .next();
                    if head.ends_with(')') {
                        // A property may take parameters too (#443).
                        let always = first.filter(|word| *word == "always");
                        return always.unwrap_or("behavior").into();
                    }
                    let word: String = head
                        .chars()
                        .rev()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect();
                    if word.chars().next().is_some_and(char::is_uppercase)
                        && !head.trim_start().starts_with("data")
                        && !is_declaration_head(head)
                    {
                        return "record".into();
                    }
                    return match word.as_str() {
                        "guard" | "update" | "init" | "with" | "where" | "if" | "fact"
                        | "unless" => word,
                        _ => first.unwrap_or_default().to_string(),
                    };
                }
                _ => {}
            }
        }
        "top".into()
    }
    /// The lines of the declaration that starts at `line`.
    fn declaration(&self, line: usize) -> Vec<(usize, &'a str)> {
        let mut lines = vec![(line, self.line(line))];
        let mut number = line + 1;
        while number <= self.lines.len() {
            let current = self.line(number);
            if current
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace() && c != '}')
            {
                break;
            }
            lines.push((number, current));
            number += 1;
        }
        lines
    }
}

fn is_declaration_head(head: &str) -> bool {
    let first = head
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or_default();
    TOP.contains(&first)
}

const TOP: &[&str] = &[
    "model",
    "ordered",
    "enum",
    "variant",
    "data",
    "sig",
    "entity",
    "rel",
    "const",
    "var",
    "init",
    "behavior",
    "fact",
    "invariant",
    "reachable",
    "always",
    "deadlock",
    "transition",
    "leads_to",
    "eventually",
    "fairness",
    "derive",
    "scope",
];

fn found_and_expected(message: &str) -> (Option<String>, Option<String>) {
    let Some(rest) = message.strip_prefix("expected ") else {
        return (None, None);
    };
    match rest.split_once(", got ") {
        Some((expected, found)) => (
            Some(found.trim_matches('"').to_string()),
            Some(expected.to_string()),
        ),
        None => (None, Some(rest.to_string())),
    }
}

/// The rule of the declaration that starts the line, when the error is in
/// its head rather than inside one of its blocks.
fn header_grammar(block: &str, line: &str) -> Option<(&'static str, &'static str)> {
    if !matches!(block, "model" | "export" | "top") {
        return None;
    }
    let first = line.split_whitespace().next().unwrap_or_default();
    let rule = match first {
        "invariant" => {
            "`invariant Name [expect holds|violated] { … }`: `expect` comes right after the name, before the body."
        }
        "reachable" => {
            "`reachable Name [expect reachable|unreachable] { … }`: `expect` comes right after the name, before the body."
        }
        "always" => {
            "`always reachable Name[(params)] [expect holds|violated] { … } [unless { … }]`: `expect` comes after the name and its parameters, before the body, and `unless` after it."
        }
        "transition" => {
            "`transition Name [expect holds|violated] [on behavior] { … }`: `expect` comes right after the name, then `on`, then the body."
        }
        "deadlock" => {
            "`deadlock Name [expect holds|violated] [unless { … }]`: `expect` comes right after the name."
        }
        "leads_to" => {
            "`leads_to Name[(params)] [expect holds|violated] [with { … }] { trigger } { goal }`: `expect` comes after the name and its parameters, before `with`."
        }
        "eventually" => {
            "`eventually [always] Name[(params)] [expect holds|violated] [with { … }] { … }`: `expect` comes after the name and its parameters, before `with`."
        }
        "data" => {
            "`data Name = Type [where { … }]` or `data Name = { field: Type, … } [where { … }]`: the constraints of `where` sit in braces."
        }
        "var" => {
            "`var name: one T`, `lone T`, `set T` or `T -> lone U`: a state variable names its multiplicity."
        }
        "behavior" => {
            "`behavior name(param: T, …) { guard { … } update { … } }`, or with a result `behavior name(…) -> name: T { … return value }`."
        }
        _ => return None,
    };
    Some((
        TOP.iter()
            .find(|word| **word == first)
            .copied()
            .unwrap_or("model"),
        rule,
    ))
}

fn block_grammar(block: &str) -> &'static str {
    match block {
        "update" => {
            "In `update`, write assignments `name = expression` separated by newlines or commas. `let name = expression` lines come first. Assignments are not separated by `and`."
        }
        "guard" | "where" | "if" | "fact" | "invariant" | "reachable" | "always" | "transition"
        | "unless" => {
            "Conditions are separated by newlines or commas and combined with `and`, `or`, `not`, `implies`, `iff`. Compare with `=`, `!=`, `<`, `<=`, `>`, `>=`; test sets with `in`, `no`, `some`, `one`, `lone`."
        }
        "init" => {
            "`init` lists conditions on the initial state, such as `x = value`, `no x` or `some x`, separated by commas or newlines."
        }
        "with" => {
            "`with { … }` lists fairness items such as `weak a`, `strong a`, `weak a(*)` or `weak (a | b)`, separated by spaces, newlines or commas, each with its own `weak` or `strong`."
        }
        "record" => {
            "A record value is `Type { field: value, field: value }`: fields separated by commas, with no comma after the last field."
        }
        "behavior" => {
            "A behavior body holds `guard { … }` and `update { … }`, and `return value` at the end where the header declares a result."
        }
        _ => {
            "At the top level, write declarations: `model`, `enum`, `variant`, `data`, `var`, `init`, `behavior`, `invariant`, `reachable`, `always reachable`, `deadlock`, `transition`, `leads_to`, `eventually`, `fairness`, `scope`."
        }
    }
}

fn syntax(text: &Source<'_>, at: &Located<'_>, out: &mut Explanation) {
    let (found, expected) = found_and_expected(at.message);
    out.found = found.clone();
    out.expected = expected.clone();
    let found = found.unwrap_or_default();
    let expected = expected.unwrap_or_default();
    let block = text.block(at.line, at.column);
    let previous = text.previous(at.line, at.column);
    let closes = matches!(found.as_str(), "}" | ")" | "]") || TOP.contains(&found.as_str());

    // A list that ends with its separator.
    if closes && let Some((line, column, separator @ (',' | '|'))) = previous {
        let excerpt = text.line(line);
        let mut removed: String = excerpt.chars().take(column - 1).collect();
        removed.extend(excerpt.chars().skip(column));
        out.code = "trailing-separator";
        out.line = line;
        out.column = column;
        out.excerpt = excerpt.to_string();
        out.summary = format!("`{separator}` after the last item; nothing follows it");
        out.rule = if block == "record" {
            block_grammar("record").into()
        } else {
            format!("A list separated by `{separator}` cannot end with `{separator}`.")
        };
        out.fixes.push(Fix {
            description: format!("Remove the `{separator}` at the end of line {line}."),
            replacement: Some(removed.trim_end().to_string()),
        });
        return;
    }
    let excerpt = text.line(at.line);
    if found == "," && expected == "|" {
        let prefix: String = excerpt.chars().take(at.column - 1).collect();
        if let Some(quantifier) = last_quantifier(&prefix) {
            let rest: String = excerpt.chars().skip(at.column).collect();
            if let Some((second, tail)) = rest.split_once('|') {
                let replacement = format!("{prefix} | {quantifier} {} |{tail}", second.trim());
                out.code = "quantifier-binders";
                out.summary =
                    format!("`{quantifier}` binds one variable; a second one follows a comma");
                out.rule = "A quantifier binds one variable: `all x: T | body`. For two variables, nest them: `all x: T | all y: U | body`.".into();
                out.fixes.push(Fix {
                    description: format!("Nest a second `{quantifier}`."),
                    replacement: Some(replacement),
                });
                return;
            }
        }
    }
    if block == "update" && expected == "=" && excerpt.trim_start().starts_with("let ") {
        out.code = "let-order";
        out.summary = "a `let` after an assignment in `update`".into();
        out.rule = block_grammar("update").into();
        out.fixes.push(Fix {
            description: "Move this `let` line above the first assignment of the `update`.".into(),
            replacement: None,
        });
        return;
    }
    out.code = "unexpected-token";
    out.summary = if expected.is_empty() {
        at.message.to_string()
    } else {
        format!("unexpected `{found}` where {expected} was expected")
    };
    // Inside `model Name { … }` the innermost block is the model's own, so
    // an error in a declaration's head gets that declaration's rule, not
    // the list of declarations (plan 0172).
    let block = match header_grammar(&block, text.line(at.line)) {
        Some((keyword, rule)) => {
            out.rule = rule.into();
            keyword.to_string()
        }
        None => {
            out.rule = block_grammar(&block).into();
            block
        }
    };
    out.fixes.push(Fix {
        description: format!("Rewrite this part of the `{block}` following the rule above."),
        replacement: None,
    });
}

fn last_quantifier(prefix: &str) -> Option<&'static str> {
    let words: Vec<&str> = prefix.split_whitespace().collect();
    let position = words
        .iter()
        .rposition(|word| matches!(*word, "all" | "some" | "no" | "one" | "lone"))?;
    let tail = &words[position + 1..];
    (tail.len() <= 2 && tail.iter().any(|word| word.ends_with(':')) || tail.len() == 2).then(|| {
        match words[position] {
            "all" => "all",
            "some" => "some",
            "no" => "no",
            "one" => "one",
            _ => "lone",
        }
    })
}

fn identifiers(source: &Source<'_>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in &source.lines {
        let code = line.split("//").next().unwrap_or_default();
        for word in code.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            if word.len() >= 2
                && word.chars().next().is_some_and(char::is_alphabetic)
                && !names.iter().any(|name| name == word)
            {
                names.push(word.to_string());
            }
        }
    }
    names
}

fn variant_tags(source: &Source<'_>) -> Vec<String> {
    let mut tags = Vec::new();
    for line in &source.lines {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("variant ") else {
            continue;
        };
        let Some((_, alternatives)) = rest.split_once('=') else {
            continue;
        };
        for alternative in alternatives.split('|') {
            let tag: String = alternative
                .trim()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !tag.is_empty() {
                tags.push(tag);
            }
        }
    }
    tags
}

fn var_names(source: &Source<'_>) -> Vec<String> {
    source
        .lines
        .iter()
        .filter_map(|line| line.trim_start().strip_prefix("var "))
        .filter_map(|rest| rest.split(':').next())
        .map(|name| name.trim().trim_start_matches(['#', '@']).to_string())
        .collect()
}

fn distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, b) in right.iter().enumerate() {
            let current = row[j + 1];
            row[j + 1] = (previous + usize::from(a != *b))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            previous = current;
        }
    }
    row[right.len()]
}

fn closest(name: &str, candidates: &[String]) -> Option<String> {
    candidates
        .iter()
        .filter(|candidate| candidate.as_str() != name)
        .map(|candidate| (distance(name, candidate), candidate))
        .filter(|(distance, candidate)| {
            *distance <= 2 && *distance < candidate.len().max(name.len()) / 2 + 1
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate.clone())
}

/// Point the explanation at the first line of the declaration containing `needle`.
fn point(text: &Source<'_>, at: &Located<'_>, out: &mut Explanation, needle: &str) -> bool {
    for (number, line) in text.declaration(at.line) {
        let code = line.split("//").next().unwrap_or_default();
        if let Some(index) = find_word(code, needle) {
            out.line = number;
            out.column = code[..index].chars().count() + 1;
            out.excerpt = line.to_string();
            return true;
        }
    }
    false
}

fn find_word(code: &str, needle: &str) -> Option<usize> {
    let mut start = 0;
    while let Some(found) = code[start..].find(needle) {
        let index = start + found;
        let before = code[..index].chars().next_back();
        let after = code[index + needle.len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let symbol = !needle.chars().next().is_some_and(char::is_alphanumeric);
        if symbol || (!word(before) && !word(after)) {
            return Some(index);
        }
        start = index + needle.len();
    }
    None
}

fn types(text: &Source<'_>, at: &Located<'_>, out: &mut Explanation) {
    let message = at.message;
    let names = identifiers(text);
    if let Some(name) = message.strip_prefix("unknown name ") {
        // A behavior's result outside a transition on it (#400).
        if let Some((name, behavior)) = name
            .split_once(": it is the result of ")
            .and_then(|(name, rest)| Some((name, rest.split_once(',')?.0)))
        {
            point(text, at, out, name);
            out.code = "result-outside-transition";
            out.summary = format!("`{name}` is the result of `{behavior}` and has no value here");
            out.rule = format!(
                "A result is no part of the state. Only a transition on its behavior reads it: `transition Name on {behavior} {{ … {name} … }}`."
            );
            out.fixes.push(Fix {
                description: format!(
                    "Read `{name}` in a `transition Name on {behavior} {{ … }}`, or write the expression that `{behavior}` returns."
                ),
                replacement: None,
            });
            return;
        }
        let name = name.trim();
        if variant_tags(text).iter().any(|tag| tag == name) {
            point(text, at, out, name);
            let replaced = replace_word(&out.excerpt, name, &format!("{name}()"));
            out.code = "tag-parentheses";
            out.summary = format!("`{name}` is a tag; a tag value needs parentheses");
            out.rule = format!(
                "A variant value is written with parentheses even without a payload: `{name}()`. Only `is(x, {name})` takes the bare tag name."
            );
            out.fixes.push(Fix {
                description: format!("Write `{name}()`."),
                replacement: Some(replaced),
            });
            return;
        }
        point(text, at, out, name);
        unknown(
            out,
            "unknown-name",
            name,
            closest(name, &names),
            "No declaration, parameter or bound variable has this name here.",
        );
        return;
    }
    if let Some(name) = message.strip_prefix("unknown variant tag ") {
        let name = name.trim();
        point(text, at, out, name);
        unknown(
            out,
            "unknown-tag",
            name,
            closest(name, &variant_tags(text)),
            "`is(x, Tag)` and tag values need a tag of the variant.",
        );
        return;
    }
    if let Some((behavior, rest)) = message.split_once(": ")
        && let Some(name) = rest.strip_suffix(" is not a var")
    {
        point(text, at, out, name);
        unknown(
            out,
            "not-a-var",
            name,
            closest(name, &var_names(text)),
            &format!("`update` in `{behavior}` assigns only declared `var`s."),
        );
        return;
    }
    if message.contains("set operation of different arities") {
        for (number, line) in text.declaration(at.line) {
            if let Some(rewritten) = parenthesize_arrow(line) {
                out.code = "arrow-precedence";
                out.line = number;
                out.column = line
                    .find("->")
                    .map_or(1, |index| line[..index].chars().count() + 1);
                out.excerpt = line.to_string();
                out.summary =
                    "`->` binds tighter than `+` and `-`, so the arithmetic applies to a pair"
                        .into();
                out.rule = "`k -> v + 1` reads as `(k -> v) + 1`: a set of pairs plus a number. Put the arithmetic in parentheses: `k -> (v + 1)`.".into();
                out.fixes.push(Fix {
                    description: "Parenthesize the value after `->`.".into(),
                    replacement: Some(rewritten),
                });
                return;
            }
        }
    }
    if message.starts_with("expected one ") {
        for (number, line) in text.declaration(at.line) {
            if line.contains("payload(") {
                out.code = "payload-single-value";
                out.line = number;
                out.column = line
                    .find("payload(")
                    .map_or(1, |index| line[..index].chars().count() + 1);
                out.excerpt = line.to_string();
                out.summary = "`payload(…)` may be empty, so it cannot fill a place that needs exactly one value".into();
                out.rule = "`payload(x, Tag)` gives at most one value. A constructor argument needs exactly one, so confirm the case first: after `guard { is(x, Tag) }`, in the `then` of `if { is(x, Tag) }` and in the arm `Tag(p) =>` of a `match`, the payload is one value.".into();
                out.fixes.push(Fix {
                    description: "Confirm the case with `is(x, Tag)` in the guard or in a conditional, or name the payload with `match x { Tag(p) => … }`.".into(),
                    replacement: None,
                });
                out.fixes.push(Fix {
                    description: "Or choose the value with a value `if` over the possible payloads, e.g. `if { x = Tag(A) } then Other(A) else Other(B)`.".into(),
                    replacement: None,
                });
                out.fixes.push(Fix {
                    description: "Or take the payload as a parameter `p` and guard with `x = Tag(p)`, then build `Other(p)`.".into(),
                    replacement: None,
                });
                return;
            }
        }
    }
    if let Some(sorts) = message.strip_prefix("join of different sorts: ") {
        for (number, line) in text.declaration(at.line) {
            if let Some((left, right)) = dotted_pair(line, &var_names(text)) {
                let swapped =
                    line.replacen(&format!("{left}.{right}"), &format!("{right}.{left}"), 1);
                out.code = "join-sorts";
                out.line = number;
                out.column = line
                    .find(&format!("{left}.{right}"))
                    .map_or(1, |index| line[..index].chars().count() + 1);
                out.excerpt = line.to_string();
                out.summary = format!("`{left}.{right}` joins values of different types ({sorts})");
                out.rule = "`a.b` matches the last column of `a` with the first column of `b`; both must have the same type. `r.x` reads `r` backwards from `x`.".into();
                out.fixes.push(Fix {
                    description: format!("Join in the other order: `{right}.{left}`."),
                    replacement: Some(swapped),
                });
                return;
            }
        }
    }
    if message.starts_with("set operation of different sorts") {
        out.code = "set-sorts";
        out.summary = message.to_string();
        out.rule =
            "`+`, `-`, `&` and `=` on sets need both sides to hold values of the same type.".into();
        out.fixes.push(Fix {
            description: "Make both sides refer to the same type.".into(),
            replacement: None,
        });
        return;
    }
    if message.starts_with("an integer comparison needs exactly one integer") {
        out.code = "lone-integer";
        out.summary = "a value that may be empty is compared as a number".into();
        out.rule = "`<`, `<=`, `>` and `>=` need exactly one integer on each side. A field read through a `lone` var may be empty.".into();
        out.fixes.push(Fix {
            description: "Check presence first in the same condition: `some x and x.field < …`."
                .into(),
            replacement: None,
        });
        return;
    }
    out.code = "type-error";
    out.summary = message.to_string();
    out.rule = "The expression's types do not fit where it is used.".into();
}

fn unknown(
    out: &mut Explanation,
    code: &'static str,
    name: &str,
    suggestion: Option<String>,
    rule: &str,
) {
    out.code = code;
    out.summary = format!("`{name}` is not declared");
    out.rule = rule.into();
    if let Some(suggestion) = suggestion {
        out.fixes.push(Fix {
            description: format!("Did you mean `{suggestion}`?"),
            replacement: Some(replace_word(&out.excerpt, name, &suggestion)),
        });
    }
}

fn replace_word(line: &str, name: &str, with: &str) -> String {
    match find_word(line, name) {
        Some(index) => format!("{}{with}{}", &line[..index], &line[index + name.len()..]),
        None => line.to_string(),
    }
}

/// `k -> a.b + 1` becomes `k -> (a.b + 1)`.
fn parenthesize_arrow(line: &str) -> Option<String> {
    let index = line.find("->")?;
    let after = &line[index + 2..];
    let value = after.trim_start();
    if value.starts_with('(') {
        return None;
    }
    let end = value.find(['}', '\n']).unwrap_or(value.len());
    let expression = value[..end].trim_end();
    if !(expression.contains(" + ") || expression.contains(" - ")) {
        return None;
    }
    let lead = &line[..index + 2];
    let spacing = &after[..after.len() - value.len()];
    Some(format!(
        "{lead}{spacing}({expression}){}",
        &value[expression.len()..]
    ))
}

/// The first `a.b` on a line where both are declared vars.
fn dotted_pair(line: &str, vars: &[String]) -> Option<(String, String)> {
    let code = line.split("//").next().unwrap_or_default();
    let words: Vec<char> = code.chars().collect();
    let mut index = 0;
    while index < words.len() {
        if words[index] == '.' {
            let left: String = words[..index]
                .iter()
                .rev()
                .take_while(|c| c.is_alphanumeric() || **c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let right: String = words[index + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric() || **c == '_')
                .collect();
            if (vars.contains(&left) || vars.contains(&right))
                && !left.is_empty()
                && !right.is_empty()
            {
                return Some((left, right));
            }
        }
        index += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Runtime

type Parents = BTreeMap<Snapshot, Option<(Snapshot, String, Vec<(String, String)>)>>;

/// A value as a model's source writes it.
pub(crate) fn render(data: &Data) -> String {
    match data {
        Data::Atom(name) => name.clone(),
        Data::Int(value) => value.to_string(),
        Data::Record(name, fields) if fields.len() == 1 && fields[0].0 == "value" => {
            format!("{name}({})", render(&fields[0].1))
        }
        Data::Record(name, fields) => format!(
            "{name} {{ {} }}",
            fields
                .iter()
                .map(|(field, value)| format!("{field}: {}", render(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Data::Sequence(items) => format!(
            "[{}]",
            items.iter().map(render).collect::<Vec<_>>().join(", ")
        ),
        Data::Variant(tag, None) => format!("{tag}()"),
        Data::Variant(tag, Some(payload)) => format!("{tag}({})", render(payload)),
    }
}

fn render_value(tuples: &[Vec<Data>]) -> String {
    let items: Vec<String> = tuples
        .iter()
        .map(|tuple| tuple.iter().map(render).collect::<Vec<_>>().join(" -> "))
        .collect();
    match items.len() {
        0 => "none".into(),
        1 => items[0].clone(),
        _ => format!("{{{}}}", items.join(", ")),
    }
}

fn value_of(machine: &Machine<'_>, state: &Snapshot, var: &str) -> String {
    machine
        .state_data(state)
        .into_iter()
        .find(|(name, _)| name == var)
        .map(|(_, tuples)| render_value(&tuples))
        .unwrap_or_default()
}

fn runtime(
    model: &idealis_model::Model,
    path: &str,
    source: Option<&str>,
    written: &crate::project::Written,
    max_states: usize,
) -> Result<Option<Explanation>, String> {
    let machine =
        Machine::new(model).map_err(|error| format!("the model cannot be explored: {error}"))?;
    let mut parents: Parents = BTreeMap::new();
    let mut truncated = false;
    for configuration in machine.configurations() {
        let mut queue = VecDeque::new();
        parents.clear();
        let initial = machine.initial(&configuration);
        if let Some(message) = machine.evaluation_error() {
            return Err(format!("{message}; the search stopped there"));
        }
        for state in initial {
            if parents.insert(state.clone(), None).is_none() {
                queue.push_back(state);
            }
        }
        while let Some(state) = queue.pop_front() {
            let steps = machine.steps(&configuration, &state);
            if let Some(message) = machine.evaluation_error() {
                return Err(format!("{message}; the search stopped there"));
            }
            for step in steps {
                let arguments: Vec<(String, String)> = step
                    .args
                    .iter()
                    .map(|(name, value)| {
                        (
                            model.written_parameter(&step.action, name).to_owned(),
                            render(value),
                        )
                    })
                    .collect();
                match step.next {
                    Some(Next::State(next)) => {
                        if parents.contains_key(&next) {
                        } else if parents.len() >= max_states {
                            truncated = true;
                        } else {
                            parents.insert(
                                next.clone(),
                                Some((state.clone(), step.action.clone(), arguments)),
                            );
                            queue.push_back(next);
                        }
                    }
                    Some(Next::Broken(escaped) | Next::Outside(escaped)) => {
                        let mut trace = vec![TraceStep {
                            behavior: step.action.clone(),
                            arguments: arguments.clone(),
                        }];
                        let mut cursor = state.clone();
                        while let Some(Some((parent, behavior, arguments))) = parents.get(&cursor) {
                            trace.push(TraceStep {
                                behavior: behavior.clone(),
                                arguments: arguments.clone(),
                            });
                            cursor = parent.clone();
                        }
                        trace.reverse();
                        let fault =
                            machine.faults(&escaped).into_iter().next().ok_or_else(|| {
                                format!(
                                    "{} leaves the model, but no fault was located",
                                    step.action
                                )
                            })?;
                        return Ok(Some(runtime_explanation(
                            model,
                            &machine,
                            path,
                            source,
                            written,
                            &state,
                            &escaped,
                            &fault,
                            step.action,
                            arguments,
                            trace,
                        )));
                    }
                    None => {}
                }
            }
        }
    }
    if truncated {
        return Err(format!(
            "no error in the first {max_states} states; the search stopped there"
        ));
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn runtime_explanation(
    model: &idealis_model::Model,
    machine: &Machine<'_>,
    path: &str,
    source: Option<&str>,
    written: &crate::project::Written,
    state: &Snapshot,
    escaped: &Snapshot,
    fault: &Fault,
    behavior: String,
    arguments: Vec<(String, String)>,
    trace: Vec<TraceStep>,
) -> Explanation {
    let text = Source::new(source.unwrap_or_default());
    let behavior_line = written.declaration_line(&behavior).unwrap_or(0);
    // The fixes add to the guard, so point at it; without one, at the head.
    let guard_line = written.guard_line(&behavior).unwrap_or(behavior_line);
    let var_line = text
        .lines
        .iter()
        .position(|line| {
            line.trim_start().strip_prefix("var ").is_some_and(|rest| {
                rest.split(':')
                    .next()
                    .is_some_and(|name| name.trim() == fault.var)
            })
        })
        .map_or(0, |index| index + 1);
    let range = text.lines.iter().find_map(|line| {
        let rest = line.split("Int =").nth(1)?;
        Some(rest.split(',').next()?.trim().to_string())
    });
    let value = value_of(machine, escaped, &fault.var);
    let before = value_of(machine, state, &fault.var);
    // A composition's names as its files write them (issue #227).
    let behavior = written.name(&behavior);
    let var = written.name(&fault.var);
    let trace = trace
        .into_iter()
        .map(|step| TraceStep {
            behavior: written.name(&step.behavior),
            ..step
        })
        .collect();
    let call = format!(
        "{behavior}({})",
        arguments
            .iter()
            .map(|(name, value)| format!("{name} = {value}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let declaration_text = match text.offset(var_line) {
        Some(byte) if var_line > 0 => written.line(byte).2.trim().to_string(),
        _ => text.line(var_line).trim().to_string(),
    };
    let (code, declaration, summary, rule, fixes) = match &fault.kind {
        FaultKind::OutsideScope => (
            "scope-exit",
            None,
            format!(
                "`{call}` sets `{}` to {value}, outside `scope Int = {}`",
                var,
                range.clone().unwrap_or_default()
            ),
            format!(
                "Every integer a state holds must stay inside `scope Int = {}` (`Nat` also excludes negative numbers). The checker does not explore a state outside the scope, so the properties depending on it become `unknown`.",
                range.clone().unwrap_or_default()
            ),
            vec![
                Fix {
                    description: format!(
                        "Add a guard to `{behavior}` so that it runs only while the new value of `{}` stays in range (it was {before} before this step).",
                        var
                    ),
                    replacement: None,
                },
                Fix {
                    description: "Or widen `scope Int` if larger values are meant to be reachable."
                        .into(),
                    replacement: None,
                },
            ],
        ),
        FaultKind::Multiplicity(mult) => {
            let word = match mult {
                idealis_model::Mult::Lone => "lone",
                idealis_model::Mult::One => "one",
                idealis_model::Mult::Some => "some",
                idealis_model::Mult::Set => "set",
            };
            (
                "multiplicity",
                Some(word.to_string()),
                format!("`{call}` leaves `{var}` = {value}, breaking `{declaration_text}`"),
                match word {
                    "lone" => "`lone` allows at most one value (per key). `+` adds a value next to the existing one; `++` replaces it.".to_string(),
                    "one" => "`one` requires exactly one value (per key); an assignment that yields none or several breaks it.".to_string(),
                    _ => "`some` requires at least one value (per key).".to_string(),
                },
                vec![Fix {
                    description: format!(
                        "Guard `{behavior}` so that the result keeps the `{word}` declaration (for example require that the key has no value yet, or that the assigned set has exactly one element), or use `++` to replace instead of add."
                    ),
                    replacement: None,
                }],
            )
        }
        FaultKind::Domain(sig) if model.range(sig).is_some() => {
            // The declaration as written, so that a derived or pinned end
            // keeps its name; the model holds only the parsed ends.
            let range = text
                .lines
                .iter()
                .find_map(|line| {
                    let line = line.split("//").next()?.trim();
                    let rest = line.strip_prefix("entity ")?.trim_start();
                    let ends = rest
                        .strip_prefix(sig.as_str())?
                        .trim_start()
                        .strip_prefix('=')?;
                    Some(ends.trim().to_owned())
                })
                .unwrap_or_else(|| "lo..hi".to_owned());
            (
                "domain",
                Some(sig.clone()),
                format!(
                    "`{call}` builds a `{sig}` value outside `{sig} = {range}`: `{}` = {value}",
                    var
                ),
                format!(
                    "Values of `{sig}` are the integers {range}. A parameter of type `{sig}` ranges only over them, but an integer built by arithmetic is not filtered: storing one outside the range breaks `Declarations`."
                ),
                vec![Fix {
                    description: format!(
                        "Add to `{behavior}`'s guard a condition that keeps the stored integer within {range}."
                    ),
                    replacement: None,
                }],
            )
        }
        FaultKind::Domain(sig) if model.holds_range(sig) => (
            "domain",
            Some(sig.clone()),
            format!(
                "`{call}` builds a `{sig}` value with a field outside its declaration: `{}` = {value}",
                var
            ),
            format!(
                "A field of a range sort holds only the integers of the range, and a `where` must hold. A parameter of type `{sig}` ranges only over such values, but one built by arithmetic is not filtered: storing it breaks `Declarations`."
            ),
            vec![Fix {
                description: format!(
                    "Add to `{behavior}`'s guard a condition that keeps each field of `{sig}` within its range."
                ),
                replacement: None,
            }],
        ),
        FaultKind::Domain(sig) => (
            "domain",
            Some(sig.clone()),
            format!(
                "`{call}` builds a `{sig}` value that breaks its `where`: `{}` = {value}",
                var
            ),
            format!(
                "Values of `{sig}` must satisfy its `where`. A parameter of type `{sig}` ranges only over valid values, but a value built from separate parameters or arithmetic is not filtered: building an invalid one breaks `Declarations`."
            ),
            vec![Fix {
                description: format!(
                    "Add to `{behavior}`'s guard the same condition as `{sig}`'s `where`, stated on the parameters or values used to build it."
                ),
                replacement: None,
            }],
        ),
    };
    let (file, line, excerpt) = match text.offset(guard_line) {
        Some(byte) if guard_line > 0 => {
            let (file, line, excerpt) = written.line(byte);
            (file.display().to_string(), line, excerpt)
        }
        _ => (path.to_string(), 0, String::new()),
    };
    Explanation {
        code,
        phase: Phase::Runtime,
        summary,
        rule,
        file,
        line,
        column: if line > 0 { 1 } else { 0 },
        excerpt,
        found: None,
        expected: None,
        subject: Some(Subject {
            var: Some(var),
            declaration,
            behavior: Some(behavior),
            arguments,
        }),
        value: Some(value),
        before: Some(before),
        range: match fault.kind {
            FaultKind::OutsideScope => range,
            _ => None,
        },
        trace,
        fixes,
        message: match fault.kind {
            FaultKind::OutsideScope => "scope_exit".into(),
            _ => "declaration_violation".into(),
        },
    }
}

// ---------------------------------------------------------------------------
// Text for people

pub fn render_text(explanations: &[Explanation]) -> String {
    if explanations.is_empty() {
        return "No errors: the model loads and no reachable step leaves the integer scope or breaks a declaration.\n".into();
    }
    let mut out = String::new();
    for explanation in explanations {
        let label = match explanation.phase {
            Phase::Syntax => "syntax error",
            Phase::Type => "type error",
            Phase::Runtime => "runtime error",
        };
        out.push_str(&format!(
            "{label}[{}]: {}\n",
            explanation.code, explanation.summary
        ));
        if explanation.line > 0 {
            out.push_str(&format!(
                "  --> {}:{}:{}\n",
                explanation.file, explanation.line, explanation.column
            ));
            let number = explanation.line.to_string();
            let pad = " ".repeat(number.len());
            out.push_str(&format!("{pad} |\n{number} | {}\n", explanation.excerpt));
            let marker: String = explanation
                .excerpt
                .chars()
                .take(explanation.column.saturating_sub(1))
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect();
            out.push_str(&format!("{pad} | {marker}^\n"));
        }
        out.push_str(&format!("  = why: {}\n", explanation.rule));
        if let Some(subject) = &explanation.subject
            && explanation.phase == Phase::Runtime
            && let (Some(var), Some(before), Some(value)) =
                (&subject.var, &explanation.before, &explanation.value)
        {
            out.push_str(&format!(
                "  = value: `{var}` was {before}, became {value}\n"
            ));
        }
        if !explanation.trace.is_empty() {
            let steps: Vec<String> = explanation
                .trace
                .iter()
                .map(|step| {
                    format!(
                        "{}({})",
                        step.behavior,
                        step.arguments
                            .iter()
                            .map(|(name, value)| format!("{name} = {value}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .collect();
            out.push_str(&format!(
                "  = path from the initial state: {}\n",
                steps.join(" -> ")
            ));
        }
        for fix in &explanation.fixes {
            out.push_str(&format!("  = fix: {}\n", fix.description));
            if let Some(replacement) = &fix.replacement {
                for line in replacement.lines() {
                    out.push_str(&format!("        {line}\n"));
                }
            }
        }
        out.push_str(&format!("  = checker message: {}\n", explanation.message));
    }
    out
}
