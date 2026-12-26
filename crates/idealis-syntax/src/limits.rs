//! How large a model may be, and how much of it the checkers write out.

/// A size that a caller may set (`--limit fold=64`). What the representation
/// of a state fixes, such as the 64 bits of a word, is not one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Sequence,
    Entity,
    Integers,
    Fold,
    Nodes,
    Values,
    Pairs,
    Tests,
    Unroll,
    Lowering,
    Instances,
}

/// What a limit is called and what it may be.
pub struct Allowed {
    pub limit: Limit,
    pub name: &'static str,
    pub default: usize,
    /// The largest value that a caller may set.
    pub most: usize,
    pub about: &'static str,
}

const fn allowed(
    limit: Limit,
    name: &'static str,
    default: usize,
    most: usize,
    about: &'static str,
) -> Allowed {
    Allowed {
        limit,
        name,
        default,
        most,
        about,
    }
}

/// Every limit, in the order of `Limit`.
pub const LIMITS: [Allowed; 11] = [
    allowed(
        Limit::Sequence,
        "sequence",
        32,
        256,
        "the `max` of a sequence",
    ),
    allowed(
        Limit::Entity,
        "entity",
        7,
        64,
        "the atoms of an entity in a scope",
    ),
    // The reference evaluator and the explicit checker materialise the whole
    // range where a quantifier or a parameter ranges over it (plan 0165). A
    // checker with a smaller universe reports the model as unsupported.
    allowed(
        Limit::Integers,
        "integers",
        1 << 16,
        1 << 24,
        "the integers of `scope Int` or of a range",
    ),
    // The checkers unroll a fold into one nested evaluation per element.
    allowed(
        Limit::Fold,
        "fold",
        32,
        256,
        "the elements that one fold visits (#386)",
    ),
    allowed(
        Limit::Nodes,
        "nodes",
        1 << 12,
        1 << 20,
        "the nodes of one declaration as written; 16 times as many once derives and lets are expanded",
    ),
    allowed(
        Limit::Values,
        "values",
        1 << 14,
        1 << 26,
        "the nodes of all values of a type that a checker lists",
    ),
    allowed(
        Limit::Pairs,
        "pairs",
        20,
        24,
        "the members of a set or a relation with no fixed first value; every subset is tried",
    ),
    allowed(
        Limit::Tests,
        "tests",
        1 << 24,
        // Fits the 32-bit sizes of WebAssembly.
        4_000_000_000,
        "the conditions that one evaluation of a formula tests",
    ),
    allowed(
        Limit::Unroll,
        "unroll",
        250_000,
        100_000_000,
        "the nodes of an expression whose folds and relations are written out",
    ),
    allowed(
        Limit::Lowering,
        "lowering",
        1_000_000,
        1_000_000_000,
        "the nodes that rprob makes of a model",
    ),
    allowed(
        Limit::Instances,
        "instances",
        1 << 12,
        1 << 24,
        "the choices of arguments that a coverage report tells apart",
    ),
];

/// The value of each limit for one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits([usize; LIMITS.len()]);

impl Default for Limits {
    fn default() -> Self {
        Self(LIMITS.map(|allowed| allowed.default))
    }
}

impl Limits {
    pub fn get(&self, limit: Limit) -> usize {
        self.0[limit as usize]
    }

    pub fn set(&mut self, limit: Limit, value: usize) -> Result<(), String> {
        let Allowed { name, most, .. } = LIMITS[limit as usize];
        if !(1..=most).contains(&value) {
            return Err(format!("--limit {name}={value}: outside 1..={most}"));
        }
        self.0[limit as usize] = value;
        Ok(())
    }

    /// Reads `fold=64` or `fold=64,sequence=64`.
    pub fn read(&mut self, text: &str) -> Result<(), String> {
        for part in text.split(',') {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| format!("--limit {part}: write NAME=NUMBER"))?;
            let allowed = LIMITS.iter().find(|allowed| allowed.name == name);
            let allowed = allowed.ok_or_else(|| {
                let names: Vec<&str> = LIMITS.iter().map(|allowed| allowed.name).collect();
                format!("--limit {name}: no such limit; one of {}", names.join(", "))
            })?;
            let value = value
                .replace('_', "")
                .parse()
                .map_err(|_| format!("--limit {part}: {value} is not a number"))?;
            self.set(allowed.limit, value)?;
        }
        Ok(())
    }

    /// Those that differ from the default, as `read` takes them.
    pub fn changed(&self) -> String {
        let changed = (LIMITS.iter())
            .filter(|allowed| self.get(allowed.limit) != allowed.default)
            .map(|allowed| format!("{}={}", allowed.name, self.get(allowed.limit)));
        changed.collect::<Vec<_>>().join(",")
    }

    /// The end of a refusal: how to allow `needed`.
    pub fn allowing(limit: Limit, needed: u128) -> String {
        let Allowed { name, most, .. } = LIMITS[limit as usize];
        if needed > most as u128 {
            format!("; --limit {name} goes up to {most}")
        } else {
            format!("; --limit {name}={needed} allows it")
        }
    }

    /// The end of a refusal where counting stopped at the limit.
    pub fn allowing_more(&self, limit: Limit) -> String {
        Self::more_than(limit, self.get(limit))
    }

    /// `allowing_more` where the limit is `now`.
    pub fn more_than(limit: Limit, now: usize) -> String {
        let Allowed { name, most, .. } = LIMITS[limit as usize];
        if now >= most {
            format!("; --limit {name} goes up to {most}")
        } else {
            let more = now.saturating_mul(4).min(most);
            format!("; a larger --limit {name}, such as {name}={more}, may allow it")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_the_order_of_the_limits() {
        for (index, allowed) in LIMITS.iter().enumerate() {
            assert_eq!(allowed.limit as usize, index, "{}", allowed.name);
            assert!(allowed.default <= allowed.most, "{}", allowed.name);
        }
    }

    #[test]
    fn limits_are_read_by_name() {
        let mut limits = Limits::default();
        limits.read("fold=64,lowering=2_000_000").unwrap();
        assert_eq!(limits.get(Limit::Fold), 64);
        assert_eq!(limits.get(Limit::Lowering), 2_000_000);
        assert_eq!(limits.get(Limit::Sequence), 32);
        assert_eq!(limits.changed(), "fold=64,lowering=2000000");
        for (text, reason) in [
            ("fold", "write NAME=NUMBER"),
            ("fold=many", "many is not a number"),
            ("fold=0", "outside 1..=256"),
            ("fold=257", "outside 1..=256"),
            ("bits=128", "no such limit; one of sequence, entity,"),
        ] {
            let error = limits.read(text).unwrap_err();
            assert!(error.contains(reason), "{text}: {error}");
        }
    }

    #[test]
    fn a_refusal_names_what_would_allow_it() {
        assert_eq!(
            Limits::allowing(Limit::Sequence, 40),
            "; --limit sequence=40 allows it"
        );
        assert_eq!(
            Limits::allowing(Limit::Sequence, 400),
            "; --limit sequence goes up to 256"
        );
    }
}
