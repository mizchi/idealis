//! Models with the answers of `idealis tlc` and of TLC, and of the Blood checker.
use crate::Failure;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The places of the plan.
const PLACES: [&str; 4] = [
    "evals/experiments/adaptive-workers/models/",
    "evals/experiments/adaptive-workers/third/",
    "crates/idealis-cli/tests/specs/",
    "fixtures/",
];

/// Models written for this comparison, which are counted apart.
const OWN: &str = "fixtures/blood-port/";

#[derive(Clone)]
pub struct Model {
    pub directory: PathBuf,
    pub config: String,
    pub module: String,
}

/// Every tracked configuration with the module of its name, or else the only module beside it.
pub fn models(root: &Path, own: bool) -> Result<Vec<Model>, Failure> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z"])
        .args(PLACES)
        .output()?;
    let files = String::from_utf8(output.stdout)?;
    let files: Vec<&str> = files
        .split_terminator('\0')
        .filter(|file| file.starts_with(OWN) == own)
        .collect();
    let modules = |directory: &str| -> Vec<&str> {
        files
            .iter()
            .filter_map(|file| file.rsplit_once('/'))
            .filter(|(parent, name)| *parent == directory && name.ends_with(".tla"))
            .map(|(_, name)| name)
            .collect()
    };
    let mut found = Vec::new();
    for (directory, config) in files.iter().filter_map(|file| file.rsplit_once('/')) {
        let Some(stem) = config.strip_suffix(".cfg") else {
            continue;
        };
        let beside = modules(directory);
        let named = format!("{stem}.tla");
        let module = match beside.as_slice() {
            all if all.contains(&named.as_str()) => named,
            [only] => (*only).to_owned(),
            _ => continue,
        };
        found.push(Model {
            directory: PathBuf::from(directory),
            config: config.to_owned(),
            module,
        });
    }
    Ok(found)
}

/// Runs `job` on every item with `threads` workers and keeps the order.
pub fn each<T: Sync, R: Send>(threads: usize, items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new((0..items.len()).map(|_| None).collect::<Vec<_>>());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(item) = {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    items.get(at).map(|item| (at, item))
                } {
                    let result = job(item.1);
                    results.lock().expect("results")[item.0] = Some(result);
                }
            });
        }
    });
    let results = results.into_inner().expect("results");
    results
        .into_iter()
        .map(|result| result.expect("job"))
        .collect()
}

/// A copy of the model's directory, so that no checker writes beside the tracked files.
struct Workplace(PathBuf);

impl Workplace {
    fn new(root: &Path, model: &Model, name: &str) -> std::io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("blood-port-{}-{count}-{name}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        for entry in std::fs::read_dir(root.join(&model.directory))? {
            let entry = entry?;
            let name = entry.file_name();
            let text = name.to_string_lossy();
            if text.ends_with(".tla") || text.ends_with(".cfg") {
                std::fs::copy(entry.path(), path.join(&name))?;
            }
        }
        Ok(Self(path))
    }
}

