//! usage: partition-repair-probe MODEL CHECK MAX_WORK [cov]
//! Lowering, compile and search time and rtlc work of one explicit check;
//! with `cov`, the work of each action from the coverage counters.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let source = std::fs::read_to_string(&a[1]).unwrap();
    let model = idealis_model::parse(&source).unwrap();
    let max_work: u64 = a[3].parse().unwrap();
    let t = std::time::Instant::now();
    let (tla, cfg) = idealis_model::to_tla(&model, &a[2]).unwrap();
    let lower = t.elapsed();
    let t = std::time::Instant::now();
    let program = idealis_core::compile_tla_with_options(
        &tla,
        &cfg,
        idealis_core::CompileOptions {
            irVersion: idealis_core::IrVersion::V2,
        },
    )
    .unwrap();
    let compile = t.elapsed();
    let bounds = idealis_core::SafetyBounds {
        max_depth: 1000,
        max_states: 2_000_000,
        max_work,
        max_temporal_nodes: None,
    };
    let t = std::time::Instant::now();
    if a.get(4).map(String::as_str) == Some("cov") {
        let c = program.check_with_coverage(bounds).unwrap();
        let r = c.result;
        println!(
            "{}\tstatus={} states={} work={}\tsearch={:?}",
            a[2],
            r.status,
            r.states,
            r.work,
            t.elapsed()
        );
        for x in c.coverage.initial.iter().chain(&c.coverage.next) {
            println!(
                "  {}\tattempts={} enabled={} work={}",
                x.name, x.attempts, x.enabled, x.work
            );
        }
        println!("  unattributed={}", c.coverage.unattributed_work);
        return;
    }
    let r = program.check(bounds).unwrap();
    println!(
        "{}\tstatus={} reason={:?} states={} work={} violation={}\tlower={:?} compile={:?} search={:?}",
        a[2],
        r.status,
        r.reason,
        r.states,
        r.work,
        r.violation.is_some(),
        lower,
        compile,
        t.elapsed()
    );
}
