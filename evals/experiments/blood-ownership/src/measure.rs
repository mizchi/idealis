//! The runs of plans 0182 and 0183: judge the program sets with the model,
//! with its memory side and with Blood, and count where they differ.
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
pub const VARIANTS: [&str; 15] = [
    "withoutUseAfterMove",
    "withoutLiveView",
    "withoutMutPlaceEmpty",
    "withoutViewEscapes",
    "withoutWholeMove",
    "dropsElse",
    "overwritesOnBranch",
    "omitsCallWrite",
    "rebindForgets",
    "oneTurn",
    "forgetsZeroTurns",
    "turnLives",
    "fieldForgets",
    "keepForgets",
    "omitsStore",
];

/// The checkers with the readings of rule 13. The first is the one compared.
const READINGS: [&str; 3] = ["blood", "bystruct", "fieldwise"];

/// The configurations that never accept a dangerous program.
pub(crate) const SOUND: [&str; 5] = [
    "blood",
    "bystruct",
    "fieldwise",
    "withoutWholeMove",
    "straight",
];

/// The longest prefix a sampled program takes from the state cover.
const PREFIX: usize = 3;
/// Turns to write out when a loop is compared with the rules without it.
const TURNS: usize = 4;

pub const ARCHIVE_SHA256: &str = "d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c";
/// Programs one oracle judges at a time.
const CHUNK: usize = 10_000;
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

/// Programs of a prefix that reaches a state of the checker's side, and then
/// one to three statements, or a loop and what follows it.
pub fn sample(
    cover: &[Program],
    outside: &[String],
    inside: &[String],
    seed: u64,
    count: usize,
) -> Vec<Program> {
    let mut random = Random(seed);
    let mut chosen = BTreeSet::new();
    let draw = |random: &mut Random, from: &[String], length: usize| -> Program {
        let one = |_| from[random.below(from.len())].clone();
        (0..length).map(one).collect()
    };
    while chosen.len() < count {
        let prefix = &cover[random.below(cover.len())];
        let program = if random.below(4) == 0 {
            let length = 1 + random.below(3);
            [prefix.clone(), draw(&mut random, outside, length)].concat()
        } else {
            let (turn, rest) = (1 + random.below(3), random.below(3));
            let body = draw(&mut random, inside, turn);
            program::with_loop(prefix, &body, &draw(&mut random, outside, rest))
        };
        if program::canonical(&program) {
            chosen.insert(program);
        }
    }
    chosen.into_iter().collect()
}

/// Every program of at most two statements without loops that uses the struct.
fn structs(outside: &[String]) -> Vec<Program> {
    let mut programs = program::exhaustive(outside, 2);
    programs.retain(|program| program.iter().any(|s| program::about_keep(s)));
    programs
}

/// Every way for the origin of a view to go through one or two statements on
/// the struct: a view of `s`, the statements, a write to `s`, and a use.
fn flows(outside: &[String]) -> Vec<Program> {
    let about: Vec<&String> = outside.iter().filter(|s| program::about_keep(s)).collect();
    let mut middles: Vec<Vec<&String>> = about.iter().map(|one| vec![*one]).collect();
    for one in &about {
        middles.extend(about.iter().map(|two| vec![*one, *two]));
    }
    let uses = [
        "useView V",
        "useView W",
        "useView One",
        "useView Two",
        "seeKeep",
    ];
    let mut programs = Vec::new();
    for source in ["borrow V S", "borrow One S", "borrow Two S"] {
        for middle in &middles {
            for last in uses {
                let mut program = vec![source.to_string()];
                program.extend(middle.iter().map(|s| s.to_string()));
                program.extend(["write S".to_string(), last.to_string()]);
                programs.push(program);
            }
        }
    }
    programs
}

