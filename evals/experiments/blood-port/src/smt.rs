//! SMT requests with the replies of `rusmt`: saved inputs, and random ones.
use crate::random::Random;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

pub struct Case {
    pub set: &'static str,
    pub request: String,
    pub reply: String,
}

/// The Rust version, with `solve-cdcl` added in the shape of its other replies.
#[derive(Default)]
pub struct Oracle(rusmt::Engine);

impl Oracle {
    pub fn reply(&mut self, line: &str) -> Value {
        let command: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        let request = &command["request"];
        if request["kind"] != "solve-cdcl" {
            return self.0.dispatch(line.as_bytes());
        }
        let limits = rusmt::Limits {
            linear: request["linear"].as_bool().unwrap_or(false),
            ..rusmt::Limits::default()
        };
        let source = request["source"].as_str().expect("source");
        let work = request["maxWork"].as_u64().expect("maxWork") as u32;
        match rusmt::Problem::parse_with_limits(source, &limits) {
            Ok(problem) => json!({"kind": "solution", "result": problem.solve_cdcl(work)}),
            Err(error) => json!({"kind": "error", "code": error.code, "message": error.message}),
        }
    }
    fn case(&mut self, set: &'static str, request: Value) -> Case {
        let request = json!({"version": 1, "request": request}).to_string();
        let reply = self.reply(&request).to_string();
        Case {
            set,
            request,
            reply,
        }
    }
}

/// Every `source` below `value`.
fn sources(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    Value::String(text) if key == "source" => {
                        found.insert(text.clone());
                    }
                    _ => sources(value, found),
                }
            }
        }
        Value::Array(values) => values.iter().for_each(|value| sources(value, found)),
        _ => {}
    }
}

