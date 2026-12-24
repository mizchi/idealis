//! Wall-clock times of whole processes, taking turns so that a slow moment hits all alike.
use crate::{Failure, smt, syntax};
use serde_json::{Value, json};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const TURNS: usize = 3;

/// Models of the corpus with some thousand states, by directory and name.
const MODELS: [(&str, &str); 6] = [
    ("models", "Philosophers"),
    ("models", "Votes"),
    ("third", "Hanoi"),
    ("third", "Jugs"),
    ("third", "Paxos"),
    ("third", "Queens"),
];

fn milliseconds(command: &mut Command) -> Result<f64, Failure> {
    let started = Instant::now();
    let status = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    if !status.success() {
        return Err(format!("{command:?} ended with {status}").into());
    }
    Ok((elapsed * 10.0).round() / 10.0)
}

type Entrant<'a> = (&'a str, Box<dyn Fn() -> Result<Command, Failure> + 'a>);

fn race(entrants: &[Entrant]) -> Result<Value, Failure> {
    let mut times = vec![Vec::new(); entrants.len()];
    for _ in 0..TURNS {
        for ((_, command), times) in entrants.iter().zip(&mut times) {
            times.push(milliseconds(&mut command()?)?);
        }
    }
    let row = |times: &Vec<f64>| {
        let mut sorted = times.clone();
        sorted.sort_by(f64::total_cmp);
        json!({"median": sorted[TURNS / 2], "all": times})
    };
    let rows = entrants.iter().zip(&times);
    Ok(rows
        .map(|((name, _), times)| ((*name).to_owned(), row(times)))
        .collect::<serde_json::Map<_, _>>()
        .into())
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn times(root: &Path, idealis: &Path, jar: &Path, seed: u64) -> Result<Value, Failure> {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("blood-port-times-{}", std::process::id())));
    std::fs::create_dir_all(&scratch.0)?;
    let own = std::env::current_exe()?;
    let bin = |name: &str| root.join("blood/bin").join(name);
    let mut result = serde_json::Map::new();
    let hard = smt::hard(seed)
        .into_iter()
        .map(|case| case.request)
        .collect::<Vec<_>>();
    let sources = syntax::sources(root)?
        .into_iter()
        .map(|case| case.request)
        .collect::<Vec<_>>();
    for (name, program, requests) in [
        ("smt hard", "smt", hard),
        ("syntax sources", "tla", sources),
    ] {
        let path = scratch.0.join(program);
        std::fs::write(&path, requests.join("\n") + "\n")?;
        let fed = |program: PathBuf, arguments: Vec<String>, path: PathBuf| {
            move || {
                let mut command = Command::new(&program);
                command.args(&arguments).stdin(File::open(&path)?);
                Ok(command)
            }
        };
        let oracle = vec!["oracle".into(), "--program".into(), program.into()];
        let entrants: [Entrant; 2] = [
            ("rust", Box::new(fed(own.clone(), oracle, path.clone()))),
            ("blood", Box::new(fed(bin(program), vec![], path))),
        ];
        let mut row = race(&entrants)?;
        row["requests"] = requests.len().into();
        result.insert(name.to_owned(), row);
    }
    for (directory, name) in MODELS {
        let from = root
            .join("evals/experiments/adaptive-workers")
            .join(directory);
        let place = scratch.0.join(name);
        std::fs::create_dir_all(&place)?;
        let (module, config) = (format!("{name}.tla"), format!("{name}.cfg"));
        for file in [&module, &config] {
            std::fs::copy(from.join(file), place.join(file))?;
        }
        let checker = |program: PathBuf, arguments: &'static [&str]| {
            let (place, module, config) = (place.clone(), module.clone(), config.clone());
            move || {
                let mut command = Command::new(&program);
                command
                    .current_dir(&place)
                    .args(arguments)
                    .args(["-config", &config, &module]);
                Ok(command)
            }
        };
        let java = || {
            let mut command = Command::new("java");
            command
                .current_dir(&place)
                .arg(format!("-Djava.io.tmpdir={}", place.display()))
                .args(["-XX:+UseSerialGC", "-Xmx2g", "-cp"])
                .arg(jar)
                .args([
                    "tlc2.TLC", "-workers", "1", "-metadir", "states", "-config", &config, &module,
                ]);
            Ok(command)
        };
        let entrants: [Entrant; 3] = [
            (
                "rust",
                Box::new(checker(idealis.to_owned(), &["tlc", "-workers", "1"])),
            ),
            ("blood", Box::new(checker(bin("tlc"), &[]))),
            ("tlc", Box::new(java)),
        ];
        result.insert(name.to_owned(), race(&entrants)?);
    }
    Ok(result.into())
}
