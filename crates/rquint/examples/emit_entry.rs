use std::{env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [
        bundle,
        source,
        config,
        init,
        step,
        deadlock,
        invariants @ ..,
    ] = args.as_slice()
    else {
        return Err("expected: bundle.json output.tla output.cfg init step check-deadlock|ignore-deadlock [invariant ...]".into());
    };
    let policy = match deadlock.as_str() {
        "check-deadlock" => "TRUE",
        "ignore-deadlock" => "FALSE",
        _ => return Err("select check-deadlock or ignore-deadlock".into()),
    };
    let result = rquint::translate_entry(
        &fs::read_to_string(bundle)?,
        &rquint::Options {
            init: init.clone(),
            step: step.clone(),
            invariants: invariants.to_vec(),
        },
    )?;
    fs::write(source, result.source)?;
    fs::write(
        config,
        format!("{}CHECK_DEADLOCK {policy}\n", result.config),
    )?;
    Ok(())
}
