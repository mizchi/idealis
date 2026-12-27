use roracle::{
    BenchConfig, Observation, OracleGroup, Provenance, Recorded, RegressionConfig, Workload,
    compare_performance,
};
use roracle_cli::render::{Format, MISSING, render};
use roracle_cli::report::{Saved, document, load};
use serde_json::{Value, json};

const HOSTILE: &str =
    "<script>alert(1)</script>|`x`\n# title\n::error::*b* [l](javascript:x) \u{1b}[31m\u{202e}";

fn bench(target_ns: u64, broken: bool) -> String {
    let turn = std::cell::Cell::new(0);
    let calls = std::cell::Cell::new(0);
    let mut group = OracleGroup::new("render");
    group
        .sized_case("small", json!(1), Workload::bytes(1000))
        .sized_case("large", json!(2), Workload::bytes(4000))
        .reference("oracle", |input: &Value| Observation::value(input.clone()))
        .test_function("base", |input| {
            turn.set(0);
            Observation::value(input.clone())
        })
        .test_function("fast|er", |input| {
            turn.set(1);
            calls.set(calls.get() + 1);
            Observation::value(if broken && calls.get() > 5 {
                json!(HOSTILE)
            } else {
                input.clone()
            })
        });
    let (mut now, mut reads) = (0, 0_u32);
    let config = BenchConfig {
        baseline: "base".into(),
        samples: 12,
        ..BenchConfig::default()
    };
    let report = group
        .bench_with_clock(config, || {
            reads += 1;
            if reads.is_multiple_of(2) {
                now += [1000, target_ns][turn.get()];
            }
            now
        })
        .unwrap();
    let provenance = Provenance {
        cpu: Some("cpu <1>".into()),
        ..Provenance::default()
    };
    serde_json::to_string(&Recorded::new(provenance, report)).unwrap()
}

/// Cells of every table, unescaped, so that formats can be compared with each other.
fn cells(text: &str, format: Format) -> Vec<Vec<String>> {
    let decode = |cell: &str| {
        let mut output = cell.trim().to_string();
        for (from, to) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\"")] {
            output = output.replace(from, to);
        }
        while let Some(start) = output.find("&#") {
            let end = start + output[start..].find(';').unwrap();
            let code: u32 = output[start + 2..end].parse().unwrap();
            output.replace_range(start..=end, &char::from_u32(code).unwrap().to_string());
        }
        output
            .replace("&amp;", "&")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let lines = text.lines();
    match format {
        Format::Html => lines
            .filter(|line| line.starts_with("<tr>"))
            .map(|line| {
                let line = line
                    .trim_start_matches("<tr><td>")
                    .trim_end_matches("</td></tr>");
                line.split("</td><td>").map(decode).collect()
            })
            .collect(),
        _ => {
            let mut rows = vec![];
            let mut inside = false;
            for line in lines {
                if line.starts_with("| --- ") {
                    inside = true;
                } else if !line.starts_with("| ") {
                    inside = false;
                } else if inside {
                    let line = line.trim_start_matches("| ").trim_end_matches(" |");
                    rows.push(line.split(" | ").map(decode).collect());
                }
            }
            rows
        }
    }
}

fn all(text: &str) -> [(Format, String); 3] {
    let saved = load(text).unwrap();
    let document = document(&saved, None);
    [Format::Html, Format::Markdown, Format::Github]
        .map(|format| (format, render(&document, format)))
}

#[test]
fn every_format_shows_the_same_verdict_numbers_and_gaps() {
    for text in [bench(400, false), bench(400, true)] {
        let outputs = all(&text);
        let [html, markdown, github] = outputs
            .each_ref()
            .map(|(format, text)| cells(text, *format));
        assert!(html.len() > 8);
        assert_eq!(html, markdown);
        assert_eq!(html, github);
    }
}

#[test]
fn sections_go_from_correctness_to_times() {
    for (_, text) in all(&bench(400, false)) {
        let at = |heading: &str| text.find(heading).unwrap_or_else(|| panic!("{heading}"));
        assert!(at("Correctness") < at("Conditions"));
        assert!(at("Conditions") < at("Times per iteration"));
        assert!(at("Times per iteration") < at("Sizes"));
        assert!(!text.contains("Failures"));
        for shown in [
            "2.50x",
            "400.000 ns",
            "1.000 µs",
            "faster",
            "1.000e9 byte/s",
        ] {
            assert!(text.contains(shown), "{shown}");
        }
    }
}

