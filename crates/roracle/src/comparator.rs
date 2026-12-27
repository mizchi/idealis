use crate::report::compare_by;
use crate::{Error, Observation, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The identity of a comparison rule. Replay requires the same id, version and config.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ComparatorSpec {
    pub id: String,
    pub version: u32,
    pub config: Value,
}

type Rule<'a, O> = Box<dyn Fn(&O, &O) -> Result<(), String> + 'a>;

/// Decides whether an actual value is acceptable for an expected one.
/// It never sees `Unknown`, `Invalid` or `Error`; those keep their own status.
pub struct Comparator<'a, O> {
    pub(crate) spec: ComparatorSpec,
    pub(crate) rule: Rule<'a, O>,
}

impl<'a, O> Comparator<'a, O> {
    /// `rule` takes the expected and the actual value and returns the reason for a mismatch.
    /// Put every setting that changes the verdict in `config`, and raise `version` when the rule changes.
    pub fn new(
        id: impl Into<String>,
        version: u32,
        config: Value,
        rule: impl Fn(&O, &O) -> Result<(), String> + 'a,
    ) -> Self {
        Self {
            spec: ComparatorSpec {
                id: id.into(),
                version,
                config,
            },
            rule: Box::new(rule),
        }
    }

    pub fn spec(&self) -> &ComparatorSpec {
        &self.spec
    }
}

pub(crate) fn judge<O: PartialEq>(
    comparator: Option<&Comparator<'_, O>>,
    reference: &Observation<O>,
    actual: &Observation<O>,
) -> Status {
    compare_by(reference, actual, |expected, value| match comparator {
        Some(comparator) => (comparator.rule)(expected, value).is_ok(),
        None => expected == value,
    })
}

/// Two floats match when any one of the three tolerances accepts them.
/// Equal infinities match; an infinity never matches a different value.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FloatTolerance {
    pub absolute: f64,
    /// Relative to the larger magnitude of the two values.
    pub relative: f64,
    /// Distance in representable values of the compared type.
    pub ulps: u64,
    pub nan_equal: bool,
    /// Reject `0.0` against `-0.0` whatever the tolerances are.
    pub distinguish_zero_sign: bool,
}

impl FloatTolerance {
    pub fn accepts(&self, expected: f64, actual: f64) -> bool {
        self.within(expected, actual, || {
            let order = |value: f64| {
                let magnitude = (value.to_bits() & !(1 << 63)) as i64;
                if value.is_sign_negative() {
                    -magnitude
                } else {
                    magnitude
                }
            };
            order(expected).abs_diff(order(actual))
        })
    }

    pub fn accepts_f32(&self, expected: f32, actual: f32) -> bool {
        self.within(expected.into(), actual.into(), || {
            let order = |value: f32| {
                let magnitude = (value.to_bits() & !(1 << 31)) as i32;
                if value.is_sign_negative() {
                    -magnitude
                } else {
                    magnitude
                }
            };
            order(expected).abs_diff(order(actual)).into()
        })
    }

    fn within(&self, expected: f64, actual: f64, ulps: impl FnOnce() -> u64) -> bool {
        if expected.is_nan() || actual.is_nan() {
            return self.nan_equal && expected.is_nan() && actual.is_nan();
        }
        if self.distinguish_zero_sign
            && expected == 0.0
            && actual == 0.0
            && expected.is_sign_negative() != actual.is_sign_negative()
        {
            return false;
        }
        if expected == actual {
            return true;
        }
        if expected.is_infinite() || actual.is_infinite() {
            return false;
        }
        let difference = (expected - actual).abs();
        (difference.is_finite()
            && (difference <= self.absolute
                || difference <= self.relative * expected.abs().max(actual.abs())))
            || ulps() <= self.ulps
    }

    fn config(self) -> Result<Value, Error> {
        if [self.absolute, self.relative]
            .iter()
            .any(|bound| !bound.is_finite() || *bound < 0.0)
        {
            return Err(Error(
                "float tolerances must be finite and nonnegative".into(),
            ));
        }
        Ok(json!(self))
    }
}

impl<'a> Comparator<'a, f64> {
    pub fn float(tolerance: FloatTolerance) -> Result<Self, Error> {
        let config = tolerance.config()?;
        Ok(Self::new("float", 1, config, move |expected, actual| {
            if tolerance.accepts(*expected, *actual) {
                Ok(())
            } else {
                Err(format!(
                    "{actual:?} is not within tolerance of {expected:?}"
                ))
            }
        }))
    }
}

impl<'a> Comparator<'a, Vec<f64>> {
    /// Elementwise, in order, with equal lengths.
    pub fn floats(tolerance: FloatTolerance) -> Result<Self, Error> {
        let config = tolerance.config()?;
        Ok(Self::new(
            "floats",
            1,
            config,
            move |expected: &Vec<f64>, actual: &Vec<f64>| {
                if expected.len() != actual.len() {
                    return Err(format!(
                        "expected {} elements, got {}",
                        expected.len(),
                        actual.len()
                    ));
                }
                match expected
                    .iter()
                    .zip(actual)
                    .position(|(expected, actual)| !tolerance.accepts(*expected, *actual))
                {
                    None => Ok(()),
                    Some(index) => Err(format!(
                        "element {index}: {:?} is not within tolerance of {:?}",
                        actual[index], expected[index]
                    )),
                }
            },
        ))
    }
}

