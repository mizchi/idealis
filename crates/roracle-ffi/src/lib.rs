//! Calls native implementations through the ABI in `include/roracle_ffi.h`.
use roracle::{CheckedOutput, Measured, Observation};

pub const VERSION: u32 = 1;

const OK: u32 = 0;
const ERROR: u32 = 1;
const UNKNOWN: u32 = 2;
const INVALID: u32 = 3;
const BUFFER_TOO_SMALL: u32 = 4;
const UNSUPPORTED_VERSION: u32 = 5;

/// `roracle_output` in the header.
#[repr(C)]
#[derive(Debug)]
pub struct Output {
    pub data: *mut u8,
    pub capacity: usize,
    pub len: usize,
}

/// `roracle_timing` in the header.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub elapsed_ns: u64,
    pub iterations: u64,
    pub checked: u32,
}

/// `roracle_run` in the header.
pub type Run = unsafe extern "C" fn(
    version: u32,
    input: *const u8,
    input_len: usize,
    iterations: u32,
    output: *mut Output,
    timing: *mut Timing,
) -> u32;

/// A native implementation and the output buffer that its calls share.
pub struct Native {
    run: Run,
    buffer: Vec<u8>,
    max_output: usize,
}

impl Native {
    /// The buffer starts at `capacity` bytes and grows up to `max_output` on request.
    ///
    /// # Safety
    ///
    /// `run` must follow the contract in `include/roracle_ffi.h` for as long as this value lives.
    pub unsafe fn new(run: Run, capacity: usize, max_output: usize) -> Self {
        Self {
            run,
            buffer: vec![0; capacity.min(max_output)],
            max_output,
        }
    }

    /// Get one result without timing. Use it in `test_function`.
    pub fn observe(&mut self, input: &[u8]) -> Observation<Vec<u8>> {
        self.call(input, 1, None)
    }

    /// Get a result and the time measured by the implementation. Use it in `measured_function`.
    /// The call basis of roracle then covers this whole function, including copies.
    pub fn measure(&mut self, input: &[u8], iterations: u32) -> Measured<Vec<u8>> {
        let mut timing = Timing::default();
        let observation = self.call(input, iterations, Some(&mut timing));
        let (checked, observation) = match timing.checked {
            0 => (CheckedOutput::Every, observation),
            1 => (CheckedOutput::First, observation),
            2 => (CheckedOutput::Last, observation),
            other => (
                CheckedOutput::Every,
                broken(format!("unknown checked output {other}")),
            ),
        };
        Measured::new(observation, timing.elapsed_ns, timing.iterations, checked)
    }

    fn call(
        &mut self,
        input: &[u8],
        iterations: u32,
        mut timing: Option<&mut Timing>,
    ) -> Observation<Vec<u8>> {
        // The second attempt uses the size that the first one asked for.
        for attempt in 0..2 {
            let mut output = Output {
                data: self.buffer.as_mut_ptr(),
                capacity: self.buffer.len(),
                len: 0,
            };
            let timing = timing
                .as_deref_mut()
                .map_or(std::ptr::null_mut(), |timing| {
                    *timing = Timing::default();
                    timing
                });
            // SAFETY: the pointers are valid for the call, and `new` requires `run` to keep the contract.
            let status = unsafe {
                (self.run)(
                    VERSION,
                    input.as_ptr(),
                    input.len(),
                    iterations,
                    &mut output,
                    timing,
                )
            };
            let len = output.len;
            if status == BUFFER_TOO_SMALL {
                if attempt > 0 || len <= self.buffer.len() {
                    return broken(format!(
                        "asked for {len} bytes with a buffer of {}",
                        self.buffer.len()
                    ));
                }
                if len > self.max_output {
                    return broken(format!(
                        "the result needs {len} bytes, above the limit of {}",
                        self.max_output
                    ));
                }
                self.buffer = vec![0; len];
                continue;
            }
            let Some(written) = self.buffer.get_mut(..len) else {
                return broken(format!(
                    "wrote {len} bytes to a buffer of {}",
                    self.buffer.len()
                ));
            };
            let result = written.to_vec();
            // An implementation that reports a length without writing must not show this result again.
            written.fill(0);
            return observation(status, result);
        }
        unreachable!("the second attempt returns")
    }
}

fn broken(message: String) -> Observation<Vec<u8>> {
    Observation::Error {
        message: format!("ABI violation: {message}"),
    }
}

fn observation(status: u32, result: Vec<u8>) -> Observation<Vec<u8>> {
    let text = |fallback: &str| {
        if result.is_empty() {
            fallback.to_string()
        } else {
            String::from_utf8_lossy(&result).into_owned()
        }
    };
    match status {
        OK => Observation::value(result),
        ERROR => Observation::Error {
            message: text("the implementation failed"),
        },
        UNKNOWN => Observation::Unknown {
            reason: text("the implementation does not know"),
        },
        INVALID => Observation::Invalid {
            reason: text("the implementation rejected the input"),
        },
        UNSUPPORTED_VERSION => Observation::Error {
            message: format!("the implementation does not support ABI version {VERSION}"),
        },
        other => broken(format!("unknown status {other}")),
    }
}
