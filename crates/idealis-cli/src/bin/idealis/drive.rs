//! `idealis drive`: check an implementation behind a stdio driver process against a finite model.
//! The protocol is documented in docs/stdio-driver.md. The driver only resets the SUT and
//! returns observations; this host owns checking (idealis-core) and generation/shrinking
//! (idealis-connect).

mod concurrent;

use crate::Result;
use idealis_connect::{Case, Effect, Generator, Limits, Phase, Plan, Session, TestStatus, Verdict};
use idealis_core::{
    ConformanceResult, Effect as ModelEffect, FiniteModel, PreparedFiniteModel, Response, Status,
    Value,
};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::num::{IntErrorKind, ParseIntError};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

const USAGE: &str = "Usage: idealis drive --model model.json [--edge-cover | --property [--seed N] [--cases N] [--min-length N] [--max-length N] [--max-shrink-checks N] [--max-actions N] [--max-cases N] [--max-states N] [--max-transitions N] [--max-trial-bytes N] | --replay case.json | --concurrent [--processes N] [--length N] [--seed N] [--cases N] [--max-nodes N]] [--timeout ms] [--report path] -- command [args...]";

/// How long an abandoned driver gets to exit after its stdin closes before it is killed.
const CLEANUP_GRACE: Duration = Duration::from_secs(2);
/// Longer signatures are replaced by their SHA-256 digest.
const SIGNATURE_LIMIT: usize = 256;
const MAX_WORK: u32 = 50_000_000;

pub(crate) enum Mode {
    EdgeCover,
    Property,
    Replay(String),
    Concurrent,
}

pub(crate) struct Options {
    pub(crate) model: String,
    pub(crate) mode: Mode,
    seed: u32,
    cases: u32,
    min_length: usize,
    max_length: usize,
    max_shrink_checks: u32,
    limits: Limits,
    processes: usize,
    length: usize,
    max_nodes: u32,
    timeout: Duration,
    report: Option<String>,
    command: Vec<String>,
}

fn usage(message: &str) -> (u8, String) {
    (2, format!("{message}\n{USAGE}"))
}

/// Parses a numeric option at the width of its field, so an out-of-range value is an error.
fn number<T: std::str::FromStr<Err = ParseIntError>>(name: &str, v: Option<String>) -> Result<T> {
    v.ok_or_else(|| usage(&format!("{name} needs a value")))?
        .parse()
        .map_err(|e: ParseIntError| match e.kind() {
            IntErrorKind::PosOverflow => usage(&format!("{name} is too large")),
            _ => usage(&format!("{name} needs a non-negative integer")),
        })
}

/// Parses a structural limit: 1 up to its hard ceiling in [`Limits::CEILING`].
fn limit(name: &str, v: Option<String>, field: fn(&Limits) -> u32) -> Result<u32> {
    let ceiling = field(&Limits::CEILING);
    let value: u64 = number(name, v)?;
    if value == 0 || value > u64::from(ceiling) {
        return Err(usage(&format!(
            "{name} must be between 1 and {ceiling} (the hard ceiling)"
        )));
    }
    Ok(value as u32)
}

