//! Plan 0168: generated evidence types that let an operation apply only
//! after the implementation's own policy check, compared with today's
//! bindings on two models. See README.md.

pub mod generate;
pub mod measure;
pub mod scenarios;

#[rustfmt::skip]
#[path = "generated/permissions.rs"]
pub mod permissions;
#[rustfmt::skip]
#[path = "generated/sessions.rs"]
pub mod sessions;
#[rustfmt::skip]
#[path = "generated/evidence_permissions.rs"]
pub mod evidence_permissions;
#[rustfmt::skip]
#[path = "generated/evidence_sessions.rs"]
pub mod evidence_sessions;

/// The implementations against today's bindings, with extra entry points
/// that `conform` does not call.
pub mod bool_version {
    pub mod permissions;
    pub mod sessions;
}

/// The same implementations against the evidence layer.
pub mod evidence_version {
    pub mod permissions;
    pub mod sessions;
}

/// The models, as (fixture, module name).
pub const MODELS: [(&str, &str); 2] = [
    ("fixtures/rmodel/permissions.ideal", "permissions"),
    ("fixtures/rmodel/sessions.ideal", "sessions"),
];

/// The repository root.
pub fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The generated files, as (path under this crate, text).
pub fn generated() -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for (fixture, name) in MODELS {
        let source = std::fs::read_to_string(root().join(fixture)).map_err(|e| e.to_string())?;
        files.push((
            format!("src/generated/{name}.rs"),
            generate::bindings(&source)?,
        ));
        files.push((
            format!("src/generated/evidence_{name}.rs"),
            generate::evidence(&source, name)?,
        ));
    }
    Ok(files)
}

/// Fails when a generated file differs from what the generator writes now.
pub fn fresh() -> Result<(), String> {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (path, text) in generated()? {
        let on_disk =
            std::fs::read_to_string(here.join(&path)).map_err(|e| format!("{path}: {e}"))?;
        if on_disk != text {
            return Err(format!("{path} is stale: run `cargo run -- generate`"));
        }
    }
    Ok(())
}

/// The command line: `generate`, `fresh`, `scenarios`, `measure <run-id>`.
pub fn run(args: &[String]) -> Result<(), String> {
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("generate"), None) => {
            let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            for (path, text) in generated()? {
                std::fs::write(here.join(&path), text).map_err(|e| format!("{path}: {e}"))?;
            }
            Ok(())
        }
        (Some("fresh"), None) => fresh(),
        (Some("scenarios"), None) => {
            let records = scenarios::run();
            println!(
                "{}",
                serde_json::to_string(&records).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        (Some("measure"), Some(run_id)) => measure::measure(run_id),
        _ => Err("usage: generate | fresh | scenarios | measure <run-id>".into()),
    }
}
