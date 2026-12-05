use super::{Emitter, Error, Result};
use serde_json::Value;

impl Emitter<'_> {
    pub(super) fn collection(&mut self, opcode: &str, args: &[Value]) -> Result<String> {
        if opcode == "Map" {
            return self.map_literal(args);
        }
        let values = self.all(args)?;
        let valid = |guard: String, body: String| {
            format!("IF {guard} THEN {body} ELSE Assert(FALSE, \"invalid Quint {opcode} bounds\")")
        };
        Ok(match (opcode, values.as_slice()) {
            ("tuples", factors) if factors.len() >= 2 => format!("({})", factors.join(" \\X ")),
            ("indices", [list]) => format!("(0 .. (Len({list}) - 1))"),
            ("range", [start, end]) => {
                let (a, b, i) = (self.bound("from"), self.bound("to"), self.bound("index"));
                let range = valid(
                    format!("{a} <= {b}"),
                    format!("[{i} \\in 1 .. ({b} - {a}) |-> {a} + ({i} - 1)]"),
                );
                format!("(LET {a} == {start} {b} == {end} IN {range})")
            }
            ("slice" | "replaceAt", [list, start, last]) => {
                let (xs, a, b) = (self.bound("list"), self.bound("index"), self.bound("arg"));
                let value = if opcode == "slice" {
                    valid(
                        format!("0 <= {a} /\\ {a} <= {b} /\\ {b} <= Len({xs})"),
                        format!("SubSeq({xs}, {a} + 1, {b})"),
                    )
                } else {
                    valid(
                        format!("0 <= {a} /\\ {a} < Len({xs})"),
                        format!("[{xs} EXCEPT ![{a} + 1] = {b}]"),
                    )
                };
                format!("(LET {xs} == {list} {a} == {start} {b} == {last} IN {value})")
            }
            _ => return Err(Error(format!("unsupported Quint arity for {opcode}"))),
        })
    }

    fn map_literal(&mut self, entries: &[Value]) -> Result<String> {
        let key = self.bound("key");
        if entries.is_empty() {
            return Ok(format!("[{key} \\in {{}} |-> TRUE]"));
        }
        if entries.iter().enumerate().all(|(index, entry)| {
            entry["kind"] == "app"
                && entry["opcode"] == "Tup"
                && entry["args"].as_array().is_some_and(|args| {
                    args.len() == 2
                        && args[0]["kind"] == "int"
                        && args[0]["value"].as_u64() == Some(index as u64)
                })
        }) {
            let values = entries
                .iter()
                .map(|entry| self.expression(&entry["args"][1]))
                .collect::<Result<Vec<_>>>()?;
            let table = self.bound("values");
            return Ok(format!(
                "(LET {table} == <<{}>> IN [{key} \\in 0 .. {} |-> {table}[{key} + 1]])",
                values.join(", "),
                entries.len() - 1
            ));
        }
        let (pairs, i, j) = (
            self.bound("entries"),
            self.bound("index"),
            self.bound("later"),
        );
        let keys = format!("{{{pairs}[{i}][1] : {i} \\in DOMAIN {pairs}}}");
        let final_position = format!(
            "(CHOOSE {i} \\in DOMAIN {pairs}: {pairs}[{i}][1] = {key} /\\ (\\A {j} \\in ({i} + 1) .. Len({pairs}): {pairs}[{j}][1] # {key}))"
        );
        Ok(format!(
            "(LET {pairs} == <<{}>> IN [{key} \\in {keys} |-> {pairs}[{final_position}][2]])",
            self.all(entries)?.join(", ")
        ))
    }
}
