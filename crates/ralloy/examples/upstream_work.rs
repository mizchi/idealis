//! The answer and the work of every command of the models shipped with
//! Alloy 6.2.0 (`tests/alloy/upstream`), loaded as the upstream replay does
//! (plan 0184). Prints one JSON object per command; a model ralloy rejects
//! is one object with its error. Work is deterministic, so this is the
//! effect measurement of a plan, not a timing.
//!
//! cargo run --release --example upstream_work -- <budget>
#[path = "../tests/alloy/oracle.rs"]
mod oracle;

use ralloy::Model;
use serde_json::json;

fn main() {
    let budget: u64 = std::env::args()
        .nth(1)
        .expect("usage: upstream_work <budget>")
        .parse()
        .expect("a budget in units of work");
    for (id, model) in oracle::upstream_models() {
        let parsed = match Model::parse_with_modules(&model.source, &model.modules) {
            Ok(parsed) => parsed,
            Err(error) => {
                println!("{}", json!({"model": id, "error": error.to_string()}));
                continue;
            }
        };
        for index in 0..parsed.commands().len() {
            let line = match parsed.analyze(index, budget) {
                Ok(analysis) => json!({
                    "model": id,
                    "command": index,
                    "status": format!("{:?}", analysis.status),
                    "work": analysis.stats.work,
                }),
                Err(error) => json!({"model": id, "command": index, "error": error.to_string()}),
            };
            println!("{line}");
        }
    }
}
