use roracle::{
    BenchConfig, CheckReport, Comparator, FloatTolerance, ImageTolerance, Observation, OracleGroup,
    Region, RgbaImage, Status,
};
use serde_json::json;

fn status<O: Clone + PartialEq>(
    comparator: Comparator<'_, O>,
    reference: Observation<O>,
    actual: Observation<O>,
) -> Status {
    let mut group = OracleGroup::new("policy");
    group
        .case("only", ())
        .compare_with(comparator)
        .reference("oracle", move |_| reference.clone())
        .test_function("target", move |_| actual.clone());
    group.check().unwrap().status
}

fn float(tolerance: FloatTolerance, expected: f64, actual: f64) -> bool {
    let comparator = Comparator::float(tolerance).unwrap();
    status(
        comparator,
        Observation::value(expected),
        Observation::value(actual),
    ) == Status::Matched
}

const EXACT: FloatTolerance = FloatTolerance {
    absolute: 0.0,
    relative: 0.0,
    ulps: 0,
    nan_equal: false,
    distinguish_zero_sign: false,
};

#[test]
fn float_tolerances_include_their_boundary_and_combine_as_alternatives() {
    let absolute = FloatTolerance {
        absolute: 0.5,
        ..EXACT
    };
    assert!(float(absolute, 1.0, 1.5));
    assert!(!float(absolute, 1.0, 1.5_f64.next_up()));
    let relative = FloatTolerance {
        relative: 0.25,
        ..EXACT
    };
    assert!(float(relative, 3.0, 4.0));
    assert!(!float(relative, 3.0, 4.1));
    assert!(!float(relative, 0.0, 1e-300));
    let ulps = FloatTolerance { ulps: 2, ..EXACT };
    let two = 1.0_f64.next_up().next_up();
    assert!(float(ulps, 1.0, two));
    assert!(!float(ulps, 1.0, two.next_up()));
    // Neighbours across zero are adjacent.
    assert!(float(ulps, 0.0_f64.next_down(), 0.0_f64.next_up()));
    let either = FloatTolerance {
        absolute: 0.5,
        relative: 0.25,
        ..EXACT
    };
    assert!(float(either, 0.0, 0.5) && float(either, 3.0, 4.0));
}

#[test]
fn nan_infinity_and_signed_zero_are_explicit() {
    let loose = FloatTolerance {
        absolute: f64::MAX,
        relative: 1.0,
        ulps: u64::MAX,
        ..EXACT
    };
    assert!(!float(loose, f64::NAN, f64::NAN));
    assert!(!float(loose, f64::INFINITY, f64::MAX));
    assert!(!float(loose, f64::INFINITY, f64::NEG_INFINITY));
    assert!(float(EXACT, f64::INFINITY, f64::INFINITY));
    assert!(float(EXACT, 0.0, -0.0));
    let nan = FloatTolerance {
        nan_equal: true,
        ..loose
    };
    assert!(float(nan, f64::NAN, -f64::NAN));
    assert!(!float(nan, f64::NAN, 1.0));
    let signed = FloatTolerance {
        distinguish_zero_sign: true,
        ..loose
    };
    assert!(!float(signed, 0.0, -0.0));
    assert!(signed.accepts_f32(-0.0, -0.0));
    let ulp = FloatTolerance { ulps: 1, ..EXACT };
    assert!(ulp.accepts_f32(1.0, 1.0_f32.next_up()));
    assert!(!ulp.accepts(1.0, f64::from(1.0_f32.next_up())));
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        let tolerance = FloatTolerance {
            absolute: bad,
            ..EXACT
        };
        assert!(Comparator::float(tolerance).is_err());
    }
}

