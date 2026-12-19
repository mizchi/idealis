//! Records Alloy 6.2.0's answers for the models shipped with Alloy
//! (`tests/alloy/upstream`) as a roracle report.
//!
//! cargo run --release --example record_upstream -- <java> <alloy.dist.jar> [timeout-seconds]
//!
//! Alloy runs on each vendored file in place, so `open` resolves by Alloy's
//! own rule and `util` comes from the jar. Each command runs alone
//! (`--command <index>`): a receipt keeps one entry per command name, and
//! upstream models repeat names. A command that takes longer than the
//! timeout makes the model `unknown`; an Alloy error makes it `error`.
#[path = "../tests/alloy/oracle.rs"]
mod oracle;

use oracle::{AlloyModel, Outcomes};
use roracle::{Observation, OracleGroup};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

enum Run {
    Solved(bool),
    End,
    Failed(String),
    TimedOut,
}

fn run_command(java: &str, jar: &str, file: &Path, index: usize, timeout: Duration) -> Run {
    let output = std::env::temp_dir().join(format!(
        "ralloy-upstream-{}-{}-{index}",
        std::process::id(),
        file.to_string_lossy().replace('/', "_")
    ));
    let mut child = Command::new(java)
        .args([
            "-jar", jar, "exec", "--quiet", "--force", "--solver", "sat4j",
        ])
        .args([
            "--command",
            &index.to_string(),
            "--type",
            "json",
            "--output",
        ])
        .arg(&output)
        .arg(file)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Run::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut stderr = String::new();
    use std::io::Read;
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    if !status.success() {
        if stderr.contains("is more than available commands") {
            return Run::End;
        }
        // `exec` fails a command whose answer differs from its `expect N`;
        // the answer is then the opposite of what N asks for.
        if let Some(expected) = stderr
            .split_once("' was not satisfied against")
            .and_then(|(before, _)| before.rsplit_once(" expect "))
            .and_then(|(_, number)| number.trim().parse::<u32>().ok())
        {
            return Run::Solved(expected == 0);
        }
        return Run::Failed(stderr.trim().to_owned());
    }
    let receipt: Value =
        serde_json::from_slice(&std::fs::read(output.join("receipt.json")).unwrap()).unwrap();
    let commands = receipt["commands"].as_object().unwrap();
    assert_eq!(commands.len(), 1, "{}: command {index}", file.display());
    let command = commands.values().next().unwrap();
    Run::Solved(
        command["solution"]
            .as_array()
            .is_some_and(|solutions| !solutions.is_empty()),
    )
}

fn alloy(java: &str, jar: &str, file: &Path, timeout: Duration) -> Observation<Outcomes> {
    let mut outcomes = Outcomes::new();
    for index in 0.. {
        match run_command(java, jar, file, index, timeout) {
            Run::Solved(solved) => {
                outcomes.insert(format!("{index:02}"), solved);
            }
            Run::End => break,
            Run::Failed(message) => return Observation::Error { message },
            Run::TimedOut => {
                return Observation::Unknown {
                    reason: format!("command {index}: over {}s", timeout.as_secs()),
                };
            }
        }
    }
    if outcomes.is_empty() {
        return Observation::Error {
            message: "no commands".into(),
        };
    }
    Observation::value(outcomes)
}

fn sha256(bytes: &[u8]) -> String {
    let output = Command::new("shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(bytes)?;
            child.wait_with_output()
        })
        .unwrap();
    String::from_utf8(output.stdout).unwrap()[..64].to_string()
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (java, jar, timeout) = match arguments.as_slice() {
        [java, jar] => (java, jar, 120),
        [java, jar, timeout] => (java, jar, timeout.parse().unwrap()),
        _ => panic!("usage: record_upstream <java> <alloy.dist.jar> [timeout-seconds]"),
    };
    let timeout = Duration::from_secs(timeout);
    let models = oracle::upstream_models();
    let directory = oracle::root().join("upstream/models");

    // Alloy runs in parallel; the reference below only looks answers up.
    let queue = Arc::new(Mutex::new(
        models.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
    ));
    let answers = Arc::new(Mutex::new(BTreeMap::<String, Observation<Outcomes>>::new()));
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let (queue, answers) = (queue.clone(), answers.clone());
            let (java, jar, directory) = (java.clone(), jar.clone(), directory.clone());
            std::thread::spawn(move || {
                while let Some(id) = queue.lock().unwrap().pop() {
                    let file: PathBuf = directory.join(format!("{id}.als"));
                    let answer = alloy(&java, &jar, &file, timeout);
                    eprintln!(
                        "{id}: {}",
                        match &answer {
                            Observation::Value { value } => format!("{} commands", value.len()),
                            other => format!("{other:?}").chars().take(120).collect(),
                        }
                    );
                    answers.lock().unwrap().insert(id, answer);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let answers = answers.lock().unwrap().clone();
    let by_source: BTreeMap<&str, &str> = models
        .iter()
        .map(|(id, model)| (model.source.as_str(), id.as_str()))
        .collect();

    let mut group = OracleGroup::new("upstream");
    for (id, model) in &models {
        group.case(id.as_str(), model.clone());
    }
    group
        .reference("alloy-6.2.0", |model: &AlloyModel| {
            answers[by_source[model.source.as_str()]].clone()
        })
        .test_function("ralloy", oracle::ralloy_by_index);
    let report = group.check().unwrap();
    let root = oracle::root();
    std::fs::write(
        root.join("upstream.json"),
        serde_json::to_string_pretty(&report).unwrap() + "\n",
    )
    .unwrap();
    let java_version = Command::new(java).arg("-version").output().unwrap();
    let provenance = json!({
        "group": "upstream",
        "reference": "alloy-6.2.0",
        "source": "https://github.com/AlloyTools/org.alloytools.alloy/tree/v6.2.0",
        "jar": Path::new(jar).file_name().map(|name| name.to_string_lossy().into_owned()),
        "jarSha256": sha256(&std::fs::read(jar).unwrap()),
        // JAVA_TOOL_OPTIONS and _JAVA_OPTIONS print "Picked up ..." first.
        "java": String::from_utf8_lossy(&java_version.stderr).lines().find(|line| !line.starts_with("Picked up")),
        "solver": "sat4j",
        "timeoutSeconds": timeout.as_secs(),
        "keys": "command index, two digits",
        "models": models.iter().map(|(id, model)| json!({"id": id, "sha256": sha256(model.source.as_bytes())})).collect::<Vec<_>>(),
    });
    std::fs::write(
        root.join("upstream.provenance.json"),
        serde_json::to_string_pretty(&provenance).unwrap() + "\n",
    )
    .unwrap();
    println!("upstream: {:?}", report.status);
}
