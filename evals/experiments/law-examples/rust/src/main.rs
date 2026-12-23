//! Plan 0145: do a law's examples detect claim formulas that the claim's
//! expected verdict alone does not?
//!
//! For every law with a claim in the given specifications, the formula of
//! the claimed property is mutated at every site by fixed operators. Each
//! mutant is classified as equivalent within the scope (exhaustively over
//! the relations it reads), detected by the claim's expected verdict (A),
//! and detected by A or the law's examples (B).
//!
//! usage: idealis-law-examples-eval <cases.json> [--out result.json]
//!
//! Plan 0146: `--timing <cases.json> [--scale N]` times only
//! `evaluate_law_examples` per law, after the specification and models are
//! loaded, with no claim model checking. `--scale N` repeats every example N
//! times under new names (a probe of how the time grows with examples).
use idealis_semantics::reference::{
    ExampleError, ExampleInput, ExampleStep, ExampleValues, evaluate_example, property_reads,
};
use idealis_spec::{ExampleExpect, LawExamplesStatus, Rule, evaluate_law_examples};
use idealis_syntax::{Compare, Expr, Formula, Int, Model, Phase, Shape};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// Valuations beyond this are not enumerated; the mutant's equivalence is unknown.
const MAX_VALUATIONS: u128 = 1_000_000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--timing") {
        return timing(&args[1..]);
    }
    let (cases_path, out) = match args.as_slice() {
        [cases] => (cases.as_str(), None),
        [cases, flag, out] if flag == "--out" => (cases.as_str(), Some(out.as_str())),
        _ => {
            eprintln!("usage: idealis-law-examples-eval <cases.json> [--out result.json]");
            std::process::exit(2);
        }
    };
    let cases: Value =
        serde_json::from_str(&std::fs::read_to_string(cases_path).expect("cases")).expect("JSON");
    let mut laws = Vec::new();
    for case in cases["cases"].as_array().expect("cases array") {
        let spec_path = case["spec"].as_str().expect("spec");
        let budget = case["maxStates"].as_u64().expect("maxStates") as usize;
        let spec = idealis_spec::read_spec(Path::new(spec_path)).expect("spec");
        let mut models = BTreeMap::new();
        for rule in spec.rules.iter().filter(|rule| rule.law.is_some()) {
            let Some(claim) = rule.claims.first() else {
                continue;
            };
            let model = models
                .entry(claim.model.clone())
                .or_insert_with(|| {
                    idealis_check::project::load_spec_model(&claim.model, None)
                        .expect("model")
                        .model
                })
                .clone();
            eprintln!("{} ({})", rule.id, claim.check);
            laws.push(law(rule, &model, &claim.check, &claim.expect, budget));
        }
    }
    let summary = summarize(&laws);
    let result = json!({"plan": "0145", "summary": summary, "laws": laws});
    let text = serde_json::to_string_pretty(&result).expect("JSON");
    match out {
        // A run is never overwritten: a retry needs a new path.
        Some(path) => {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .unwrap_or_else(|error| panic!("{path}: {error} (results are not overwritten)"));
            file.write_all((text + "\n").as_bytes()).expect("write");
        }
        None => println!("{text}"),
    }
}

const TIMING_WARMUP: usize = 100;
const TIMING_RUNS: usize = 1_000;