/// The saved inputs of plans 0041, 0042 and 0077 and the benchmark fixtures,
/// each as a script and as a single check, by both searches.
pub fn saved(root: &Path) -> std::io::Result<Vec<Case>> {
    let mut found = BTreeSet::new();
    let runs = [
        "0041-smt-script-confirmation/inputs.jsonl",
        "0041-smt-script-development/inputs.jsonl",
        "0042-smt-correctness-confirmation/inputs.jsonl",
        "0042-smt-correctness-development/inputs.jsonl",
        "0077-smt-correctness-confirmation/inputs.json",
        "0077-smt-correctness-development/inputs.json",
    ];
    for run in runs {
        let text = std::fs::read_to_string(root.join("evals/runs").join(run))?;
        for value in serde_json::Deserializer::from_str(&text).into_iter::<Value>() {
            sources(&value?, &mut found);
        }
    }
    let mut fixtures: Vec<_> = std::fs::read_dir(root.join("crates/rusmt/benches/fixtures"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<_>>()?;
    fixtures.sort();
    for path in fixtures {
        found.insert(std::fs::read_to_string(path)?);
    }
    let mut oracle = Oracle::default();
    Ok(found
        .iter()
        .flat_map(|source| {
            [
                json!({"kind": "run-script", "source": source, "maxWork": 1_000_000}),
                json!({"kind": "solve", "source": source, "maxWork": 1_000_000}),
                json!({"kind": "solve-cdcl", "source": source, "maxWork": 1_000_000}),
            ]
        })
        .map(|request| oracle.case("saved", request))
        .collect())
}

/// Random terms. Most stay inside the supported subset; a few leave it, so that
/// the errors are compared too.
struct Terms<'r> {
    random: &'r mut Random,
    integers: Vec<String>,
    booleans: Vec<String>,
    /// Sums with several factors, for the linear constraints.
    linear: bool,
}

impl Terms<'_> {
    fn constant(&mut self) -> String {
        let value = match self.random.below(40) {
            0 => "123456789012345678901234567890".to_owned(),
            1 => "9223372036854775807".to_owned(),
            2 => "007".to_owned(),
            _ => self.random.below(12).to_string(),
        };
        if self.random.one_in(3) {
            format!("(- {value})")
        } else {
            value
        }
    }
    fn variable(&mut self) -> String {
        if self.random.one_in(150) {
            return "missing".to_owned();
        }
        self.random.pick(&self.integers).clone()
    }
    fn integer(&mut self, depth: usize) -> String {
        if depth == 0 || self.random.one_in(3) {
            return if self.random.one_in(4) {
                self.constant()
            } else {
                self.variable()
            };
        }
        match self.random.below(if self.linear { 9 } else { 6 }) {
            0 | 1 => format!("(+ {} {})", self.variable(), self.constant()),
            2 => format!("(- {} {})", self.variable(), self.constant()),
            3 => format!(
                "(ite {} {} {})",
                self.boolean(depth - 1),
                self.integer(depth - 1),
                self.integer(depth - 1)
            ),
            4 => {
                let name = *self.random.pick(&["t", "u"]);
                let value = self.integer(depth - 1);
                self.integers.push(name.to_owned());
                let body = self.integer(depth - 1);
                self.integers.pop();
                format!("(let (({name} {value})) {body})")
            }
            5 => format!(
                "(- {} (- {} {}))",
                self.variable(),
                self.variable(),
                self.variable()
            ),
            6 => format!("(* {} {})", self.constant(), self.integer(depth - 1)),
            7 => format!("(* {} {})", self.integer(depth - 1), self.constant()),
            _ => format!(
                "(+ {} {} {})",
                self.integer(depth - 1),
                self.integer(depth - 1),
                self.integer(depth - 1)
            ),
        }
    }
    fn comparison(&mut self, depth: usize) -> String {
        let operator = *self
            .random
            .pick(&["<", "<=", ">", ">=", "=", "=", "distinct"]);
        if !self.linear && !self.random.one_in(8) {
            // Difference logic: at most one variable on each side.
            let mut side = |other: bool| match self.random.below(6) {
                0 => self.constant(),
                1 | 2 => format!("(+ {} {})", self.variable(), self.constant()),
                3 if depth > 0 && other => format!(
                    "(ite {} {} {})",
                    self.boolean(depth - 1),
                    self.variable(),
                    self.constant()
                ),
                _ => self.variable(),
            };
            let (left, right) = (side(true), side(false));
            return format!("({operator} {left} {right})");
        }
        let count = if self.random.one_in(5) { 3 } else { 2 };
        let sides: Vec<_> = (0..count).map(|_| self.integer(depth.min(2))).collect();
        format!("({operator} {})", sides.join(" "))
    }
    fn boolean(&mut self, depth: usize) -> String {
        if depth == 0 || self.random.one_in(4) {
            return match self.random.below(14) {
                0 => "true".to_owned(),
                1 => "false".to_owned(),
                2..=6 => self.random.pick(&self.booleans).clone(),
                _ => self.comparison(depth),
            };
        }
        let count = 1 + self.random.below(4);
        match self.random.below(24) {
            0..=4 => self.gate("and", count, depth),
            5..=9 => self.gate("or", count, depth),
            10..=12 => self.gate("not", 1, depth),
            13 | 14 => self.gate("=>", count + 1, depth),
            15 | 16 => self.gate("xor", count + 1, depth),
            17 | 18 => self.gate("=", 2, depth),
            19 => self.gate("distinct", count.clamp(2, 3), depth),
            20 | 21 => self.gate("ite", 3, depth),
            22 => {
                let name = *self.random.pick(&["p", "q"]);
                let value = self.boolean(depth - 1);
                self.booleans.push(name.to_owned());
                let body = self.boolean(depth - 1);
                self.booleans.pop();
                format!("(let (({name} {value})) {body})")
            }
            _ => {
                if self.random.one_in(12) {
                    let operator = *self
                        .random
                        .pick(&["and", "bogus", "not", "ite", "+", "let"]);
                    let count = self.random.below(4);
                    self.gate(operator, count, depth)
                } else {
                    self.comparison(depth)
                }
            }
        }
    }
    fn gate(&mut self, operator: &str, count: usize, depth: usize) -> String {
        let mut text = format!("({operator}");
        for _ in 0..count {
            text.push(' ');
            text.push_str(&self.boolean(depth - 1));
        }
        text + ")"
    }
}

