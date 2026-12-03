//! `idealis mutate`: enumerate mutants of a finite model, and run a driver check against each to
//! report how many it kills. A kill shows that the check can tell the mutant from the model; it
//! measures the discriminating power of the check, not bugs in the implementation.

mod analysis;
mod operators;

use crate::Result;
use crate::drive;
use analysis::{Class, Graph, Witness};
use idealis_core::FiniteModel;
use operators::{Mutant, OPERATORS};
use serde_json::{Value as Json, json};

const USAGE: &str = "Usage: idealis mutate list <model.json> [--operators a,b] [--max-candidates N] [--max-pairs N] [--witnesses]
       idealis mutate show <model.json> <mutant-id> [--max-candidates N]
       idealis mutate run <model.json> [--operators a,b] [--max-candidates N] [--max-pairs N] [--witnesses] [--max-mutants N] [--mutant-seed N] [--min-score X] [--report path] [drive options: --edge-cover | --property ... | --replay case.json, --timeout ms] -- command [args...]";

/// `drive` options that take a value, forwarded with it.
const DRIVE_VALUES: [&str; 10] = [
    "--seed",
    "--cases",
    "--min-length",
    "--max-length",
    "--max-shrink-checks",
    "--timeout",
    "--replay",
    "--processes",
    "--length",
    "--max-nodes",
];

fn usage(message: &str) -> (u8, String) {
    (2, format!("{message}\n{USAGE}"))
}

struct Selection {
    operators: Vec<&'static str>,
    max_candidates: usize,
    max_pairs: usize,
    /// Include each witness trace in the output (it can be as long as the model is deep).
    witnesses: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            operators: OPERATORS.to_vec(),
            max_candidates: 3,
            max_pairs: 100_000,
            witnesses: false,
        }
    }
}

fn value<T: std::str::FromStr>(name: &str, v: Option<String>) -> Result<T> {
    v.ok_or_else(|| usage(&format!("{name} needs a value")))?
        .parse()
        .map_err(|_| usage(&format!("{name} has an invalid value")))
}

impl Selection {
    /// Consumes a selection option; returns false when `arg` is not one.
    fn option(&mut self, arg: &str, args: &mut impl Iterator<Item = String>) -> Result<bool> {
        match arg {
            "--operators" => {
                let list: String = value("--operators", args.next())?;
                self.operators = list
                    .split(',')
                    .map(|name| {
                        OPERATORS
                            .iter()
                            .copied()
                            .find(|o| *o == name)
                            .ok_or_else(|| {
                                usage(&format!(
                                    "unknown operator {name}; expected some of {}",
                                    OPERATORS.join(",")
                                ))
                            })
                    })
                    .collect::<Result<_>>()?;
            }
            "--max-candidates" => self.max_candidates = value("--max-candidates", args.next())?,
            "--max-pairs" => self.max_pairs = value("--max-pairs", args.next())?,
            "--witnesses" => self.witnesses = true,
            _ => return Ok(false),
        }
        if self.max_candidates == 0 {
            return Err(usage("--max-candidates must be 1 or more"));
        }
        Ok(true)
    }

    fn enumerate(&self, model: &FiniteModel) -> Vec<Mutant> {
        operators::enumerate(model, &self.operators, self.max_candidates)
    }
}

fn load(path: &str) -> Result<FiniteModel> {
    drive::load(path)?
        .normalize()
        .map_err(|e| (2, format!("invalid finite model: {e}")))
}

struct Classified {
    mutant: Mutant,
    class: Class,
    witness: Option<Witness>,
}

fn classify(model: &FiniteModel, s: &Selection) -> (Graph, Vec<Classified>) {
    let mut graph = Graph::new(model, s.max_pairs);
    let all = s
        .enumerate(model)
        .into_iter()
        .map(|mutant| {
            let v = graph.classify(model, &mutant.change, s.max_pairs);
            Classified {
                mutant,
                class: v.class,
                witness: v.witness,
            }
        })
        .collect();
    (graph, all)
}

fn entry(graph: &Graph, c: &Classified, witnesses: bool) -> Json {
    let mut e = json!({
        "id": c.mutant.id, "operator": c.mutant.operator,
        "description": c.mutant.description, "class": c.class.name(),
    });
    if let Some(w) = &c.witness {
        e["witnessSteps"] = json!(graph.witness_steps(w));
        if witnesses {
            e["witness"] = graph.witness_json(w);
        }
    }
    e
}

fn class_totals(all: &[Classified]) -> Json {
    let n = |class: Class| all.iter().filter(|c| c.class == class).count();
    json!({
        "distinguishable": n(Class::Distinguishable), "undetectable": n(Class::Undetectable),
        "equivalent": n(Class::Equivalent), "unknown": n(Class::Unknown),
    })
}