fn timing(args: &[String]) {
    let (cases_path, scale) = match args {
        [cases] => (cases.as_str(), 1),
        [cases, flag, n] if flag == "--scale" => (cases.as_str(), n.parse().expect("scale")),
        _ => {
            eprintln!("usage: idealis-law-examples-eval --timing <cases.json> [--scale N]");
            std::process::exit(2);
        }
    };
    let cases: Value =
        serde_json::from_str(&std::fs::read_to_string(cases_path).expect("cases")).expect("JSON");
    let mut laws = Vec::new();
    let mut total = 0u128;
    for case in cases["cases"].as_array().expect("cases array") {
        let spec =
            idealis_spec::read_spec(Path::new(case["spec"].as_str().expect("spec"))).expect("spec");
        for rule in spec.rules.iter().filter(|rule| rule.law.is_some()) {
            let Some(claim) = rule.claims.first() else {
                continue;
            };
            let model = idealis_check::project::load_spec_model(&claim.model, None)
                .expect("model")
                .model;
            let mut rule = rule.clone();
            let law = rule.law.as_mut().unwrap();
            let original = law.examples.clone();
            law.examples = (0..scale)
                .flat_map(|copy| {
                    original.iter().cloned().map(move |mut example| {
                        if copy > 0 {
                            example.name = format!("{} #{copy}", example.name);
                        }
                        example
                    })
                })
                .collect();
            let examples = law.examples.len();
            for _ in 0..TIMING_WARMUP {
                std::hint::black_box(evaluate_law_examples(&model, &rule));
            }
            let mut samples: Vec<u128> = (0..TIMING_RUNS)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(evaluate_law_examples(&model, &rule));
                    start.elapsed().as_nanos()
                })
                .collect();
            samples.sort_unstable();
            let median = samples[samples.len() / 2];
            total += median;
            laws.push(json!({
                "id": rule.id, "examples": examples, "medianNs": median as u64,
                "minNs": samples[0] as u64, "maxNs": samples[samples.len() - 1] as u64,
            }));
        }
    }
    let result = json!({
        "plan": "0146", "scale": scale, "warmup": TIMING_WARMUP, "runs": TIMING_RUNS,
        "laws": laws, "totalMedianNs": total as u64,
    });
    println!("{}", serde_json::to_string_pretty(&result).expect("JSON"));
}

fn law(rule: &Rule, model: &Model, check: &str, expect: &str, budget: usize) -> Value {
    let formula = property(model, check)
        .expect("an invariant or transition")
        .clone();
    let transition = model.transitions.iter().any(|t| t.name == check);
    let baseline_verdict = verdict(model, check, budget);
    let baseline_examples = evaluate_law_examples(model, rule).expect("a law with a claim");
    // An example that does not match on the original formula would detect
    // every mutant; it is reported and left out of the mutant analysis.
    let excluded: Vec<String> = baseline_examples
        .examples
        .iter()
        .filter(|example| example.result != idealis_spec::ExampleResult::Matched)
        .map(|example| example.name.clone())
        .collect();
    let mut kept = rule.clone();
    kept.law
        .as_mut()
        .unwrap()
        .examples
        .retain(|example| !excluded.contains(&example.name));
    let rule = &kept;
    let analysed_examples = evaluate_law_examples(model, rule).expect("a law with a claim");
    let controls = controls(rule, model);
    let mut mutants = Vec::new();
    for (operator, site, mutated) in mutants_of(&formula, model, transition) {
        let changed = with_property(model, check, mutated);
        let equivalence = equivalence(model, &changed, check, transition);
        let a = match verdict(&changed, check, budget).as_str() {
            "empty" | "unknown" | "error" => "unknown",
            found if found == expect => "missed",
            _ => "detected",
        };
        let examples = catch_unwind(AssertUnwindSafe(|| {
            evaluate_law_examples(&changed, rule).expect("a law").status
        }));
        let by_examples = match examples {
            Ok(LawExamplesStatus::Mismatch | LawExamplesStatus::Invalid) => "detected",
            Ok(_) => "missed",
            Err(_) => "error",
        };
        let b = if a == "detected" || by_examples == "detected" {
            "detected"
        } else if a == "unknown" {
            "unknown"
        } else {
            "missed"
        };
        mutants.push(json!({
            "operator": operator, "site": site, "equivalence": equivalence,
            "a": a, "examples": by_examples, "b": b,
        }));
    }
    json!({
        "id": rule.id,
        "check": check,
        "kind": if transition { "transition" } else { "invariant" },
        "examples": rule.law.as_ref().unwrap().examples.len(),
        "rejects": rule.law.as_ref().unwrap().examples.iter()
            .filter(|example| example.expect == ExampleExpect::Rejects).count(),
        "baseline": {"verdict": baseline_verdict, "examples": baseline_examples},
        "excludedExamples": excluded,
        "analysedExamples": analysed_examples.status,
        "controls": controls,
        "mutants": mutants,
    })
}

