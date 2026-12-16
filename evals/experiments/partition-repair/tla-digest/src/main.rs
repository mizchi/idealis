//! Prints `MODEL<TAB>QUESTION<TAB>digest` of the TLA+ lowering of every question
//! (`skip` when the model does not parse). Two builds of this crate on two
//! commits show which questions' lowering changed. With the same rtlc, an
//! unchanged lowering gets the same explicit answer and work.
//!
//! usage: tla-digest MODEL...
use std::hash::{Hash, Hasher};
fn main() {
    for path in std::env::args().skip(1) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(model) = idealis_model::parse(&source) else {
            println!("{path}\tskip");
            continue;
        };
        let mut names: Vec<String> = model.checks.iter().map(|c| c.name.clone()).collect();
        names.extend(model.transitions.iter().map(|c| c.name.clone()));
        names.extend(model.temporal.iter().map(|c| c.name.clone()));
        names.push(idealis_model::DECLARATIONS.to_owned());
        for name in names {
            let digest = match idealis_model::to_tla(&model, &name) {
                Ok(lowered) => {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    lowered.hash(&mut h);
                    format!("{:016x}", h.finish())
                }
                Err(_) => "error".into(),
            };
            println!("{path}\t{name}\t{digest}");
        }
    }
}
