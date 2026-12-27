use roracle::{CheckReport, Error, Observation, OracleGroup, Status};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 16 * 1024 * 1024;
const STDERR_TAIL: usize = 4096;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub id: String,
    /// Run directly, without a shell.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// The program prints `{"ready":true}` before it reads requests.
    #[serde(default)]
    pub ready: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    pub group: String,
    pub reference: Program,
    pub implementations: Vec<Program>,
    pub cases: Vec<roracle::Case<Value>>,
    /// Limit for each answer, for the ready line and for the exit.
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

fn default_timeout() -> u64 {
    10_000
}

#[derive(Serialize)]
struct Request<'a> {
    id: &'a str,
    input: &'a Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: String,
    observation: Observation<Value>,
    #[serde(default)]
    elapsed_ns: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FaultKind {
    StartFailed,
    InvalidJson,
    UnknownId,
    Duplicate,
    /// The output ended before the case was answered.
    Missing,
    Timeout,
    ExitStatus,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    pub kind: FaultKind,
    pub case: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CallTiming {
    pub case: String,
    /// From writing the request to reading the answer, including pipes and JSON.
    pub round_trip_ns: u64,
    /// The time that the implementation measured by itself.
    pub reported_ns: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProcessReport {
    pub id: String,
    /// From the start of the process to its ready line. Without `ready`, the first round trip
    /// contains the startup and this is `None`.
    pub startup_ns: Option<u64>,
    pub calls: Vec<CallTiming>,
    pub faults: Vec<Fault>,
    pub exit: String,
    /// The end of the standard error output, for diagnosis only.
    pub stderr: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunReport {
    pub version: u32,
    /// `error` when any process misbehaved, otherwise the status of `check`.
    pub status: Status,
    pub check: CheckReport<Value, Value>,
    pub processes: Vec<ProcessReport>,
}

/// Run the reference and every implementation on all cases.
pub fn run(suite: &Suite) -> Result<RunReport, Error> {
    let mut group = OracleGroup::new(&suite.group);
    for case in &suite.cases {
        group.case(&case.id, case.input.clone());
    }
    let programs = std::iter::once(&suite.reference).chain(&suite.implementations);
    require_valid(suite, &suite.cases)?;
    let mut outcomes = programs.map(|program| drive(program, &suite.cases, suite.timeout_ms));
    let (reference, first) = outcomes.next().expect("the reference");
    let mut processes = vec![first];
    group.reference(&suite.reference.id, in_order(reference));
    for (program, (observations, process)) in suite.implementations.iter().zip(outcomes) {
        group.test_function(&program.id, in_order(observations));
        processes.push(process);
    }
    let check = group.check()?;
    Ok(finish(check, processes))
}

/// Run only the implementations against the recorded reference. The suite's cases are not used.
pub fn replay(suite: &Suite, saved: &RunReport) -> Result<RunReport, Error> {
    if saved.version != 1 {
        return Err(Error("unsupported run report version".into()));
    }
    let cases = saved
        .check
        .cases
        .iter()
        .map(|case| case.case.clone())
        .collect::<Vec<_>>();
    require_valid(suite, &cases)?;
    // Reject a record that does not fit the suite before any process starts.
    let recorded = |index: usize| {
        saved
            .check
            .cases
            .iter()
            .filter_map(|case| Some(case.comparisons.get(index)?.actual.clone()))
            .collect::<Vec<_>>()
    };
    let replay = |targets: Vec<Vec<Observation<Value>>>| {
        let mut group = OracleGroup::new(&suite.group);
        group.reference(&suite.reference.id, |_| {
            unreachable!("replay uses the record")
        });
        for (program, observations) in suite.implementations.iter().zip(targets) {
            group.test_function(&program.id, in_order(observations));
        }
        group.replay(&saved.check)
    };
    replay((0..suite.implementations.len()).map(recorded).collect())?;
    let (observations, processes) = suite
        .implementations
        .iter()
        .map(|program| drive(program, &cases, suite.timeout_ms))
        .unzip();
    Ok(finish(replay(observations)?, processes))
}

fn finish(check: CheckReport<Value, Value>, processes: Vec<ProcessReport>) -> RunReport {
    let faulty = processes.iter().any(|process| !process.faults.is_empty());
    RunReport {
        version: 1,
        status: if faulty { Status::Error } else { check.status },
        check,
        processes,
    }
}

/// Group calls each function once for each case, in the order of the cases.
fn in_order(observations: Vec<Observation<Value>>) -> impl FnMut(&Value) -> Observation<Value> {
    let mut observations = observations.into_iter();
    move |_| {
        observations.next().unwrap_or_else(|| Observation::Error {
            message: "no observation for this case".into(),
        })
    }
}

fn require_valid(suite: &Suite, cases: &[roracle::Case<Value>]) -> Result<(), Error> {
    // The group rejects empty and duplicate identities. Let it do so before starting processes.
    let mut probe = OracleGroup::<(), ()>::new(&suite.group);
    probe.reference(&suite.reference.id, |_| Observation::value(()));
    for program in &suite.implementations {
        probe.test_function(&program.id, |_| Observation::value(()));
    }
    for case in cases {
        probe.case(&case.id, ());
    }
    probe.check().map(|_| ())
}

enum Line {
    Text(Vec<u8>),
    TooLong,
}

fn read_lines(output: impl Read, lines: Sender<Line>) {
    let mut output = BufReader::new(output);
    loop {
        let mut line = Vec::new();
        match output
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)
        {
            Ok(0) | Err(_) => return,
            Ok(_) if line.len() as u64 > MAX_LINE => {
                let _ = lines.send(Line::TooLong);
                return;
            }
            Ok(_) => {
                if lines.send(Line::Text(line)).is_err() {
                    return;
                }
            }
        }
    }
}

struct Session<'a> {
    cases: &'a [roracle::Case<Value>],
    answers: BTreeMap<String, Observation<Value>>,
    report: ProcessReport,
    timeout: Duration,
}

/// Why no further case can be asked.
struct Stopped(String);

impl Session<'_> {
    fn fault(&mut self, kind: FaultKind, case: Option<&str>, message: impl Into<String>) {
        self.report.faults.push(Fault {
            kind,
            case: case.map(Into::into),
            message: message.into(),
        });
    }

    /// Accept one line. Returns true when it settles the pending case.
    fn accept(&mut self, line: Line, pending: Option<(&str, Instant)>) -> bool {
        let case = pending.map(|(id, _)| id);
        let reply = match line {
            Line::Text(bytes) => serde_json::from_slice::<Reply>(&bytes).map_err(|e| e.to_string()),
            Line::TooLong => Err("the answer exceeds 16 MiB".into()),
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(message) => {
                self.fault(FaultKind::InvalidJson, case, &message);
                if let Some(id) = case {
                    let message = format!("invalid answer: {message}");
                    self.answers
                        .insert(id.into(), Observation::Error { message });
                }
                return true;
            }
        };
        if let Some((id, start)) = pending
            && reply.id == id
        {
            self.report.calls.push(CallTiming {
                case: id.into(),
                round_trip_ns: u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
                reported_ns: reply.elapsed_ns,
            });
            self.answers.insert(reply.id, reply.observation);
            return true;
        }
        if let Some(answer) = self.answers.get_mut(&reply.id) {
            // Two answers for one case: neither can be trusted.
            *answer = Observation::Error {
                message: "answered more than once".into(),
            };
            self.fault(
                FaultKind::Duplicate,
                Some(&reply.id),
                "answered more than once",
            );
        } else {
            let known = self.cases.iter().any(|case| case.id == reply.id);
            let message = if known {
                "answered before it was asked"
            } else {
                "no such case"
            };
            self.fault(FaultKind::UnknownId, Some(&reply.id), message);
        }
        false
    }

    fn receive(
        &mut self,
        lines: &Receiver<Line>,
        case: Option<&str>,
        deadline: Instant,
    ) -> Result<Line, Stopped> {
        let left = deadline.saturating_duration_since(Instant::now());
        lines.recv_timeout(left).map_err(|error| {
            let (kind, message) = match error {
                RecvTimeoutError::Timeout => {
                    (FaultKind::Timeout, "no answer within the time limit")
                }
                RecvTimeoutError::Disconnected => {
                    (FaultKind::Missing, "the output ended without an answer")
                }
            };
            self.fault(kind, case, message);
            Stopped(message.into())
        })
    }

    fn converse(
        &mut self,
        ready: bool,
        requests: &Sender<Vec<u8>>,
        lines: &Receiver<Line>,
        started: Instant,
    ) -> Result<(), Stopped> {
        if ready {
            let line = self.receive(lines, None, started + self.timeout)?;
            let signal = match &line {
                Line::Text(bytes) => serde_json::from_slice::<Value>(bytes).ok(),
                Line::TooLong => None,
            };
            if signal != Some(serde_json::json!({ "ready": true })) {
                self.fault(FaultKind::InvalidJson, None, "expected {\"ready\":true}");
                return Err(Stopped("the process did not become ready".into()));
            }
            self.report.startup_ns =
                Some(u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX));
        }
        for case in self.cases {
            let mut line = serde_json::to_vec(&Request {
                id: &case.id,
                input: &case.input,
            })
            .expect("serializable request");
            line.push(b'\n');
            let start = Instant::now();
            // A closed pipe shows up as the end of the output below.
            let _ = requests.send(line);
            loop {
                let line = self.receive(lines, Some(&case.id), start + self.timeout)?;
                if self.accept(line, Some((&case.id, start))) {
                    break;
                }
            }
        }
        Ok(())
    }
}