/// The controls of plan 0145: swapped expectations all mismatch, and an
/// atom outside the scope is invalid rather than matched.
fn controls(rule: &Rule, model: &Model) -> Value {
    let mut swapped = rule.clone();
    for example in &mut swapped.law.as_mut().unwrap().examples {
        example.expect = match example.expect {
            ExampleExpect::Rejects => ExampleExpect::Admits,
            ExampleExpect::Admits => ExampleExpect::Rejects,
        };
    }
    let swapped = evaluate_law_examples(model, &swapped).unwrap();
    let swapped_all_fail = swapped
        .examples
        .iter()
        .all(|example| example.result != idealis_spec::ExampleResult::Matched);

    let mut outside = rule.clone();
    let mut changed = 0;
    for example in &mut outside.law.as_mut().unwrap().examples {
        let values = match (&mut example.state, &mut example.step) {
            (Some(state), _) => state,
            (_, Some(step)) => &mut step.before,
            _ => continue,
        };
        if let Some(tuples) = values.values_mut().find(|tuples| !tuples.is_empty()) {
            let mut tuple = tuples.pop_first().unwrap();
            tuple[0] = "Outside9".into();
            tuples.insert(tuple);
            changed += 1;
        }
    }
    let outside = evaluate_law_examples(model, &outside).unwrap();
    json!({
        "swappedAllFail": swapped_all_fail,
        "outsideScopeExamples": changed,
        "outsideScopeStatus": outside.status,
    })
}

fn verdict(model: &Model, check: &str, budget: usize) -> String {
    catch_unwind(AssertUnwindSafe(|| {
        idealis_check::conform::witness(model, check, budget)
            .ok()
            .and_then(|evidence| evidence["verdict"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "error".into())
    }))
    .unwrap_or_else(|_| "error".into())
}

fn property<'m>(model: &'m Model, name: &str) -> Option<&'m Formula> {
    model
        .checks
        .iter()
        .find(|check| check.name == name)
        .map(|check| &check.formula)
        .or_else(|| {
            model
                .transitions
                .iter()
                .find(|check| check.name == name)
                // One formula, not one for each alternative (#409).
                .and_then(|check| match check.formulas.as_slice() {
                    [formula] => Some(formula),
                    _ => None,
                })
        })
}

fn with_property(model: &Model, name: &str, formula: Formula) -> Model {
    let mut model = model.clone();
    if let Some(check) = model.checks.iter_mut().find(|check| check.name == name) {
        check.formula = formula;
    } else if let Some(check) = model
        .transitions
        .iter_mut()
        .find(|check| check.name == name)
    {
        check.formulas = vec![formula];
    }
    model
}

// ---------------------------------------------------------------- mutants

/// Formula and expression nodes in pre-order, with whether a name is bound.
#[derive(Default)]
struct Sites {
    formulas: Vec<Formula>,
    exprs: Vec<(Expr, bool)>,
}

fn collect(formula: &Formula) -> Sites {
    let mut sites = Sites::default();
    let mut bound = Vec::new();
    collect_formula(formula, &mut sites, &mut bound);
    sites
}

fn collect_formula(formula: &Formula, sites: &mut Sites, bound: &mut Vec<String>) {
    sites.formulas.push(formula.clone());
    match formula {
        Formula::BesideConnective(..) => {
            unreachable!("comparisons beside a connective are removed by type checking")
        }
        Formula::Compare(_, l, r) => {
            collect_expr(l, sites, bound);
            collect_expr(r, sites, bound);
        }
        Formula::Ints(_, l, r) => {
            collect_int(l, sites, bound);
            collect_int(r, sites, bound);
        }
        Formula::Mult(_, e) | Formula::Empty(e) | Formula::HasTag(e, _) => {
            collect_expr(e, sites, bound)
        }
        Formula::Not(f) => collect_formula(f, sites, bound),
        Formula::And(items) => items.iter().for_each(|f| collect_formula(f, sites, bound)),
        Formula::Or(l, r) | Formula::Implies(l, r) => {
            collect_formula(l, sites, bound);
            collect_formula(r, sites, bound);
        }
        Formula::Quantified(_, var, _, _, body) => {
            bound.push(var.clone());
            collect_formula(body, sites, bound);
            bound.pop();
        }
    }
}

fn collect_int(int: &Int, sites: &mut Sites, bound: &mut Vec<String>) {
    match int {
        Int::Count(e) | Int::Value(e) | Int::LocatedValue(e, _) => collect_expr(e, sites, bound),
        Int::Literal(_) => {}
    }
}

