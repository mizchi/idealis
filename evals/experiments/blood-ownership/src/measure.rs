//! The run of plan 0182: judge the three program sets with the model, with
//! its memory side and with Blood, and count where they differ.
use crate::blood::{Blood, Real, digest};
use crate::oracle::{Oracle, Verdict};
use crate::{crate_dir, program, read, root};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// The checkers with one rule removed or one mistake added.
pub const VARIANTS: [&str; 9] = [
    "withoutUseAfterMove",
    "withoutLiveView",
    "withoutMutPlaceEmpty",
    "withoutViewEscapes",
    "withoutWholeMove",
    "dropsElse",
    "overwritesOnBranch",
    "omitsCallWrite",
    "rebindForgets",
];

pub const ARCHIVE_SHA256: &str = "d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c";
/// Enough for every configuration to finish.
const MODEL_STATES: &str = "4000000";
const SAMPLE: usize = 100_000;
const EXAMPLES: usize = 5;

type Program = Vec<String>;

/// SplitMix64, so that a seed names the same programs on every machine.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }
}

/// Every state of the checker's side followed by up to two statements, or a
/// sample of them. Returns the size of the whole set too.
pub fn covering(
    cover: &[Program],
    alphabet: &[String],
    seed: u64,
    limit: usize,
) -> (Vec<Program>, usize) {
    let width = alphabet.len();
    let tails = 1 + width + width * width;
    let total = cover.len() * tails;
    let program = |index: usize| {
        let mut program = cover[index / tails].clone();
        match index % tails {
            0 => {}
            tail if tail <= width => program.push(alphabet[tail - 1].clone()),
            tail => {
                let pair = tail - 1 - width;
                program.push(alphabet[pair / width].clone());
                program.push(alphabet[pair % width].clone());
            }
        }
        program
    };
    let mut chosen = BTreeSet::new();
    if total <= limit {
        chosen.extend(0..total);
    } else {
        let mut random = Random(seed);
        while chosen.len() < limit {
            chosen.insert(random.below(total));
        }
    }
    (chosen.into_iter().map(program).collect(), total)
}

/// Blood's code for a rule of the model. It reports rule 9 as a use after move.
pub fn code(rule: &str) -> &'static str {
    match rule {
        "UseAfterMove" | "WholeMove" => "use_after_move",
        "LiveView" => "live_view",
        "MutPlaceEmpty" => "mut_place_empty",
        "ViewEscapes" => "view_escapes",
        _ => unreachable!("{rule}"),
    }
}

fn judge(config: &str, programs: &[Program]) -> Result<(Vec<Verdict>, usize), String> {
    let mut oracle = Oracle::new(config)?;
    let verdicts = programs
        .iter()
        .map(|program| oracle.judge(program))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((verdicts, oracle.states()))
}

/// Runs `work` on every item, as many at a time as there are processors.
fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((id, item)) = {
                    let id = next.fetch_add(1, Ordering::Relaxed);
                    items.get(id).map(|item| (id, item))
                } {
                    let result = work(item);
                    results.lock().unwrap().push((id, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(id, _)| *id);
    results.into_iter().map(|(_, result)| result).collect()
}

/// The verdicts of several configurations.
fn judge_all(
    configs: &[&'static str],
    programs: &[Program],
) -> Result<BTreeMap<&'static str, (Vec<Verdict>, usize)>, String> {
    let judged = parallel(configs, |config| judge(config, programs));
    let named = configs.iter().zip(judged);
    named.map(|(c, result)| Ok((*c, result?))).collect()
}

/// What `idealis-check` says of every configuration, with its own checker and
/// not the evaluator the programs are judged with.
fn check_model(checker: &Path) -> Result<Vec<Value>, String> {
    // The slowest first, so that none of them is left running alone.
    let configs: Vec<&str> = ["memory", "blood"].into_iter().chain(VARIANTS).collect();
    let answers = parallel(&configs, |config| {
        let started = Instant::now();
        let output = Command::new(checker)
            .arg(crate_dir().join("ownership.ideal"))
            .args(["--config", config, "--checker", "rprob"])
            .args(["--max-states", MODEL_STATES])
            .output()
            .map_err(|e| format!("{}: {e}", checker.display()))?;
        let answers: Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("{config}: {e}: {}", String::from_utf8_lossy(&output.stderr)))?;
        let questions = answers.as_array().ok_or("no answers")?.iter();
        let answered = questions.map(|q| (&q["question"], &q["answers"][0]));
        let asked = answered.filter(|(_, answer)| answer["verdict"] != "skipped");
        Ok::<_, String>(json!({
            "config": config,
            "asExpected": output.status.success(),
            "answers": asked.map(|(question, answer)| json!({
                "question": question, "verdict": answer["verdict"],
                "coverage": answer["coverage"]["kind"], "depth": answer["depth"],
            })).collect::<Vec<_>>(),
            "seconds": started.elapsed().as_secs_f64(),
        }))
    });
    answers.into_iter().collect()
}

