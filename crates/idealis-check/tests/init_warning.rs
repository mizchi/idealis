//! A var that `init` never mentions starts at any value of its type. The
//! CLI says so on stderr and keeps the verdicts and the exit code (plan
//! 0172, the user's decision).

use std::process::Command;

#[test]
fn a_var_missing_from_init_is_warned_about_without_changing_the_result() {
    let path =
        std::env::temp_dir().join(format!("idealis-init-warning-{}.ideal", std::process::id()));
    std::fs::write(
        &path,
        "enum Job = J1 | J2\nmodel Inbox {\n  var inbox: set Job\n  var seen: set Job\n  init { no seen }\n  reachable Full expect reachable { inbox = Job }\n  scope steps = 1\n}\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(
            "warning: init does not mention var inbox, so it starts at any value of its type"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("var seen"), "{stderr}");
}
