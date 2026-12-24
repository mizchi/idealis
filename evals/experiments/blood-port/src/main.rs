//! Compares the Blood implementations under `blood/` with the Rust ones (plan 0185).
mod faults;
mod models;
mod random;
mod record;
mod smt;
mod syntax;
mod timing;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub type Failure = Box<dyn std::error::Error>;

/// The replies of a JSONL program to `lines`, one per line.
fn replies(program: &Path, lines: &[&str]) -> Result<Vec<String>, Failure> {
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped");
    let text = lines.join("\n") + "\n";
    let writer = std::thread::spawn(move || input.write_all(text.as_bytes()));
    let output = child.wait_with_output()?;
    // A program that stopped early shows as missing replies.
    let _ = writer.join().expect("writer");
    let found: Vec<_> = String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect();
    if found.len() != lines.len() {
        return Err(format!(
            "{} answered {} of {} requests ({})",
            program.display(),
            found.len(),
            lines.len(),
            output.status
        )
        .into());
    }
    Ok(found)
}

/// The texts of `protocol` errors come from the JSON library, so only the code
/// is compared.
fn agrees(expected: &str, found: &str) -> bool {
    if expected == found {
        return true;
    }
    let protocol = |text: &str| {
        serde_json::from_str::<Value>(text)
            .is_ok_and(|reply| reply["kind"] == "error" && reply["code"] == "protocol")
    };
    protocol(expected) && protocol(found)
}

fn outcome(reply: &str) -> String {
    let reply: Value = serde_json::from_str(reply).expect("reply");
    match reply["kind"].as_str().expect("kind") {
        "solution" => match reply["result"]["reason"].as_str() {
            Some(reason) => format!("unknown ({reason})"),
            None => reply["result"]["status"]
                .as_str()
                .expect("status")
                .to_owned(),
        },
        "error" => format!("error ({})", reply["code"].as_str().expect("code")),
        kind => kind.to_owned(),
    }
}

fn compare_smt(blood: &Path, cases: &[smt::Case]) -> Result<Value, Failure> {
    let lines: Vec<&str> = cases.iter().map(|case| case.request.as_str()).collect();
    let found = replies(blood, &lines)?;
    let mut sets: BTreeMap<&str, (usize, usize, BTreeMap<String, usize>)> = BTreeMap::new();
    let mut mismatches: Vec<(&smt::Case, &String)> = Vec::new();
    for (case, found) in cases.iter().zip(&found) {
        let set = sets.entry(case.set).or_default();
        set.0 += 1;
        *set.2.entry(outcome(&case.reply)).or_default() += 1;
        if !agrees(&case.reply, found) {
            set.1 += 1;
            mismatches.push((case, found));
        }
    }
    mismatches.sort_by_key(|(case, _)| case.request.len());
    Ok(json!({
        "sets": sets.iter().map(|(name, (cases, mismatches, outcomes))| (
            (*name).to_owned(),
            json!({"requests": cases, "mismatches": mismatches, "outcomes": outcomes}),
        )).collect::<serde_json::Map<_, _>>(),
        "smallestMismatches": mismatches.iter().take(5).map(|(case, found)| json!({
            "set": case.set, "request": case.request, "rust": case.reply, "blood": found,
        })).collect::<Vec<_>>(),
    }))
}

