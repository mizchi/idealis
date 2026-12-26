use rprob::SafetyAnalysis;
use std::process::ExitCode;

/// The analysis, with the answer to each question it leaves to
/// `rprob::always_reachable`.
fn check() -> Result<(SafetyAnalysis, Vec<String>), String> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let mut limits = idealis_syntax::Limits::default();
    while let Some(at) = args.iter().position(|arg| arg == "--limit") {
        let set = args.get(at + 1).ok_or("--limit needs NAME=NUMBER")?;
        limits.read(set)?;
        args.drain(at..at + 2);
    }
    let (safety, args) = match args.split_first() {
        Some((flag, rest)) if flag == "--safety" => (true, rest),
        _ => (false, args.as_slice()),
    };
    let (path, budget) = match args {
        [path] => (path, 1_000_000),
        [path, flag, value] if flag == "--max-states" => {
            let budget = value.parse().map_err(|_| "invalid --max-states")?;
            (path, budget)
        }
        _ => {
            return Err(
                "usage: rprob [--safety] <model> [--max-states N] [--limit NAME=NUMBER]".into(),
            );
        }
    };
    let source = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let model =
        idealis_syntax::parse_within(&source, &limits).map_err(|error| error.to_string())?;
    if !safety && !model.temporal.is_empty() {
        return Err(
            "unsupported: temporal obligations are outside the finite atom fragment".into(),
        );
    }
    let analysis =
        rprob::analyze_safety(&model, budget).map_err(|error| format!("unsupported: {error}"))?;
    let always_reachable = (analysis.omitted_always_reachable.iter())
        .map(|name| match rprob::always_reachable(&model, name, budget) {
            Ok(report) => format!("{name}: {:?}", report.verdicts[0].outcome),
            Err(error) => format!("{name}: unsupported ({error})"),
        })
        .collect();
    Ok((analysis, always_reachable))
}

fn main() -> ExitCode {
    match check() {
        Ok((
            SafetyAnalysis {
                report,
                omitted_temporal,
                ..
            },
            always_reachable,
        )) => {
            println!(
                "Scope: {:?}\nDeclarations: {:?}",
                report.scope, report.declarations
            );
            for verdict in report.verdicts {
                println!("{}: {:?}", verdict.check, verdict.outcome);
            }
            for name in omitted_temporal {
                println!("{name}: unsupported (temporal)");
            }
            for answer in always_reachable {
                println!("{answer}");
            }
            for (action, enabled) in report.enabled {
                println!("action {action}: {enabled:?}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
