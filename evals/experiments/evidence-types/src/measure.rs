//! The run of plan 0168: compile each version with each fault, run the
//! fault-validity scenarios, check both versions with `conform`, count the
//! implementation lines, and write `evals/runs/<run-id>/`.
use crate::{bool_version, evidence_version, root, scenarios};
use idealis_check::conform::{Budget, Report, Status};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The faults that change an entry point, each as (ID, bool feature,
/// evidence feature). `F1-direct` is the reference bypass that writes the
/// field; plan 0168 does not count it.
const COMPILE_FAULTS: [(&str, &str, &str); 5] = [
    ("F1", "bool_f1", "evidence_f1"),
    ("F2", "bool_f2", "evidence_f2"),
    ("F4", "bool_f4", "evidence_f4"),
    ("F5", "bool_f5", "evidence_f5"),
    ("F1-direct", "bool_f1_direct", "evidence_f1_direct"),
];

/// The scenario each fault's entry point runs in.
fn scenario_of(fault: &str) -> &'static str {
    match fault {
        "F1" | "F1-direct" => "F1 bulk_read",
        "F2" => "F2 login_pair",
        "F4" => "F4 switch",
        "F5" => "F5 lock_and_leave",
        _ => unreachable!(),
    }
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn cargo(args: &[&str]) -> Command {
    let mut command = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    // `--manifest-path` goes before the arguments: after `--` it would
    // reach the binary.
    command
        .arg(args[0])
        .arg("--manifest-path")
        .arg(crate_dir().join("Cargo.toml"))
        .args(&args[1..])
        .env("CARGO_TARGET_DIR", crate_dir().join("target/measure"));
    command
}

/// The lines of `file` between `// FAULT-BEGIN feature` and `// FAULT-END
/// feature`, counted from 1.
fn fault_region(file: &Path, feature: &str) -> Result<(usize, usize), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut begin = None;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line == format!("// FAULT-BEGIN {feature}") {
            begin = Some(index + 1);
        } else if line == format!("// FAULT-END {feature}") {
            return begin
                .map(|b| (b, index + 1))
                .ok_or(format!("{feature}: FAULT-END before FAULT-BEGIN"));
        }
    }
    Err(format!("{feature}: no fault region in {}", file.display()))
}

fn fault_file(feature: &str) -> PathBuf {
    let version = if feature.starts_with("bool_") {
        "bool_version"
    } else {
        "evidence_version"
    };
    let model = match feature
        .trim_start_matches("bool_")
        .trim_start_matches("evidence_")
    {
        "f2" | "f5" => "sessions",
        _ => "permissions",
    };
    crate_dir().join(format!("src/{version}/{model}.rs"))
}

/// `cargo check` with one fault, or none: whether it compiles, and each
/// error with its code and whether its primary span is in the fault region.
fn compile(feature: Option<&str>) -> Result<Value, String> {
    let mut args = vec!["check", "--locked", "--message-format=json"];
    if let Some(feature) = feature {
        args.extend(["--features", feature]);
    }
    let output = cargo(&args).output().map_err(|e| e.to_string())?;
    let region = match feature {
        Some(feature) => Some((
            fault_file(feature),
            fault_region(&fault_file(feature), feature)?,
        )),
        None => None,
    };
    let mut errors = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if message["reason"] != "compiler-message" || message["message"]["level"] != "error" {
            continue;
        }
        let spans: Vec<&Value> = message["message"]["spans"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|span| span["is_primary"] == true)
            .collect();
        if spans.is_empty() {
            continue; // "aborting due to …" has no span
        }
        for span in spans {
            let file = crate_dir().join(span["file_name"].as_str().unwrap_or_default());
            let line = span["line_start"].as_u64().unwrap_or(0) as usize;
            let in_region = region
                .as_ref()
                .is_some_and(|(path, (b, e))| *path == file && (*b..=*e).contains(&line));
            errors.push(json!({
                "code": message["message"]["code"]["code"],
                "message": message["message"]["message"],
                "file": span["file_name"],
                "line": line,
                "inFaultRegion": in_region,
            }));
        }
    }
    let compiles = output.status.success();
    if !compiles && errors.is_empty() {
        return Err(format!(
            "cargo check failed without an error message: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let detected = !compiles && errors.iter().all(|e| e["inFaultRegion"] == true);
    Ok(json!({
        "feature": feature,
        "compiles": compiles,
        "detected": detected,
        "region": region.map(|(path, (b, e))| json!({
            "file": path.strip_prefix(crate_dir()).unwrap_or(&path).display().to_string(),
            "lines": [b, e],
        })),
        "errors": errors,
    }))
}

/// The scenarios of a build with one fault.
fn scenarios_with(feature: &str) -> Result<Vec<Value>, String> {
    let output = cargo(&[
        "run",
        "--quiet",
        "--locked",
        "--features",
        feature,
        "--",
        "scenarios",
    ])
    .output()
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "scenarios with {feature}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("scenarios with {feature}: {e}"))
}

fn find<'a>(records: &'a [Value], scenario: &str, version: &str) -> Option<&'a Value> {
    records
        .iter()
        .find(|r| r["scenario"] == scenario && r["version"] == version)
}