fn collect_expr(expr: &Expr, sites: &mut Sites, bound: &mut Vec<String>) {
    let is_bound = matches!(expr, Expr::Name(name) if bound.contains(name));
    sites.exprs.push((expr.clone(), is_bound));
    match expr {
        Expr::If(c, t, e) => {
            collect_formula(c, sites, bound);
            collect_expr(t, sites, bound);
            collect_expr(e, sites, bound);
        }
        Expr::Select(var, _, _, body) => {
            bound.push(var.clone());
            collect_formula(body, sites, bound);
            bound.pop();
        }
        _ => {
            for index in 0.. {
                let Some(child) = child(expr, index) else {
                    break;
                };
                collect_expr(child, sites, bound);
            }
        }
    }
}

/// Expression children other than those of `If` and `Select`.
fn child(expr: &Expr, index: usize) -> Option<&Expr> {
    match expr {
        Expr::At(_, inner) => (index == 0).then_some(&**inner),
        Expr::Record(_, items) | Expr::Sequence(_, items) => items.get(index),
        Expr::Binary(_, l, r)
        | Expr::Arith(_, l, r)
        | Expr::Append(l, r)
        | Expr::Take(l, r)
        | Expr::RemoveAt(l, r)
        | Expr::RemoveAll(l, r)
        | Expr::ReachableFrom(l, r)
        | Expr::Index(l, r) => match index {
            0 => Some(l),
            1 => Some(r),
            _ => None,
        },
        Expr::Variant(_, Some(inner))
        | Expr::Count(inner)
        | Expr::Field(inner, _)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Payload(inner, _) => (index == 0).then_some(&**inner),
        _ => None,
    }
}

/// Copy a formula, replacing the n-th formula or expression node (pre-order).
struct Rewrite<'r> {
    formula_at: Option<usize>,
    expr_at: Option<usize>,
    formulas: usize,
    exprs: usize,
    formula_with: &'r dyn Fn(&Formula) -> Formula,
    expr_with: &'r dyn Fn(&Expr) -> Expr,
}

impl Rewrite<'_> {
    fn formula(&mut self, formula: &Formula) -> Formula {
        let index = self.formulas;
        self.formulas += 1;
        if self.formula_at == Some(index) {
            // Count the replaced subtree so later indices stay aligned.
            let skipped = collect(formula);
            self.formulas += skipped.formulas.len() - 1;
            self.exprs += skipped.exprs.len();
            return (self.formula_with)(formula);
        }
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(op, l, r) => Formula::Compare(*op, self.expr(l), self.expr(r)),
            Formula::Ints(op, l, r) => Formula::Ints(*op, self.int(l), self.int(r)),
            Formula::Mult(m, e) => Formula::Mult(*m, self.expr(e)),
            Formula::Empty(e) => Formula::Empty(self.expr(e)),
            Formula::HasTag(e, tag) => Formula::HasTag(self.expr(e), tag.clone()),
            Formula::Not(f) => Formula::Not(Box::new(self.formula(f))),
            Formula::And(items) => Formula::And(items.iter().map(|f| self.formula(f)).collect()),
            Formula::Or(l, r) => Formula::Or(Box::new(self.formula(l)), Box::new(self.formula(r))),
            Formula::Implies(l, r) => {
                Formula::Implies(Box::new(self.formula(l)), Box::new(self.formula(r)))
            }
            Formula::Quantified(q, var, sort, domain, body) => Formula::Quantified(
                *q,
                var.clone(),
                sort.clone(),
                domain.clone(),
                Box::new(self.formula(body)),
            ),
        }
    }

    fn int(&mut self, int: &Int) -> Int {
        match int {
            Int::Count(e) => Int::Count(self.expr(e)),
            Int::Value(e) => Int::Value(self.expr(e)),
            Int::LocatedValue(e, offset) => Int::LocatedValue(self.expr(e), *offset),
            Int::Literal(value) => Int::Literal(*value),
        }
    }

    fn expr(&mut self, expr: &Expr) -> Expr {
        let index = self.exprs;
        self.exprs += 1;
        if self.expr_at == Some(index) {
            return (self.expr_with)(expr);
        }
        let b = |rewrite: &mut Self, e: &Expr| Box::new(rewrite.expr(e));
        match expr {
            Expr::If(c, t, e) => Expr::If(Box::new(self.formula(c)), b(self, t), b(self, e)),
            Expr::Select(var, sort, domain, body) => Expr::Select(
                var.clone(),
                sort.clone(),
                domain.clone(),
                Box::new(self.formula(body)),
            ),
            Expr::At(phase, inner) => Expr::At(*phase, b(self, inner)),
            Expr::Record(name, items) => {
                Expr::Record(name.clone(), items.iter().map(|e| self.expr(e)).collect())
            }
            Expr::Sequence(name, items) => {
                Expr::Sequence(name.clone(), items.iter().map(|e| self.expr(e)).collect())
            }
            Expr::Binary(op, l, r) => Expr::Binary(*op, b(self, l), b(self, r)),
            Expr::Arith(op, l, r) => Expr::Arith(*op, b(self, l), b(self, r)),
            Expr::Append(l, r) => Expr::Append(b(self, l), b(self, r)),
            Expr::Take(l, r) => Expr::Take(b(self, l), b(self, r)),
            Expr::RemoveAt(l, r) => Expr::RemoveAt(b(self, l), b(self, r)),
            Expr::RemoveAll(l, r) => Expr::RemoveAll(b(self, l), b(self, r)),
            Expr::ReachableFrom(l, r) => Expr::ReachableFrom(b(self, l), b(self, r)),
            Expr::Index(l, r) => Expr::Index(b(self, l), b(self, r)),
            Expr::Variant(name, Some(inner)) => Expr::Variant(name.clone(), Some(b(self, inner))),
            Expr::Count(inner) => Expr::Count(b(self, inner)),
            Expr::Field(inner, field) => Expr::Field(b(self, inner), field.clone()),
            Expr::Tail(inner) => Expr::Tail(b(self, inner)),
            Expr::Keys(inner) => Expr::Keys(b(self, inner)),
            Expr::Closure(inner) => Expr::Closure(b(self, inner)),
            Expr::Length(inner) => Expr::Length(b(self, inner)),
            Expr::Elements(inner) => Expr::Elements(b(self, inner)),
            Expr::Payload(inner, field) => Expr::Payload(b(self, inner), field.clone()),
            other => other.clone(),
        }
    }
}

