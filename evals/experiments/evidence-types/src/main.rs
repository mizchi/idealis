fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = idealis_evidence_types::run(&args) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