fn status(report: &Report) -> &'static str {
    match report.status {
        Status::Matched => "matched",
        Status::Bounded => "bounded",
        Status::Mismatch => "mismatch",
        Status::Invalid => "invalid",
        Status::Unknown => "unknown",
        Status::Empty => "empty",
        Status::Error => "error",
    }
}

fn report(report: Report) -> Value {
    json!({
        "status": status(&report),
        "configurations": report.configurations,
        "states": report.states,
        "transitions": report.transitions,
        "calls": report.calls,
        "failurePathLength": report.failure.as_ref().map(|f| f.path.len()),
        "failureReason": report.failure.as_ref().map(|f| f.reason.clone()),
    })
}

/// Both versions under `conform`, normal and with each fault it can reach.
fn conformance() -> Vec<Value> {
    let budget = Budget::default();
    let mut out = Vec::new();
    let mut push = |model: &str, fault: &str, bool_report: Report, evidence_report: Report| {
        out.push(json!({
            "model": model,
            "fault": fault,
            "bool": report(bool_report),
            "evidence": report(evidence_report),
        }))
    };
    use crate::{
        evidence_permissions as ep, evidence_sessions as es, permissions as p, sessions as s,
    };
    use bool_version::{permissions::Permissions as BP, sessions::Sessions as BS};
    use evidence_version::{permissions::Permissions as EP, sessions::Sessions as ES};
    push(
        "permissions",
        "normal",
        p::conformance::<BP<0>>(budget),
        ep::conformance::<EP<0>>(budget),
    );
    push(
        "permissions",
        "F3",
        p::conformance::<BP<4>>(budget),
        ep::conformance::<EP<4>>(budget),
    );
    push(
        "permissions",
        "F6 read without grant",
        p::conformance::<BP<1>>(budget),
        ep::conformance::<EP<1>>(budget),
    );
    push(
        "permissions",
        "F6 close keeps open",
        p::conformance::<BP<2>>(budget),
        ep::conformance::<EP<2>>(budget),
    );
    push(
        "sessions",
        "normal",
        s::conformance::<BS<0>>(budget),
        es::conformance::<ES<0>>(budget),
    );
    push(
        "sessions",
        "F6 login over capacity",
        s::conformance::<BS<3>>(budget),
        es::conformance::<ES<3>>(budget),
    );
    out
}

/// Code lines of an implementation: no blank or comment lines, no `#[cfg`
/// lines, and nothing inside a fault region.
fn code_lines(file: &Path) -> Result<usize, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut in_fault = false;
    let mut count = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("// FAULT-BEGIN") {
            in_fault = true;
        } else if line.starts_with("// FAULT-END") {
            in_fault = false;
        } else if !(in_fault
            || line.is_empty()
            || line.starts_with("//")
            || line.starts_with("#[cfg"))
        {
            count += 1;
        }
    }
    Ok(count)
}

fn cost() -> Result<Value, String> {
    let mut models = Vec::new();
    let (mut bool_total, mut evidence_total, mut operations_total) = (0, 0, 0);
    for (model, operations) in [("permissions", 2usize), ("sessions", 4)] {
        let bool_lines = code_lines(&crate_dir().join(format!("src/bool_version/{model}.rs")))?;
        let evidence_lines =
            code_lines(&crate_dir().join(format!("src/evidence_version/{model}.rs")))?;
        let layer =
            std::fs::read_to_string(crate_dir().join(format!("src/generated/evidence_{model}.rs")))
                .map_err(|e| e.to_string())?
                .lines()
                .count();
        bool_total += bool_lines;
        evidence_total += evidence_lines;
        operations_total += operations;
        models.push(json!({
            "model": model,
            "operations": operations,
            "boolLines": bool_lines,
            "evidenceLines": evidence_lines,
            "addedPerOperation": (evidence_lines as f64 - bool_lines as f64) / operations as f64,
            "generatedLayerLines": layer,
        }));
    }
    Ok(json!({
        "models": models,
        "boolLines": bool_total,
        "evidenceLines": evidence_total,
        "operations": operations_total,
        "addedPerOperation": (evidence_total as f64 - bool_total as f64) / operations_total as f64,
    }))
}