fn list(mut args: impl Iterator<Item = String>) -> Result<u8> {
    let mut path = None;
    let mut s = Selection::default();
    while let Some(arg) = args.next() {
        if !s.option(&arg, &mut args)? {
            if arg.starts_with("--") || path.is_some() {
                return Err(usage(&format!("unexpected argument {arg}")));
            }
            path = Some(arg);
        }
    }
    let path = path.ok_or_else(|| usage("a model path is required"))?;
    let model = load(&path)?;
    let (graph, all) = classify(&model, &s);
    let report = json!({
        "format": "idealis.mutants", "version": 1, "model": model.name,
        "operators": s.operators, "maxCandidates": s.max_candidates, "maxPairs": s.max_pairs,
        "total": all.len(), "classes": class_totals(&all),
        "mutants": all.iter().map(|c| entry(&graph, c, s.witnesses)).collect::<Vec<_>>(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("serializable")
    );
    Ok(0)
}

fn show(mut args: impl Iterator<Item = String>) -> Result<u8> {
    let mut positional = vec![];
    let mut s = Selection::default();
    while let Some(arg) = args.next() {
        if !s.option(&arg, &mut args)? {
            positional.push(arg);
        }
    }
    let [path, id] = positional.as_slice() else {
        return Err(usage("show needs a model path and a mutant id"));
    };
    let model = load(path)?;
    let mutant = s
        .enumerate(&model)
        .into_iter()
        .find(|m| &m.id == id)
        .ok_or_else(|| (2, format!("no mutant {id} in {path}")))?;
    let text = serde_json::to_string_pretty(&operators::apply(&model, &mutant.change))
        .expect("serializable");
    println!("{text}");
    Ok(0)
}

/// xorshift32, as the property generator uses, for a reproducible run order.
fn shuffle<T>(items: &mut [T], seed: u32) {
    let mut x = seed;
    for i in (1..items.len()).rev() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        items.swap(i, x as usize % (i + 1));
    }
}

struct RunOptions {
    selection: Selection,
    max_mutants: Option<usize>,
    mutant_seed: u32,
    min_score: Option<f64>,
    report: Option<String>,
    check: drive::Options,
}

fn parse_run(mut args: impl Iterator<Item = String>) -> Result<RunOptions> {
    let mut selection = Selection::default();
    let mut max_mutants = None;
    let mut mutant_seed = 1u32;
    let mut min_score = None;
    let mut report = None;
    let mut path = None;
    let mut forward = vec![];
    while let Some(arg) = args.next() {
        if selection.option(&arg, &mut args)? {
            continue;
        }
        match arg.as_str() {
            "--max-mutants" => max_mutants = Some(value("--max-mutants", args.next())?),
            "--mutant-seed" => mutant_seed = value("--mutant-seed", args.next())?,
            "--min-score" => {
                let x: f64 = value("--min-score", args.next())?;
                if !(0.0..=1.0).contains(&x) {
                    return Err(usage("--min-score must be between 0 and 1"));
                }
                min_score = Some(x);
            }
            "--report" => report = Some(value("--report", args.next())?),
            "--model" => path = Some(value("--model", args.next())?),
            "--concurrent" => {
                return Err(usage(
                    "--concurrent is not supported by mutate: concurrent checks are probabilistic and need every action enabled in every state",
                ));
            }
            "--" => {
                forward.push(arg);
                forward.extend(args.by_ref());
                break;
            }
            other if !other.starts_with("--") && path.is_none() => path = Some(arg),
            other => {
                forward.push(arg.clone());
                if DRIVE_VALUES.contains(&other) {
                    forward.extend(args.next());
                }
            }
        }
    }
    if mutant_seed == 0 {
        return Err(usage("--mutant-seed must be 1 or more"));
    }
    let path: String = path.ok_or_else(|| usage("a model path is required"))?;
    let check = drive::parse(["--model".to_string(), path].into_iter().chain(forward))
        .map_err(|(code, message)| (code, format!("{message}\n{USAGE}")))?;
    Ok(RunOptions {
        selection,
        max_mutants,
        mutant_seed,
        min_score,
        report,
        check,
    })
}

/// The outcome of the check against one mutant.
fn outcome(result: Result<(u8, Json)>) -> Json {
    match result {
        Ok((0, _)) => json!({"outcome": "survived"}),
        Ok((1, report)) => {
            json!({"outcome": "killed", "status": report["status"], "mismatch": report["mismatch"]})
        }
        Ok((_, report)) => {
            json!({"outcome": "invalid", "status": report["status"], "reason": report["reason"]})
        }
        Err((_, message)) => json!({"outcome": "invalid", "error": message}),
    }
}

fn run(args: impl Iterator<Item = String>) -> Result<u8> {
    let o = parse_run(args)?;
    let model = load(&o.check.model)?;
    let (graph, all) = classify(&model, &o.selection);
    let mut report = json!({
        "format": "idealis.mutation-report", "version": 1, "model": model.name,
        "check": drive::describe(&o.check), "operators": o.selection.operators,
        "maxCandidates": o.selection.max_candidates, "maxPairs": o.selection.max_pairs,
        "mutantSeed": o.mutant_seed, "maxMutants": o.max_mutants,
        "classes": class_totals(&all),
    });
    let (code, baseline) = drive::check(&model, &o.check)?;
    report["baseline"] = json!({"status": baseline["status"]});
    let mut entries: Vec<Json> = all
        .iter()
        .map(|c| entry(&graph, c, o.selection.witnesses))
        .collect();
    if code != 0 {
        // A check that rejects the original model says nothing about mutants.
        report["baseline"] = baseline;
        report["status"] = json!("baseline-failed");
        for e in &mut entries {
            e["outcome"] = json!("not-run");
        }
        report["mutants"] = json!(entries);
        return finish(&report, o.report.as_deref(), 2);
    }
    let mut order: Vec<usize> = (0..all.len())
        .filter(|&i| matches!(all[i].class, Class::Distinguishable | Class::Unknown))
        .collect();
    shuffle(&mut order, o.mutant_seed);
    let budget = o.max_mutants.unwrap_or(usize::MAX);
    for (n, &i) in order.iter().enumerate() {
        let result = if n < budget {
            outcome(drive::check(
                &operators::apply(&model, &all[i].mutant.change),
                &o.check,
            ))
        } else {
            json!({"outcome": "not-run"})
        };
        for (k, v) in result.as_object().expect("object") {
            if !v.is_null() {
                entries[i][k] = v.clone();
            }
        }
    }
    for (e, c) in entries.iter_mut().zip(&all) {
        if matches!(c.class, Class::Equivalent | Class::Undetectable) {
            e["outcome"] = json!("excluded");
        }
    }
    let n = |name: &str| entries.iter().filter(|e| e["outcome"] == name).count();
    let (killed, survived, not_run) = (n("killed"), n("survived"), n("not-run"));
    let possibly_equivalent = entries
        .iter()
        .zip(&all)
        .filter(|(e, c)| e["outcome"] == "survived" && c.class == Class::Unknown)
        .count();
    report["totals"] = json!({
        "mutants": entries.len(), "killed": killed, "survived": survived,
        "invalid": n("invalid"), "notRun": not_run, "excluded": n("excluded"),
        "possiblyEquivalent": possibly_equivalent,
    });
    let score = (killed + survived > 0).then(|| killed as f64 / (killed + survived) as f64);
    report["score"] = json!(score);
    let (status, code) = if not_run > 0 {
        ("bounded", 2)
    } else if score.is_none() {
        ("empty", 2)
    } else if matches!((o.min_score, score), (Some(min), Some(s)) if s < min) {
        ("complete", 1)
    } else {
        ("complete", 0)
    };
    report["status"] = json!(status);
    report["mutants"] = json!(entries);
    finish(&report, o.report.as_deref(), code)
}

fn finish(report: &Json, path: Option<&str>, code: u8) -> Result<u8> {
    let text = serde_json::to_string_pretty(report).expect("serializable report");
    if let Some(path) = path {
        std::fs::write(path, &text).map_err(|e| (2, format!("cannot write {path}: {e}")))?;
    }
    println!("{text}");
    Ok(code)
}

pub fn dispatch(mut args: impl Iterator<Item = String>) -> Result<u8> {
    match args.next().as_deref() {
        Some("list") => list(args),
        Some("show") => show(args),
        Some("run") => run(args),
        Some(other) => Err(usage(&format!("unknown mutate command {other}"))),
        None => Err(usage("a mutate command is required")),
    }
}

#[cfg(test)]
mod tests {
    use super::shuffle;

    #[test]
    fn shuffle_is_a_seeded_permutation() {
        let mut a: Vec<usize> = (0..20).collect();
        let mut b = a.clone();
        shuffle(&mut a, 7);
        shuffle(&mut b, 7);
        assert_eq!(a, b);
        let mut sorted = a.clone();
        sorted.sort();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        let mut c: Vec<usize> = (0..20).collect();
        shuffle(&mut c, 8);
        assert_ne!(a, c);
    }
}