fn replace_formula(formula: &Formula, at: usize, with: &dyn Fn(&Formula) -> Formula) -> Formula {
    Rewrite {
        formula_at: Some(at),
        expr_at: None,
        formulas: 0,
        exprs: 0,
        formula_with: with,
        expr_with: &|e| e.clone(),
    }
    .formula(formula)
}

fn replace_expr(formula: &Formula, at: usize, with: &dyn Fn(&Expr) -> Expr) -> Formula {
    Rewrite {
        formula_at: None,
        expr_at: Some(at),
        formulas: 0,
        exprs: 0,
        formula_with: &|f| f.clone(),
        expr_with: with,
    }
    .formula(formula)
}

fn same_type(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Unary { sig: x, .. }, Shape::Unary { sig: y, .. }) => x == y,
        (
            Shape::Binary {
                from: f1, to: t1, ..
            },
            Shape::Binary {
                from: f2, to: t2, ..
            },
        ) => f1 == f2 && t1 == t2,
        _ => false,
    }
}

/// Every mutant of the formula by the operators of plan 0145, without
/// duplicates or the original: (operator, site, formula).
fn mutants_of(
    formula: &Formula,
    model: &Model,
    transition: bool,
) -> Vec<(String, String, Formula)> {
    let sites = collect(formula);
    let mut out = vec![(
        "true".to_owned(),
        "root".to_owned(),
        Formula::And(Vec::new()),
    )];
    for (index, node) in sites.formulas.iter().enumerate() {
        let site = format!("f{index}");
        match node {
            Formula::Implies(_, consequent) => {
                let consequent = (**consequent).clone();
                out.push((
                    "drop-antecedent".into(),
                    site.clone(),
                    replace_formula(formula, index, &|_| consequent.clone()),
                ));
            }
            Formula::Compare(op @ (Compare::In | Compare::Equal), _, _) => {
                let flipped = if *op == Compare::In {
                    Compare::Equal
                } else {
                    Compare::In
                };
                out.push((
                    "in-eq".into(),
                    site.clone(),
                    replace_formula(formula, index, &|f| match f {
                        Formula::Compare(_, l, r) => {
                            Formula::Compare(flipped, l.clone(), r.clone())
                        }
                        other => other.clone(),
                    }),
                ));
            }
            _ => {}
        }
        if matches!(
            node,
            Formula::Compare(..)
                | Formula::Ints(..)
                | Formula::Mult(..)
                | Formula::Empty(_)
                | Formula::HasTag(..)
        ) {
            out.push((
                "negate".into(),
                site,
                replace_formula(formula, index, &|f| Formula::Not(Box::new(f.clone()))),
            ));
        }
    }
    for (index, (node, bound)) in sites.exprs.iter().enumerate() {
        let site = format!("e{index}");
        match node {
            Expr::Name(name) if !bound => {
                let Some(relation) = model.relation(name) else {
                    continue;
                };
                for other in model.relations.iter().filter(|other| {
                    other.name != relation.name
                        && other.var == relation.var
                        && same_type(&other.shape, &relation.shape)
                }) {
                    let replacement = Expr::Name(other.name.clone());
                    out.push((
                        "rel-swap".into(),
                        format!("{site}:{}", other.name),
                        replace_expr(formula, index, &|_| replacement.clone()),
                    ));
                }
            }
            Expr::At(phase, _) if transition => {
                let flipped = match phase {
                    Phase::Before => Phase::After,
                    Phase::After => Phase::Before,
                };
                out.push((
                    "before-after".into(),
                    site,
                    replace_expr(formula, index, &|e| match e {
                        Expr::At(_, inner) => Expr::At(flipped, inner.clone()),
                        other => other.clone(),
                    }),
                ));
            }
            _ => {}
        }
    }
    let original = format!("{formula:?}");
    let mut seen = BTreeSet::from([original]);
    out.retain(|(_, _, mutated)| seen.insert(format!("{mutated:?}")));
    out
}

