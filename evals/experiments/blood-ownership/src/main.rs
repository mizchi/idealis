use idealis_blood_ownership::measure::{Options, lint, measure, record};
use idealis_blood_ownership::refute::refute;

const USAGE: &str = "usage:
  idealis-blood-ownership measure <run-id> --blood <binary> --work <directory> --checker <idealis-check> --seed <hex> --private <file>
  idealis-blood-ownership record --blood <binary> --work <directory>
  idealis-blood-ownership lint --blood <binary> --work <directory>
  idealis-blood-ownership refute <run-id> --checker <idealis-check>";

fn run() -> Result<(), String> {
    let mut words = Vec::new();
    let mut options = std::collections::BTreeMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.strip_prefix("--") {
            Some(name) => {
                options.insert(name.to_string(), args.next().ok_or(USAGE)?);
            }
            None => words.push(arg),
        }
    }
    let option = |name: &str| options.get(name).cloned().ok_or(USAGE.to_string());
    let path = |name: &str| std::path::absolute(option(name)?).map_err(|e| e.to_string());
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["measure", run] => measure(&Options {
            run: run.to_string(),
            binary: path("blood")?,
            work: path("work")?,
            checker: path("checker")?,
            seed: u64::from_str_radix(option("seed")?.trim_start_matches("0x"), 16)
                .map_err(|e| format!("--seed: {e}"))?,
            private: path("private")?,
        }),
        ["record"] => record(path("blood")?, path("work")?),
        ["lint"] => lint(path("blood")?, path("work")?),
        ["refute", run] => refute(run, &path("checker")?),
        _ => Err(USAGE.into()),
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
