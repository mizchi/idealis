use crate::{CaseReport, Observation, Status};
use serde::Serialize;
use std::fmt::{Debug, Display, Formatter, Write};

/// The first position where two outputs differ, with short escaped excerpts around it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Difference {
    /// Byte offset. In text it is the start of the differing character.
    /// It equals the shorter length when one output is a prefix of the other.
    pub offset: usize,
    pub expected_len: usize,
    pub actual_len: usize,
    pub expected: String,
    pub actual: String,
}

/// Outputs whose first difference has a meaningful position.
pub trait Locate {
    /// `None` when the outputs are equal or have no position to point at.
    fn locate(&self, actual: &Self) -> Option<Difference>;
}

const CONTEXT: usize = 20;

fn common_prefix(expected: &[u8], actual: &[u8]) -> Option<usize> {
    let shorter = expected.len().min(actual.len());
    expected
        .iter()
        .zip(actual)
        .position(|(a, b)| a != b)
        .or((expected.len() != actual.len()).then_some(shorter))
}

fn text_window(text: &str, offset: usize, before: usize, after: usize) -> &str {
    let mut start = offset.min(text.len()).saturating_sub(before);
    let mut end = offset.saturating_add(after).min(text.len());
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    while !text.is_char_boundary(end) {
        end += 1;
    }
    &text[start..end]
}

impl Locate for [u8] {
    fn locate(&self, actual: &Self) -> Option<Difference> {
        let offset = common_prefix(self, actual)?;
        let excerpt = |bytes: &[u8]| {
            let end = (offset + CONTEXT).min(bytes.len());
            bytes[offset.saturating_sub(CONTEXT)..end]
                .escape_ascii()
                .to_string()
        };
        Some(Difference {
            offset,
            expected_len: self.len(),
            actual_len: actual.len(),
            expected: excerpt(self),
            actual: excerpt(actual),
        })
    }
}

impl Locate for str {
    fn locate(&self, actual: &Self) -> Option<Difference> {
        let mut offset = common_prefix(self.as_bytes(), actual.as_bytes())?;
        while !self.is_char_boundary(offset) || !actual.is_char_boundary(offset) {
            offset -= 1;
        }
        let excerpt = |text: &str| {
            text_window(text, offset, CONTEXT, CONTEXT)
                .escape_debug()
                .to_string()
        };
        Some(Difference {
            offset,
            expected_len: self.len(),
            actual_len: actual.len(),
            expected: excerpt(self),
            actual: excerpt(actual),
        })
    }
}

impl Locate for String {
    fn locate(&self, actual: &Self) -> Option<Difference> {
        self.as_str().locate(actual)
    }
}

impl Locate for Vec<u8> {
    fn locate(&self, actual: &Self) -> Option<Difference> {
        self.as_slice().locate(actual)
    }
}

/// Strings are located in their text, other values in their compact JSON.
impl Locate for serde_json::Value {
    fn locate(&self, actual: &Self) -> Option<Difference> {
        match (self, actual) {
            (Self::String(expected), Self::String(actual)) => expected.locate(actual),
            _ => self.to_string().locate(&actual.to_string()),
        }
    }
}

macro_rules! locate_through_pointer {
    ($($pointer:ty),*) => {$(
        impl<T: Locate + ?Sized> Locate for $pointer {
            fn locate(&self, actual: &Self) -> Option<Difference> {
                T::locate(self, actual)
            }
        }
    )*};
}
locate_through_pointer!(&T, Box<T>, std::rc::Rc<T>, std::sync::Arc<T>);

/// One failed comparison, borrowed from a report.
#[derive(Debug)]
pub struct Failure<'a, I, O> {
    /// `check` (also for a replay), `preflight`, `warmup`, `calibration` or `sample` for a
    /// failed comparison; `clock`, `iterations` or `budget` when the measurement itself failed.
    pub phase: &'a str,
    pub case: &'a str,
    pub input: &'a I,
    pub implementation: &'a str,
    pub sample: Option<u32>,
    pub iteration: Option<u32>,
    pub status: Status,
    pub expected: &'a Observation<O>,
    /// The observation of the failed call, or the reason why the measurement failed.
    pub actual: &'a Observation<O>,
}

