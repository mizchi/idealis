//! `idealis drive`: check an implementation behind a stdio driver process against a finite model.
//! The protocol is documented in docs/stdio-driver.md. The driver only resets the SUT and
//! returns observations; this host owns checking (idealis-core) and generation/shrinking
//! (idealis-connect).

use crate::Result;
use idealis_connect::{ActionEdge, Case, Effect, Generator, Plan, Session, TestStatus, Verdict};
use idealis_core::{
    ConformanceResult, FiniteModel, PreparedFiniteModel, Status, Step, Trace, Value,
};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const USAGE: &str = "Usage: idealis drive --model model.json [--edge-cover | --property [--seed N] [--cases N] [--min-length N] [--max-length N] | --replay case.json] [--report path] -- command [args...]";

enum Mode {
    EdgeCover,
    Property,
    Replay(String),
}

struct Options {
    model: String,
    mode: Mode,
    seed: u32,
    cases: u32,
    min_length: usize,
    max_length: usize,
    max_shrink_checks: u32,
    report: Option<String>,
    command: Vec<String>,
}

fn usage(message: &str) -> (u8, String) {
    (2, format!("{message}\n{USAGE}"))
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options {
        model: String::new(),
        mode: Mode::EdgeCover,
        seed: 1,
        cases: 64,
        min_length: 0,
        max_length: 64,
        max_shrink_checks: 512,
        report: None,
        command: vec![],
    };
    let number = |name: &str, v: Option<String>| -> Result<u64> {
        v.ok_or_else(|| usage(&format!("{name} needs a value")))?
            .parse()
            .map_err(|_| usage(&format!("{name} needs a non-negative integer")))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => o.model = args.next().ok_or_else(|| usage("--model needs a path"))?,
            "--edge-cover" => o.mode = Mode::EdgeCover,
            "--property" => o.mode = Mode::Property,
            "--replay" => {
                o.mode = Mode::Replay(args.next().ok_or_else(|| usage("--replay needs a path"))?)
            }
            "--report" => {
                o.report = Some(args.next().ok_or_else(|| usage("--report needs a path"))?)
            }
            "--seed" => o.seed = number("--seed", args.next())? as u32,
            "--cases" => o.cases = number("--cases", args.next())? as u32,
            "--min-length" => o.min_length = number("--min-length", args.next())? as usize,
            "--max-length" => o.max_length = number("--max-length", args.next())? as usize,
            "--max-shrink-checks" => {
                o.max_shrink_checks = number("--max-shrink-checks", args.next())? as u32
            }
            "--" => {
                o.command = args.by_ref().collect();
                break;
            }
            other => return Err(usage(&format!("unknown option {other}"))),
        }
    }
    if o.model.is_empty() {
        return Err(usage("--model is required"));
    }
    if o.command.is_empty() {
        return Err(usage("a driver command is required after --"));
    }
    if o.seed == 0 {
        return Err(usage("--seed must be 1 or more"));
    }
    Ok(o)
}

/// A running driver process. Every request gets exactly one JSON line back.
struct Driver {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Driver {
    fn spawn(command: &[String]) -> Result<Self> {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| (2, format!("cannot start driver {:?}: {e}", command[0])))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    fn request(&mut self, request: Json) -> Result<Json> {
        let op = request["op"].as_str().unwrap_or("?").to_string();
        let mut line = serde_json::to_string(&request).expect("serializable request");
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| (2, format!("driver closed its stdin during {op}: {e}")))?;
        let mut reply = String::new();
        let n = self
            .stdout
            .read_line(&mut reply)
            .map_err(|e| (2, format!("cannot read the driver reply to {op}: {e}")))?;
        if n == 0 {
            return Err((2, format!("driver exited without replying to {op}")));
        }
        let reply: Json = serde_json::from_str(reply.trim_end()).map_err(|e| {
            (
                2,
                format!(
                    "driver reply to {op} is not JSON ({e}): {}",
                    reply.trim_end()
                ),
            )
        })?;
        match reply.get("ok") {
            Some(Json::Bool(true)) => Ok(reply),
            Some(Json::Bool(false)) => Err((
                2,
                format!(
                    "driver failed during {op}: {}",
                    reply
                        .get("error")
                        .and_then(Json::as_str)
                        .unwrap_or("(no message)")
                ),
            )),
            _ => Err((
                2,
                format!("driver reply to {op} has no boolean ok: {reply}"),
            )),
        }
    }

    fn observation(reply: Json, op: &str) -> Result<Value> {
        let obs = reply
            .get("observation")
            .cloned()
            .ok_or_else(|| (2, format!("driver reply to {op} has no observation")))?;
        serde_json::from_value(obs).map_err(|e| {
            (
                2,
                format!("driver observation for {op} is not a portable value: {e}"),
            )
        })
    }

    fn hello(&mut self, model: &str) -> Result<()> {
        let reply = self.request(json!({"op": "hello", "protocol": "idealis.stdio-driver", "version": 1, "model": model}))?;
        if reply.get("version") != Some(&json!(1)) {
            return Err((
                2,
                format!("driver does not speak protocol version 1: {reply}"),
            ));
        }
        Ok(())
    }