/// Proofs are outside the port, so those refusals are counted apart from the agreements.
fn compare_syntax(blood: &Path, sets: &[(&str, Vec<syntax::Case>); 2]) -> Result<Value, Failure> {
    let mut result = serde_json::Map::new();
    for (name, cases) in sets {
        let lines: Vec<&str> = cases.iter().map(|case| case.request.as_str()).collect();
        let found = replies(blood, &lines)?;
        let (mut trees, mut errors, mut proofs) = (0, 0, 0);
        let mut mismatches = Vec::new();
        for (case, found) in cases.iter().zip(&found) {
            if found == &case.reply {
                if case.reply.starts_with(r#"{"kind":"error""#) {
                    errors += 1;
                } else {
                    trees += 1;
                }
            } else if found.contains(r#""message":"Proofs are not supported""#) {
                proofs += 1;
            } else {
                mismatches.push((case, found));
            }
        }
        mismatches.sort_by_key(|(case, _)| case.request.len());
        // The replies are long; show them from where they part.
        let part = |case: &syntax::Case, found: &str| {
            let at = case
                .reply
                .bytes()
                .zip(found.bytes())
                .take_while(|(left, right)| left == right)
                .count()
                .saturating_sub(80);
            let cut = |text: &str| {
                String::from_utf8_lossy(&text.as_bytes()[at..text.len().min(at + 300)]).into_owned()
            };
            json!({"path": case.path, "rust": cut(&case.reply), "blood": cut(found)})
        };
        result.insert((*name).to_owned(), json!({
            "requests": cases.len(),
            "trees": trees,
            "errors": errors,
            "unsupportedProofs": proofs,
            "mismatches": mismatches.len(),
            "smallestMismatches": mismatches.iter().take(5).map(|(case, found)| part(case, found)).collect::<Vec<_>>(),
        }));
    }
    Ok(Value::Object(result))
}

