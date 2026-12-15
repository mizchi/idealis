//! Checker agreement (issue #286): every checker answers every question of
//! every `.ideal` under `examples/` and `fixtures/`, and of seeded random
//! models, and the answers must obey the rules in `rules.rs`.
//!
//! Each model runs in a child process (this test binary, re-run with
//! `AGREEMENT_JOB`), so a checker that aborts or overruns its budget is
//! reported as a crash or a timeout of that model instead of ending the run.
mod generator;
mod known;
mod rules;
mod worker;

use rules::{Rule, Violation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use worker::{QuestionResult, ReplayOutcome};

const JOB: &str = "AGREEMENT_JOB";
const LINE: &str = "AGREEMENT\t";
const END: &str = "AGREEMENT-END\t";

/// A wall-clock limit per model on top of the fixed budgets. The questions
/// left when it is hit are listed as not compared, never as agreeing; the
/// limit is generous because CI machines and loaded hosts are slow.
const TIMEOUT: Duration = Duration::from_secs(300);

/// Fixed seeds `0..SEEDS` (issue #286). `IDEALIS_AGREEMENT_SEEDS=N` runs
/// more locally; the known failures below are keyed by these seeds.
const SEEDS: u64 = 300;

/// Models left out of the corpus, each with the issue that tracks it.
const EXCLUDED: &[(&str, u32, &str)] = &[(
    "examples/model-patterns/subscriptions/partition-repair.ideal",
    287,
    "takes minutes under every checker",
)];

#[derive(Debug, Default, Serialize, Deserialize)]
struct End {
    load_error: Option<String>,
    text: Option<String>,
    shrunk: Vec<Shrunk>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Shrunk {
    question: String,
    rule: Rule,
    checker: String,
    text: String,
}

#[derive(Debug)]
enum Status {
    Done,
    /// The checker and question the job was running.
    Timeout(String),
    Crashed(String),
}

#[derive(Debug)]
struct JobResult {
    job: String,
    questions: Vec<QuestionResult>,
    end: Option<End>,
    status: Status,
    elapsed: Duration,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn emit(line: &str, value: &impl Serialize) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}{}", serde_json::to_string(value).unwrap()).unwrap();
    out.flush().unwrap();
}

/// Runs this process's job and returns true, when it is a worker.
fn work() -> bool {
    let Ok(job) = std::env::var(JOB) else {
        return false;
    };
    worker::capture_panics();
    let mut end = End::default();
    if let Some(path) = job.strip_prefix("corpus:") {
        let relative = Path::new(path)
            .strip_prefix(root())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| path.to_owned());
        match worker::corpus_models(path) {
            Err(error) => end.load_error = Some(error),
            Ok(models) => {
                for (label, model) in models {
                    for question in idealis_check::questions(&model) {
                        let key = format!("{relative}|{label}|{}", question.name);
                        emit(LINE, &worker::question(&model, key, &question));
                    }
                }
            }
        }
    } else if let Some(seed) = job.strip_prefix("random:") {
        let seed: u64 = seed.parse().unwrap();
        let generated = generator::Generated::new(seed);
        let text = generated.text();
        end.text = Some(text.clone());
        match idealis_model::parse(&text) {
            Err(error) => end.load_error = Some(error.to_string()),
            Ok(model) => {
                for question in idealis_check::questions(&model) {
                    let key = format!("random:{seed}|-|-|{}", question.name);
                    let result = worker::question(&model, key, &question);
                    if let Some(first) = result.violations.first() {
                        end.shrunk.push(shrink(&generated, &question.name, first));
                    }
                    emit(LINE, &result);
                }
            }
        }
    } else {
        panic!("unknown job {job}");
    }
    emit(END, &end);
    true
}

/// The smallest variant the shrinks reach that still breaks the same rule
/// for the same checkers.
fn shrink(start: &generator::Generated, question: &str, broken: &Violation) -> Shrunk {
    let same = |model: &generator::Generated| {
        let Ok(parsed) = idealis_model::parse(&model.text()) else {
            return false;
        };
        let Some(q) = idealis_check::questions(&parsed)
            .into_iter()
            .find(|q| q.name == question)
        else {
            return false;
        };
        worker::question(&parsed, String::new(), &q)
            .violations
            .iter()
            .any(|v| {
                v.rule == broken.rule && v.checker == broken.checker && v.other == broken.other
            })
    };
    let mut current = start.clone();
    let mut tries = 0;
    'outer: while tries < 200 {
        for candidate in current.shrinks(question) {
            tries += 1;
            if same(&candidate) {
                current = candidate;
                continue 'outer;
            }
        }
        break;
    }
    Shrunk {
        question: question.to_owned(),
        rule: broken.rule,
        checker: broken.checker.clone(),
        text: current.text(),
    }
}