impl<I, O: Locate> Failure<'_, I, O> {
    /// Where the outputs differ. For an allowed set, against the value with the longest common prefix.
    pub fn difference(&self) -> Option<Difference> {
        let Observation::Value { value: actual } = self.actual else {
            return None;
        };
        match self.expected {
            Observation::Value { value } => value.locate(actual),
            Observation::Allowed { values } => values
                .iter()
                .filter_map(|value| value.locate(actual))
                .max_by_key(|difference| difference.offset),
            _ => None,
        }
    }
}

impl<I: Debug, O: Debug + Locate> Failure<'_, I, O> {
    /// The `Display` text followed by the position of the difference.
    pub fn describe(&self) -> String {
        let mut text = self.to_string();
        if let Some(difference) = self.difference() {
            write!(
                text,
                "\n  first difference at byte {} (expected {} bytes, actual {} bytes)",
                difference.offset, difference.expected_len, difference.actual_len
            )
            .expect("write to a string");
        }
        text
    }
}

const DEBUG_LIMIT: usize = 64 * 1024;

/// Debug text cut at `DEBUG_LIMIT`, so that a huge output is not formatted in full.
fn bounded_debug(value: &impl Debug) -> String {
    struct Bounded(String);
    impl Write for Bounded {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            let room = DEBUG_LIMIT - self.0.len();
            if text.len() <= room {
                self.0.push_str(text);
                return Ok(());
            }
            let mut end = room;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            self.0.push_str(&text[..end]);
            Err(std::fmt::Error)
        }
    }
    let mut output = Bounded(String::new());
    let _ = write!(output, "{value:?}");
    output.0
}

fn excerpt(text: &str, around: usize) -> String {
    let window = text_window(text, around, 60, 120);
    let start = window.as_ptr() as usize - text.as_ptr() as usize;
    let mark = |cut| if cut { "..." } else { "" };
    format!(
        "{}{window}{}",
        mark(start > 0),
        mark(start + window.len() < text.len())
    )
}

impl<I: Debug, O: Debug> Display for Failure<'_, I, O> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let status = match self.status {
            Status::Matched => "matched",
            Status::Mismatch => "mismatch",
            Status::Invalid => "invalid",
            Status::Unknown => "unknown",
            Status::Error => "error",
        };
        write!(
            formatter,
            "{status} in {}: case {:?}, implementation {:?}",
            self.phase, self.case, self.implementation
        )?;
        if let Some(sample) = self.sample {
            write!(formatter, ", sample {sample}")?;
        }
        if let Some(iteration) = self.iteration {
            write!(formatter, ", iteration {iteration}")?;
        }
        let (expected, actual) = (bounded_debug(self.expected), bounded_debug(self.actual));
        let at = common_prefix(expected.as_bytes(), actual.as_bytes()).unwrap_or(0);
        write!(
            formatter,
            "\n  input: {}\n  expected: {}\n  actual: {}",
            excerpt(&bounded_debug(self.input), 0),
            excerpt(&expected, at),
            excerpt(&actual, at)
        )
    }
}

pub(crate) fn case_failures<'a, I, O>(
    phase: &'a str,
    cases: &'a [CaseReport<I, O>],
) -> impl Iterator<Item = Failure<'a, I, O>> {
    cases.iter().flat_map(move |case| {
        case.comparisons
            .iter()
            .filter(|comparison| comparison.status != Status::Matched)
            .map(move |comparison| Failure {
                phase,
                case: &case.case.id,
                input: &case.case.input,
                implementation: &comparison.id,
                sample: None,
                iteration: None,
                status: comparison.status,
                expected: &case.reference,
                actual: &comparison.actual,
            })
    })
}

#[track_caller]
pub(crate) fn assert_matched<'a, I: Debug + 'a, O: Debug + 'a>(
    group: &str,
    status: Status,
    mut failures: impl Iterator<Item = Failure<'a, I, O>>,
) {
    const SHOWN: usize = 5;
    if status == Status::Matched {
        return;
    }
    let mut message = format!("group {group:?} is {status:?}, not Matched");
    for failure in failures.by_ref().take(SHOWN) {
        write!(message, "\n{failure}").expect("write to a string");
    }
    let hidden = failures.count();
    if hidden > 0 {
        write!(message, "\nand {hidden} more failures").expect("write to a string");
    }
    panic!("{message}");
}
