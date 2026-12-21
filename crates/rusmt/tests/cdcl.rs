//! `solve_cdcl` (plan 0176): clause learning with a difference-logic theory
//! answers the same problems as `solve`, and Boolean refutations that the
//! splitting search runs out of work on.
use rusmt::Problem;

const WORK: u32 = 10_000_000;

fn status(source: &str, cdcl: bool) -> String {
    let problem = Problem::parse(source).unwrap();
    let solution = if cdcl {
        problem.solve_cdcl(WORK)
    } else {
        problem.solve(WORK)
    };
    solution.status
}

/// The problem with every variable fixed to the solution's value: sat
/// exactly when the solution satisfies every assertion.
fn pinned(source: &str, solution: &rusmt::Solution) -> String {
    let mut pins = String::new();
    for (name, value) in &solution.values {
        let value: i128 = value.parse().unwrap();
        let literal = if value < 0 {
            format!("(- {})", -value)
        } else {
            value.to_string()
        };
        pins.push_str(&format!("(assert (= {name} {literal}))"));
    }
    for (name, value) in &solution.booleans {
        pins.push_str(&if *value {
            format!("(assert {name})")
        } else {
            format!("(assert (not {name}))")
        });
    }
    format!("{source}{pins}")
}

fn literal(value: i64) -> String {
    if value < 0 {
        format!("(- {})", -value)
    } else {
        value.to_string()
    }
}

/// Random formulas of Booleans and difference constraints.
struct Random(u64);
impl Random {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
    fn atom(&mut self) -> String {
        let ints = ["x", "y", "z"];
        match self.next(3) {
            0 => ["p", "q", "r", "s"][self.next(4) as usize].into(),
            1 => {
                let a = ints[self.next(3) as usize];
                let b = ints[self.next(3) as usize];
                let op = ["<", "<=", "=", ">", ">="][self.next(5) as usize];
                format!("({op} (- {a} {b}) {})", literal(self.next(5) as i64 - 2))
            }
            _ => {
                let a = ints[self.next(3) as usize];
                let op = ["<", "<=", "=", ">="][self.next(4) as usize];
                format!("({op} {a} {})", literal(self.next(7) as i64 - 3))
            }
        }
    }
    fn formula(&mut self, depth: u32) -> String {
        if depth == 0 || self.next(3) == 0 {
            return self.atom();
        }
        match self.next(4) {
            0 => format!("(not {})", self.formula(depth - 1)),
            1 => format!(
                "(and {} {})",
                self.formula(depth - 1),
                self.formula(depth - 1)
            ),
            2 => format!(
                "(or {} {})",
                self.formula(depth - 1),
                self.formula(depth - 1)
            ),
            _ => format!(
                "(= {} {})",
                self.formula(depth - 1),
                self.formula(depth - 1)
            ),
        }
    }
}

#[test]
fn agrees_with_the_splitting_search_and_its_models_satisfy_the_problem() {
    let mut random = Random(0x0176);
    let (mut sat, mut unsat) = (0, 0);
    for _ in 0..600 {
        let mut source = String::from(
            "(declare-const p Bool)(declare-const q Bool)(declare-const r Bool)(declare-const s Bool)(declare-const x Int)(declare-const y Int)(declare-const z Int)",
        );
        for _ in 0..1 + random.next(5) {
            source.push_str(&format!("(assert {})", random.formula(3)));
        }
        let expected = status(&source, false);
        let problem = Problem::parse(&source).unwrap();
        let solution = problem.solve_cdcl(WORK);
        assert_eq!(solution.status, expected, "{source}");
        if solution.status == "sat" {
            assert_eq!(
                status(&pinned(&source, &solution), false),
                "sat",
                "{source}"
            );
            sat += 1;
        } else {
            unsat += 1;
        }
    }
    assert!(sat > 100 && unsat > 100, "{sat} {unsat}");
}

/// `holes + 1` pigeons in `holes` holes, a Bool per pigeon and hole.
fn pigeons(holes: usize) -> String {
    let birds = holes + 1;
    let mut source = String::new();
    for pigeon in 0..birds {
        for hole in 0..holes {
            source.push_str(&format!("(declare-const p{pigeon}h{hole} Bool)"));
        }
    }
    for pigeon in 0..birds {
        let holes: Vec<String> = (0..holes).map(|hole| format!("p{pigeon}h{hole}")).collect();
        source.push_str(&format!("(assert (or {}))", holes.join(" ")));
    }
    for hole in 0..holes {
        for a in 0..birds {
            for b in a + 1..birds {
                source.push_str(&format!("(assert (not (and p{a}h{hole} p{b}h{hole})))"));
            }
        }
    }
    source
}

#[test]
fn refutes_a_boolean_problem_the_splitting_search_runs_out_of_work_on() {
    let source = pigeons(5);
    let problem = Problem::parse(&source).unwrap();
    assert_eq!(problem.solve(1_000_000).status, "unknown");
    assert_eq!(problem.solve_cdcl(1_000_000).status, "unsat");
}

#[test]
fn a_negative_cycle_across_branches_is_unsat() {
    // Each disjunction alone is consistent; every choice closes a cycle.
    let source = "(declare-const x Int)(declare-const y Int)(declare-const z Int)
        (assert (or (< x y) (< x (- y 5))))
        (assert (or (< y z) (< y (- z 3))))
        (assert (or (< z x) (= z x)))";
    assert_eq!(status(source, false), "unsat");
    assert_eq!(status(source, true), "unsat");
}

#[test]
fn running_out_of_work_is_unknown() {
    let problem = Problem::parse(&pigeons(5)).unwrap();
    let solution = problem.solve_cdcl(10);
    assert_eq!(solution.status, "unknown");
    assert_eq!(solution.reason.as_deref(), Some("work"));
}