/// Every loop over at most two statements, and every loop over one statement
/// with one more after it.
fn loops(outside: &[String], inside: &[String]) -> Vec<Program> {
    let bodies = program::exhaustive(inside, 2);
    let alone = bodies.iter().map(|body| program::with_loop(&[], body, &[]));
    let mut programs: Vec<Program> = alone.collect();
    for body in inside {
        for after in outside {
            let one = std::slice::from_ref;
            programs.push(program::with_loop(&[], one(body), one(after)));
        }
    }
    programs.retain(|program| program::canonical(program));
    programs
}

/// How many loops get the answer of the rules without loops: refused when some
/// number of turns, written out, is refused.
fn against_unrolled(programs: &[Program]) -> Result<Value, String> {
    let flat: Vec<&Program> = programs
        .iter()
        .filter(|program| !program.iter().any(|s| s.starts_with("borrowTurn")))
        .collect();
    let chunks: Vec<&[&Program]> = flat.chunks(1_000).collect();
    let differs = parallel(&chunks, |chunk| {
        let mut oracle = Oracle::new("blood")?;
        let mut different = Vec::new();
        for program in *chunk {
            let refused = oracle.refusal(program)?.is_some();
            let mut unrolled = false;
            for turns in 0..=TURNS {
                let written = program::unrolled(program, turns);
                unrolled |= oracle.refusal(&written)?.is_some();
            }
            if unrolled != refused {
                different.push((*program).clone());
            }
        }
        Ok::<_, String>(different)
    });
    let different = differs.into_iter().collect::<Result<Vec<_>, _>>()?.concat();
    Ok(json!({
        "same": flat.len() - different.len(),
        "different": different.len(),
        "withTurnLocals": programs.len() - flat.len(),
        "first": different.iter().take(EXAMPLES).collect::<Vec<_>>(),
    }))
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

/// The verdicts of a configuration. Only `full` ones follow every real path.
fn judge(config: &str, programs: &[Program], full: bool) -> Result<Vec<Verdict>, String> {
    let mut oracle = Oracle::new(config)?;
    let verdicts = programs.iter().map(|program| {
        if full {
            return oracle.judge(program);
        }
        Ok(Verdict {
            refused: oracle.refusal(program)?,
            hazard: false,
            passes: 0,
        })
    });
    verdicts.collect()
}

/// Runs `work` on every item, as many at a time as there are processors.
fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    parallel_by(workers, items, work)
}

/// Runs `work` on every item, `workers` at a time.
pub(crate) fn parallel_by<T: Sync, R: Send>(
    workers: usize,
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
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

/// The verdicts of several configurations. `memory` says which programs are
/// dangerous, and `blood` is followed on every real path too, to check that
/// the real path never changes the checker's answer.
fn judge_all(
    configs: &[&'static str],
    programs: &[Program],
) -> Result<BTreeMap<&'static str, Vec<Verdict>>, String> {
    let chunks: Vec<&[Program]> = programs.chunks(CHUNK).collect();
    let full = |config: &str| matches!(config, "blood" | "memory");
    // The slow ones first, so that none of them is left running alone.
    let mut order = configs.to_vec();
    order.sort_by_key(|config| !full(config));
    let each = |config: &&'static str| chunks.iter().map(|chunk| (*config, *chunk)).collect();
    let tasks: Vec<_> = order.iter().flat_map(|c| -> Vec<_> { each(c) }).collect();
    let judged = parallel(&tasks, |(config, chunk)| judge(config, chunk, full(config)));
    let mut all: BTreeMap<&'static str, Vec<Verdict>> = BTreeMap::new();
    for ((config, _), verdicts) in tasks.iter().zip(judged) {
        all.entry(config).or_default().extend(verdicts?);
    }
    let dangerous: Vec<bool> = all["memory"].iter().map(|verdict| verdict.hazard).collect();
    for (config, verdicts) in &mut all {
        for (index, verdict) in verdicts.iter_mut().enumerate() {
            let hazard = verdict.refused.is_none() && dangerous[index];
            if full(config) && verdict.hazard != hazard {
                return Err(format!("{config}: {:?}: two answers", programs[index]));
            }
            verdict.hazard = hazard;
        }
    }
    Ok(all)
}

/// What `idealis-check inductive` says of the configurations that never
/// accept a dangerous program.
fn check_model(checker: &Path) -> Result<Vec<Value>, String> {
    let answers = SOUND.iter().map(|config| {
        let started = Instant::now();
        let output = Command::new(checker)
            .arg("inductive")
            .arg(crate_dir().join("ownership.ideal"))
            .args(["--config", config])
            .output()
            .map_err(|e| format!("{}: {e}", checker.display()))?;
        let answer: Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("{config}: {e}: {}", String::from_utf8_lossy(&output.stderr)))?;
        let invariants = answer["invariants"].as_array().ok_or("no invariants")?;
        let named = invariants
            .iter()
            .map(|i| (i["name"].as_str().unwrap_or("?"), &i["answer"]));
        Ok::<_, String>(json!({
            "config": config,
            "status": answer["status"],
            "invariants": named.collect::<BTreeMap<_, _>>(),
            "seconds": started.elapsed().as_secs_f64(),
        }))
    });
    answers.collect()
}