impl Drop for Workplace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Standard output and error of a program that is stopped after a minute.
fn run(mut command: Command) -> std::io::Result<Option<String>> {
    let log = std::env::temp_dir().join(format!(
        "blood-port-{}-{:?}.log",
        std::process::id(),
        std::thread::current().id()
    ));
    let file = std::fs::File::create(&log)?;
    let mut child = command.stdout(file.try_clone()?).stderr(file).spawn()?;
    let started = Instant::now();
    let finished = loop {
        if child.try_wait()?.is_some() {
            break true;
        }
        if started.elapsed() > Duration::from_secs(60) {
            child.kill()?;
            child.wait()?;
            break false;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let text = String::from_utf8_lossy(&std::fs::read(&log)?).into_owned();
    std::fs::remove_file(&log)?;
    Ok(finished.then_some(text))
}

fn between<'a>(text: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let rest = &text[text.find(before)? + before.len()..];
    Some(&rest[..rest.find(after)?])
}

fn count(text: &str) -> Option<u64> {
    text.replace(',', "").parse().ok()
}

/// The verdict common to the programs, with the name of what was violated.
fn verdict(text: &str) -> Option<(&'static str, Option<String>)> {
    if text.contains("Model checking completed. No error has been found.") {
        return Some(("complete", None));
    }
    if text.contains("Error: Deadlock reached.") {
        return Some(("deadlock", None));
    }
    if let Some(name) = between(text, "Error: Invariant ", " is violated") {
        return Some(("invariant", Some(name.to_owned())));
    }
    for before in ["Error: Property ", "Error: Action property "] {
        if let Some(name) = between(text, before, " is violated") {
            return Some(("property", Some(name.to_owned())));
        }
    }
    if let Some(name) = between(text, "Error: property-violation: ", "\n") {
        return Some(("property", Some(name.to_owned())));
    }
    if text.contains("Error: Temporal properties were violated.") {
        return Some(("property", None));
    }
    let assumption = text.contains("Error: Assumption ") && text.contains(" is false");
    assumption.then_some(("assumption", None))
}

/// The answer of a program that prints like `idealis tlc`.
fn native(
    program: &Path,
    arguments: &[&str],
    root: &Path,
    model: &Model,
) -> Result<Value, Failure> {
    let place = Workplace::new(root, model, "native")?;
    let mut command = Command::new(program);
    command
        .current_dir(&place.0)
        .args(arguments)
        .args(["-config", &model.config, &model.module]);
    let Some(text) = run(command)? else {
        return Ok(json!({"error": "timeout"}));
    };
    let Some((verdict, name)) = verdict(&text) else {
        return Ok(json!({"error": text.trim()}));
    };
    let states = text
        .lines()
        .find_map(|line| line.split_once(" distinct states found. depth "));
    let (states, depth) = match states {
        Some((states, rest)) => (count(states), count(rest.split(',').next().unwrap_or(""))),
        None => (None, None),
    };
    let trace = text
        .lines()
        .filter(|line| line.starts_with('{'))
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|value| value["trace"].clone());
    Ok(json!({
        "verdict": verdict,
        "name": name,
        "states": states,
        "depth": depth,
        "traceLength": trace.as_ref().and_then(Value::as_array).map(Vec::len),
        "lastState": trace.as_ref().and_then(Value::as_array).and_then(|trace| trace.last()).map(|state| state["values"].clone()),
    }))
}

pub fn blood(program: &Path, root: &Path, model: &Model) -> Result<Value, Failure> {
    native(program, &[], root, model)
}

pub fn rust(program: &Path, root: &Path, model: &Model) -> Result<Value, Failure> {
    native(program, &["tlc", "-workers", "1"], root, model)
}

pub fn tlc(jar: &Path, root: &Path, model: &Model) -> Result<Value, Failure> {
    let place = Workplace::new(root, model, "tlc")?;
    let mut command = Command::new("java");
    // TLC unpacks its modules under the same names into the temporary directory each time, and
    // removes them at its end, so runs side by side need one each.
    command
        .current_dir(&place.0)
        .arg(format!("-Djava.io.tmpdir={}", place.0.display()))
        .args(["-XX:+UseSerialGC", "-Xmx2g", "-cp"])
        .arg(jar)
        .args([
            "tlc2.TLC",
            "-workers",
            "1",
            "-metadir",
            "states",
            "-config",
            &model.config,
        ])
        .arg(&model.module);
    let Some(text) = run(command)? else {
        return Ok(json!({"error": "timeout"}));
    };
    let Some((verdict, name)) = verdict(&text) else {
        let line = text.lines().find(|line| line.starts_with("Error:"));
        return Ok(json!({"error": line.unwrap_or("no verdict")}));
    };
    Ok(json!({
        "verdict": verdict,
        "name": name,
        "states": between(&text, "states generated, ", " distinct states found").and_then(count),
        "depth": between(&text, "The depth of the complete state graph search is ", ".").and_then(count),
        "traceLength": (verdict != "complete" && verdict != "assumption")
            .then(|| text.lines().filter(|line| line.starts_with("State ") && line.contains(": <")).count().max(1)),
        "milliseconds": between(&text, "Finished in ", " at").map(str::to_owned),
    }))
}