/// Limits the child processes across the tests of this binary.
static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn slots() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

fn run_job(test: &str, job: String) -> JobResult {
    {
        let (count, ready) = &SLOTS;
        let mut count = count.lock().unwrap();
        while *count >= slots() {
            count = ready.wait(count).unwrap();
        }
        *count += 1;
    }
    let started = Instant::now();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(JOB, &job)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut questions = Vec::new();
        let mut end = None;
        for line in BufReader::new(stdout).lines() {
            let line = line.unwrap();
            if let Some(json) = line.strip_prefix(LINE) {
                questions.push(serde_json::from_str(json).unwrap());
            } else if let Some(json) = line.strip_prefix(END) {
                end = Some(serde_json::from_str(json).unwrap());
            }
        }
        (questions, end)
    });
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let mut status = loop {
        if let Some(exit) = child.try_wait().unwrap() {
            break if exit.success() {
                Status::Done
            } else {
                Status::Crashed(format!("{exit}"))
            };
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break Status::Timeout(String::new());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (questions, end) = reader.join().unwrap();
    let stderr = errors.join().unwrap();
    if let Status::Timeout(last) = &mut status {
        *last = stderr
            .lines()
            .rev()
            .find(|l| l.starts_with("running "))
            .unwrap_or_default()
            .to_owned();
    }
    if let Status::Crashed(exit) = &status {
        let tail: Vec<&str> = stderr.lines().rev().take(8).collect();
        status = Status::Crashed(format!(
            "{exit}: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" / ")
        ));
    }
    {
        let (count, ready) = &SLOTS;
        *count.lock().unwrap() -= 1;
        ready.notify_one();
    }
    JobResult {
        job,
        questions,
        end,
        status,
        elapsed: started.elapsed(),
    }
}

fn run_all(test: &str, jobs: Vec<String>) -> Vec<JobResult> {
    let queue = Mutex::new(jobs.into_iter().enumerate().collect::<Vec<_>>());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..slots() {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap().pop();
                    let Some((index, job)) = next else { break };
                    let result = run_job(test, job);
                    results.lock().unwrap().push((index, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Prints the run and returns its failures: every broken rule not listed
/// in `known.rs`, every listed one that no longer appears, and crashes.
/// A timed-out job is printed and its remaining questions are not compared.
fn judge(label: &str, results: &[JobResult]) -> Vec<String> {
    let mut failures = Vec::new();
    let mut seen_known = std::collections::BTreeSet::new();
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_checker: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut replays: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut tally = |name: &str| *totals.entry(name.to_owned()).or_default() += 1;
    for result in results {
        tally("jobs");
        match &result.status {
            Status::Done => {}
            Status::Timeout(last) => {
                tally("jobs timed out (rest not compared)");
                println!(
                    "timeout, rest not compared: {} after {:?} ({} questions answered, {last})",
                    result.job,
                    TIMEOUT,
                    result.questions.len()
                );
            }
            Status::Crashed(why) => failures.push(format!("{}: crashed: {why}", result.job)),
        }
        if let Some(error) = result.end.as_ref().and_then(|e| e.load_error.as_ref()) {
            tally("not loaded");
            let first = error.lines().next().unwrap_or_default();
            if result.job.starts_with("random:") {
                failures.push(format!(
                    "{}: generated model does not load: {first}",
                    result.job
                ));
            } else {
                println!("not loaded: {}: {first}", result.job);
            }
        }
        for question in &result.questions {
            tally("questions");
            tally(match rules::decided(&question.replies) {
                0 => "questions with no verdict",
                1 => "questions with one verdict",
                _ => "questions compared",
            });
            for reply in &question.replies {
                let verdict = serde_json::to_value(reply.verdict).unwrap();
                *by_checker
                    .entry((reply.checker.clone(), verdict.as_str().unwrap().to_owned()))
                    .or_default() += 1;
                if reply.verdict == rules::Verdict::Error {
                    let detail = reply.detail.clone().unwrap_or_default();
                    let short: String = detail.chars().take(100).collect();
                    *errors
                        .entry(format!("{}: {short}", reply.checker))
                        .or_default() += 1;
                }
            }
            for replay in &question.replays {
                let kind = match &replay.outcome {
                    ReplayOutcome::Verified => "verified".to_owned(),
                    ReplayOutcome::Unverified(r) => format!("unverified ({r})"),
                    ReplayOutcome::Unavailable(r) => format!("unavailable ({r})"),
                    ReplayOutcome::Failed(_) => "failed".to_owned(),
                };
                let kind: String = kind.chars().take(90).collect();
                *replays.entry((replay.checker.clone(), kind)).or_default() += 1;
            }
            for violation in &question.violations {
                match known::find(&question.key, violation) {
                    Some(index) => {
                        seen_known.insert(index);
                    }
                    None => failures.push(format!(
                        "{} [{:?}] {}: {}",
                        question.key, violation.rule, violation.checker, violation.detail
                    )),
                }
            }
        }
        if let Some(end) = &result.end {
            for shrunk in &end.shrunk {
                let key = format!("{}|-|-|{}", result.job, shrunk.question);
                let listed = known::KNOWN
                    .iter()
                    .any(|k| k.key == key && k.rule == shrunk.rule && k.checker == shrunk.checker);
                if !listed {
                    println!(
                        "--- shrunk {key} [{:?}] {} (save under fixtures/agreement/)\n{}",
                        shrunk.rule, shrunk.checker, shrunk.text
                    );
                }
            }
        }
    }
    let prefix = if label == "random" { "random:" } else { "" };
    for (index, entry) in known::KNOWN.iter().enumerate() {
        let ours = entry.key.starts_with("random:") == (prefix == "random:");
        if !ours {
            continue;
        }
        if seen_known.contains(&index) {
            println!(
                "known failure #{}: {} [{:?}] {}",
                entry.issue, entry.key, entry.rule, entry.checker
            );
        } else {
            failures.push(format!(
                "known failure #{} no longer occurs, remove it from known.rs: {} [{:?}] {}",
                entry.issue, entry.key, entry.rule, entry.checker
            ));
        }
    }
    println!("== {label}");
    for (name, count) in &totals {
        println!("{name}: {count}");
    }
    for ((checker, verdict), count) in &by_checker {
        println!("answer {checker} {verdict}: {count}");
    }
    for (detail, count) in &errors {
        println!("error x{count} {detail}");
    }
    for ((checker, kind), count) in &replays {
        println!("replay {checker} {kind}: {count}");
    }
    let mut slow: Vec<&JobResult> = results.iter().collect();
    slow.sort_by_key(|r| std::cmp::Reverse(r.elapsed));
    for result in slow.iter().take(5) {
        println!("slow {:?} {}", result.elapsed, result.job);
    }
    if totals.get("questions compared").copied().unwrap_or(0) == 0 {
        failures.push(format!("{label}: no question had two verdicts to compare"));
    }
    failures
}

fn finish(label: &str, results: &[JobResult]) {
    let failures = judge(label, results);
    for failure in &failures {
        println!("FAIL {failure}");
    }
    assert!(failures.is_empty(), "{label}: {} failures", failures.len());
}

fn corpus_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "ideal") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    for dir in ["examples", "fixtures"] {
        walk(&root().join(dir), &mut files);
    }
    files
}

#[test]
fn corpus_checkers_agree() {
    if work() {
        return;
    }
    let root = root();
    let mut jobs = Vec::new();
    for path in corpus_files() {
        let path = path.canonicalize().unwrap();
        let relative = path.strip_prefix(&root).unwrap().display().to_string();
        if let Some((_, issue, why)) = EXCLUDED.iter().find(|(p, _, _)| *p == relative) {
            println!("excluded: {relative} (#{issue}: {why})");
            continue;
        }
        jobs.push(format!("corpus:{}", path.display()));
    }
    let started = Instant::now();
    let results = run_all("corpus_checkers_agree", jobs);
    println!("corpus: {:?}", started.elapsed());
    finish("corpus", &results);
}

#[test]
fn random_models_checkers_agree() {
    if work() {
        return;
    }
    let seeds = std::env::var("IDEALIS_AGREEMENT_SEEDS")
        .ok()
        .map(|n| n.parse().expect("IDEALIS_AGREEMENT_SEEDS is a count"))
        .unwrap_or(SEEDS);
    println!("random seeds: 0..{seeds}");
    let jobs = (0..seeds).map(|seed| format!("random:{seed}")).collect();
    let started = Instant::now();
    let results = run_all("random_models_checkers_agree", jobs);
    println!("random: {:?}", started.elapsed());
    finish("random", &results);
}
