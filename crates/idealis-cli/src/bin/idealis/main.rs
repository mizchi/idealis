mod drive;
mod modules;
mod mutate;
mod tla;
mod tlc;

use std::process::ExitCode;

type Failure = (u8, String);
type Result<T> = std::result::Result<T, Failure>;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("tlc") => tlc::run(args),
        Some("tla") => tla::run(args),
        Some("drive") => drive::run(args),
        Some("mutate") => mutate::dispatch(args),
        _ => Err((
            1,
            "Usage: idealis tlc [options] spec | idealis tla [-s] [-l] [-stat] spec... | idealis drive --model model.json [--edge-cover|--property|--replay case.json|--concurrent] -- command... | idealis mutate list|show|run model.json ...".into(),
        )),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err((code, message)) => {
            eprintln!("{message}");
            ExitCode::from(code)
        }
    }
}
