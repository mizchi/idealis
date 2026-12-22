//! Linear integer arithmetic in `solve_cdcl` (plan 0177): opted in through
//! `Limits::linear`, so `Problem::parse` and the protocol keep rejecting
//! constraints outside difference logic.
use rusmt::{Limits, Problem};

const WORK: u32 = 10_000_000;

fn linear(source: &str) -> Problem {
    let limits = Limits {
        linear: true,
        ..Limits::default()
    };
    Problem::parse_with_limits(source, &limits).unwrap()
}

const HEADER: &str = "(declare-const x Int)(declare-const y Int)(declare-const z Int)";

#[test]
fn the_default_limits_still_reject_a_sum_of_two_variables() {
    let source = format!("{HEADER}(assert (<= (+ x y) 3))(check-sat)");
    let error = Problem::parse(&source).err().expect("rejected");
    assert!(
        error.message.contains("not integer difference logic"),
        "{error}"
    );
}

#[test]
fn a_sum_of_two_variables_has_an_integer_model() {
    let source =
        format!("{HEADER}(assert (= (+ x y) 7))(assert (>= x 3))(assert (= (- x (* 2 y)) 1))");
    let solution = linear(&source).solve_cdcl(WORK);
    assert_eq!(solution.status, "sat");
    assert_eq!(solution.values["x"], "5");
    assert_eq!(solution.values["y"], "2");
}

#[test]
fn a_system_feasible_over_the_rationals_only_is_unsat() {
    // x = y = 1/2 is the only rational point.
    let source = format!("{HEADER}(assert (= (+ x y) 1))(assert (= x y))");
    assert_eq!(linear(&source).solve_cdcl(WORK).status, "unsat");
}

#[test]
fn linear_atoms_combine_with_boolean_structure() {
    let source = format!(
        "{HEADER}(declare-const b Bool)\
         (assert (or (<= (+ x y) 2) b))(assert (not b))\
         (assert (>= x 2))(assert (>= y 1))"
    );
    assert_eq!(linear(&source).solve_cdcl(WORK).status, "unsat");
    let source = source.replace("(assert (not b))", "");
    assert_eq!(linear(&source).solve_cdcl(WORK).status, "sat");
}

/// A small deterministic generator, so a failure names its seed.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, bound: i64) -> i64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % bound as u64) as i64
    }
}

fn literal(value: i64) -> String {
    if value < 0 {
        format!("(- {})", -value)
    } else {
        value.to_string()
    }
}

#[test]
fn random_bounded_systems_agree_with_enumeration() {
    let names = ["x", "y", "z"];
    for seed in 0..300u64 {
        let mut random = Lcg(seed);
        // Atoms sum c * v <= b over three variables bounded to -3..3.
        let mut atoms: Vec<(Vec<i64>, i64)> = Vec::new();
        for _ in 0..6 {
            let coefficients: Vec<i64> = (0..3).map(|_| random.next(5) - 2).collect();
            atoms.push((coefficients, random.next(9) - 4));
        }
        // Three clauses of two literals each.
        let clauses: Vec<Vec<(usize, bool)>> = (0..3)
            .map(|_| {
                (0..2)
                    .map(|_| (random.next(6) as usize, random.next(2) == 0))
                    .collect()
            })
            .collect();
        let atom_text = |(coefficients, bound): &(Vec<i64>, i64)| {
            let terms: Vec<String> = coefficients
                .iter()
                .zip(names)
                .map(|(c, name)| format!("(* {} {name})", literal(*c)))
                .collect();
            format!("(<= (+ {}) {})", terms.join(" "), literal(*bound))
        };
        let mut source = HEADER.to_string();
        for name in names {
            source.push_str(&format!("(assert (<= (- 3) {name} 3))"));
        }
        for clause in &clauses {
            let literals: Vec<String> = clause
                .iter()
                .map(|(atom, positive)| {
                    let text = atom_text(&atoms[*atom]);
                    if *positive {
                        text
                    } else {
                        format!("(not {text})")
                    }
                })
                .collect();
            source.push_str(&format!("(assert (or {}))", literals.join(" ")));
        }
        let holds = |point: &[i64]| {
            clauses.iter().all(|clause| {
                clause.iter().any(|(atom, positive)| {
                    let (coefficients, bound) = &atoms[*atom];
                    let sum: i64 = coefficients.iter().zip(point).map(|(c, v)| c * v).sum();
                    (sum <= *bound) == *positive
                })
            })
        };
        let mut expected = false;
        for x in -3..=3 {
            for y in -3..=3 {
                for z in -3..=3 {
                    expected |= holds(&[x, y, z]);
                }
            }
        }
        let solution = linear(&source).solve_cdcl(WORK);
        assert_eq!(
            solution.status,
            if expected { "sat" } else { "unsat" },
            "seed {seed}: {source}"
        );
        if expected {
            let point: Vec<i64> = names
                .iter()
                .map(|name| solution.values[*name].parse().unwrap())
                .collect();
            assert!(holds(&point), "seed {seed}: model {point:?} of {source}");
        }
    }
}