pub(crate) fn parse(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options {
        model: String::new(),
        mode: Mode::EdgeCover,
        seed: 1,
        cases: 64,
        min_length: 0,
        max_length: 64,
        max_shrink_checks: 512,
        limits: Limits::default(),
        processes: 2,
        length: 3,
        max_nodes: 100_000,
        timeout: Duration::from_millis(30_000),
        report: None,
        command: vec![],
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => o.model = args.next().ok_or_else(|| usage("--model needs a path"))?,
            "--edge-cover" => o.mode = Mode::EdgeCover,
            "--property" => o.mode = Mode::Property,
            "--concurrent" => o.mode = Mode::Concurrent,
            "--processes" => o.processes = number("--processes", args.next())?,
            "--length" => o.length = number("--length", args.next())?,
            "--max-nodes" => o.max_nodes = number("--max-nodes", args.next())?,
            "--replay" => {
                o.mode = Mode::Replay(args.next().ok_or_else(|| usage("--replay needs a path"))?)
            }
            "--report" => {
                o.report = Some(args.next().ok_or_else(|| usage("--report needs a path"))?)
            }
            "--seed" => o.seed = number("--seed", args.next())?,
            "--cases" => o.cases = number("--cases", args.next())?,
            "--min-length" => o.min_length = number("--min-length", args.next())?,
            "--max-length" => o.max_length = number("--max-length", args.next())?,
            "--max-shrink-checks" => {
                o.max_shrink_checks = number("--max-shrink-checks", args.next())?
            }
            "--max-actions" => o.limits.max_actions = limit(&arg, args.next(), |c| c.max_actions)?,
            "--max-cases" => o.limits.max_cases = limit(&arg, args.next(), |c| c.max_cases)?,
            "--max-states" => o.limits.max_states = limit(&arg, args.next(), |c| c.max_states)?,
            "--max-transitions" => {
                o.limits.max_transitions = limit(&arg, args.next(), |c| c.max_transitions)?
            }
            "--max-trial-bytes" => {
                o.limits.max_trial_bytes = limit(&arg, args.next(), |c| c.max_trial_bytes)?
            }
            "--timeout" => {
                let ms: u64 = number("--timeout", args.next())?;
                if ms == 0 {
                    return Err(usage("--timeout must be 1 or more"));
                }
                o.timeout = Duration::from_millis(ms);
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
    if !(1..=concurrent::MAX_PROCESSES).contains(&o.processes) {
        return Err(usage(&format!(
            "--processes must be between 1 and {}",
            concurrent::MAX_PROCESSES
        )));
    }
    if o.length == 0 {
        return Err(usage("--length must be 1 or more"));
    }
    if o.max_nodes == 0 {
        return Err(usage("--max-nodes must be 1 or more"));
    }
    Ok(o)
}

/// Waits for the child until `limit`, then kills it. Returns its exit status.
fn wait_bounded(child: &mut Child, limit: Duration) -> std::io::Result<ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return child.wait();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// One line read by the reader thread: `Ok(None)` is EOF.
type Line = std::result::Result<Option<String>, String>;

/// A running driver process. Every request gets exactly one JSON line back within `timeout`.
/// Dropping a driver that was not closed closes its stdin, waits briefly, then kills it.
struct Driver {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Line>,
    timeout: Duration,
    closed: bool,
}

impl Driver {
    fn spawn(command: &[String], timeout: Duration) -> Result<Self> {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| (2, format!("cannot start driver {:?}: {e}", command[0])))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                let item = match reader.read_line(&mut line) {
                    Ok(0) => Ok(None),
                    Ok(_) => Ok(Some(line)),
                    Err(e) => Err(e.to_string()),
                };
                let last = !matches!(item, Ok(Some(_)));
                if tx.send(item).is_err() || last {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            lines,
            timeout,
            closed: false,
        })
    }

    fn request(&mut self, request: Json) -> Result<Json> {
        let op = request["op"].as_str().unwrap_or("?").to_string();
        let mut line = serde_json::to_string(&request).expect("serializable request");
        line.push('\n');
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| (2, format!("driver stdin is closed before {op}")))?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| (2, format!("driver closed its stdin during {op}: {e}")))?;
        let reply = match self.lines.recv_timeout(self.timeout) {
            Ok(Ok(Some(reply))) => reply,
            Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => {
                return Err((2, format!("driver exited without replying to {op}")));
            }
            Ok(Err(e)) => return Err((2, format!("cannot read the driver reply to {op}: {e}"))),
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                return Err((
                    2,
                    format!(
                        "driver did not reply to {op} within {} ms; killed it",
                        self.timeout.as_millis()
                    ),
                ));
            }
        };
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

    /// Sends `bye`, closes stdin and waits for the driver to exit 0.
    fn close(mut self) -> Result<()> {
        self.closed = true;
        let bye = self.request(json!({"op": "bye"}));
        drop(self.stdin.take());
        let status = wait_bounded(&mut self.child, self.timeout);
        bye?;
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err((2, format!("driver exited with {status}"))),
            Err(e) => Err((2, format!("cannot wait for the driver: {e}"))),
        }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if !self.closed {
            drop(self.stdin.take());
            let _ = wait_bounded(&mut self.child, CLEANUP_GRACE);
        }
    }
}