struct Names {
    integers: Vec<String>,
    booleans: Vec<String>,
    declarations: String,
}

fn names(random: &mut Random) -> Names {
    let integers: Vec<_> = (0..1 + random.below(5)).map(|i| format!("x{i}")).collect();
    let mut booleans: Vec<_> = (0..1 + random.below(4)).map(|i| format!("b{i}")).collect();
    if random.one_in(10) {
        booleans.push("|odd \"name|".to_owned());
    }
    let mut declarations: Vec<_> = integers
        .iter()
        .map(|name| match name.as_str() {
            "x1" => format!("(declare-fun {name} () Int)"),
            _ => format!("(declare-const {name} Int)"),
        })
        .chain(
            booleans
                .iter()
                .map(|name| format!("(declare-const {name} Bool)")),
        )
        .collect();
    for i in (1..declarations.len()).rev() {
        declarations.swap(i, random.below(i + 1));
    }
    if random.one_in(6) {
        declarations.insert(0, "(set-logic QF_LIA) ; logic\n".to_owned());
    }
    if random.one_in(40) {
        declarations.push(
            (*random.pick(&[
                "(declare-const x0 Int)",
                "(declare-const and Bool)",
                "(set-info x)",
                "(declare-const r Real)",
            ]))
            .to_owned(),
        );
    }
    Names {
        integers,
        booleans,
        declarations: declarations.join(" "),
    }
}

fn assertion(random: &mut Random, names: &Names, linear: bool) -> String {
    let depth = random.below(5);
    let mut terms = Terms {
        random,
        integers: names.integers.clone(),
        booleans: names.booleans.clone(),
        linear,
    };
    terms.boolean(depth)
}

fn work(random: &mut Random) -> u32 {
    *random.pick(&[0, 7, 60, 400, 20_000, 20_000, 20_000, 200_000])
}

fn single(random: &mut Random, linear: bool) -> String {
    let names = names(random);
    let mut source = names.declarations.clone();
    for _ in 0..random.below(7) {
        source.push_str(&format!("\n(assert {})", assertion(random, &names, linear)));
    }
    if random.one_in(2) {
        source.push_str("(check-sat)");
    }
    if random.one_in(60) {
        // Cut or damage the text.
        let at = random.below(source.len());
        match random.below(3) {
            0 => source.truncate(at),
            1 => source.insert(
                at,
                *random.pick(&['(', ')', '|', '"', '\\', 'é', '\u{3000}']),
            ),
            _ => {
                source.remove(at);
            }
        }
    }
    source
}

fn literal(random: &mut Random, names: &Names) -> (String, bool) {
    let symbol = if random.one_in(30) {
        random.pick(&names.integers).clone()
    } else {
        random.pick(&names.booleans).clone()
    };
    (symbol, random.one_in(2))
}

fn script(random: &mut Random) -> String {
    let names = names(random);
    let mut source = names.declarations.clone();
    let mut depth = 0usize;
    for _ in 0..3 + random.below(14) {
        match random.below(12) {
            0..=4 => source.push_str(&format!("(assert {})", assertion(random, &names, false))),
            5 | 6 => {
                let count = random.below(3);
                depth += count;
                source.push_str(&format!("(push {count})"));
            }
            7 if depth > 0 || random.one_in(30) => {
                let count = 1 + random.below(depth.max(1));
                depth = depth.saturating_sub(count);
                source.push_str(&format!("(pop {count})"));
            }
            8 | 9 => {
                let literals: Vec<_> = (0..random.below(3))
                    .map(|_| {
                        let (symbol, positive) = literal(random, &names);
                        if positive {
                            symbol
                        } else {
                            format!("(not {symbol})")
                        }
                    })
                    .collect();
                source.push_str(&format!("(check-sat-assuming ({}))", literals.join(" ")));
            }
            _ => source.push_str("(check-sat)"),
        }
        source.push('\n');
    }
    if random.one_in(60) {
        source.push_str(random.pick(&[
            "(push)",
            "(pop 01)",
            "(declare-const late Int)",
            "(exit)",
            "x",
            "()",
            "(push 99999999999)",
        ]));
    }
    source
}

