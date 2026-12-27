use serde::{Deserialize, Serialize};

/// One named interval inside a measured call, such as `submit`, `device`, `wait`, `readback` or `total`.
/// Intervals may overlap. Times are comparable only between spans of the same clock.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Span {
    pub name: String,
    /// The time source, such as `host` or `gpu`.
    pub clock: String,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub start_ns: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub end_ns: u64,
}

/// Time covered by the spans of one clock, with overlaps counted once.
/// `None` when the clock has no span or a span ends before it starts.
pub fn covered_ns<'a>(spans: impl IntoIterator<Item = &'a Span>, clock: &str) -> Option<u64> {
    let mut intervals = spans
        .into_iter()
        .filter(|span| span.clock == clock)
        .map(|span| (span.start_ns, span.end_ns))
        .collect::<Vec<_>>();
    if intervals.is_empty() || intervals.iter().any(|(start, end)| end < start) {
        return None;
    }
    intervals.sort_unstable();
    let (mut total, mut reached) = (0_u64, 0_u64);
    for (start, end) in intervals {
        let start = start.max(reached);
        total = total.checked_add(end.saturating_sub(start))?;
        reached = reached.max(end);
    }
    Some(total)
}
