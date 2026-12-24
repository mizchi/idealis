//! Blood's own checker, asked about many programs in one file.
use crate::program;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// What Blood says about one program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Real {
    Accepted,
    /// The code of an ownership refusal, such as `live_view`.
    Refused(String),
    /// The checker did not refuse it, and the next stage says that it cannot
    /// lower it. The kind, such as `LenderKilled`, without the program's names.
    Unsupported(String),
    /// A diagnostic that is not a refusal of these rules: the rendering is wrong.
    Other(String),
}

/// The refusals of the rules in the model.
const OWNERSHIP: [&str; 4] = [
    "live_view",
    "use_after_move",
    "mut_place_empty",
    "view_escapes",
];

/// How the stage after the checker starts a line about a program it gives up.
const LOWER: &str = "[lower] unsupported ownership:";
const FILE: &str = "programs.blood";
const PACKAGE: &str = "Package {\n    name: \"ownership\"\n    version: \"0.1.0\"\n    entry: \"ownership.programs\"\n}\n";
const BATCH: usize = 2000;

/// The code and the function a diagnostic names. There is no code when Blood
/// does not judge the function, as in `unsupported ownership`.
pub fn parse_diagnostic(text: &str) -> Result<(Option<String>, String), String> {
    let line = text.lines().next().unwrap_or_default();
    let code = line.split_once("] rejected ").and_then(|(_, rest)| {
        let (code, _) = rest.split_once(':')?;
        Some(code.to_string())
    });
    let name = || {
        let before = line.rsplit_once(&format!(" at {FILE}:"))?.0;
        let name = before.rsplit_once('(')?.1.strip_suffix(')')?;
        Some(name.rsplit_once(':')?.1.to_string())
    };
    let name = name().ok_or(format!("unreadable diagnostic: {line}"))?;
    Ok((code, name))
}

/// The verdict of each named function from the checker's JSON answer.
pub fn verdicts(answer: &str, names: &[String]) -> Result<Vec<Real>, String> {
    let answer: Value = serde_json::from_str(answer).map_err(|e| format!("not JSON: {e}"))?;
    if answer["stage"] != "check" {
        let text = answer.to_string();
        return Err(format!("the checker did not run: {:.400}", text));
    }
    let mut found: BTreeMap<String, Real> = BTreeMap::new();
    for diagnostic in answer["diagnostics"].as_array().ok_or("no diagnostics")? {
        let text = diagnostic.as_str().ok_or("a diagnostic is not text")?;
        let (code, name) = parse_diagnostic(text)?;
        if !names.contains(&name) {
            return Err(format!("a diagnostic about `{name}`: {text}"));
        }
        let real = match code {
            Some(code) if OWNERSHIP.contains(&code.as_str()) => Real::Refused(code),
            None if text.starts_with(LOWER) => {
                let line = text.lines().next().unwrap_or_default();
                let kind = line.split(" (ownership:").next().unwrap_or(line);
                Real::Unsupported(kind.trim_start_matches(LOWER).trim().to_string())
            }
            _ => Real::Other(text.to_string()),
        };
        // Blood reports one ownership refusal per function. Anything else
        // wins, so a wrong rendering is never read as a refusal, and a
        // refusal wins over the stage after it.
        match (found.get(&name), &real) {
            (Some(Real::Other(_)), _) | (Some(Real::Refused(_)), Real::Unsupported(_)) => {}
            _ => {
                found.insert(name, real);
            }
        }
    }
    let verdict = |name| found.get(name).cloned().unwrap_or(Real::Accepted);
    Ok(names.iter().map(verdict).collect())
}

pub struct Blood {
    pub binary: PathBuf,
    /// Where the projects go. Also the `HOME` of the compiler.
    pub work: PathBuf,
}

impl Blood {
    pub fn version(&self) -> Result<String, String> {
        let output = Command::new(&self.binary)
            .arg("--version")
            .env("HOME", &self.work)
            .output()
            .map_err(|e| format!("{}: {e}", self.binary.display()))?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn batch(&self, id: usize, programs: &[Vec<String>]) -> Result<Vec<Real>, String> {
        let directory = self.work.join(format!("batch-{id}"));
        let io = |e: std::io::Error| format!("{}: {e}", directory.display());
        std::fs::create_dir_all(&directory).map_err(io)?;
        let mut source = String::from(program::PRELUDE);
        let mut names = Vec::with_capacity(programs.len() + 2);
        // The last two functions show that the checker reached the end of the
        // file: one must be accepted and one refused.
        let sentinels = [vec![], vec!["take S".to_string(), "read S".to_string()]];
        for (index, program) in programs.iter().chain(&sentinels).enumerate() {
            let name = format!("p{index}");
            source.push_str(&program::render(&name, program)?);
            names.push(name);
        }
        std::fs::write(directory.join("package.blood"), PACKAGE).map_err(io)?;
        std::fs::write(directory.join(FILE), source).map_err(io)?;
        let output = Command::new(&self.binary)
            .args(["--json", "check", FILE])
            .current_dir(&directory)
            .env("HOME", &self.work)
            .output()
            .map_err(io)?;
        let mut verdicts = verdicts(&String::from_utf8_lossy(&output.stdout), &names)?;
        std::fs::remove_dir_all(&directory).map_err(io)?;
        let refused = verdicts.pop();
        let accepted = verdicts.pop();
        if accepted != Some(Real::Accepted)
            || refused != Some(Real::Refused("use_after_move".into()))
        {
            return Err(format!("batch {id}: sentinels {accepted:?} {refused:?}"));
        }
        Ok(verdicts)
    }

    /// The verdict of every program, in order.
    pub fn judge(&self, programs: &[Vec<String>]) -> Result<Vec<Real>, String> {
        let batches: Vec<&[Vec<String>]> = programs.chunks(BATCH).collect();
        let results = Mutex::new(vec![None; batches.len()]);
        let next = Mutex::new(0);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let id = {
                            let mut next = next.lock().unwrap();
                            *next += 1;
                            *next - 1
                        };
                        let Some(programs) = batches.get(id) else {
                            break;
                        };
                        let result = self.batch(id, programs);
                        results.lock().unwrap()[id] = Some(result);
                    }
                });
            }
        });
        let mut all = Vec::with_capacity(programs.len());
        for result in results.into_inner().unwrap() {
            all.extend(result.ok_or("a batch did not run")??);
        }
        Ok(all)
    }
}

/// SHA-256 of a file, for the manifest.
pub fn digest(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = Sha256::digest(&bytes);
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}