/// The steps of one context, whose handle the oracle names.
fn session(random: &mut Random, oracle: &mut Oracle, cases: &mut Vec<Case>) {
    let names = names(random);
    let prepared = oracle.case(
        "session",
        json!({"kind": "prepare", "source": names.declarations}),
    );
    let handle = serde_json::from_str::<Value>(&prepared.reply).expect("reply")["handle"].clone();
    cases.push(prepared);
    if handle.is_null() {
        return;
    }
    for _ in 0..4 + random.below(16) {
        let request = match random.below(10) {
            0..=3 => {
                let expression = assertion(random, &names, false);
                json!({"kind": "assert", "handle": handle, "expression": expression})
            }
            4 | 5 => json!({"kind": "push", "handle": handle, "count": random.below(3)}),
            6 => json!({"kind": "pop", "handle": handle, "count": random.below(3)}),
            _ => {
                let assumptions: Vec<_> = (0..random.below(3))
                    .map(|_| {
                        let (symbol, positive) = literal(random, &names);
                        // The protocol names the symbol without its bars.
                        json!({"symbol": symbol.trim_matches('|'), "positive": positive})
                    })
                    .collect();
                json!({"kind": "check", "handle": handle, "maxWork": work(random), "assumptions": assumptions})
            }
        };
        cases.push(oracle.case("session", request));
    }
    if random.one_in(2) {
        cases.push(oracle.case("session", json!({"kind": "release", "handle": handle})));
    }
}

/// No two of `pigeons` pigeons share one of `pigeons - 1` holes.
fn pigeons(pigeons: usize) -> String {
    let mut source = String::new();
    for p in 0..pigeons {
        for h in 0..pigeons - 1 {
            source.push_str(&format!("(declare-const p{p}h{h} Bool)"));
        }
    }
    for p in 0..pigeons {
        let holes: Vec<_> = (0..pigeons - 1).map(|h| format!("p{p}h{h}")).collect();
        source.push_str(&format!("(assert (or {}))", holes.join(" ")));
    }
    for h in 0..pigeons - 1 {
        for p in 0..pigeons {
            for q in p + 1..pigeons {
                source.push_str(&format!("(assert (not (and p{p}h{h} p{q}h{h})))"));
            }
        }
    }
    source
}

/// Three-literal clauses over Booleans near the satisfiability threshold.
fn threshold(random: &mut Random, variables: usize) -> String {
    let mut source = String::new();
    for v in 0..variables {
        source.push_str(&format!("(declare-const v{v} Bool)"));
    }
    for _ in 0..variables * 43 / 10 {
        let literals: Vec<_> = (0..3)
            .map(|_| {
                let v = random.below(variables);
                if random.one_in(2) {
                    format!("v{v}")
                } else {
                    format!("(not v{v})")
                }
            })
            .collect();
        source.push_str(&format!("(assert (or {}))", literals.join(" ")));
    }
    source
}

/// Jobs on one machine, each pair ordered one way or the other, before a deadline.
fn schedule(random: &mut Random, jobs: usize) -> String {
    let lengths: Vec<_> = (0..jobs).map(|_| 1 + random.below(9)).collect();
    let total: usize = lengths.iter().sum();
    let deadline = total + random.below(4) - 2;
    let mut source = String::new();
    for (i, length) in lengths.iter().enumerate() {
        source.push_str(&format!(
            "(declare-const s{i} Int)(assert (>= s{i} 0))(assert (<= (+ s{i} {length}) {deadline}))"
        ));
    }
    for i in 0..jobs {
        for j in i + 1..jobs {
            source.push_str(&format!(
                "(assert (or (<= (+ s{i} {}) s{j}) (<= (+ s{j} {}) s{i})))",
                lengths[i], lengths[j]
            ));
        }
    }
    source
}