    /// Runs one case and returns the observed trace.
    fn run(&mut self, model: &str, case: u32, actions: &[Value]) -> Result<Trace> {
        let initial =
            Self::observation(self.request(json!({"op": "reset", "case": case}))?, "reset")?;
        let mut steps = Vec::with_capacity(actions.len());
        for (index, action) in actions.iter().enumerate() {
            let reply = self
                .request(json!({"op": "step", "case": case, "index": index, "action": action}))?;
            steps.push(Step {
                action: action.clone(),
                observation: Self::observation(reply, "step")?,
            });
        }
        self.request(json!({"op": "end", "case": case}))?;
        Ok(Trace {
            format: "modelt.portable-trace".into(),
            version: 1,
            model: model.into(),
            initial,
            steps,
        })
    }

    fn close(mut self) {
        let _ = self.request(json!({"op": "bye"}));
        drop(self.stdin);
        let _ = self.child.wait();
    }
}

struct Checker {
    model: PreparedFiniteModel,
    name: String,
    driver: Driver,
    next_case: u32,
}

impl Checker {
    fn check(&mut self, actions: &[Value]) -> Result<ConformanceResult> {
        let case = self.next_case;
        self.next_case += 1;
        let trace = self.driver.run(&self.name, case, actions)?;
        self.model
            .check_history(trace)
            .map_err(|e| (2, format!("model check failed: {e}")))
    }
}

/// The signature of a mismatch: the failing action, or "reset".
fn signature(result: &ConformanceResult) -> String {
    match result
        .checked_steps
        .checked_sub(1)
        .and_then(|i| result.trace.steps.get(i))
    {
        Some(step) if result.checked_steps > 0 => {
            serde_json::to_string(&step.action).expect("serializable")
        }
        _ => "reset".into(),
    }
}

fn mismatch_json(case: Json, result: &ConformanceResult) -> Json {
    json!({
        "case": case,
        "checkedSteps": result.checked_steps,
        "signature": signature(result),
        "expected": result.expected,
        "actual": result.actual,
    })
}

fn case_json(actions: &[Value]) -> Json {
    json!({
        "format": "idealis.test-case", "version": 1, "rng": "xorshift32-v1",
        "generatorId": "edge-cover", "generatorVersion": "1", "seed": 1, "index": 0,
        "actions": actions,
    })
}

/// One path per transition: the shortest path from an initial state to its source, plus the transition.
fn edge_cover(model: &FiniteModel) -> Vec<Vec<Value>> {
    let index: BTreeMap<&str, usize> = model
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key.as_str(), i))
        .collect();
    let mut prefix: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut queue = VecDeque::new();
    for initial in &model.initial {
        if !prefix.contains_key(&initial.key) {
            prefix.insert(initial.key.clone(), vec![]);
            queue.push_back(initial.key.clone());
        }
    }
    while let Some(key) = queue.pop_front() {
        let Some(&i) = index.get(key.as_str()) else {
            continue;
        };
        for edge in &model.states[i].transitions {
            if !prefix.contains_key(&edge.target) {
                let mut path = prefix[&key].clone();
                path.push(edge.action.clone());
                prefix.insert(edge.target.clone(), path);
                queue.push_back(edge.target.clone());
            }
        }
    }
    let mut paths = vec![];
    for state in &model.states {
        if let Some(pre) = prefix.get(&state.key) {
            for edge in &state.transitions {
                let mut path = pre.clone();
                path.push(edge.action.clone());
                paths.push(path);
            }
        }
    }
    paths
}

fn generator(model: &FiniteModel, min_length: usize, max_length: usize) -> Generator {
    let mut states = BTreeMap::new();
    for state in &model.states {
        let edges = state
            .transitions
            .iter()
            .map(|e| ActionEdge {
                action: serde_json::to_value(&e.action).expect("serializable"),
                target: e.target.clone(),
            })
            .collect();
        states.insert(state.key.clone(), edges);
    }
    let initial: BTreeSet<String> = model.initial.iter().map(|i| i.key.clone()).collect();
    Generator {
        id: model.name.clone(),
        version: "1".into(),
        initial: initial.into_iter().collect(),
        states,
        min_length,
        max_length,
    }
}

fn actions_of(case: &Case) -> Result<Vec<Value>> {
    case.actions
        .iter()
        .map(|a| {
            serde_json::from_value(a.clone())
                .map_err(|e| (2, format!("case action is not a portable value: {e}")))
        })
        .collect()
}

/// Drives one idealis-connect session to completion. Each Evaluate runs the case on the driver.
fn drive_session(
    checker: &mut Checker,
    mut session: Session,
) -> Result<idealis_connect::TestResult> {
    loop {
        match session.effect() {
            Effect::Done { result } => return Ok(result),
            Effect::Evaluate { id, case, .. } => {
                let actions = actions_of(&case)?;
                let result = checker.check(&actions)?;
                let verdict = match result.status {
                    Status::Matched => Verdict::Matched {},
                    Status::Mismatch => Verdict::Mismatch {
                        signature: signature(&result),
                    },
                    Status::Invalid => Verdict::Invalid {},
                };
                session
                    .resume(id, verdict)
                    .map_err(|e| (2, format!("generator session failed: {e:?}")))?;
            }
        }
    }
}

