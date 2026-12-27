//! Compare recorded Tidegate frames and position traces from the native and the WebGPU build.
use roracle::{
    CheckReport, Comparator, Error, FloatTolerance, ImageTolerance, Observation, OracleGroup,
    Region, RgbaImage, Status,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

type Failure = Box<dyn std::error::Error>;
type Frames = CheckReport<u32, RgbaImage>;

const TICKS: [u32; 3] = [0, 95, 120];

/// The limits of blood_libs `.e2e/tidegate.mjs`, which excludes both ends of the frame for the HUD.
const TIDEGATE: ImageTolerance = ImageTolerance {
    region: Some(Region {
        x: 0,
        y: 118,
        width: 960,
        height: 336,
    }),
    channel: 2,
    max_outlier_ratio: 0.10,
    max_mean: Some(3.0),
    ignore_alpha: true,
};

fn frame(directory: &Path, renderer: &str, tick: u32) -> Result<RgbaImage, Failure> {
    let path = directory.join(format!("{renderer}-{tick}.png"));
    let file =
        std::fs::File::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info()?;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("the frame is too large")?
    ];
    let info = reader.next_frame(&mut bytes)?;
    bytes.truncate(info.buffer_size());
    let pixels = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => bytes,
        (png::ColorType::Rgb, png::BitDepth::Eight) => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect(),
        other => return Err(format!("{}: unsupported format {other:?}", path.display()).into()),
    };
    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        pixels,
    })
}

fn observed(result: Result<RgbaImage, Failure>) -> Observation<RgbaImage> {
    result.map_or_else(
        |error| Observation::Error {
            message: error.to_string(),
        },
        Observation::value,
    )
}

fn frames<'a>(
    targets: &[(&str, &'a str)],
    tolerance: ImageTolerance,
    directory: &'a Path,
    shift: u32,
) -> Result<OracleGroup<'a, u32, RgbaImage>, Error> {
    let mut group = OracleGroup::new("tidegate frames");
    group.compare_with(Comparator::image(tolerance)?);
    for (id, renderer) in targets.iter().copied() {
        group.test_function(id, move |tick| {
            let index = TICKS.iter().position(|known| known == tick).unwrap();
            let shown = TICKS[(index + shift as usize) % TICKS.len()];
            observed(frame(directory, renderer, shown))
        });
    }
    Ok(group)
}

fn against_native(
    targets: &[(&str, &str)],
    tolerance: ImageTolerance,
    directory: &Path,
    shift: u32,
) -> Result<(Frames, Vec<String>), Error> {
    let mut group = frames(targets, tolerance, directory, shift)?;
    group.reference("native", |tick| observed(frame(directory, "native", *tick)));
    for tick in TICKS {
        group.case(format!("tick-{tick}"), tick);
    }
    let report = group.check()?;
    let reasons = report
        .failures()
        .map(|failure| {
            format!(
                "{} {}: {}",
                failure.case,
                failure.implementation,
                group
                    .explain(&failure)
                    .unwrap_or_else(|| format!("{:?}", failure.status))
            )
        })
        .collect();
    Ok((report, reasons))
}

/// Outlier ratio and mean channel difference, computed apart from the comparator.
fn difference(expected: &RgbaImage, actual: &RgbaImage) -> (f64, f64) {
    let (mut outliers, mut sum, mut pixels) = (0_u32, 0_u64, 0_u32);
    for index in 118 * 960..(118 + 336) * 960 {
        let at = |image: &RgbaImage, channel: usize| i32::from(image.pixels[index * 4 + channel]);
        let deltas = [0, 1, 2].map(|channel| (at(expected, channel) - at(actual, channel)).abs());
        outliers += u32::from(deltas.iter().any(|delta| *delta > 2));
        sum += deltas.iter().map(|delta| *delta as u64).sum::<u64>();
        pixels += 1;
    }
    let pixels = f64::from(pixels);
    (f64::from(outliers) / pixels, sum as f64 / (pixels * 3.0))
}

fn trace(directory: &Path, name: &str) -> Result<Vec<Vec<f64>>, Failure> {
    std::fs::read_to_string(directory.join(format!("{name}.trace")))?
        .lines()
        .map(|line| {
            let fields = line
                .split(' ')
                .map(str::parse::<u64>)
                .collect::<Result<Vec<_>, _>>()?;
            let [x, y, z, collected, won] = fields[..] else {
                return Err(format!("{name}: unexpected line {line:?}").into());
            };
            let bits = [x, y, z].map(f64::from_bits);
            Ok(bits
                .into_iter()
                .chain([collected as f64, won as f64])
                .collect())
        })
        .collect()
}

fn positions(
    native: &[Vec<f64>],
    wasm: &[Vec<f64>],
    tolerance: FloatTolerance,
) -> Result<CheckReport<usize, Vec<f64>>, Error> {
    let at = |rows: &[Vec<f64>], tick: usize| match rows.get(tick) {
        Some(row) => Observation::value(row.clone()),
        None => Observation::Invalid {
            reason: "no such tick".into(),
        },
    };
    let mut group = OracleGroup::new("tidegate positions");
    group
        .compare_with(Comparator::floats(tolerance)?)
        .reference("native", |tick| at(native, *tick))
        .test_function("wasm", |tick| at(wasm, *tick));
    for tick in 0..native.len().max(wasm.len()) {
        group.case(format!("tick-{tick}"), tick);
    }
    group.check()
}