struct Checker {
    model: PreparedFiniteModel,
    driver: Driver,
    next_case: u64,
}

impl Checker {
    /// Runs one case step by step against the model: the driver sees `reset`, then one `step` per
    /// action until the first mismatch (or an action the model cannot take), then `end`.
    fn check(&mut self, actions: &[Value]) -> Result<ConformanceResult> {
        let case = self.next_case;
        self.next_case += 1;
        let model_error = |e: idealis_core::CoreError| (2, format!("model check failed: {e}"));
        let mut session = idealis_core::Session::new(self.model.name().into(), actions.to_vec())
            .map_err(model_error)?;
        let mut index = 0usize;
        loop {
            let effect = session.effect();
            let (id, response) = match &effect {
                ModelEffect::ModelInitial { id } | ModelEffect::ModelStep { id, .. } => (
                    *id,
                    self.model
                        .response(&effect)
                        .map_err(model_error)?
                        .ok_or_else(|| (2, "model gave no response to its own effect".into()))?,
                ),
                ModelEffect::DriverReset { id } => {
                    let reply = self.driver.request(json!({"op": "reset", "case": case}))?;
                    (
                        *id,
                        Response::Observation {
                            observation: Driver::observation(reply, "reset")?,
                        },
                    )
                }
                ModelEffect::DriverStep { id, action } => {
                    let reply = self.driver.request(
                        json!({"op": "step", "case": case, "index": index, "action": action}),
                    )?;
                    index += 1;
                    (
                        *id,
                        Response::Observation {
                            observation: Driver::observation(reply, "step")?,
                        },
                    )
                }
                ModelEffect::Done { result } => {
                    self.driver.request(json!({"op": "end", "case": case}))?;
                    return Ok(result.clone());
                }
            };
            session.resume(id, response).map_err(model_error)?;
        }
    }
}

