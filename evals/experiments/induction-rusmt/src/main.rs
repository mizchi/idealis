//! Inductive invariants with rusmt over unbounded integers (plan 0170).
//!
//! ```sh
//! idealis-induction-rusmt MODEL.ideal…          # one JSON line per invariant
//! idealis-induction-rusmt --show MODEL.ideal INVARIANT ACTION  # one VC's SMT-LIB
//! ```
mod encode;
mod recheck;

use encode::{Elem, Encoder, and, not};
use serde_json::{Value, json};

fn work() -> u32 {
    std::env::var("RUSMT_WORK")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(200_000_000)
}

/// A VC: what it shows, and the SMT-LIB script whose unsat proves it.
pub struct Vc {
    pub invariant: String,
    /// `None` for initialization, else the action and its finite arguments.
    pub step: Option<(String, Vec<(String, Elem)>)>,
    pub script: String,
}

/// The model's VCs, or why it is outside the fragment.
pub fn vcs(model: &idealis_model::Model) -> Result<(Vec<Vc>, Vec<String>), String> {
    let mut encoder = Encoder::new(model);
    let pre = encoder.state("pre", None)?;
    let post = encoder.state("post", Some(&pre))?;
    let mut facts = Vec::new();
    for fact in &model.facts {
        facts.push(encoder.holds(fact, &pre)?);
    }
    let mut init = Vec::new();
    for formula in &model.init {
        init.push(encoder.holds(formula, &pre)?);
    }
    let invariants = encode::invariants(model);
    let mut before = Vec::new();
    let mut after = Vec::new();
    for (_, formula, _) in &invariants {
        before.push(encoder.holds(formula, &pre)?);
        after.push(encoder.holds(formula, &post)?);
    }
    let steps = encoder.steps(&pre, &post)?;
    let base = and([
        and(encoder.decls.facts.clone()),
        and(facts),
        encoder.multiplicities(&pre),
    ]);
    let assumed = and(invariants
        .iter()
        .zip(&before)
        .filter(|((_, _, assumed), _)| *assumed)
        .map(|(_, holds)| holds.clone()));
    let post_mult = encoder.multiplicities(&post);
    let header = header(&encoder.decls.bools, &encoder.decls.ints);
    let script = |goal: String| format!("{header}(assert {goal})\n(check-sat)\n");
    let mut out = Vec::new();
    for (index, (name, _, _)) in invariants.iter().enumerate() {
        out.push(Vc {
            invariant: (*name).to_owned(),
            step: None,
            script: script(and([
                base.clone(),
                and(init.clone()),
                not(before[index].clone()),
            ])),
        });
        for step in &steps {
            out.push(Vc {
                invariant: (*name).to_owned(),
                step: Some((step.action.clone(), step.args.clone())),
                script: script(and([
                    base.clone(),
                    assumed.clone(),
                    // The invariant itself is the induction hypothesis, also
                    // when it is not assumed for the others.
                    before[index].clone(),
                    step.guard.clone(),
                    step.update.clone(),
                    post_mult.clone(),
                    not(after[index].clone()),
                ])),
            });
        }
    }
    let ints = encoder.decls.ints.clone();
    Ok((out, ints))
}

fn header(bools: &[String], ints: &[String]) -> String {
    let mut text = String::from("(set-logic QF_LIA)\n(set-option :produce-models true)\n");
    for name in bools {
        text.push_str(&format!("(declare-const {name} Bool)\n"));
    }
    for name in ints {
        text.push_str(&format!("(declare-const {name} Int)\n"));
    }
    text
}

/// One VC's answer from rusmt.
pub enum Solved {
    Unsat,
    Sat(rusmt::Solution),
    Budget,
    Rejected(String),
}

pub fn solve(script: &str) -> Solved {
    let problem = match rusmt::Problem::parse(script) {
        Ok(problem) => problem,
        Err(error) => return Solved::Rejected(error.to_string()),
    };
    let solution = problem.solve(work());
    match solution.status.as_str() {
        "unsat" => Solved::Unsat,
        "sat" => Solved::Sat(solution),
        "unknown" => Solved::Budget,
        _ => Solved::Rejected(solution.reason.unwrap_or_default()),
    }
}

/// The same script with every integer between `-bound` and `bound`.
fn bounded(script: &str, ints: &[String], bound: i64) -> String {
    let limits: Vec<String> = ints
        .iter()
        .flat_map(|name| {
            [
                format!("(<= {name} {bound})"),
                format!("(>= {name} (- {bound}))"),
            ]
        })
        .collect();
    script.replacen(
        "(check-sat)",
        &format!("(assert {})\n(check-sat)", and(limits)),
        1,
    )
}

