//! Faults put into the Blood sources one at a time, to see whether the comparisons find them.
use crate::Failure;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Fault {
    pub name: &'static str,
    /// The program that it is in: `smt`, `tla` or `tlc`.
    pub program: &'static str,
    file: &'static str,
    /// What is replaced with what. Every text is in the file once.
    changes: &'static [(&'static str, &'static str)],
}

pub const FAULTS: [Fault; 8] = [
    Fault {
        name: "the complement of a difference constraint without its - 1",
        program: "smt",
        file: "smt/formula.blood",
        changes: &[(
            "Edge { from: e.to, to: e.from, bound: e.bound.complement() }",
            "Edge { from: e.to, to: e.from, bound: e.bound.neg() }",
        )],
    },
    Fault {
        name: "the last conflicting clause as the reason instead of the first",
        program: "smt",
        file: "smt/cdcl.blood",
        changes: &[(
            "            if conflict != NONE {
                watching[kept] = index
                kept += 1
                continue
            }
",
            "",
        )],
    },
    Fault {
        name: "constants stay bound after a pop",
        program: "smt",
        file: "smt/session.blood",
        changes: &[("    s.constants.truncate(frame.constants)\n", "")],
    },
    Fault {
        name: "a list goes on at bullets further left",
        program: "tla",
        file: "tla/expression.blood",
        changes: &[(
            "&& p.raw().location.column == location.column {",
            "&& p.raw().location.column <= location.column {",
        )],
    },
    Fault {
        name: "=> binds like \\/",
        program: "tla",
        file: "tla/parser.blood",
        changes: &[("\"=>\" => (1, 1, false),", "\"=>\" => (3, 3, false),")],
    },
    Fault {
        name: "UNCHANGED is ignored",
        program: "tlc",
        file: "tlc/actions.blood",
        changes: &[(
            ".Unchanged(inner) => m.unchanged(p, inner, at.env, rest)?,",
            ".Unchanged(_) => m.proceed(p, rest)?,",
        )],
    },
    Fault {
        name: "integers wrap around",
        program: "tlc",
        file: "tlc/eval.blood",
        changes: &[(
            "    if n < -2147483648 || n > 2147483647 { fail overflow() }
    Value.integer(n.to_i32())",
            "    Value.integer(n.to_i32())",
        )],
    },
    Fault {
        name: "states are told apart without their last variable",
        program: "tlc",
        file: "tlc/check.blood",
        changes: &[
            (
                "    for v in state { hash = mix(hash, v.bits) }",
                "    for i in 0..state.len() - 1 { hash = mix(hash, state[i].bits) }",
            ),
            (
                "let same = for i in 0..state.len() {",
                "let same = for i in 0..state.len() - 1 {",
            ),
        ],
    },
];

fn copy(from: &Path, to: &Path) -> Result<(), Failure> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if entry.file_type()?.is_dir() {
            if name != ".blood" && name != "bin" {
                copy(&entry.path(), &to.join(&name))?;
            }
        } else {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// A copy of the Blood sources, removed at the end.
struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Builds the program with the fault and hands it to `compare`, which returns how many answers
/// differ in each set.
pub fn plant(
    root: &Path,
    fault: &Fault,
    compare: impl Fn(&Path) -> Result<Value, Failure>,
) -> Result<Value, Failure> {
    let number = FAULTS.iter().position(|other| other.name == fault.name);
    let name = format!("blood-port-fault-{}-{number:?}", std::process::id());
    let place = Copy(std::env::temp_dir().join(name));
    copy(&root.join("blood"), &place.0)?;
    let file = place.0.join(fault.file);
    let mut text = std::fs::read_to_string(&file)?;
    for (old, new) in fault.changes {
        if text.matches(old).count() != 1 {
            return Err(format!("{}: not once in {}: {old}", fault.name, fault.file).into());
        }
        text = text.replace(old, new);
    }
    std::fs::write(&file, text)?;
    let blood = |arguments: &[&str]| {
        Command::new("blood")
            .current_dir(&place.0)
            .args(arguments)
            .output()
    };
    std::fs::create_dir_all(place.0.join("bin"))?;
    let entry = format!("{}.main", fault.program);
    let output = format!("bin/{}", fault.program);
    let built = blood(&["build", &entry, "-o", &output])?;
    if !built.status.success() {
        let log = String::from_utf8_lossy(&built.stdout).into_owned();
        return Err(format!("{} does not build: {log}", fault.name).into());
    }
    let differences = compare(&place.0.join(output))
        // A program that ends early is a difference too.
        .unwrap_or_else(|error| json!({"stopped": error.to_string()}));
    let tests = blood(&["test"])?;
    Ok(json!({
        "fault": fault.name,
        "program": fault.program,
        "differences": differences,
        "foundByUnitTests": !tests.status.success(),
    }))
}