/// The signature of a mismatch: the failing action as canonical JSON (or "reset"),
/// replaced by "sha256:<hex>" of that JSON when it is longer than 256 bytes.
fn signature(result: &ConformanceResult) -> String {
    let text = match result
        .checked_steps
        .checked_sub(1)
        .and_then(|i| result.trace.steps.get(i))
    {
        Some(step) => serde_json::to_string(&step.action).expect("serializable"),
        None => return "reset".into(),
    };
    if text.len() <= SIGNATURE_LIMIT {
        return text;
    }
    let digest = Sha256::digest(text.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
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

/// A model transition named by its source state and action.
struct Transition {
    source: String,
    action: Value,
}

impl Transition {
    fn json(&self) -> Json {
        json!({"source": self.source, "action": self.action})
    }
}

struct EdgeCover {
    /// One path per transition whose source is reachable: the shortest path from an initial
    /// state to the source, plus the transition.
    paths: Vec<(Transition, Vec<Value>)>,
    /// Transitions whose source no initial state reaches.
    unreachable: Vec<Transition>,
    transitions: usize,
}

fn edge_cover(model: &FiniteModel) -> EdgeCover {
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
    let mut cover = EdgeCover {
        paths: vec![],
        unreachable: vec![],
        transitions: 0,
    };
    for state in &model.states {
        for edge in &state.transitions {
            cover.transitions += 1;
            let transition = Transition {
                source: state.key.clone(),
                action: edge.action.clone(),
            };
            match prefix.get(&state.key) {
                Some(pre) => {
                    let mut path = pre.clone();
                    path.push(edge.action.clone());
                    cover.paths.push((transition, path));
                }
                None => cover.unreachable.push(transition),
            }
        }
    }
    cover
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
/// Also returns the confirmed mismatch: the result of the confirmation run, if it mismatched.
fn drive_session(
    checker: &mut Checker,
    mut session: Session,
) -> Result<(idealis_connect::TestResult, Option<ConformanceResult>)> {
    let mut confirmed = None;
    loop {
        match session.effect() {
            Effect::Done { result } => return Ok((result, confirmed)),
            Effect::Evaluate { id, phase, case } => {
                let actions = actions_of(&case)?;
                let result = checker.check(&actions)?;
                let verdict = match result.status {
                    Status::Matched => Verdict::Matched {},
                    Status::Mismatch => Verdict::Mismatch {
                        signature: signature(&result),
                    },
                    Status::Invalid => Verdict::Invalid {},
                };
                if phase == Phase::Confirmation && result.status == Status::Mismatch {
                    confirmed = Some(result);
                }
                session
                    .resume(id, verdict)
                    .map_err(|e| (2, format!("generator session failed: {e}")))?;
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

fn run_edge_cover(checker: &mut Checker, model: &FiniteModel) -> Result<(u8, Json)> {
    let cover = edge_cover(model);
    let mut paths = cover.paths;
    if paths.is_empty() {
        // Nothing to cover: still check that reset reproduces an initial observation.
        paths.push((
            Transition {
                source: String::new(),
                action: Value::Null,
            },
            vec![],
        ));
    }
    let unreachable: Vec<Json> = cover.unreachable.iter().map(Transition::json).collect();
    let mut unreached = vec![];
    let mut mismatch = None;
    for (transition, path) in &paths {
        let result = checker.check(path)?;
        match result.status {
            Status::Matched => {}
            Status::Invalid => unreached.push(transition.json()),
            Status::Mismatch => {
                mismatch = Some(mismatch_json(case_json(path), &result));
                break;
            }
        }
    }
    let mut report = json!({
        "mode": "edge-cover", "model": model.name,
        "status": if mismatch.is_some() { "mismatch" } else { "matched" },
        "cases": paths.len(), "transitions": cover.transitions,
        "unreached": unreached, "unreachable": unreachable,
    });
    let code = match mismatch {
        Some(m) => {
            report["mismatch"] = m;
            1
        }
        None => 0,
    };
    Ok((code, report))
}

fn run_replay(checker: &mut Checker, name: &str, path: &str) -> Result<(u8, Json)> {
    let text = std::fs::read(path).map_err(|e| (2, format!("cannot read {path}: {e}")))?;
    let case: Case = serde_json::from_slice(&text)
        .map_err(|e| (2, format!("{path} is not an idealis.test-case: {e}")))?;
    let result = checker.check(&actions_of(&case)?)?;
    match result.status {
        Status::Matched => Ok((
            0,
            json!({"mode": "replay", "model": name, "status": "matched"}),
        )),
        Status::Mismatch => Ok((
            1,
            json!({"mode": "replay", "model": name, "status": "mismatch", "mismatch": mismatch_json(serde_json::to_value(&case).map_err(|e| (2, e.to_string()))?, &result)}),
        )),
        Status::Invalid => Err((
            2,
            format!(
                "the model cannot run the replayed case: the action at index {} is not enabled there",
                result.checked_steps
            ),
        )),
    }
}

fn run_property(checker: &mut Checker, model: &FiniteModel, o: &Options) -> Result<(u8, Json)> {
    let generator = |min| {
        Generator::from_finite_model_with_limits(model, "1", min, o.max_length, &o.limits)
            .map_err(|e| (2, format!("cannot build a generator from the model: {e}")))
    };
    let plan = Plan {
        generator: generator(o.min_length)?,
        seed: o.seed,
        cases: o.cases,
        max_attempts: o.cases.saturating_mul(4).max(1),
        max_shrink_checks: o.max_shrink_checks,
        max_work: MAX_WORK,
        limits: o.limits,
    };
    let session =
        Session::property(plan).map_err(|e| (2, format!("cannot start property session: {e}")))?;
    let (mut result, mut confirmed) = drive_session(checker, session)?;
    // The generation minimum also bounds shrinking: shrink again on the same graph without it.
    if result.status == TestStatus::Failed
        && o.min_length > 0
        && let Some(case) = result.counterexample.clone()
    {
        let session = Session::shrink_with_limits(
            generator(0)?,
            case,
            o.max_shrink_checks,
            MAX_WORK,
            o.limits,
        )
        .map_err(|e| (2, format!("cannot start shrink session: {e}")))?;
        let (again, again_confirmed) = drive_session(checker, session)?;
        if again.status == TestStatus::Failed {
            result.counterexample = again.counterexample;
            result.shrink = again.shrink;
            result.signature = again.signature;
            confirmed = again_confirmed;
        }
    }
    let mismatch = match (&result.counterexample, confirmed) {
        (Some(case), Some(run)) if result.status == TestStatus::Failed => Some(mismatch_json(
            serde_json::to_value(case).map_err(|e| (2, e.to_string()))?,
            &run,
        )),
        _ => None,
    };
    let code = match result.status {
        TestStatus::Passed => 0,
        TestStatus::Failed => 1,
        _ => 2,
    };
    Ok((
        code,
        json!({
            "mode": "property", "model": model.name, "status": status_name(&result.status),
            "seed": result.seed, "cases": result.cases, "attempts": result.attempts,
            "skips": result.skips, "reason": result.reason, "shrink": result.shrink,
            "signature": result.signature, "counterexample": result.counterexample,
            "mismatch": mismatch,
        }),
    ))
}

/// Reads a `modelt.finite-model` artifact.
pub(crate) fn load(path: &str) -> Result<FiniteModel> {
    let source = std::fs::read(path).map_err(|e| (2, format!("cannot read {path}: {e}")))?;
    serde_json::from_slice(&source).map_err(|e| (2, format!("{path} is not a finite model: {e}")))
}

/// Runs the check selected by `o` against `model` with a fresh driver process, and returns the
/// exit code and result JSON that `idealis drive` would report. `o.model` is not read.
pub(crate) fn check(model: &FiniteModel, o: &Options) -> Result<(u8, Json)> {
    let prepared = model
        .clone()
        .prepare()
        .map_err(|e| (2, format!("invalid finite model: {e}")))?;
    let mut driver = Driver::spawn(&o.command, o.timeout)?;
    driver.hello(&model.name)?;
    let mut checker = Checker {
        model: prepared,
        driver,
        next_case: 0,
    };
    let (code, report) = match &o.mode {
        Mode::EdgeCover => run_edge_cover(&mut checker, model)?,
        Mode::Replay(path) => run_replay(&mut checker, &model.name, path)?,
        Mode::Property => run_property(&mut checker, model, o)?,
        Mode::Concurrent => concurrent::run(&mut checker, model, o)?,
    };
    checker.driver.close()?;
    Ok((code, report))
}

/// The check options that shape a result, for reports that run the check repeatedly.
pub(crate) fn describe(o: &Options) -> Json {
    match &o.mode {
        Mode::EdgeCover => json!({"mode": "edge-cover"}),
        Mode::Replay(path) => json!({"mode": "replay", "case": path}),
        Mode::Property => json!({
            "mode": "property", "seed": o.seed, "cases": o.cases, "minLength": o.min_length,
            "maxLength": o.max_length, "maxShrinkChecks": o.max_shrink_checks,
        }),
        Mode::Concurrent => json!({"mode": "concurrent"}),
    }
}

pub fn run(args: impl Iterator<Item = String>) -> Result<u8> {
    let o = parse(args)?;
    let model = load(&o.model)?;
    let (code, report) = check(&model, &o)?;
    let text = serde_json::to_string_pretty(&report).expect("serializable report");
    if let Some(path) = &o.report {
        std::fs::write(path, &text).map_err(|e| (2, format!("cannot write {path}: {e}")))?;
    }
    println!("{text}");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use idealis_core::{Step, Trace};

    fn failing_at(action: Value) -> ConformanceResult {
        ConformanceResult {
            status: Status::Mismatch,
            checked_steps: 1,
            actual: Value::Null,
            expected: vec![],
            trace: Trace {
                format: "modelt.portable-trace".into(),
                version: 1,
                model: "m".into(),
                initial: Value::Null,
                steps: vec![Step {
                    action,
                    observation: Value::Null,
                }],
            },
        }
    }

    #[test]
    fn short_signatures_are_the_canonical_action() {
        let s = signature(&failing_at(Value::String("inc".into())));
        assert_eq!(s, r#"{"type":"string","value":"inc"}"#);
    }

    #[test]
    fn long_signatures_are_hashed() {
        let s = signature(&failing_at(Value::String("x".repeat(300))));
        assert!(s.starts_with("sha256:"), "{s}");
        assert_eq!(s.len(), "sha256:".len() + 64);
    }
}