fn wait(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => return None,
        }
    }
}

fn drive(
    program: &Program,
    cases: &[roracle::Case<Value>],
    timeout_ms: u64,
) -> (Vec<Observation<Value>>, ProcessReport) {
    let mut session = Session {
        cases,
        answers: BTreeMap::new(),
        timeout: Duration::from_millis(timeout_ms),
        report: ProcessReport {
            id: program.id.clone(),
            startup_ns: None,
            calls: vec![],
            faults: vec![],
            exit: String::new(),
            stderr: String::new(),
        },
    };
    let started = Instant::now();
    let spawned = Command::new(&program.command)
        .args(&program.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let stopped = match spawned {
        Ok(child) => supervise(&mut session, program, child, started),
        Err(error) => {
            session.report.exit = "not started".into();
            session.fault(FaultKind::StartFailed, None, error.to_string());
            Some(format!("could not start: {error}"))
        }
    };
    let observations = cases
        .iter()
        .map(|case| {
            session
                .answers
                .remove(&case.id)
                .unwrap_or_else(|| Observation::Error {
                    message: stopped.clone().unwrap_or("not answered".into()),
                })
        })
        .collect();
    (observations, session.report)
}

fn supervise(
    session: &mut Session<'_>,
    program: &Program,
    mut child: Child,
    started: Instant,
) -> Option<String> {
    let mut stdin = child.stdin.take().expect("piped input");
    let stdout = child.stdout.take().expect("piped output");
    let mut stderr = child.stderr.take().expect("piped errors");
    // Each pipe has its own thread, so that a full pipe on one side cannot block the time limit.
    let (requests, pending) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        while let Ok(line) = pending.recv() {
            if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                return;
            }
        }
    });
    let (sender, lines) = channel();
    std::thread::spawn(move || read_lines(stdout, sender));
    let (errors, tail) = channel();
    std::thread::spawn(move || {
        let (mut kept, mut chunk) = (Vec::new(), [0; 4096]);
        while let Ok(read @ 1..) = stderr.read(&mut chunk) {
            kept.extend_from_slice(&chunk[..read]);
            kept.drain(..kept.len().saturating_sub(STDERR_TAIL));
        }
        let _ = errors.send(kept);
    });
    let stopped = session
        .converse(program.ready, &requests, &lines, started)
        .err();
    drop(requests);
    let deadline = Instant::now() + session.timeout;
    let timed_out = session
        .report
        .faults
        .iter()
        .any(|fault| fault.kind == FaultKind::Timeout);
    if stopped.is_none() {
        // Extra answers after the last request.
        while let Ok(line) = lines.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            session.accept(line, None);
        }
    }
    let status = if timed_out {
        None
    } else {
        wait(&mut child, deadline)
    };
    match status {
        Some(status) => {
            session.report.exit = status.to_string();
            if !status.success() {
                session.fault(FaultKind::ExitStatus, None, status.to_string());
            }
        }
        None => {
            if !timed_out {
                session.fault(FaultKind::Timeout, None, "did not exit after the last case");
            }
            let _ = child.kill();
            let _ = child.wait();
            session.report.exit = "killed after the time limit".into();
        }
    }
    let errors = tail
        .recv_timeout(Duration::from_millis(200))
        .unwrap_or_default();
    session.report.stderr = String::from_utf8_lossy(&errors).into_owned();
    stopped.map(|Stopped(message)| message)
}