/// One program set, compared. `private` receives every accepted program whose
/// memory side is dangerous; the public result only counts them.
fn compare(blood: &Blood, programs: &[Program], private: &mut Vec<Value>) -> Result<Value, String> {
    let started = Instant::now();
    let base = ["blood", "bystruct", "fieldwise", "memory"];
    let configs: Vec<&'static str> = base.into_iter().chain(VARIANTS).collect();
    let judged = judge_all(&configs, programs)?;
    let model_seconds = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let real = blood.judge(programs)?;
    let blood_seconds = started.elapsed().as_secs_f64();

    let mut table: BTreeMap<(bool, String, String), usize> = BTreeMap::new();
    let mut names: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut mismatches: BTreeMap<(bool, String, String), Vec<&Program>> = BTreeMap::new();
    let mut other = Vec::new();
    let mut unsupported: BTreeMap<(String, String, bool), Vec<&Program>> = BTreeMap::new();
    let mut dangerous_accepted = 0;
    let (mut codes_differ, mut second_cause) = (0, 0);
    let mut safely_refused: BTreeMap<(String, bool), Vec<&Program>> = BTreeMap::new();
    let (model, memory) = (&judged["blood"], &judged["memory"]);
    for (index, program) in programs.iter().enumerate() {
        let hazard = memory[index].hazard;
        let readings = READINGS.iter().map(|reading| &judged[reading][index]);
        if readings.into_iter().any(|verdict| verdict.hazard) {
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
            Real::Unsupported(kind) => {
                let group = (kind.clone(), rule.unwrap_or("accepted".into()), hazard);
                unsupported.entry(group).or_default().push(program);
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
                let rest = &judged[&*format!("without{rule}")][index].refused;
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
    let unsupported: Vec<Value> = unsupported
        .into_iter()
        .map(|((kind, model, dangerous), mut programs)| {
            programs.sort_by_key(|program| program.len());
            json!({
                "kind": kind, "model": model, "dangerous": dangerous, "count": programs.len(),
                "shortest": programs.iter().take(EXAMPLES).collect::<Vec<_>>(),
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
    let passes = model.iter().map(|verdict| verdict.passes).max();
    // How each reading of rule 13 differs from Blood where Blood judges.
    let readings: BTreeMap<&str, Value> = READINGS
        .iter()
        .map(|reading| {
            let count = |refused: bool| {
                let pairs = judged[reading].iter().zip(&real);
                let differ = pairs.filter(|(verdict, real)| match real {
                    Real::Accepted => refused && verdict.refused.is_some(),
                    Real::Refused(_) => !refused && verdict.refused.is_none(),
                    _ => false,
                });
                differ.count()
            };
            let value =
                json!({ "onlyModelRefuses": count(true), "onlyBloodRefuses": count(false) });
            (*reading, value)
        })
        .collect();
    // A dangerous program that a faulty checker accepts is a counterexample
    // to its safety, replayed by the reference evaluator.
    let unsafe_variants: BTreeMap<&str, Value> = VARIANTS
        .iter()
        .map(|variant| {
            let verdicts = judged[variant].iter().zip(programs);
            let accepts = verdicts.filter(|(verdict, _)| verdict.hazard);
            let accepts: Vec<&Program> = accepts.map(|(_, program)| program).collect();
            let shortest = accepts.iter().min_by_key(|program| program.len());
            (
                *variant,
                json!({ "count": accepts.len(), "shortest": shortest }),
            )
        })
        .collect();
    let sensitivity: BTreeMap<&str, usize> = VARIANTS
        .iter()
        .map(|variant| {
            let pairs = judged[variant].iter().zip(model);
            let differs = pairs.filter(|(a, b)| a.refused.is_some() != b.refused.is_some());
            (*variant, differs.count())
        })
        .collect();
    Ok(json!({
        "programs": programs.len(),
        "notAboutOwnership": { "count": other.len(), "first": other.iter().take(EXAMPLES).collect::<Vec<_>>() },
        "unsupported": unsupported,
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
        "dangerousAcceptedBy": unsafe_variants,
        "readings": readings,
        "passes": passes,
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
    if options.private.starts_with(root()) {
        return Err("--private must be outside the repository".into());
    }
    let directory = claim(&root().join("evals/runs"), &options.run)?;
    std::fs::create_dir_all(&options.work).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let blood = Blood {
        binary: options.binary.clone(),
        work: options.work.clone(),
    };
    let mut oracle = Oracle::new("blood")?;
    let (outside, inside) = (oracle.alphabet()?, oracle.body_alphabet()?);
    let cover = oracle.state_cover(PREFIX)?;
    let looping = loops(&outside, &inside);
    let sampled = sample(&cover, &outside, &inside, options.seed, SAMPLE);
    let (model, unrolled, reachable) = std::thread::scope(|scope| {
        let model = scope.spawn(|| check_model(&options.checker));
        let unrolled = scope.spawn(|| against_unrolled(&looping));
        let reachable = Oracle::new("straight").and_then(|mut oracle| oracle.reachable());
        (model.join().unwrap(), unrolled.join().unwrap(), reachable)
    });
    let (model, unrolled, (states, unrefused)) = (model?, unrolled?, reachable?);
    let mut private = Vec::new();
    let mut sets = serde_json::Map::new();
    for (name, programs) in [
        ("examples", examples()?),
        ("structs2", structs(&outside)),
        ("flows", flows(&outside)),
        ("loops", looping),
        ("sample", sampled),
    ] {
        eprintln!("{name}: {} programs", programs.len());
        sets.insert(name.into(), compare(&blood, &programs, &mut private)?);
    }
    let result = json!({
        "model": model,
        "straight": { "reachableStates": states, "dangerousStatesNotRefused": unrefused },
        "statements": { "outside": outside.len(), "inside": inside.len() },
        "prefixes": cover.len(),
        "unrolled": unrolled,
        "sets": sets,
        "seconds": started.elapsed().as_secs_f64(),
    });
    let mut manifest = manifest("evals/plans/0183-blood-loops-structs.md")?;
    manifest["seed"] = json!(format!("{:#x}", options.seed));
    manifest["sample"] = json!(SAMPLE);
    manifest["blood"] = json!({
        "version": blood.version()?,
        "archiveSha256": ARCHIVE_SHA256,
        "binarySha256": digest(&options.binary)?,
    });
    if !private.is_empty() {
        write(&options.private, &json!(private))?;
        eprintln!(
            "{} dangerous accepted programs: {}",
            private.len(),
            options.private.display()
        );
    }
    write(&directory.join("manifest.json"), &manifest)?;
    write(&directory.join("result.json"), &result)?;
    println!("{}", directory.display());
    Ok(())
}

/// Makes the directory of a run before the work starts, so that a run ID
/// belongs to one process. A run that fails leaves it, and its ID, used.
pub fn claim(runs: &Path, run: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(runs).map_err(|e| e.to_string())?;
    let directory = runs.join(run);
    std::fs::create_dir(&directory).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => {
            format!("{} exists: use a new run ID", directory.display())
        }
        _ => format!("{}: {error}", directory.display()),
    })?;
    Ok(directory)
}

/// The plan of a run, and the revision and the files it ran on.
pub(crate) fn manifest(plan: &str) -> Result<Value, String> {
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
    Ok(json!({
        "plan": plan,
        "revision": git(&["rev-parse", "HEAD"])?,
        "dirtyPaths": status.lines().map(|line| line[3..].to_string()).collect::<Vec<_>>(),
        "sources": sources,
    }))
}

pub(crate) fn write(path: &Path, value: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Blood's verdict on every program of at most two statements, for the test
/// that needs no Blood.
pub fn record(binary: PathBuf, work: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let blood = Blood { binary, work };
    let short = program::exhaustive(&Oracle::new("straight")?.alphabet()?, 2);
    record_to(&blood, "verdicts.json", &short)?;
    // The programs of this file are chosen by hand: its keys.
    let chosen = read(&root().join("fixtures/blood-ownership/keep-verdicts.json"))?;
    let chosen: Value = serde_json::from_str(&chosen).map_err(|e| e.to_string())?;
    let chosen = chosen["verdicts"].as_object().ok_or("no verdicts")?.keys();
    let chosen: Vec<Program> = chosen.map(|text| program::parse(text)).collect();
    record_to(&blood, "keep-verdicts.json", &chosen)
}

/// Blood's code for each program, `null` when it accepts, and `unsupported`
/// when only the stage after the checker gives up.
fn record_to(blood: &Blood, file: &str, programs: &[Program]) -> Result<(), String> {
    let mut verdicts = BTreeMap::new();
    for (program, real) in programs.iter().zip(blood.judge(programs)?) {
        let code = match real {
            Real::Accepted => Value::Null,
            Real::Refused(code) => Value::String(code),
            Real::Unsupported(_) => json!("unsupported"),
            Real::Other(text) => return Err(text),
        };
        verdicts.insert(program.join("; "), code);
    }
    let value = json!({
        "blood": blood.version()?,
        "archiveSha256": ARCHIVE_SHA256,
        "verdicts": verdicts,
    });
    write(&root().join("fixtures/blood-ownership").join(file), &value)
}

/// The programs that Blood gives no ownership verdict on, by what it says.
pub fn not_judged<'a>(
    programs: &'a [Program],
    real: &[Real],
) -> BTreeMap<String, Vec<&'a Program>> {
    let mut kinds: BTreeMap<String, Vec<&Program>> = BTreeMap::new();
    for (program, real) in programs.iter().zip(real) {
        let kind = match real {
            Real::Accepted | Real::Refused(_) => continue,
            Real::Unsupported(kind) => format!("after the checker: {kind}"),
            Real::Other(text) => {
                let line = text.lines().next().unwrap_or_default();
                let kind = line.split("(ownership:").next().unwrap_or(line);
                kind.trim_end().to_string()
            }
        };
        kinds.entry(kind).or_default().push(program);
    }
    kinds
}

/// Whether Blood can judge what the renderings write: every pair of
/// statements, outside a loop and in its body. Prints only what Blood does not
/// judge, never an accept or a refusal.
pub fn lint(binary: PathBuf, work: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let blood = Blood { binary, work };
    let mut oracle = Oracle::new("blood")?;
    let (outside, inside) = (oracle.alphabet()?, oracle.body_alphabet()?);
    let mut programs = program::exhaustive(&outside, 2);
    programs.extend(loops(&outside, &inside));
    let kinds = not_judged(&programs, &blood.judge(&programs)?);
    println!("{} programs", programs.len());
    for (kind, programs) in kinds {
        println!(
            "{} × {kind}\n    {:?}",
            programs.len(),
            &programs[..programs.len().min(EXAMPLES)]
        );
    }
    Ok(())
}
