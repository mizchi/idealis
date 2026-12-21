//! A port names its multiplicity like a `var` (plan 0172, the user's
//! decision): `port read queue: Job` is an error, not `one Job`.

use std::process::Command;

fn check(port: &str) -> (Option<i32>, String) {
    let directory = std::env::temp_dir().join(format!(
        "idealis-port-shape-{}-{}",
        std::process::id(),
        port.len()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("reader.ideal"),
        format!(
            "export enum Job = J1 | J2\n\nexport model Reader {{\n  {port}\n  var seen: set Job\n  init {{ no seen }}\n  export behavior read(j: Job) {{\n    guard {{ j in queue }}\n    update {{ seen = seen + j }}\n  }}\n}}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        directory.join("system.ideal"),
        "model System {\n  import { Job, Reader } from \"./reader.ideal\"\n  var queue: set Job\n  init { queue = J1 }\n  instance r = Reader\n  connect r.queue <- queue\n  reachable Read { some r.seen }\n  scope steps = 2\n}\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(directory.join("system.ideal"))
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn a_port_without_a_multiplicity_is_an_error() {
    let (code, stderr) = check("port read queue: Job");
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("port queue: expected a shape with its multiplicity"),
        "{stderr}"
    );
    let (code, stderr) = check("port read queue: set Job");
    assert_eq!(code, Some(0), "{stderr}");
}