/// Bounded linear equations and inequalities whose rational points may miss the
/// integers, under a few disjunctions.
fn system(random: &mut Random, variables: usize, rows: usize) -> String {
    let mut source = String::new();
    for v in 0..variables {
        source.push_str(&format!(
            "(declare-const y{v} Int)(assert (<= 0 y{v} {}))",
            3 + random.below(20)
        ));
    }
    let row = |random: &mut Random| {
        let terms: Vec<_> = (0..variables)
            .map(|v| {
                let factor = random.below(13) as i64 - 6;
                let factor = if factor < 0 {
                    format!("(- {})", -factor)
                } else {
                    factor.to_string()
                };
                format!("(* {factor} y{v})")
            })
            .collect();
        let operator = *random.pick(&["<=", ">=", "="]);
        format!("({operator} (+ {}) {})", terms.join(" "), random.below(40))
    };
    for _ in 0..rows {
        source.push_str(&match random.below(3) {
            0 => format!("(assert {})", row(random)),
            1 => format!("(assert (or {} {}))", row(random), row(random)),
            _ => format!("(assert (=> {} {}))", row(random), row(random)),
        });
    }
    source
}

/// Checks that learn, restart and branch thousands of times; the sets of
/// `generated` stop after a few conflicts.
pub fn hard(seed: u64) -> Vec<Case> {
    let mut random = Random::new(seed);
    let mut oracle = Oracle::default();
    let mut requests = Vec::new();
    for count in 4..=7 {
        requests.push(("solve-cdcl", pigeons(count), false, 2_000_000));
    }
    requests.push(("solve", pigeons(4), false, 200_000));
    for size in [20, 30, 40, 50, 60, 70, 80, 90, 100, 110] {
        for _ in 0..4 {
            requests.push(("solve-cdcl", threshold(&mut random, size), false, 400_000));
        }
    }
    for _ in 0..4 {
        requests.push(("solve", threshold(&mut random, 12), false, 400_000));
    }
    for jobs in 3..=8 {
        for _ in 0..4 {
            let source = schedule(&mut random, jobs);
            requests.push(("solve", source.clone(), false, 200_000));
            requests.push(("solve-cdcl", source, false, 400_000));
        }
    }
    for (variables, rows) in [(2, 3), (3, 4), (3, 6), (4, 6), (5, 7), (6, 8)] {
        for _ in 0..12 {
            requests.push((
                "solve-cdcl",
                system(&mut random, variables, rows),
                true,
                20_000,
            ));
        }
    }
    requests
        .into_iter()
        .map(|(kind, source, linear, work)| {
            let mut request = json!({"kind": kind, "source": source, "maxWork": work});
            if linear {
                request["linear"] = json!(true);
            }
            oracle.case("hard", request)
        })
        .collect()
}

/// The random sets of the plan: 4,000 checks, 1,000 scripts, 1,000 contexts and
/// 4,000 checks by clause learning with and without linear constraints.
pub fn generated(seed: u64) -> Vec<Case> {
    let mut random = Random::new(seed);
    let random = &mut random;
    let mut oracle = Oracle::default();
    let mut cases = Vec::new();
    for _ in 0..4_000 {
        let request =
            json!({"kind": "solve", "source": single(random, false), "maxWork": work(random)});
        cases.push(oracle.case("solve", request));
    }
    for _ in 0..1_000 {
        let request =
            json!({"kind": "run-script", "source": script(random), "maxWork": work(random)});
        cases.push(oracle.case("script", request));
    }
    for _ in 0..1_000 {
        session(random, &mut oracle, &mut cases);
    }
    for (set, linear) in [("cdcl", false), ("cdcl-linear", true)] {
        for _ in 0..4_000 {
            let request = json!({
                "kind": "solve-cdcl",
                "source": single(random, linear),
                "maxWork": work(random),
                "linear": linear,
            });
            cases.push(oracle.case(set, request));
        }
    }
    cases
}
