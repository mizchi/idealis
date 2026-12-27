//! One document, three output formats. Every number is formatted before it reaches a format.

pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
}

pub enum Block {
    Table {
        title: String,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Text(String),
    Details {
        summary: String,
        text: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Html,
    Markdown,
    /// Markdown within the size limit of a GitHub Actions step summary.
    Github,
}

pub const MISSING: &str = "n/a";
const GITHUB_LIMIT: usize = 1024 * 1024;

pub fn or_missing<T>(value: Option<T>, format: impl FnOnce(T) -> String) -> String {
    value.map_or_else(|| MISSING.into(), format)
}

pub fn count(value: usize) -> String {
    value.to_string()
}

pub fn ratio(value: f64) -> String {
    format!("{value:.2}x")
}

pub fn nanoseconds(value: f64) -> String {
    let (scaled, unit) = match value.abs() {
        size if size >= 1e9 => (value / 1e9, "s"),
        size if size >= 1e6 => (value / 1e6, "ms"),
        size if size >= 1e3 => (value / 1e3, "µs"),
        _ => (value, "ns"),
    };
    format!("{scaled:.3} {unit}")
}

pub fn render(document: &Document, format: Format) -> String {
    match format {
        Format::Html => html(document),
        Format::Markdown => markdown(document, usize::MAX),
        Format::Github => markdown(document, GITHUB_LIMIT),
    }
}

/// Control characters could change a terminal or hide text.
fn visible(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            c if c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                '\u{fffd}'
            }
            c => c,
        })
        .collect()
}

/// Newlines become references: a raw one could start a workflow command, or end an HTML block in Markdown.
fn escape_html(text: &str) -> String {
    let mut output = String::new();
    for c in visible(text).chars() {
        match c {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            '\n' => output.push_str("&#10;"),
            c => output.push(c),
        }
    }
    output
}

/// Inline Markdown. Punctuation becomes numeric entities, which no Markdown rule reads as syntax.
fn escape_markdown(text: &str) -> String {
    let mut output = String::new();
    for c in visible(text).chars() {
        match c {
            '\n' | '\t' => output.push(' '),
            '&' | '<' | '>' | '|' | '`' | '*' | '_' | '[' | ']' | '\\' | '~' | '#' | '@' | ':'
            | '!' | '$' => {
                output.push_str(&format!("&#{};", c as u32));
            }
            c => output.push(c),
        }
    }
    output
}

fn html(document: &Document) -> String {
    let title = escape_html(&document.title);
    let mut output = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n<title>{title}</title>\n\
         <style>\n:root {{ color-scheme: light dark }}\nbody {{ font: 16px/1.5 system-ui, sans-serif; margin: 2rem }}\n\
         .scroll {{ overflow-x: auto }}\ntable {{ border-collapse: collapse; font-variant-numeric: tabular-nums }}\n\
         th, td {{ border-bottom: 1px solid; padding: .25rem .75rem; text-align: left; vertical-align: top }}\n\
         pre {{ overflow-x: auto }}\n</style>\n</head>\n<body>\n<h1>{title}</h1>\n"
    );
    for block in &document.blocks {
        match block {
            Block::Table {
                title,
                columns,
                rows,
            } => {
                let cells = |tag: &str, cells: &[String]| -> String {
                    cells
                        .iter()
                        .map(|cell| format!("<{tag}>{}</{tag}>", escape_html(cell)))
                        .collect()
                };
                output.push_str(&format!(
                    "<h2>{}</h2>\n<div class=\"scroll\"><table>\n<thead><tr>{}</tr></thead>\n<tbody>\n",
                    escape_html(title),
                    cells("th", columns)
                ));
                for row in rows {
                    output.push_str(&format!("<tr>{}</tr>\n", cells("td", row)));
                }
                output.push_str("</tbody>\n</table></div>\n");
            }
            Block::Text(text) => output.push_str(&format!("<p>{}</p>\n", escape_html(text))),
            Block::Details { summary, text } => output.push_str(&format!(
                "<details><summary>{}</summary><pre>{}</pre></details>\n",
                escape_html(summary),
                escape_html(text)
            )),
        }
    }
    output.push_str("</body>\n</html>\n");
    output
}

fn markdown(document: &Document, limit: usize) -> String {
    const CUT: &str = "\nThe rest of this report exceeds the size limit.\n";
    let mut output = format!("# {}\n", escape_markdown(&document.title));
    // Cut between rows and blocks only, so that a table or a fence is never left open.
    let mut push = |piece: &str| {
        if output.len() + piece.len() + CUT.len() > limit {
            return false;
        }
        output.push_str(piece);
        true
    };
    let mut complete = true;
    'blocks: for block in &document.blocks {
        let pieces = match block {
            Block::Table {
                title,
                columns,
                rows,
            } => {
                let line = |cells: &[String]| {
                    let cells = cells.iter().map(|cell| escape_markdown(cell));
                    format!("| {} |\n", cells.collect::<Vec<_>>().join(" | "))
                };
                let head = format!(
                    "\n## {}\n\n{}|{}\n",
                    escape_markdown(title),
                    line(columns),
                    " --- |".repeat(columns.len())
                );
                std::iter::once(head)
                    .chain(rows.iter().map(|row| line(row)))
                    .collect()
            }
            Block::Text(text) => vec![format!("\n{}\n", escape_markdown(text))],
            Block::Details { summary, text } => vec![format!(
                "\n<details><summary>{}</summary><pre>{}</pre></details>\n",
                escape_html(summary),
                escape_html(text)
            )],
        };
        for piece in &pieces {
            if !push(piece) {
                complete = false;
                break 'blocks;
            }
        }
    }
    if !complete {
        output.push_str(CUT);
    }
    output
}