fn require(holds: bool, claim: &str) -> Result<(), Failure> {
    println!("{} {claim}", if holds { "ok  " } else { "FAIL" });
    if holds { Ok(()) } else { Err(claim.into()) }
}

fn main() -> Result<(), Failure> {
    let mut arguments = std::env::args().skip(1).map(PathBuf::from);
    let (Some(input), Some(output)) = (arguments.next(), arguments.next()) else {
        return Err("usage: roracle-tidegate INPUT_DIR REPORT.json".into());
    };
    let both = [("swiftshader", "swiftshader"), ("metal", "metal")];

    let mut worst = (0.0_f64, 0.0_f64);
    for (renderer, _) in both {
        for tick in TICKS {
            let pair = (
                frame(&input, "native", tick)?,
                frame(&input, renderer, tick)?,
            );
            let (ratio, mean) = difference(&pair.0, &pair.1);
            println!("     {renderer} tick {tick}: outliers {ratio:.5}, mean {mean:.5}");
            worst = (worst.0.max(ratio), worst.1.max(mean));
        }
    }

    let (report, reasons) = against_native(&both, TIDEGATE, &input, 0)?;
    reasons.iter().for_each(|reason| println!("     {reason}"));
    require(
        report.status == Status::Matched,
        "both WebGPU renderers match native",
    )?;

    let limits = |ratio: f64, mean: f64| ImageTolerance {
        max_outlier_ratio: ratio,
        max_mean: Some(mean),
        ..TIDEGATE
    };
    let status = |tolerance| Ok::<_, Error>(against_native(&both, tolerance, &input, 0)?.0.status);
    require(
        status(limits(worst.0, worst.1))? == Status::Matched,
        "the measured worst case is accepted as the limit",
    )?;
    require(
        status(limits(worst.0.next_down(), 3.0))? == Status::Mismatch,
        "a ratio just below it is rejected",
    )?;
    require(
        status(limits(0.10, worst.1.next_down()))? == Status::Mismatch,
        "a mean just below it is rejected",
    )?;

    let (whole, reasons) = against_native(
        &both,
        ImageTolerance {
            region: None,
            ..TIDEGATE
        },
        &input,
        0,
    )?;
    reasons.iter().for_each(|reason| println!("     {reason}"));
    println!("     without the region: {:?}", whole.status);

    let (shifted, reasons) = against_native(&both, TIDEGATE, &input, 1)?;
    reasons.iter().for_each(|reason| println!("     {reason}"));
    require(
        shifted.failures().count() == 6,
        "every frame of another tick is rejected",
    )?;

    let web = [("webgpu", "swiftshader")];
    let (saved, _) = against_native(&web, TIDEGATE, &input, 0)?;
    let start = Instant::now();
    std::fs::write(&output, serde_json::to_vec(&saved)?)?;
    let written = start.elapsed();
    let loaded: Frames = serde_json::from_slice(&std::fs::read(&output)?)?;
    println!(
        "     saved {} bytes in {written:.0?}, saved and loaded in {:.0?}",
        std::fs::metadata(&output)?.len(),
        start.elapsed()
    );
    require(loaded == saved, "the saved report is read back unchanged")?;
    let replay = |renderer, tolerance, shift| {
        let mut group = frames(&[("webgpu", renderer)], tolerance, &input, shift)?;
        group.reference("native", |_| {
            unreachable!("replay must not call the reference")
        });
        group.replay(&loaded)
    };
    require(
        replay("metal", TIDEGATE, 0)?.status == Status::Matched,
        "Metal replays the report saved with SwiftShader",
    )?;
    require(
        replay("metal", TIDEGATE, 1)?.status == Status::Mismatch,
        "a wrong frame fails in replay",
    )?;
    let refused = replay("metal", limits(0.2, 3.0), 0).err();
    refused.iter().for_each(|error| println!("     {error}"));
    require(refused.is_some(), "replay refuses another tolerance")?;

    let (native, wasm) = (trace(&input, "native")?, trace(&input, "wasm")?);
    let exact = FloatTolerance {
        distinguish_zero_sign: true,
        ..Default::default()
    };
    require(
        native.len() == 251 && positions(&native, &wasm, exact)?.status == Status::Matched,
        "251 positions agree bit for bit",
    )?;
    let mut nudged = wasm.clone();
    nudged[120][0] = nudged[120][0].next_up();
    let failing = positions(&native, &nudged, exact)?;
    let ids = failing
        .failures()
        .map(|failure| failure.case.to_owned())
        .collect::<Vec<_>>();
    require(
        ids == ["tick-120"],
        "one ULP at tick 120 is found at that tick",
    )?;
    let one = FloatTolerance { ulps: 1, ..exact };
    require(
        positions(&native, &nudged, one)?.status == Status::Matched,
        "one ULP is accepted when allowed",
    )?;
    require(
        positions(&native, &wasm[..250], exact)?.status != Status::Matched,
        "a missing tick is not a match",
    )?;
    Ok(())
}
