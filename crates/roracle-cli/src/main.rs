use roracle::{Error, Recorded, RegressionConfig, Status, Timings, compare_performance};
use roracle_cli::process::{RunReport, Suite, replay, run};
use roracle_cli::render::{Document, Format, render};
use roracle_cli::report::{document, load, regressions};
use std::process::ExitCode;

const USAGE: &str = "usage:
  roracle-cli run SUITE.json [--output FILE]
  roracle-cli replay SUITE.json SAVED.json [--output FILE]
  roracle-cli report SAVED.json [--before OLD.json] [--format html|markdown|github] [--output FILE]
  roracle-cli compare OLD.json NEW.json [--format json|html|markdown|github] [--relative 0.1]
      [--absolute-ns 0] [--max-spread 0.1] [--min-samples 10] [--output FILE]

exit status: 0 passed, 1 regressed, 2 failed, 3 undecided, 64 bad usage or input";

struct Arguments {
    files: Vec<String>,
    options: Vec<(String, String)>,
}

impl Arguments {
    fn parse(all: impl Iterator<Item = String>, known: &[&str]) -> Result<Self, Error> {
        let mut parsed = Self {
            files: vec![],
            options: vec![],
        };
        let mut all = all.peekable();
        while let Some(argument) = all.next() {
            if let Some(name) = argument.strip_prefix("--") {
                if !known.contains(&name) || parsed.option(name).is_some() {
                    return Err(Error(format!("unexpected option --{name}")));
                }
                let value = all
                    .next()
                    .ok_or_else(|| Error(format!("--{name} needs a value")))?;
                parsed.options.push((name.into(), value));
            } else {
                parsed.files.push(argument);
            }
        }
        Ok(parsed)
    }

    fn option(&self, name: &str) -> Option<&str> {
        let found = self.options.iter().find(|(option, _)| option == name);
        found.map(|(_, value)| value.as_str())
    }

    fn number<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T, Error> {
        self.option(name).map_or(Ok(default), |value| {
            value
                .parse()
                .map_err(|_| Error(format!("--{name}: invalid number {value:?}")))
        })
    }

    fn emit(&self, text: &str) -> Result<(), Error> {
        match self.option("output") {
            Some(path) => {
                std::fs::write(path, text).map_err(|error| Error(format!("{path}: {error}")))
            }
            None => {
                print!("{text}");
                Ok(())
            }
        }
    }
}

fn read(path: &str) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|error| Error(format!("{path}: {error}")))
}

fn parse<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, Error> {
    serde_json::from_str(&read(path)?).map_err(|error| Error(format!("{path}: {error}")))
}

fn format(name: &str) -> Result<Format, Error> {
    match name {
        "html" => Ok(Format::Html),
        "markdown" => Ok(Format::Markdown),
        "github" => Ok(Format::Github),
        _ => Err(Error(format!("unknown format {name:?}"))),
    }
}

fn pretty(value: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(value).expect("serializable report") + "\n"
}

fn judged(status: Status) -> u8 {
    match status {
        Status::Matched => 0,
        Status::Unknown => 3,
        Status::Mismatch | Status::Invalid | Status::Error => 2,
    }
}

fn timings(path: &str) -> Result<Recorded<Timings>, Error> {
    let saved = load(&read(path)?).map_err(|error| Error(format!("{path}: {error}")))?;
    let Some(timings) = saved.report.timings() else {
        return Err(Error(format!("{path}: not a benchmark report")));
    };
    Ok(Recorded::new(saved.provenance, timings))
}

fn finish_run(arguments: &Arguments, report: &RunReport) -> Result<u8, Error> {
    for process in &report.processes {
        for fault in &process.faults {
            eprintln!("{}: {:?}: {}", process.id, fault.kind, fault.message);
        }
    }
    for failure in report.check.failures().take(5) {
        eprintln!("{}", failure.describe());
    }
    arguments.emit(&pretty(report))?;
    Ok(judged(report.status))
}

fn execute(mut all: impl Iterator<Item = String>) -> Result<u8, Error> {
    let command = all.next().unwrap_or_default();
    let known: &[&str] = match &*command {
        "run" | "replay" => &["output"],
        "report" => &["output", "before", "format"],
        "compare" => &[
            "output",
            "format",
            "relative",
            "absolute-ns",
            "max-spread",
            "min-samples",
        ],
        _ => return Err(Error("unknown command".into())),
    };
    let arguments = Arguments::parse(all, known)?;
    match (&*command, &arguments.files[..]) {
        ("run", [suite]) => finish_run(&arguments, &run(&parse::<Suite>(suite)?)?),
        ("replay", [suite, saved]) => finish_run(
            &arguments,
            &replay(&parse::<Suite>(suite)?, &parse(saved)?)?,
        ),
        ("report", [path]) => {
            let saved = load(&read(path)?).map_err(|error| Error(format!("{path}: {error}")))?;
            let regression = match arguments.option("before") {
                Some(before) => Some(compare_performance(
                    &[timings(before)?],
                    &[timings(path)?],
                    &RegressionConfig::default(),
                )?),
                None => None,
            };
            let format = format(arguments.option("format").unwrap_or("markdown"))?;
            arguments.emit(&render(&document(&saved, regression.as_ref()), format))?;
            let performance = regression.map_or(0, |report| report.status.exit_code());
            Ok(match judged(saved.report.status()) {
                0 => performance,
                failed => failed,
            })
        }
        ("compare", [before, after]) => {
            let default = RegressionConfig::default();
            let config = RegressionConfig {
                relative: arguments.number("relative", default.relative)?,
                absolute_ns: arguments.number("absolute-ns", default.absolute_ns)?,
                max_spread: arguments.number("max-spread", default.max_spread)?,
                min_samples: arguments.number("min-samples", default.min_samples)?,
            };
            let report = compare_performance(&[timings(before)?], &[timings(after)?], &config)?;
            let text = match arguments.option("format").unwrap_or("json") {
                "json" => pretty(&report),
                name => {
                    let mut blocks = vec![];
                    regressions(&report, &mut blocks);
                    let title = "Benchmark comparison".into();
                    render(&Document { title, blocks }, format(name)?)
                }
            };
            arguments.emit(&text)?;
            Ok(report.status.exit_code())
        }
        _ => Err(Error("wrong number of files".into())),
    }
}

fn main() -> ExitCode {
    match execute(std::env::args().skip(1)) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("roracle-cli: {error}\n\n{USAGE}");
            ExitCode::from(64)
        }
    }
}