fn git(args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn version_of(program: &str) -> String {
    Command::new(program)
        .arg("-V")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn sources() -> Result<Value, String> {
    let mut files: Vec<PathBuf> = vec![
        crate_dir().join("Cargo.toml"),
        crate_dir().join("Cargo.lock"),
    ];
    let mut stack = vec![crate_dir().join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    for (fixture, _) in crate::MODELS {
        files.push(root().join(fixture));
    }
    files.sort();
    let mut digests = serde_json::Map::new();
    for file in files {
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        let digest: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let name = file
            .canonicalize()
            .ok()
            .and_then(|f| {
                f.strip_prefix(root().canonicalize().ok()?)
                    .ok()
                    .map(Path::to_path_buf)
            })
            .unwrap_or(file);
        digests.insert(name.display().to_string(), Value::String(digest));
    }
    Ok(Value::Object(digests))
}

pub fn measure(run_id: &str) -> Result<(), String> {
    if !scenarios::faults().is_empty() {
        return Err("measure runs from a build without fault features".into());
    }
    let dir = root().join("evals/runs").join(run_id);
    if dir.exists() {
        return Err(format!(
            "{} exists; a run is never overwritten",
            dir.display()
        ));
    }
    crate::fresh()?;
    let manifest = json!({
        "plan": "evals/plans/0168-evidence-types.md",
        "revision": git(&["rev-parse", "HEAD"]),
        "dirtyPaths": git(&["status", "--porcelain"]).lines().map(str::to_string).collect::<Vec<_>>(),
        "rustc": version_of("rustc"),
        "cargo": version_of("cargo"),
        "budget": format!("{:?}", Budget::default()),
        "sources": sources()?,
    });

    eprintln!("compile: normal");
    let normal_compile = compile(None)?;
    if normal_compile["compiles"] != true {
        return Err(format!(
            "the normal build does not compile: {normal_compile}"
        ));
    }
    let normal_scenarios = scenarios::run();
    let mut faults = Vec::new();
    for (id, bool_feature, evidence_feature) in COMPILE_FAULTS {
        let scenario = scenario_of(id);
        let mut versions = serde_json::Map::new();
        for (version, feature) in [("bool", bool_feature), ("evidence", evidence_feature)] {
            eprintln!("compile: {feature}");
            let compiled = compile(Some(feature))?;
            let run = if compiled["compiles"] == true {
                let records = scenarios_with(feature)?;
                let record = find(&records, scenario, version)
                    .cloned()
                    .ok_or("no scenario record")?;
                let normal =
                    find(&normal_scenarios, scenario, version).ok_or("no normal record")?;
                let deviates =
                    record["state"] != normal["state"] || record["result"] != normal["result"];
                let breaks = record["violations"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
                json!({ "record": record, "deviatesFromNormal": deviates, "breaksInvariant": breaks })
            } else {
                Value::Null
            };
            versions.insert(
                version.into(),
                json!({ "compile": compiled, "scenario": run }),
            );
        }
        faults.push(json!({ "fault": id, "scenario": scenario, "versions": versions }));
    }

    eprintln!("conform");
    let conformance = conformance();
    let cost = cost()?;

    // Plan 0168, "判断の基準".
    let normal_same = conformance
        .iter()
        .filter(|c| c["fault"] == "normal")
        .all(|c| c["bool"] == c["evidence"] && c["bool"]["status"] == "matched");
    let counted = ["F1", "F2", "F4", "F5"];
    let detected: Vec<&str> = faults
        .iter()
        .filter(|f| counted.contains(&f["fault"].as_str().unwrap_or("")))
        .filter(|f| f["versions"]["evidence"]["compile"]["detected"] == true)
        .map(|f| f["fault"].as_str().unwrap_or(""))
        .collect();
    let valid: Vec<&str> = faults
        .iter()
        .filter(|f| f["versions"]["bool"]["scenario"]["deviatesFromNormal"] == true)
        .map(|f| f["fault"].as_str().unwrap_or(""))
        .collect();
    let detected_valid: Vec<&str> = detected
        .iter()
        .copied()
        .filter(|f| valid.contains(f))
        .collect();
    let conform_keeps = conformance
        .iter()
        .filter(|c| c["fault"] != "normal")
        .all(|c| c["evidence"]["status"] == "mismatch" && c["bool"]["status"] == "mismatch");
    let cheap = cost["addedPerOperation"]
        .as_f64()
        .is_some_and(|x| x <= 10.0);
    let decide = |b: bool| {
        if normal_same && b && conform_keeps && cheap {
            "adopt"
        } else if normal_same && conform_keeps {
            "hold"
        } else {
            "reject"
        }
    };
    let result = json!({
        "faults": faults,
        "normalScenarios": normal_scenarios,
        "conformance": conformance,
        "cost": cost,
        "criteria": {
            "a_normalReportsSame": normal_same,
            "b_detectedAtCompileTime": detected,
            "b_atLeastTwo": detected.len() >= 2,
            "c_conformStillDetects": conform_keeps,
            "d_addedPerOperationAtMost10": cheap,
            "decision": decide(detected.len() >= 2),
            "addedAfterPlan": {
                "note": "Not in plan 0168: count only faults whose bool version leaves a state or result other than the normal version's.",
                "validFaults": valid,
                "detectedValid": detected_valid,
                "decision": decide(detected_valid.len() >= 2),
            },
        },
    });

    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, value) in [("manifest.json", &manifest), ("result.json", &result)] {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())? + "\n";
        std::fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&result["criteria"]).unwrap_or_default()
    );
    Ok(())
}
