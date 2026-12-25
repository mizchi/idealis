//! `idealis-check fmt`: the indentation of an Idealis source.
//!
//! Only the whitespace at the start of each line changes, and trailing
//! whitespace goes. Brackets decide the indentation of statements: a line
//! sits two columns right of the line that opened its innermost bracket,
//! and a line that starts with closing brackets sits where the line that
//! opened the first of them does. A line that continues the expression of
//! the line before it (it starts with an operator, `then`, `else`, `with` or
//! a brace, or the line before ends with an operator) and that its author
//! indented further than the statement's first line keeps that distance,
//! so continued expressions stay aligned as written. So do the lines of a
//! `derive` with `let` bindings, whose value has no brackets around it. The lines
//! inside a string that spans lines (`"""…"""`) are kept as they are.

use super::composition::{DECLARATIONS, Kind, Token, scan};

const INDENT: usize = 2;

/// Words and symbols that cannot start a statement.
const CONTINUES: &[&str] = &[
    "and", "or", "implies", "iff", "then", "else", "with", "in", "+", "-", "&", "|", ".", "->",
    "++", "=", "!", "<", ">", "*", "/", "%", "..", "{",
];

/// Words and symbols after which an expression goes on.
const OPEN_ENDED: &[&str] = &[
    ":", "and", "or", "implies", "iff", "then", "else", "in", "+", "-", "&", "|", "->", "++", "=",
    "<", ">", "*", "/", "%", "..",
];

fn opens(text: &str) -> bool {
    matches!(text, "{" | "(" | "[")
}

fn closes(text: &str) -> bool {
    matches!(text, "}" | ")" | "]")
}

/// Whether a line that starts with this word, followed by `next`, is a
/// declaration, and so not the next line of the one before it.
fn declares(word: &str, next: Option<&str>) -> bool {
    DECLARATIONS.contains(&word)
        || (word == "always" && next == Some("reachable"))
        || matches!(
            word,
            "config"
                | "connect"
                | "data"
                | "entity"
                | "enum"
                | "export"
                | "fact"
                | "fairness"
                | "init"
                | "instance"
                | "model"
                | "ordered"
                | "scope"
                | "sequence"
                | "type"
                | "variant"
        )
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The first line of the statement that later lines may continue.
struct Statement {
    written: usize,
    column: usize,
}

/// `source` with every line indented by its brackets. Fails if the result
/// would read as other tokens, which would be a bug of the formatter.
pub fn format(source: &str) -> Result<String, String> {
    let tokens = scan(source);
    let starts: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let line_of = |offset: usize| starts.partition_point(|&start| start <= offset) - 1;
    let lines: Vec<&str> = source.split('\n').collect();
    // The tokens that start on each line, and the lines inside a string.
    let mut by_line: Vec<Vec<&Token>> = vec![Vec::new(); lines.len()];
    let mut verbatim = vec![false; lines.len()];
    for token in &tokens {
        let first = line_of(token.span.start);
        by_line[first].push(token);
        if token.kind == Kind::Text {
            let last = line_of(token.span.end.saturating_sub(1).max(token.span.start));
            verbatim[first + 1..=last].fill(true);
        }
    }
    // The column of the line that opened each open bracket, and for each
    // depth the statement that a line at that depth may continue.
    let mut stack: Vec<usize> = Vec::new();
    let mut statements: Vec<Option<Statement>> = vec![None];
    // The `derive` whose `let` bindings and value the lines at its depth are.
    let mut derive: Option<(usize, Statement)> = None;
    let mut ended_open = true;
    let mut last_word = String::new();
    let mut out = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        let line_tokens = &by_line[index];
        if verbatim[index] {
            // Inside a string; the tokens after it on its last line still
            // open and close brackets.
            let column = stack.last().map_or(0, |column| column + INDENT);
            for token in line_tokens {
                if opens(&token.text) {
                    stack.push(column);
                } else if closes(&token.text) {
                    stack.pop();
                }
            }
            statements.resize_with(stack.len() + 1, || None);
            if let Some(last) = line_tokens.last() {
                ended_open = opens(&last.text);
                last_word.clone_from(&last.text);
            }
            out.push((*line).to_owned());
            continue;
        }
        let text = line.trim();
        let written = indentation(line);
        let base = stack.last().map_or(0, |column| column + INDENT);
        let depth = stack.len();
        // The column of a line that continues the statement at this depth,
        // kept at the distance its author wrote.
        let continued = |first: &str| {
            statements[depth]
                .as_ref()
                .filter(|statement| {
                    !ended_open
                        && written > statement.written
                        && (CONTINUES.contains(&first) || OPEN_ENDED.contains(&last_word.as_str()))
                })
                .map(|statement| statement.column + (written - statement.written))
        };
        let Some(first) = line_tokens.first() else {
            // A blank or comment line sits where a statement would; the
            // lines of a `#|` text go on like an expression.
            out.push(if text.is_empty() {
                String::new()
            } else if text.starts_with("#|") {
                format!("{}{text}", " ".repeat(continued("#|").unwrap_or(base)))
            } else {
                format!("{}{text}", " ".repeat(base))
            });
            continue;
        };
        let next = line_tokens.get(1).map(|token| token.text.as_str());
        let declares = declares(&first.text, next);
        let column = if closes(&first.text) {
            stack.last().copied().unwrap_or(0)
        } else if let Some(column) = continued(&first.text) {
            column
        } else if let Some((_, start)) = derive
            .as_ref()
            .filter(|(at, start)| *at == depth && written > start.written && !declares)
        {
            start.column + (written - start.written)
        } else {
            statements[depth] = Some(Statement {
                written,
                column: base,
            });
            // A line inside brackets does not end the derive around them.
            derive = derive.filter(|(at, _)| *at < depth);
            base
        };
        let follows = |word: &str| {
            line_tokens
                .windows(2)
                .any(|pair| pair[0].text == "=" && pair[1].text == word)
        };
        if first.text == "derive"
            && (follows("let")
                || line_tokens.last().is_some_and(|last| last.text == "=")
                    && by_line[index + 1..]
                        .iter()
                        .find_map(|tokens| tokens.first())
                        .is_some_and(|next| next.text == "let"))
        {
            derive = Some((depth, Statement { written, column }));
        }
        // Brackets opened on this line are relative to the outermost line
        // whose bracket this line closes, so `} then {` keeps its `if`'s place.
        let mut anchor = column;
        for token in line_tokens {
            if opens(&token.text) {
                stack.push(anchor);
            } else if closes(&token.text)
                && let Some(opened) = stack.pop()
            {
                anchor = anchor.min(opened);
            }
        }
        let last = line_tokens.last().expect("the line has a token");
        ended_open = opens(&last.text);
        last_word.clone_from(&last.text);
        let grew = stack.len() > depth;
        statements.resize_with(stack.len() + 1, || None);
        if closes(&first.text) || (grew && !ended_open) {
            // A statement goes on after the brackets this line closed, or
            // inside the bracket it opened before its first line break.
            statements[stack.len()] = Some(Statement { written, column });
        } else if grew {
            statements[stack.len()] = None;
        }
        out.push(format!("{}{text}", " ".repeat(column)));
    }
    let formatted = out.join("\n");
    let words = |text: &str| {
        scan(text)
            .into_iter()
            .map(|token| token.text)
            .collect::<Vec<_>>()
    };
    if words(&formatted) != words(source) {
        return Err("formatting would change the tokens of the source".to_owned());
    }
    Ok(formatted)
}
