//! Parser requests with the replies of `rtla`: the tracked sources, and damaged copies.
use crate::Failure;
use crate::random::Random;
use serde_json::json;
use std::path::Path;
use std::process::Command;

pub struct Case {
    pub path: String,
    pub request: String,
    pub reply: String,
}

struct Source {
    path: String,
    text: String,
}

fn tracked(root: &Path) -> Result<Vec<Source>, Failure> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z", "*.tla", "*.cfg"])
        .output()?;
    if !output.status.success() {
        return Err("git ls-files failed".into());
    }
    String::from_utf8(output.stdout)?
        .split_terminator('\0')
        .map(|path| {
            Ok(Source {
                path: path.to_owned(),
                text: std::fs::read_to_string(root.join(path))?,
            })
        })
        .collect()
}

fn case(path: String, text: &str) -> Case {
    let kind = if path.contains(".cfg") {
        "config"
    } else {
        "module"
    };
    let request = json!({"kind": kind, "source": text}).to_string();
    let reply = String::from_utf8(rtla::dispatch(request.as_bytes())).expect("UTF-8 reply");
    Case {
        path,
        request,
        reply,
    }
}

pub fn sources(root: &Path) -> Result<Vec<Case>, Failure> {
    Ok(tracked(root)?
        .into_iter()
        .map(|source| case(source.path, &source.text))
        .collect())
}

/// Copies with one character removed, or swapped with the next.
pub fn damaged(root: &Path, seed: u64) -> Result<Vec<Case>, Failure> {
    let sources = tracked(root)?;
    let mut random = Random::new(seed);
    let mut cases = Vec::new();
    while cases.len() < 2_000 {
        let source = random.pick(&sources);
        let mut characters: Vec<char> = source.text.chars().collect();
        if characters.len() < 2 {
            continue;
        }
        let at = random.below(characters.len() - 1);
        let change = if random.one_in(2) {
            characters.remove(at);
            "without"
        } else {
            characters.swap(at, at + 1);
            "swapped"
        };
        let text: String = characters.into_iter().collect();
        cases.push(case(format!("{} {change} {at}", source.path), &text));
    }
    Ok(cases)
}
