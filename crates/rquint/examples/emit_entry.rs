use std::{env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (folds, args) = match args.as_slice() {
        [mode, rest @ ..] if mode == "--apalache-folds" => (rquint::FoldOperators::Apalache, rest),
        rest => (rquint::FoldOperators::Standard, rest),
    };
    let [
        bundle,
        source,
        config,
        init,
        step,
        deadlock,
        invariants @ ..,
    ] = args
    else {
        return Err("expected: [--apalache-folds] bundle.json output.tla output.cfg init step check-deadlock|ignore-deadlock [invariant ...]".into());
    };
    let policy = match deadlock.as_str() {
        "check-deadlock" => "TRUE",
        "ignore-deadlock" => "FALSE",
        _ => return Err("select check-deadlock or ignore-deadlock".into()),
    };
    let result = rquint::translate_entry_with_folds(
        &fs::read_to_string(bundle)?,
        &rquint::Options {
            init: init.clone(),
            step: step.clone(),
            invariants: invariants.to_vec(),
        },
        folds,
    )?;
    fs::write(source, result.source)?;
    fs::write(
        config,
        format!("{}CHECK_DEADLOCK {policy}\n", result.config),
    )?;
    Ok(())
}