#[test]
fn observation_kinds_keep_their_meaning_under_a_policy() {
    let near = || {
        Comparator::float(FloatTolerance {
            absolute: 0.1,
            ..EXACT
        })
        .unwrap()
    };
    let allowed = |values: Vec<f64>| Observation::Allowed { values };
    let value = Observation::value;
    let unknown = || Observation::Unknown {
        reason: "budget".into(),
    };
    for (reference, actual, expected) in [
        (allowed(vec![1.0, 2.0]), value(2.05), Status::Matched),
        (allowed(vec![1.0, 2.0]), value(1.5), Status::Mismatch),
        (allowed(vec![]), value(1.0), Status::Invalid),
        (value(1.0), allowed(vec![1.0]), Status::Invalid),
        (unknown(), unknown(), Status::Unknown),
        (
            value(1.0),
            Observation::Error {
                message: "crash".into(),
            },
            Status::Error,
        ),
    ] {
        assert_eq!(status(near(), reference, actual), expected);
    }
}

#[test]
fn sequences_sets_and_multisets_differ_on_order_and_multiplicity() {
    let run = |comparator, expected: &[i32], actual: &[i32]| {
        status(
            comparator,
            Observation::value(expected.to_vec()),
            Observation::value(actual.to_vec()),
        ) == Status::Matched
    };
    assert!(run(Comparator::set(), &[1, 2, 2], &[2, 1]));
    assert!(!run(Comparator::set(), &[1, 2], &[1]));
    assert!(!run(Comparator::set(), &[1], &[1, 2]));
    assert!(run(Comparator::multiset(), &[1, 2, 2], &[2, 1, 2]));
    assert!(!run(Comparator::multiset(), &[1, 2, 2], &[2, 1, 1]));
    let floats = Comparator::floats(EXACT).unwrap();
    assert_eq!(
        status(
            floats,
            Observation::value(vec![1.0]),
            Observation::value(vec![1.0, 2.0])
        ),
        Status::Mismatch
    );
}

fn image(width: u32, height: u32, shade: impl Fn(u32, u32) -> u8) -> RgbaImage {
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| [shade(x, y), 0, 0, 255])
        .collect();
    RgbaImage {
        width,
        height,
        pixels,
    }
}

#[test]
fn images_compare_size_region_channel_distance_and_outliers() {
    let run = |tolerance: ImageTolerance, expected: &RgbaImage, actual: &RgbaImage| {
        status(
            Comparator::image(tolerance).unwrap(),
            Observation::value(expected.clone()),
            Observation::value(actual.clone()),
        ) == Status::Matched
    };
    let strict = ImageTolerance {
        region: None,
        channel: 2,
        max_outlier_ratio: 0.0,
        max_mean: None,
        ignore_alpha: false,
    };
    let black = image(10, 10, |_, _| 0);
    assert!(run(strict, &black, &image(10, 10, |_, _| 2)));
    let one_pixel = image(10, 10, |x, y| if (x, y) == (0, 0) { 3 } else { 0 });
    assert!(!run(strict, &black, &one_pixel));
    let outlier = ImageTolerance {
        max_outlier_ratio: 0.01,
        ..strict
    };
    assert!(run(outlier, &black, &one_pixel));
    let central = ImageTolerance {
        region: Some(Region {
            x: 1,
            y: 1,
            width: 9,
            height: 9,
        }),
        ..strict
    };
    assert!(run(central, &black, &one_pixel));
    // One of four channels differs by 2, so the mean is exactly 0.5.
    for (limit, accepted) in [(0.5, true), (0.49, false)] {
        let mean = ImageTolerance {
            max_mean: Some(limit),
            ..strict
        };
        assert_eq!(run(mean, &black, &image(10, 10, |_, _| 2)), accepted);
    }
    assert!(!run(strict, &black, &image(20, 5, |_, _| 0)));
    // The region reaches outside the image: nothing may pass by being skipped.
    let small = image(5, 5, |_, _| 0);
    assert!(!run(central, &small, &small));
    let truncated = RgbaImage {
        pixels: vec![],
        ..black.clone()
    };
    assert!(!run(strict, &truncated, &truncated));
    let clear = RgbaImage {
        pixels: vec![0; 400],
        ..black.clone()
    };
    assert!(!run(strict, &black, &clear));
    let opaque = ImageTolerance {
        ignore_alpha: true,
        ..strict
    };
    assert!(run(opaque, &black, &clear));
}