/// One program set, compared. `private` receives every accepted program whose
/// memory side is dangerous; the public result only counts them.
fn compare(blood: &Blood, programs: &[Program], private: &mut Vec<Value>) -> Result<Value, String> {
    let started = Instant::now();
    let configs: Vec<&'static str> = ["blood", "memory"].into_iter().chain(VARIANTS).collect();
    let judged = judge_all(&configs, programs)?;
    let model_seconds = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let real = blood.judge(programs)?;
    let blood_seconds = started.elapsed().as_secs_f64();

    let mut table: BTreeMap<(bool, String, String), usize> = BTreeMap::new();
    let mut names: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut mismatches: BTreeMap<(bool, String, String), Vec<&Program>> = BTreeMap::new();
    let mut other = Vec::new();
    let mut dangerous_accepted = 0;
    let (mut codes_differ, mut second_cause) = (0, 0);
    let mut safely_refused: BTreeMap<(String, bool), Vec<&Program>> = BTreeMap::new();
    let (model, memory) = (&judged["blood"].0, &judged["memory"].0);
    for (index, program) in programs.iter().enumerate() {
        let hazard = memory[index].hazard;
        if model[index].hazard {
            return Err(format!(
                "the model accepts a dangerous program: {program:?}"
            ));
        }
        let rule = model[index].refused.clone();
        let (refused, found) = match &real[index] {
            Real::Other(text) => {
                other.push(json!({ "program": program, "diagnostic": text }));
                continue;
            }
            Real::Accepted => (false, "accepted".to_string()),
            Real::Refused(code) => (true, code.clone()),
        };
        let word = |refused: bool| if refused { "refused" } else { "accepted" }.to_string();
        let row = (hazard, word(rule.is_some()), word(refused));
        *table.entry(row).or_default() += 1;
        if hazard && !refused {
            dangerous_accepted += 1;
            private.push(json!({ "program": program, "rule": rule }));
        }
        let expected = rule.as_deref().map_or("accepted", code).to_string();
        if rule.is_some() != refused {
            let group = (hazard, rule.unwrap_or("accepted".into()), found.clone());
            mismatches.entry(group).or_default().push(program);
        }
        if let Some(rule) = &model[index].refused {
            if refused && expected != found {
                codes_differ += 1;
                // Without the rule the model named, is the program refused
                // for the reason Blood named?
                let rest = &judged[&*format!("without{rule}")].0[index].refused;
                second_cause += usize::from(rest.as_deref().map(code) == Some(found.as_str()));
            }
            if !hazard {
                let conditional = program
                    .iter()
                    .any(|s| s.contains("Maybe") || s.contains("Either") || s.contains("Inner"));
                safely_refused
                    .entry((rule.clone(), conditional))
                    .or_default()
                    .push(program);
            }
        }
        *names.entry((expected, found)).or_default() += 1;
    }
    let mismatches: Vec<Value> = mismatches
        .into_iter()
        .map(|((hazard, model, blood), mut programs)| {
            programs.sort_by_key(|program| program.len());
            // Blood asks for private reports of soundness holes.
            let withheld = hazard && blood == "accepted";
            let shown = programs.iter().take(if withheld { 0 } else { EXAMPLES });
            json!({
                "dangerous": hazard, "model": model, "blood": blood,
                "count": programs.len(), "withheld": withheld,
                "shortest": shown.collect::<Vec<_>>(),
            })
        })
        .collect();
    let safely_refused: Vec<Value> = safely_refused
        .into_iter()
        .map(|((rule, conditional), mut programs)| {
            programs.sort_by_key(|program| program.len());
            json!({
                "rule": rule, "conditional": conditional, "count": programs.len(),
                "shortest": programs.iter().take(EXAMPLES).collect::<Vec<_>>(),
            })
        })
        .collect();
    let sensitivity: BTreeMap<&str, usize> = VARIANTS
        .iter()
        .map(|variant| {
            let pairs = judged[variant].0.iter().zip(model);
            let differs = pairs.filter(|(a, b)| a.refused.is_some() != b.refused.is_some());
            (*variant, differs.count())
        })
        .collect();
    Ok(json!({
        "programs": programs.len(),
        "notAboutOwnership": { "count": other.len(), "first": other.iter().take(EXAMPLES).collect::<Vec<_>>() },
        "table": table.into_iter().map(|((dangerous, model, blood), count)| json!({
            "dangerous": dangerous, "model": model, "blood": blood, "count": count,
        })).collect::<Vec<_>>(),
        "codes": names.into_iter().map(|((model, blood), count)| json!({
            "model": model, "blood": blood, "count": count,
        })).collect::<Vec<_>>(),
        "codesDiffer": { "count": codes_differ, "explainedBySecondCause": second_cause },
        "safelyRefused": safely_refused,
        "mismatches": mismatches,
        "dangerousAccepted": dangerous_accepted,
        "programsThatSeparate": sensitivity,
        "modelStates": judged.iter().map(|(c, (_, states))| (*c, *states)).collect::<BTreeMap<_, _>>(),
        "modelSeconds": model_seconds,
        "bloodSeconds": blood_seconds,
    }))
}