// ------------------------------------------------------------ equivalence

/// Every atom name of a sort within the scope.
fn atoms(model: &Model, sort: &str) -> Vec<String> {
    if let Some((_, members)) = model.enums.iter().find(|(name, _)| name == sort) {
        return members.clone();
    }
    if let Some(&size) = model.scope.sizes.get(sort) {
        return (0..size).map(|i| format!("{sort}{i}")).collect();
    }
    if let Some((low, high)) = model.scope.ints {
        return (low..=high).map(|i| i.to_string()).collect();
    }
    Vec::new()
}

fn domain(model: &Model, name: &str) -> Vec<Vec<String>> {
    match &model.relation(name).expect("a relation").shape {
        Shape::Unary { sig, .. } => atoms(model, sig).into_iter().map(|a| vec![a]).collect(),
        Shape::Binary { from, to, .. } => {
            let targets = atoms(model, to);
            atoms(model, from)
                .into_iter()
                .flat_map(|key| targets.iter().map(move |t| vec![key.clone(), t.clone()]))
                .collect()
        }
    }
}

/// Whether the mutated property has the original's truth value on every
/// well-formed valuation of the relations either reads (and, for a
/// transition, every argument binding of its action).
fn equivalence(original: &Model, changed: &Model, check: &str, transition: bool) -> &'static str {
    let (mut before, mut after) = property_reads(original, check).expect("reads");
    let (b2, a2) = property_reads(changed, check).expect("reads");
    before.extend(b2);
    after.extend(a2);
    // Each dimension: (phase, relation, subsets) or an argument.
    let mut dims: Vec<(String, Vec<Vec<Vec<String>>>)> = Vec::new();
    for (phase, names) in [("before", &before), ("after", &after)] {
        for name in names {
            let domain = domain(original, name);
            if domain.len() > 20 {
                return "unknown";
            }
            let subsets = (0u32..1 << domain.len())
                .map(|mask| {
                    domain
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, t)| t.clone())
                        .collect()
                })
                .collect();
            dims.push((format!("{phase} {name}"), subsets));
        }
    }
    // A transition over several alternatives has no single step to
    // evaluate, so it stays unknown like one that judges every step.
    let action = original
        .transitions
        .iter()
        .find(|t| t.name == check)
        .and_then(|t| match t.actions.as_slice() {
            [name] => Some(name.clone()),
            _ => None,
        });
    let params = action
        .as_ref()
        .and_then(|name| original.actions.iter().find(|a| &a.name == name))
        .map(|a| a.params.clone())
        .unwrap_or_default();
    for (param, sort) in &params {
        dims.push((
            format!("arg {param}"),
            atoms(original, sort)
                .into_iter()
                .map(|a| vec![vec![a]])
                .collect(),
        ));
    }
    let total = dims.iter().try_fold(1u128, |acc, (_, values)| {
        acc.checked_mul(values.len() as u128)
    });
    if total.is_none_or(|total| total > MAX_VALUATIONS) {
        return "unknown";
    }
    if transition && action.is_none() {
        return "unknown";
    }
    let mut index = vec![0usize; dims.len()];
    loop {
        let mut before_values = ExampleValues::new();
        let mut after_values = ExampleValues::new();
        let mut args = BTreeMap::new();
        for ((name, values), &i) in dims.iter().zip(&index) {
            let value = &values[i];
            if let Some(rel) = name.strip_prefix("before ") {
                before_values.insert(rel.to_owned(), value.iter().cloned().collect());
            } else if let Some(rel) = name.strip_prefix("after ") {
                after_values.insert(rel.to_owned(), value.iter().cloned().collect());
            } else if let Some(param) = name.strip_prefix("arg ") {
                args.insert(param.to_owned(), value[0][0].clone());
            }
        }
        let input = ExampleInput {
            before: &before_values,
            step: action.as_deref().map(|action| ExampleStep {
                action,
                args: &args,
                after: &after_values,
            }),
        };
        let left = catch_unwind(AssertUnwindSafe(|| {
            evaluate_example(original, check, &input)
        }));
        let right = catch_unwind(AssertUnwindSafe(|| {
            evaluate_example(changed, check, &input)
        }));
        match (left, right) {
            (Ok(Ok(l)), Ok(Ok(r))) if l.truths[check] != r.truths[check] => return "different",
            (Ok(Ok(_)), Ok(Ok(_))) => {}
            (Ok(Err(ExampleError::Invalid(_))), Ok(Err(ExampleError::Invalid(_)))) => {}
            _ => return "unknown",
        }
        // Advance the mixed-radix counter.
        let mut position = 0;
        loop {
            if position == index.len() {
                return "equivalent";
            }
            index[position] += 1;
            if index[position] < dims[position].1.len() {
                break;
            }
            index[position] = 0;
            position += 1;
        }
    }
}