fn status_name(status: &TestStatus) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

pub fn run(args: impl Iterator<Item = String>) -> Result<u8> {
    let o = parse(args)?;
    let source =
        std::fs::read(&o.model).map_err(|e| (2, format!("cannot read {}: {e}", o.model)))?;
    let model: FiniteModel = serde_json::from_slice(&source)
        .map_err(|e| (2, format!("{} is not a finite model: {e}", o.model)))?;
    let name = model.name.clone();
    let prepared = model
        .clone()
        .prepare()
        .map_err(|e| (2, format!("invalid finite model: {e}")))?;
    let mut driver = Driver::spawn(&o.command)?;
    driver.hello(&name)?;
    let mut checker = Checker {
        model: prepared,
        name: name.clone(),
        driver,
        next_case: 0,
    };

    let (code, report) = match &o.mode {
        Mode::EdgeCover => {
            let paths = edge_cover(&model);
            let mut outcome = (
                0,
                json!({"mode": "edge-cover", "model": name, "status": "matched", "cases": paths.len()}),
            );
            for path in &paths {
                let result = checker.check(path)?;
                match result.status {
                    Status::Matched => {}
                    Status::Mismatch => {
                        outcome = (
                            1,
                            json!({"mode": "edge-cover", "model": name, "status": "mismatch", "cases": paths.len(), "mismatch": mismatch_json(case_json(path), &result)}),
                        );
                        break;
                    }
                    Status::Invalid => {
                        return Err((2, "edge-cover produced a path the model rejects".into()));
                    }
                }
            }
            outcome
        }
        Mode::Replay(path) => {
            let text = std::fs::read(path).map_err(|e| (2, format!("cannot read {path}: {e}")))?;
            let case: Case = serde_json::from_slice(&text)
                .map_err(|e| (2, format!("{path} is not an idealis.test-case: {e}")))?;
            let actions = actions_of(&case)?;
            let result = checker.check(&actions)?;
            match result.status {
                Status::Matched => (
                    0,
                    json!({"mode": "replay", "model": name, "status": "matched"}),
                ),
                Status::Mismatch => (
                    1,
                    json!({"mode": "replay", "model": name, "status": "mismatch", "mismatch": mismatch_json(serde_json::to_value(&case).map_err(|e| (2, e.to_string()))?, &result)}),
                ),
                Status::Invalid => (
                    2,
                    json!({"mode": "replay", "model": name, "status": "invalid"}),
                ),
            }
        }
        Mode::Property => {
            let generator_full = generator(&model, o.min_length, o.max_length);
            let plan = Plan {
                generator: generator_full.clone(),
                seed: o.seed,
                cases: o.cases,
                max_attempts: o.cases.saturating_mul(4).max(1),
                max_shrink_checks: o.max_shrink_checks,
                max_work: 50_000_000,
            };
            let session = Session::property(plan)
                .map_err(|e| (2, format!("cannot start property session: {e:?}")))?;
            let mut result = drive_session(&mut checker, session)?;
            // The generation minimum also bounds shrinking: shrink again on the same graph without it.
            if result.status == TestStatus::Failed
                && o.min_length > 0
                && let Some(case) = result.counterexample.clone()
            {
                let relaxed = generator(&model, 0, o.max_length);
                let session = Session::shrink(relaxed, case, o.max_shrink_checks, 50_000_000)
                    .map_err(|e| (2, format!("cannot start shrink session: {e:?}")))?;
                let again = drive_session(&mut checker, session)?;
                if again.counterexample.is_some() {
                    result.counterexample = again.counterexample;
                    result.shrink = again.shrink;
                    result.signature = again.signature;
                }
            }
            // Re-run the final counterexample once so the report carries its observations.
            let mismatch = match &result.counterexample {
                Some(case) => {
                    let actions = actions_of(case)?;
                    let r = checker.check(&actions)?;
                    Some(mismatch_json(
                        serde_json::to_value(case).map_err(|e| (2, e.to_string()))?,
                        &r,
                    ))
                }
                None => None,
            };
            let status = status_name(&result.status);
            let code = match result.status {
                TestStatus::Passed => 0,
                TestStatus::Failed => 1,
                _ => 2,
            };
            (
                code,
                json!({
                    "mode": "property", "model": name, "status": status, "seed": result.seed,
                    "cases": result.cases, "attempts": result.attempts, "skips": result.skips,
                    "reason": result.reason, "shrink": result.shrink, "signature": result.signature,
                    "counterexample": result.counterexample, "mismatch": mismatch,
                }),
            )
        }
    };
    checker.driver.close();
    let text = serde_json::to_string_pretty(&report).expect("serializable report");
    if let Some(path) = &o.report {
        std::fs::write(path, &text).map_err(|e| (2, format!("cannot write {path}: {e}")))?;
    }
    println!("{text}");
    Ok(code)
}