fn masked<'a>(mask: usize) -> Comparator<'a, Vec<u8>> {
    // The first bytes hold a timestamp.
    Comparator::new(
        "masked-bytes",
        1,
        json!({ "mask": mask }),
        move |a: &Vec<u8>, b: &Vec<u8>| {
            if a.get(mask..) == b.get(mask..) {
                Ok(())
            } else {
                Err(format!("bytes after {mask} differ"))
            }
        },
    )
}

fn bytes_group<'a>(comparator: Option<Comparator<'a, Vec<u8>>>) -> OracleGroup<'a, u8, Vec<u8>> {
    let mut group = OracleGroup::new("bytes");
    group
        .case("only", 7)
        .reference("oracle", |input| Observation::value(vec![0, *input]))
        .test_function("target", |input| Observation::value(vec![1, *input]));
    if let Some(comparator) = comparator {
        group.compare_with(comparator);
    }
    group
}

#[test]
fn replay_requires_the_recorded_comparator() {
    let saved = bytes_group(Some(masked(1))).check().unwrap();
    saved.assert_matched();
    assert_eq!(saved.version, 2);
    let text = serde_json::to_string(&saved).unwrap();
    let saved: CheckReport<u8, Vec<u8>> = serde_json::from_str(&text).unwrap();
    bytes_group(Some(masked(1)))
        .replay(&saved)
        .unwrap()
        .assert_matched();
    let missing = bytes_group(None).replay(&saved).unwrap_err();
    assert!(missing.to_string().contains("masked-bytes"), "{missing}");
    assert!(bytes_group(Some(masked(2))).replay(&saved).is_err());
    let newer = Comparator::new("masked-bytes", 2, json!({"mask": 1}), |_, _| Ok(()));
    assert!(bytes_group(Some(newer)).replay(&saved).is_err());

    let mut unversioned = saved.clone();
    unversioned.version = 1;
    assert!(bytes_group(Some(masked(1))).replay(&unversioned).is_err());
}

#[test]
fn version_1_records_keep_exact_equality_and_their_json_shape() {
    let report = bytes_group(None).check().unwrap();
    assert_eq!((report.version, report.status), (1, Status::Mismatch));
    let value = serde_json::to_value(&report).unwrap();
    assert!(value.get("comparator").is_none());
    let old: CheckReport<u8, Vec<u8>> = serde_json::from_value(value).unwrap();
    assert_eq!(bytes_group(None).replay(&old).unwrap(), old);
    assert!(bytes_group(Some(masked(1))).replay(&old).is_err());
}

#[test]
fn check_bench_and_replay_share_the_policy_and_explain_a_mismatch() {
    let config = || BenchConfig {
        baseline: "target".into(),
        samples: 2,
        ..BenchConfig::default()
    };
    let mut ticks = 0;
    let mut clock = || {
        ticks += 1;
        ticks
    };
    bytes_group(Some(masked(1)))
        .bench_with_clock(config(), &mut clock)
        .unwrap()
        .assert_matched();
    let mut strict = bytes_group(Some(masked(0)));
    let report = strict.bench_with_clock(config(), &mut clock).unwrap();
    assert_eq!(report.status, Status::Mismatch);
    let failure = report.failures().next().unwrap();
    assert_eq!(
        strict.explain(&failure).as_deref(),
        Some("bytes after 0 differ")
    );
}

#[test]
fn recorded_floats_survive_json_exactly() {
    let mut bits = 0x9E37_79B9_7F4A_7C15_u64;
    let mut group = OracleGroup::new("floats");
    for index in 0..2000 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        let input = f64::from_bits(bits);
        if input.is_finite() {
            group.case(index.to_string(), input);
        }
    }
    group
        .reference("oracle", |input| Observation::value(*input))
        .test_function("target", |input| Observation::value(*input));
    let saved = group.check().unwrap();
    let text = serde_json::to_string(&saved).unwrap();
    let decoded = serde_json::from_str(&text).unwrap();
    assert_eq!(saved, decoded);
    group.replay(&decoded).unwrap().assert_matched();
}