// ---------------------------------------------------------------- summary

fn summarize(laws: &[Value]) -> Value {
    let mut per_law = Vec::new();
    let mut laws_with_additional = 0;
    let mut controls_ok = true;
    for law in laws {
        let mutants = law["mutants"].as_array().unwrap();
        let counted: Vec<_> = mutants
            .iter()
            .filter(|m| m["equivalence"] == "different")
            .collect();
        let count = |key: &str| counted.iter().filter(|m| m[key] == "detected").count();
        let additional = counted
            .iter()
            .filter(|m| m["b"] == "detected" && m["a"] != "detected")
            .count();
        if additional > 0 {
            laws_with_additional += 1;
        }
        let baseline_ok = law["analysedExamples"] == "matched";
        let control_ok = law["controls"]["swappedAllFail"] == true
            && (law["controls"]["outsideScopeExamples"] == 0
                || law["controls"]["outsideScopeStatus"] == "invalid");
        controls_ok &= baseline_ok && control_ok;
        per_law.push(json!({
            "id": law["id"],
            "mutants": mutants.len(),
            "equivalent": mutants.iter().filter(|m| m["equivalence"] == "equivalent").count(),
            "equivalenceUnknown": mutants.iter().filter(|m| m["equivalence"] == "unknown").count(),
            "different": counted.len(),
            "aDetected": count("a"),
            "aUnknown": counted.iter().filter(|m| m["a"] == "unknown").count(),
            "bDetected": count("b"),
            "additional": additional,
            "baselineVerdict": law["baseline"]["verdict"],
            "baselineExamples": law["baseline"]["examples"]["status"],
            "excludedExamples": law["excludedExamples"],
            "controls": baseline_ok && control_ok,
        }));
    }
    json!({
        "laws": per_law,
        "lawsWithAdditional": laws_with_additional,
        "controlsOk": controls_ok,
    })
}