/// What the Blood checker answers, next to the answers already taken.
pub fn compare(program: &Path, root: &Path, answers: &[Value]) -> Result<Value, Failure> {
    let found = each(4, answers, |answer| {
        let text = |name: &str| answer[name].as_str().unwrap_or_default().to_owned();
        let model = Model {
            directory: PathBuf::from(text("directory")),
            config: text("config"),
            module: text("module"),
        };
        blood(program, root, &model).unwrap_or_else(|error| json!({"error": error.to_string()}))
    });
    let known = |answer: &Value| answer.get("verdict").is_some();
    let path = |answer: &Value| {
        let text = |name: &str| answer[name].as_str().unwrap_or_default().to_owned();
        format!("{}/{}", text("directory"), text("config"))
    };
    // The reason of a refusal, without the place in the source.
    let unsupported = |found: &Value| {
        let reason = found["error"]
            .as_str()?
            .strip_prefix("Error: unsupported: ")?;
        Some(reason.split(" at ").next().unwrap_or(reason).to_owned())
    };
    let mut verdicts = BTreeMap::<&str, usize>::new();
    let mut refused = BTreeMap::<String, usize>::new();
    let (mut agreed, mut matches, mut other_ends) = (0, 0, 0);
    let mut mismatches = Vec::new();
    // Outside the plan's set: what TLC alone answers, or answers another way than Rust.
    let mut others = BTreeMap::<&str, Vec<Value>>::new();
    for (answer, found) in answers.iter().zip(&found) {
        let (rust, tlc) = (&answer["rust"], &answer["tlc"]);
        let same = |left: &Value, right: &Value| {
            left["verdict"] == right["verdict"] && left["states"] == right["states"]
        };
        if known(rust) && known(tlc) && same(rust, tlc) {
            agreed += 1;
            if let Some(reason) = unsupported(found) {
                *refused.entry(reason).or_default() += 1;
            } else if ["verdict", "name", "states", "depth", "traceLength"]
                .iter()
                .all(|field| found[field] == rust[field])
            {
                matches += 1;
                *verdicts
                    .entry(rust["verdict"].as_str().expect("verdict"))
                    .or_default() += 1;
                other_ends += usize::from(found["lastState"] != rust["lastState"]);
            } else {
                mismatches.push(json!({"model": path(answer), "rust": rust, "blood": found}));
            }
            continue;
        }
        let group = if unsupported(found).is_some() {
            "unsupported"
        } else if known(tlc) {
            // TLC leaves out the number of states when an initial state is wrong.
            let states = tlc["states"].is_null() || tlc["states"] == found["states"];
            if tlc["verdict"] == found["verdict"] && states {
                "asTlc"
            } else {
                "notAsTlc"
            }
        } else if known(found) {
            "onlyBloodAnswers"
        } else {
            "noAnswerFromTlcAndBlood"
        };
        others.entry(group).or_default().push(json!({
            "model": path(answer), "rust": rust, "tlc": tlc, "blood": found,
        }));
    }
    // The Blood version answers what TLC refuses, or refuses or answers otherwise what it answers.
    let apart = |group: &str| others.get(group).map_or(0, Vec::len);
    let differences = mismatches.len() + apart("notAsTlc") + apart("onlyBloodAnswers");
    Ok(json!({
        "models": answers.len(),
        "differences": differences,
        "agreedByRustAndTlc": agreed,
        "matches": matches,
        "verdicts": verdicts,
        "otherLastStates": other_ends,
        "unsupported": refused,
        "mismatches": mismatches,
        "others": others.iter().map(|(group, found)| (*group, found.len())).collect::<BTreeMap<_, _>>(),
        "otherModels": others,
    }))
}