fn git(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .map_err(|e| format!("git: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

fn examples() -> Result<Vec<Program>, String> {
    let source = read(&root().join("fixtures/blood-ownership/examples.json"))?;
    let value: Value = serde_json::from_str(&source).map_err(|e| e.to_string())?;
    let list = value["examples"].as_array().ok_or("no examples")?;
    let program = |example: &Value| serde_json::from_value(example["program"].clone());
    let programs = list.iter().map(program).collect::<Result<_, _>>();
    programs.map_err(|e| e.to_string())
}

pub struct Options {
    pub run: String,
    pub binary: PathBuf,
    pub work: PathBuf,
    /// An `idealis-check` built from this repository.
    pub checker: PathBuf,
    pub seed: u64,
    /// Where dangerous programs that Blood accepts go. Never in the repository.
    pub private: PathBuf,
}

pub fn measure(options: &Options) -> Result<(), String> {
    let directory = root().join("evals/runs").join(&options.run);
    if directory.exists() {
        return Err(format!("{} exists: use a new run ID", directory.display()));
    }
    if options.private.starts_with(root()) {
        return Err("--private must be outside the repository".into());
    }
    std::fs::create_dir_all(&options.work).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let blood = Blood {
        binary: options.binary.clone(),
        work: options.work.clone(),
    };
    let (model, reachable) = std::thread::scope(|scope| {
        let model = scope.spawn(|| check_model(&options.checker));
        let reachable = Oracle::new("blood").and_then(|mut oracle| oracle.reachable());
        (model.join().unwrap(), reachable)
    });
    let (model, (states, unrefused)) = (model?, reachable?);
    let mut oracle = Oracle::new("blood")?;
    let alphabet = oracle.alphabet();
    let cover = oracle.state_cover()?;
    let (covered, total) = covering(&cover, &alphabet, options.seed, SAMPLE);
    let mut private = Vec::new();
    let mut sets = serde_json::Map::new();
    for (name, programs) in [
        ("examples", examples()?),
        ("exhaustive3", program::exhaustive(&alphabet, 3)),
        ("stateCover", covered),
    ] {
        eprintln!("{name}: {} programs", programs.len());
        sets.insert(name.into(), compare(&blood, &programs, &mut private)?);
    }
    let result = json!({
        "model": model,
        "reachableStates": states,
        "dangerousStatesNotRefused": unrefused,
        "statements": alphabet.len(),
        "checkerStates": cover.len(),
        "longestCover": cover.iter().map(Vec::len).max(),
        "stateCoverTotal": total,
        "sets": sets,
        "seconds": started.elapsed().as_secs_f64(),
    });
    let mut sources = BTreeMap::new();
    for file in git(&[
        "ls-files",
        "evals/experiments/blood-ownership",
        "fixtures/blood-ownership",
    ])?
    .lines()
    {
        sources.insert(file.to_string(), digest(&root().join(file))?);
    }
    let status = git(&["status", "--porcelain"])?;
    let manifest = json!({
        "plan": "evals/plans/0182-blood-ownership.md",
        "revision": git(&["rev-parse", "HEAD"])?,
        "dirtyPaths": status.lines().map(|line| line[3..].to_string()).collect::<Vec<_>>(),
        "seed": format!("{:#x}", options.seed),
        "sample": SAMPLE,
        "blood": {
            "version": blood.version()?,
            "archiveSha256": ARCHIVE_SHA256,
            "binarySha256": digest(&options.binary)?,
        },
        "sources": sources,
    });
    if !private.is_empty() {
        write(&options.private, &json!(private))?;
        eprintln!(
            "{} dangerous accepted programs: {}",
            private.len(),
            options.private.display()
        );
    }
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    write(&directory.join("manifest.json"), &manifest)?;
    write(&directory.join("result.json"), &result)?;
    println!("{}", directory.display());
    Ok(())
}

fn write(path: &Path, value: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Blood's verdict on every program of at most two statements, for the test
/// that needs no Blood.
pub fn record(binary: PathBuf, work: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let blood = Blood { binary, work };
    let programs = program::exhaustive(&Oracle::new("blood")?.alphabet(), 2);
    let mut verdicts = BTreeMap::new();
    for (program, real) in programs.iter().zip(blood.judge(&programs)?) {
        let code = match real {
            Real::Accepted => Value::Null,
            Real::Refused(code) => Value::String(code),
            Real::Other(text) => return Err(text),
        };
        verdicts.insert(program.join("; "), code);
    }
    let value = json!({
        "blood": blood.version()?,
        "archiveSha256": ARCHIVE_SHA256,
        "verdicts": verdicts,
    });
    write(
        &root().join("fixtures/blood-ownership/verdicts.json"),
        &value,
    )
}
