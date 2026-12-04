use std::process::{Command, Output, Stdio};

fn run(verbose: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_idealis-core"));
    command
        .env_remove("MIMALLOC_VERBOSE")
        .env_remove("MIMALLOC_SHOW_STATS")
        .env_remove("MIMALLOC_SHOW_ERRORS")
        .stdin(Stdio::null());
    if verbose {
        command.env("MIMALLOC_VERBOSE", "1");
    }
    command.output().unwrap()
}

#[test]
fn native_binary_runs_on_mimalloc() {
    let output = run(true);
    assert!(output.status.success(), "{:?}", output.status);
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("mimalloc"), "{stderr:?}");
}

#[test]
fn native_binary_is_silent_without_the_allocator_switch() {
    let output = run(false);
    assert!(output.status.success(), "{:?}", output.status);
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}