impl<'a, T: Ord> Comparator<'a, Vec<T>> {
    /// Ignores order and repetition.
    pub fn set() -> Self {
        Self::new("set", 1, Value::Null, |expected, actual| {
            same_elements(expected, actual, true)
        })
    }

    /// Ignores order but not repetition.
    pub fn multiset() -> Self {
        Self::new("multiset", 1, Value::Null, |expected, actual| {
            same_elements(expected, actual, false)
        })
    }
}

fn same_elements<T: Ord>(expected: &[T], actual: &[T], unique: bool) -> Result<(), String> {
    let sorted = |values: &[T]| {
        let mut indices = (0..values.len()).collect::<Vec<_>>();
        indices.sort_by(|a, b| values[*a].cmp(&values[*b]));
        if unique {
            indices.dedup_by(|a, b| values[*a] == values[*b]);
        }
        indices
    };
    let (left, right) = (sorted(expected), sorted(actual));
    let same = left
        .iter()
        .zip(&right)
        .take_while(|(a, b)| expected[**a] == actual[**b])
        .count();
    let missing = |index: usize| Err(format!("expected element {index} is missing"));
    let extra = |index: usize| Err(format!("actual element {index} is not expected"));
    match (left.get(same), right.get(same)) {
        (None, None) => Ok(()),
        (Some(a), Some(b)) if expected[*a] < actual[*b] => missing(*a),
        (_, Some(b)) => extra(*b),
        (Some(a), None) => missing(*a),
    }
}

/// Rows of 8-bit RGBA pixels, from the top left.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Images must have equal dimensions and satisfy both the outlier and the mean limit.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImageTolerance {
    /// Compare only this part. It must lie inside the image.
    pub region: Option<Region>,
    /// A pixel is an outlier when any channel differs by more than this.
    pub channel: u8,
    /// Accepted share of outliers among the compared pixels, from 0 to 1.
    pub max_outlier_ratio: f64,
    /// Accepted mean channel difference over all compared pixels.
    pub max_mean: Option<f64>,
    pub ignore_alpha: bool,
}

impl<'a> Comparator<'a, RgbaImage> {
    pub fn image(tolerance: ImageTolerance) -> Result<Self, Error> {
        if !(0.0..=1.0).contains(&tolerance.max_outlier_ratio)
            || tolerance
                .max_mean
                .is_some_and(|mean| !mean.is_finite() || mean < 0.0)
            || tolerance
                .region
                .is_some_and(|region| region.width == 0 || region.height == 0)
        {
            return Err(Error(
                "image tolerance needs a ratio from 0 to 1, a finite nonnegative mean and a nonempty region".into(),
            ));
        }
        Ok(Self::new(
            "rgba-image",
            1,
            json!(tolerance),
            move |expected, actual| compare_images(tolerance, expected, actual),
        ))
    }
}

fn compare_images(
    tolerance: ImageTolerance,
    expected: &RgbaImage,
    actual: &RgbaImage,
) -> Result<(), String> {
    let (width, height) = (expected.width, expected.height);
    if (width, height) != (actual.width, actual.height) {
        return Err(format!(
            "expected {width}x{height}, got {}x{}",
            actual.width, actual.height
        ));
    }
    let bytes = u128::from(width) * u128::from(height) * 4;
    if [expected, actual]
        .iter()
        .any(|image| image.pixels.len() as u128 != bytes)
    {
        return Err(format!("{width}x{height} RGBA needs {bytes} bytes"));
    }
    let region = tolerance.region.unwrap_or(Region {
        x: 0,
        y: 0,
        width,
        height,
    });
    let inside = |start: u32, size: u32, limit: u32| {
        size > 0 && start.checked_add(size).is_some_and(|end| end <= limit)
    };
    if !inside(region.x, region.width, width) || !inside(region.y, region.height, height) {
        return Err(format!("{region:?} is not inside {width}x{height}"));
    }
    let channels = if tolerance.ignore_alpha { 3 } else { 4 };
    let (mut outliers, mut sum, mut first) = (0_u64, 0_u64, None);
    for y in region.y..region.y + region.height {
        let row = y as usize * width as usize;
        let range = (row + region.x as usize) * 4..(row + (region.x + region.width) as usize) * 4;
        let pairs = expected.pixels[range.clone()]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.pixels[range].as_chunks::<4>().0.iter());
        for (x, (a, b)) in (region.x..).zip(pairs) {
            let differences = a[..channels].iter().zip(b).map(|(a, b)| a.abs_diff(*b));
            sum += differences.clone().map(u64::from).sum::<u64>();
            if differences.max() > Some(tolerance.channel) {
                outliers += 1;
                first.get_or_insert((x, y));
            }
        }
    }
    let compared = u64::from(region.width) * u64::from(region.height);
    let ratio = outliers as f64 / compared as f64;
    if ratio > tolerance.max_outlier_ratio {
        let (x, y) = first.expect("an outlier was counted");
        return Err(format!(
            "{outliers} of {compared} pixels exceed the channel tolerance, first at ({x}, {y})"
        ));
    }
    let mean = sum as f64 / (compared as f64 * channels as f64);
    match tolerance.max_mean {
        Some(limit) if mean > limit => {
            Err(format!("mean channel difference {mean} exceeds {limit}"))
        }
        _ => Ok(()),
    }
}