fn read_answers(path: &str) -> Result<Vec<Value>, Failure> {
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

fn requests(root: &Path, seed: u64) -> Result<Vec<smt::Case>, Failure> {
    let mut cases = smt::saved(root)?;
    cases.extend(smt::generated(seed));
    cases.extend(smt::hard(seed));
    Ok(cases)
}

fn sources(root: &Path, seed: u64) -> Result<[(&'static str, Vec<syntax::Case>); 2], Failure> {
    let damaged = syntax::damaged(root, seed)?;
    Ok([("sources", syntax::sources(root)?), ("damaged", damaged)])
}

/// What `idealis tlc` and TLC say of each model.
fn answers(root: &Path, idealis: &Path, jar: &Path, own: bool) -> Result<Vec<Value>, Failure> {
    let models = models::models(root, own)?;
    Ok(models::each(4, &models, |model| {
        let answer = |found: Result<Value, Failure>| {
            found.unwrap_or_else(|error| json!({"error": error.to_string()}))
        };
        json!({
            "directory": model.directory,
            "config": model.config,
            "module": model.module,
            "rust": answer(models::rust(idealis, root, model)),
            "tlc": answer(models::tlc(jar, root, model)),
        })
    }))
}

/// Writes every comparison of the plan, or only those that the seed changes when no oracle for the
/// models is given, to `evals/runs/`.
fn measure(root: &Path, options: &Options) -> Result<Value, Failure> {
    let place = root.join("evals/runs").join(options.get("run")?);
    if place.exists() {
        return Err(format!("{} exists", place.display()).into());
    }
    let seed = options.seed()?;
    let bin = |name: &str| root.join("blood/bin").join(name);
    let mut result = json!({
        "smt": compare_smt(&bin("smt"), &requests(root, seed)?)?,
        "syntax": compare_syntax(&bin("tla"), &sources(root, seed)?)?,
    });
    let mut oracles = Vec::new();
    if let Ok(jar) = options.get("jar") {
        let jar = std::path::absolute(jar)?;
        let idealis = std::path::absolute(options.get("idealis")?)?;
        let corpus = answers(root, &idealis, &jar, false)?;
        let features = answers(root, &idealis, &jar, true)?;
        result["models"] = json!({
            "corpus": models::compare(&bin("tlc"), root, &corpus)?,
            "features": models::compare(&bin("tlc"), root, &features)?,
        });
        result["sensitivity"] = sensitivity(root, seed, &corpus, &features)?;
        // Nothing else runs meanwhile.
        result["milliseconds"] = timing::times(root, &idealis, &jar, seed)?;
        oracles = vec![("idealis", idealis), ("tla2tools.jar", jar)];
    }
    let manifest = record::manifest(root, seed, &oracles)?;
    std::fs::create_dir(&place)?;
    for (name, value) in [("manifest.json", &manifest), ("result.json", &result)] {
        std::fs::write(
            place.join(name),
            serde_json::to_string_pretty(value)? + "\n",
        )?;
    }
    Ok(json!({"run": place}))
}

/// Puts each fault into the sources and counts the differences that each set shows.
fn sensitivity(
    root: &Path,
    seed: u64,
    corpus: &[Value],
    features: &[Value],
) -> Result<Value, Failure> {
    let requests = requests(root, seed)?;
    let sources = sources(root, seed)?;
    let counts = |sets: &Value| -> Value {
        let sets = sets.as_object().expect("sets").iter();
        sets.map(|(name, set)| (name.clone(), set["mismatches"].clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    let found = models::each(2, &faults::FAULTS, |fault| {
        faults::plant(root, fault, |program| {
            Ok(match fault.program {
                "smt" => counts(&compare_smt(program, &requests)?["sets"]),
                "tla" => counts(&compare_syntax(program, &sources)?),
                _ => json!({
                    "corpus": models::compare(program, root, corpus)?["differences"],
                    "features": models::compare(program, root, features)?["differences"],
                }),
            })
        })
        .map_err(|error| error.to_string())
    });
    Ok(found.into_iter().collect::<Result<Vec<_>, _>>()?.into())
}

struct Options(BTreeMap<String, String>);

impl Options {
    fn parse(arguments: &[String]) -> Result<Self, Failure> {
        let mut options = BTreeMap::new();
        for pair in arguments.chunks(2) {
            let [name, value] = pair else {
                return Err(format!("{} needs a value", pair[0]).into());
            };
            let name = name.strip_prefix("--").ok_or("expected an option")?;
            options.insert(name.to_owned(), value.clone());
        }
        Ok(Self(options))
    }
    fn get(&self, name: &str) -> Result<&str, Failure> {
        self.0
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("missing --{name}").into())
    }
    fn seed(&self) -> Result<u64, Failure> {
        let seed = self.get("seed")?;
        Ok(u64::from_str_radix(seed.trim_start_matches("0x"), 16)?)
    }
}

fn run() -> Result<(), Failure> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = arguments.split_first() else {
        return Err("usage: idealis-blood-port smt|syntax|answers|check|sensitivity|times|measure|oracle --option value ...".into());
    };
    let options = Options::parse(rest)?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let bin = |name: &str| root.join("blood/bin").join(name);
    let result = match command.as_str() {
        // Answers like the Blood program, for one request per line.
        "oracle" => {
            let mut oracle = smt::Oracle::default();
            let syntax = options.get("program")? == "tla";
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            for line in std::io::stdin().lines() {
                let line = line?;
                if syntax {
                    out.write_all(&rtla::dispatch(line.as_bytes()))?;
                } else {
                    write!(out, "{}", oracle.reply(&line))?;
                }
                out.write_all(b"\n")?;
            }
            out.flush()?;
            return Ok(());
        }
        "smt" => compare_smt(&bin("smt"), &requests(&root, options.seed()?)?)?,
        "syntax" => compare_syntax(&bin("tla"), &sources(&root, options.seed()?)?)?,
        // The answers of `idealis tlc` and TLC, which take a while, as a file for `check`.
        "answers" => {
            let own = match options.get("set")? {
                "corpus" => false,
                "features" => true,
                set => return Err(format!("unknown set {set}").into()),
            };
            let idealis = PathBuf::from(options.get("idealis")?);
            let jar = std::path::absolute(options.get("jar")?)?;
            answers(&root, &idealis, &jar, own)?.into()
        }
        "check" => models::compare(&bin("tlc"), &root, &read_answers(options.get("answers")?)?)?,
        "times" => {
            let jar = std::path::absolute(options.get("jar")?)?;
            let idealis = std::path::absolute(options.get("idealis")?)?;
            timing::times(&root, &idealis, &jar, options.seed()?)?
        }
        "sensitivity" => {
            let corpus = read_answers(options.get("corpus")?)?;
            let features = read_answers(options.get("features")?)?;
            sensitivity(&root, options.seed()?, &corpus, &features)?
        }
        "measure" => measure(&root, &options)?,
        _ => return Err(format!("unknown command {command}").into()),
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
