use roracle::{MeasuredConfig, Observation, OracleGroup, Status, TimingBasis};
use roracle_ffi::{Native, Run};
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

fn load(library: &std::path::Path, name: &str) -> Run {
    let path = CString::new(library.to_str().unwrap()).unwrap();
    let name = CString::new(name).unwrap();
    // SAFETY: both strings are valid, and the symbol is defined with the type in the header.
    unsafe {
        let library = dlopen(path.as_ptr(), 2);
        assert!(!library.is_null(), "dlopen failed");
        let symbol = dlsym(library, name.as_ptr());
        assert!(!symbol.is_null(), "missing symbol");
        std::mem::transmute::<*mut c_void, Run>(symbol)
    }
}

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

fn c_library() -> &'static PathBuf {
    static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let name = format!("reverse-c-{}.so", std::process::id());
        let output = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let status = Command::new(std::env::var_os("CC").unwrap_or("cc".into()))
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-D_POSIX_C_SOURCE=200809L",
            ])
            .args(["-O2", "-shared", "-fPIC", "-I"])
            .arg(path("include"))
            .arg("-o")
            .args([&output, &path("tests/native/reverse.c")])
            .status()
            .unwrap();
        assert!(status.success());
        output
    })
}

fn native(capacity: usize) -> Native {
    // SAFETY: reverse.c follows the header, apart from the violations that the tests provoke.
    unsafe { Native::new(load(c_library(), "reverse"), capacity, 1 << 20) }
}

fn fixture() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("empty", vec![]),
        ("text", b"hello".to_vec()),
        ("nul", b"a\0b\0".to_vec()),
        ("not-utf8", vec![0xff, 0xfe, 0, 0x80]),
        ("large", (0..100_000_u32).map(|n| n as u8).collect()),
    ]
}

fn group<'a>(target: Native) -> OracleGroup<'a, Vec<u8>, Vec<u8>> {
    let mut target = target;
    let mut group = OracleGroup::new("reverse");
    for (id, input) in fixture() {
        group.case(id, input);
    }
    group
        .reference("rust", |input: &Vec<u8>| {
            Observation::value(input.iter().rev().copied().collect())
        })
        .test_function("native", move |input| target.observe(input));
    group
}

#[test]
fn c_matches_the_rust_reference_on_every_input() {
    group(native(0)).check().unwrap().assert_matched();
    group(native(1 << 20)).check().unwrap().assert_matched();
}

/// CI has no Zig. Run with `just roracle-ffi-zig-test`.
#[test]
#[ignore = "needs zig"]
fn zig_matches_the_rust_reference_on_every_input() {
    let output = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("reverse-zig.so");
    let status = Command::new("zig")
        .args(["build-lib", "-dynamic", "-O", "ReleaseSafe", "-lc", "-I"])
        .arg(path("include"))
        .arg(format!("-femit-bin={}", output.display()))
        .arg(path("tests/native/reverse.zig"))
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .status()
        .unwrap();
    assert!(status.success());
    // SAFETY: reverse.zig follows the header.
    let zig = unsafe { Native::new(load(&output, "reverse"), 16, 1 << 20) };
    group(zig).check().unwrap().assert_matched();
}

#[test]
fn failures_keep_their_kind_and_do_not_affect_the_next_call() {
    let mut native = native(8);
    let error = |message: &str| Observation::Error {
        message: message.into(),
    };
    for (input, expected) in [
        ("!e", error("native f")),
        (
            "!u",
            Observation::Unknown {
                reason: "the implementation does not know".into(),
            },
        ),
        (
            "!i",
            Observation::Invalid {
                reason: "bad inpu".into(),
            },
        ),
        ("!o", error("ABI violation: wrote 9 bytes to a buffer of 8")),
        (
            "!s",
            error("ABI violation: asked for 8 bytes with a buffer of 8"),
        ),
        ("!?", error("ABI violation: unknown status 99")),
    ] {
        assert_eq!(native.observe(input.as_bytes()), expected);
        assert_eq!(native.observe(b"abc"), Observation::value(b"cba".to_vec()));
    }
}

#[test]
fn an_earlier_result_never_appears_in_a_later_one() {
    let mut native = native(8);
    assert_eq!(
        native.observe(b"secret"),
        Observation::value(b"terces".to_vec())
    );
    assert_eq!(native.observe(b"!n"), Observation::value(vec![0; 4]));
}

#[test]
fn a_result_above_the_limit_is_an_error() {
    // SAFETY: as in `native`.
    let mut native = unsafe { Native::new(load(c_library(), "reverse"), 4, 16) };
    assert_eq!(native.observe(&[1; 16]), Observation::value(vec![1; 16]));
    assert!(matches!(
        native.observe(&[1; 17]),
        Observation::Error { .. }
    ));
    assert_eq!(native.observe(b"ab"), Observation::value(b"ba".to_vec()));
}

#[test]
fn another_abi_version_is_refused() {
    // SAFETY: `other_version` touches no pointer.
    let mut native = unsafe { Native::new(load(c_library(), "other_version"), 4, 4) };
    let Observation::Error { message } = native.observe(b"x") else {
        panic!("must fail")
    };
    assert!(message.contains("version 1"));
}

#[test]
fn internal_time_and_the_whole_call_are_both_recorded() {
    let mut target = native(1 << 16);
    let mut group = OracleGroup::new("timing");
    group
        .case("bytes", vec![7_u8; 20_000])
        .reference("rust", |input: &Vec<u8>| Observation::value(input.clone()))
        .measured_function("native", move |input, iterations| {
            target.measure(input, iterations)
        });
    for basis in [TimingBasis::Kernel, TimingBasis::Call] {
        let report = group
            .bench_measured(MeasuredConfig {
                baseline: "native".into(),
                basis,
                samples: 3,
                target_sample_ns: 200_000,
                ..MeasuredConfig::default()
            })
            .unwrap();
        assert_eq!(report.status, Status::Matched);
        for sample in &report.cases[0].measurements[0].samples {
            // The call contains the kernel, a copy of the result and the ABI itself.
            assert!(sample.call_ns >= sample.kernel_ns.unwrap());
        }
    }
}