#[test]
fn a_failed_run_shows_no_speedup_or_time() {
    for (format, text) in all(&bench(400, true)) {
        assert!(!text.contains("2.50x") && !text.contains("400.000 ns"));
        assert!(text.contains("Failures") && text.contains("mismatch"));
        let rows = cells(&text, format);
        let times: Vec<_> = rows.iter().filter(|row| row.len() == 8).collect();
        assert_eq!(times.len(), 4);
        assert!(
            times
                .iter()
                .all(|row| row[3..].iter().all(|cell| cell == MISSING))
        );
    }
}

#[test]
fn rounding_does_not_change_the_side_that_was_faster() {
    for (ns, word) in [(1001, "slower"), (999, "faster"), (1000, "equal")] {
        let (_, text) = &all(&bench(ns, false))[1];
        assert!(text.contains("1.00x") && text.contains(word), "{ns}");
    }
}

#[test]
fn outside_text_cannot_become_markup() {
    let mut group = OracleGroup::new(HOSTILE);
    group
        .case(HOSTILE, json!(HOSTILE))
        .reference("oracle", |_: &Value| Observation::value(json!("fine")))
        .test_function(HOSTILE, |_| Observation::Error {
            message: HOSTILE.into(),
        });
    let report = serde_json::to_string(&group.check().unwrap()).unwrap();
    for (format, text) in all(&report) {
        for raw in ["<script", "\u{1b}", "\u{202e}"] {
            assert!(!text.contains(raw), "{format:?} contains {raw:?}");
        }
        assert!(text.lines().all(|line| !line.starts_with("::")));
        if format != Format::Html {
            // Details are HTML blocks on one line, where Markdown is not read.
            let mut inline = text.lines().filter(|line| !line.starts_with("<details>"));
            assert!(inline.all(|line| !line.contains("](") && line != "# title"));
            // Every row of a table has the columns of its header.
            let widths = text.lines().filter(|line| line.starts_with("| "));
            assert!(
                widths
                    .map(|line| line.matches(" | ").count())
                    .all(|n| [1, 3, 5].contains(&n))
            );
        }
    }
}

#[test]
fn long_outputs_are_cut_and_the_github_limit_holds() {
    let mut group = OracleGroup::new("long");
    for index in 0..30 {
        group.case(format!("case-{index}"), json!("i".repeat(100_000)));
    }
    group
        .reference("oracle", |_: &Value| {
            Observation::value(json!("a".repeat(100_000)))
        })
        .test_function("target", |_| Observation::value(json!("b".repeat(100_000))));
    let report = serde_json::to_string(&group.check().unwrap()).unwrap();
    let [(_, html), _, (_, github)] = all(&report);
    assert!(html.len() < 100_000 && github.len() < 1024 * 1024);
    assert!(github.contains("10 more failures"));
}

#[test]
fn contradictory_and_empty_reports_are_rejected() {
    let good: Value = serde_json::from_str(&bench(400, false)).unwrap();
    let mut wrong_status = good.clone();
    wrong_status["report"]["status"] = json!("mismatch");
    let mut hidden = good.clone();
    hidden["report"]["preflight"]["cases"][0]["comparisons"][0]["status"] = json!("mismatch");
    let mut empty = good.clone();
    empty["report"]["preflight"]["cases"] = json!([]);
    for broken in [wrong_status, hidden, empty, json!({}), json!([1])] {
        assert!(load(&broken.to_string()).is_err());
    }
    assert!(load("{").is_err());
    assert!(matches!(
        load(&good.to_string()).unwrap().report,
        Saved::Bench(_)
    ));
}

#[test]
fn a_regression_is_listed_after_the_times() {
    let record = |text: &str| {
        let saved = load(text).unwrap();
        let timings = saved.report.timings().unwrap();
        vec![Recorded::new(saved.provenance, timings)]
    };
    let (before, after) = (bench(400, false), bench(800, false));
    let regression = compare_performance(
        &record(&before),
        &record(&after),
        &RegressionConfig::default(),
    )
    .unwrap();
    let document = document(&load(&after).unwrap(), Some(&regression));
    for format in [Format::Html, Format::Markdown] {
        let text = render(&document, format);
        assert!(text.find("Times per iteration") < text.find("Regressions"));
        assert!(text.contains("100.0%"));
        assert!(text.contains("regressed"));
        assert!(text.contains("compiler"), "unrecorded conditions are named");
    }
}
