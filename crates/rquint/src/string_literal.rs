use crate::{Result, unsupported};

pub(super) fn encode(value: &str, context: &str) -> Result<String> {
    let mut literal = String::with_capacity(value.len() + 2);
    literal.push('"');
    for ch in value.chars() {
        match ch {
            '"' => literal.push_str(r#"\""#),
            '\\' => literal.push_str(r"\\"),
            '\n' => literal.push_str(r"\n"),
            '\r' => literal.push_str(r"\r"),
            '\t' => literal.push_str(r"\t"),
            '\u{c}' => literal.push_str(r"\f"),
            ' '..='~' | '\u{a1}'..='\u{ac}' | '\u{ae}'..='\u{ff}' if ch != '`' => {
                literal.push(ch);
            }
            ch => {
                return unsupported(format_args!(
                    "{context} cannot be emitted as a TLA+ literal: U+{:04X}",
                    u32::from(ch)
                ));
            }
        }
    }
    literal.push('"');
    Ok(literal)
}
