//! The run of plan 0184: counterexamples of the broken checkers from
//! `idealis-check --checker sat`, one step more at a time, and the same
//! question for the checkers that accept no dangerous program.
use crate::measure::{SOUND, VARIANTS, claim, manifest, parallel_by, write};
use crate::{blood::digest, root};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const QUESTION: &str = "RefusedBeforeHazard";
const MODEL: &str = "evals/experiments/blood-ownership/ownership.ideal";
/// The most steps a counterexample is looked for in.
const STEPS: usize = 6;
/// The steps the sound checkers are asked for.
const SOUND_STEPS: usize = 3;
const LIMIT: Duration = Duration::from_secs(600);
/// The questions asked at a time, whatever the machine.
const WORKERS: usize = 4;

/// What one answer of `idealis-check` says: its verdict, and the depth and
/// the behaviors of a counterexample. One whose path could not be read back
/// with the reference semantics is `undecoded`, not `violated`.
pub fn read_answer(report: &Value) -> Value {
    let answer = &report[0]["answers"][0];
    let verdict = answer["verdict"].as_str().unwrap_or("no answer");
    if verdict != "violated" {
        return json!({ "verdict": verdict, "detail": answer["detail"] });
    }
    match answer["trace"]["commands"].as_array() {
        Some(commands) => json!({
            "verdict": verdict,
            "depth": answer["depth"],
            "commands": commands.iter().map(statement).collect::<Vec<_>>(),
        }),
        None => json!({ "verdict": "undecoded", "detail": answer["trace"]["undecoded"] }),
    }
}

/// A behavior and its arguments by name.
fn statement(command: &Value) -> String {
    let mut text = command["kind"].as_str().unwrap_or("?").to_string();
    for (name, value) in command.as_object().into_iter().flatten() {
        if name != "kind" {
            let value = value.as_str().map_or(value.to_string(), str::to_string);
            text.push_str(&format!(" {name}={value}"));
        }
    }
    text
}

/// The checker and the model of a run, copied before its first question, so
/// that a build or an edit during the run changes no answer. The copies go
/// with the value.
pub struct Subject {
    directory: PathBuf,
    pub checker: PathBuf,
    pub model: PathBuf,
}

impl Subject {
    pub fn copy(directory: PathBuf, checker: &Path, model: &Path) -> Result<Self, String> {
        std::fs::create_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?;
        let subject = Self {
            checker: directory.join("idealis-check"),
            model: directory.join("ownership.ideal"),
            directory,
        };
        for (from, to) in [(checker, &subject.checker), (model, &subject.model)] {
            std::fs::copy(from, to).map_err(|e| format!("{}: {e}", from.display()))?;
        }
        Ok(subject)
    }
}

impl Drop for Subject {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn ask(subject: &Subject, config: &str, steps: usize) -> Result<Value, String> {
    let started = Instant::now();
    let mut child = Command::new(&subject.checker)
        .arg(&subject.model)
        .args(["--config", config, "--question", QUESTION])
        .args(["--checker", "sat", "--sat-steps", &steps.to_string()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", subject.checker.display()))?;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if started.elapsed() > LIMIT {
            child.kill().map_err(|e| e.to_string())?;
            child.wait().map_err(|e| e.to_string())?;
            return Ok(json!({ "steps": steps, "verdict": "timeout", "seconds": LIMIT.as_secs() }));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    // Without an answer there is no JSON, only the reason on stderr.
    let mut answer = match serde_json::from_slice(&output.stdout) {
        Ok(report) => read_answer(&report),
        Err(_) => json!({
            "verdict": "no answer",
            "detail": String::from_utf8_lossy(&output.stderr).trim(),
        }),
    };
    answer["steps"] = json!(steps);
    answer["seconds"] = json!(started.elapsed().as_secs_f64());
    Ok(answer)
}

pub fn refute(run: &str, checker: &Path) -> Result<(), String> {
    let directory = claim(&root().join("evals/runs"), run)?;
    let mut manifest = manifest("evals/plans/0184-sat-selection.md")?;
    let copies = std::env::temp_dir().join(format!("blood-refute-{run}-{}", std::process::id()));
    let subject = Subject::copy(copies, checker, &root().join(MODEL))?;
    if manifest["sources"][MODEL] != json!(digest(&subject.model)?) {
        return Err(format!("{MODEL} changed while the run started"));
    }
    manifest["checkerSha256"] = json!(digest(&subject.checker)?);
    let started = Instant::now();
    let broken = VARIANTS.iter().filter(|config| !SOUND.contains(config));
    let configs: Vec<(&str, bool)> = broken
        .map(|config| (*config, true))
        .chain([("memory", true)])
        .chain(SOUND.map(|config| (config, false)))
        .collect();
    let answers = parallel_by(WORKERS, &configs, |&(config, broken)| {
        let mut answers = Vec::new();
        for steps in if broken {
            1..=STEPS
        } else {
            SOUND_STEPS..=SOUND_STEPS
        } {
            let answer = ask(&subject, config, steps)?;
            eprintln!("{config} {steps}: {}", answer["verdict"]);
            let more = answer["verdict"] == "holds";
            answers.push(answer);
            if !more {
                break;
            }
        }
        Ok::<_, String>(json!({ "config": config, "broken": broken, "answers": answers }))
    });
    let answers: Vec<Value> = answers.into_iter().collect::<Result<_, _>>()?;
    let result = json!({
        "question": QUESTION,
        "configs": answers,
        "seconds": started.elapsed().as_secs_f64(),
    });
    write(&directory.join("manifest.json"), &manifest)?;
    write(&directory.join("result.json"), &result)?;
    println!("{}", directory.display());
    Ok(())
}