/// Per invariant: its answer and, when not inductive, the CTI checked again.
fn judge(path: &str, model: &idealis_model::Model) -> Vec<Value> {
    let (vcs, ints) = match vcs(model) {
        Ok(found) => found,
        Err(reason) => {
            return encode::invariants(model)
                .iter()
                .map(|(name, _, _)| json!({ "model": path, "invariant": name, "answer": "unsupported", "reason": reason }))
                .collect();
        }
    };
    let names: Vec<String> = encode::invariants(model)
        .iter()
        .map(|(name, _, _)| (*name).to_owned())
        .collect();
    let mut results: Vec<(String, Value)> = Vec::new();
    for vc in &vcs {
        let outcome = match solve(&vc.script) {
            Solved::Unsat => ("unsat".to_owned(), Value::Null),
            Solved::Budget => ("budget".to_owned(), Value::Null),
            Solved::Rejected(reason) => ("rejected".to_owned(), Value::String(reason)),
            Solved::Sat(_) => {
                let cti = [4, 16, 64, 256].iter().find_map(|bound| {
                    match solve(&bounded(&vc.script, &ints, *bound)) {
                        Solved::Sat(solution) => Some(solution),
                        _ => None,
                    }
                });
                let checked = match &cti {
                    Some(solution) => recheck::confirm(model, vc, solution),
                    None => Err("no CTI within the bounds".into()),
                };
                (
                    "sat".to_owned(),
                    json!({
                        "step": vc.step.as_ref().map(|(action, _)| action),
                        "confirmed": checked.is_ok(),
                        "recheck": checked.err(),
                    }),
                )
            }
        };
        results.push((
            vc.invariant.clone(),
            json!({ "status": outcome.0, "detail": outcome.1 }),
        ));
    }
    let all_unsat = results.iter().all(|(_, r)| r["status"] == "unsat");
    names
        .iter()
        .map(|name| {
            let own: Vec<&Value> = results
                .iter()
                .filter(|(n, _)| n == name)
                .map(|(_, r)| r)
                .collect();
            let status = |s: &str| own.iter().any(|r| r["status"] == s);
            let answer = if status("sat") {
                "not-inductive"
            } else if status("rejected") {
                "rejected"
            } else if status("budget") {
                "budget"
            } else if all_unsat {
                "inductive"
            } else {
                "relative"
            };
            let ctis: Vec<&Value> = own
                .iter()
                .filter(|r| r["status"] == "sat")
                .map(|r| &r["detail"])
                .collect();
            let rejected: Vec<&Value> = own
                .iter()
                .filter(|r| r["status"] == "rejected")
                .map(|r| &r["detail"])
                .take(1)
                .collect();
            json!({
                "model": path,
                "invariant": name,
                "answer": answer,
                "ctis": ctis,
                "rejected": rejected,
                "vcs": own.len(),
            })
        })
        .collect()
}

/// The reference evaluator's verdict on each invariant.
fn reference(model: &idealis_model::Model) -> Value {
    let mut out = serde_json::Map::new();
    for (name, _, _) in encode::invariants(model) {
        let verdict = idealis_check::check(
            model,
            name,
            &idealis_check::Selection::Named("reference".into()),
            idealis_check::Budget::default(),
        )
        .ok()
        .and_then(|report| {
            report
                .answers
                .first()
                .map(|a| a.verdict.as_str().to_owned())
        })
        .unwrap_or_else(|| "error".into());
        out.insert(name.to_owned(), Value::String(verdict));
    }
    Value::Object(out)
}

/// The model itself and each of its configs.
fn variants(path: &str) -> Result<Vec<(String, idealis_model::Model)>, String> {
    let (model, _) = idealis_check::project::load_configurable_model_source(path)?;
    let model = model.into_model();
    let names: Vec<String> = model.config_names().map(str::to_owned).collect();
    let mut out = Vec::new();
    if names.is_empty() {
        out.push((String::new(), model.clone()));
    } else {
        // The model without a config: every value of its rels at once.
        out.push(("(any)".into(), model.clone()));
        for name in names {
            if let Some(configured) = model.configured(&name) {
                out.push((name, configured));
            }
        }
    }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--solve") {
        let script = std::fs::read_to_string(&args[1]).unwrap();
        match rusmt::Problem::parse(&script) {
            Ok(problem) => println!("{}", serde_json::to_string(&problem.solve(work())).unwrap()),
            Err(error) => println!("parse error: {error}"),
        }
        return;
    }
    if args.first().map(String::as_str) == Some("--show") {
        let [_, path, invariant, step] = args.as_slice() else {
            eprintln!("usage: --show MODEL INVARIANT ACTION|init");
            std::process::exit(2);
        };
        let (_, model) = variants(path).unwrap().remove(0);
        let (vcs, _) = vcs(&model).unwrap();
        for vc in vcs {
            let name = vc
                .step
                .as_ref()
                .map_or("init", |(action, _)| action.as_str());
            if vc.invariant == *invariant && name == step {
                println!("{}", vc.script);
                return;
            }
        }
        return;
    }
    for path in args {
        let variants = match variants(&path) {
            Ok(variants) => variants,
            Err(reason) => {
                println!(
                    "{}",
                    json!({ "model": path, "answer": "unloadable", "reason": reason })
                );
                continue;
            }
        };
        for (config, model) in variants {
            if encode::invariants(&model).is_empty() {
                continue;
            }
            let reference = if config == "(any)" {
                Value::Null
            } else {
                reference(&model)
            };
            for mut line in judge(&path, &model) {
                let name = line["invariant"].as_str().unwrap_or_default().to_owned();
                line["config"] = Value::String(config.clone());
                line["reference"] = reference.get(&name).cloned().unwrap_or(Value::Null);
                println!("{line}");
            }
        }
    }
}
