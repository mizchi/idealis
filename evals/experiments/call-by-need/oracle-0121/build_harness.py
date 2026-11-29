import sys, os
tree, mode = sys.argv[1], sys.argv[2]
assert mode in ("probe", "plain")
predict = len(sys.argv) > 3 and sys.argv[3] == "predict"
assert predict <= (mode == "probe")
here = os.path.dirname(os.path.abspath(__file__))
fn_rt = open(os.path.join(here, "probe_fn_rt.txt")).read()
lib_body = """{
        let summary = crate::probe::summary();
        let published = match summary.published {
            crate::probe::Published::Own => "own".to_string(),
            crate::probe::Published::Hit(code, message) => format!("hit:error code={code} message={message}"),
            crate::probe::Published::Cut(result, work) => format!(
                "cut(hitWork={work:?}):{}",
                probe_describe(&result.map_err(|(code, message)| crate::CoreError {
                    code: Box::leak(code.into_boxed_str()),
                    message,
                }))
            ),
        };
        format!(
            "peak={} total={} h256={} h128={} exh={} pub={published}",
            summary.peak_depth, summary.peak_total, summary.hits_256, summary.hits_128, summary.exhausted
        )
    }"""
def prediction(text, crate):
    text = text.replace(
        'exh={} pub={published}"',
        'exh={} memohits={} saved={} predicted={} pub={published}"',
    )
    return text.replace(
        "summary.hits_128, summary.exhausted",
        "summary.hits_128, summary.exhausted, "
        f"{crate}::predict::summary().memo_hits, {crate}::predict::summary().saved, "
        f"{crate}::predict::reported(summary.hits_256 + summary.hits_128 == 0 && !summary.exhausted)",
    )


def render(text, lib=False):
    if mode == "probe":
        if predict:
            lib_text = prediction(lib_body, "crate")
            rt_text = prediction(fn_rt, "rtlc")
        else:
            lib_text, rt_text = lib_body, fn_rt
        begin = "crate::probe::begin();" if lib else "rtlc::probe::begin();"
        text = text.replace("PROBE_FN", rt_text).replace("PROBE_BEGIN", begin)
        text = text.replace("PROBE_LINE_BODY", lib_text)
    else:
        text = text.replace("PROBE_FN", "fn probe_line() -> String {\n    String::new()\n}").replace("PROBE_BEGIN", "")
        text = text.replace("PROBE_LINE_BODY", "String::new()")
    return text.replace("PROBE_LINE", "probe_line()") if not lib else text
w = lambda rel, content: open(os.path.join(tree, rel), "w").write(content)
w("crates/rtla-compiler/tests/oracle_probe.rs", render(open(os.path.join(here, "harness_a.rs.txt")).read()))
w("crates/rtlc/tests/oracle_probe_deep.rs", render(open(os.path.join(here, "harness_b.rs.txt")).read()))
if predict or mode == "plain":
    w("crates/rtla-compiler/tests/predicted_cells.rs", render(open(os.path.join(here, "harness_e.rs.txt")).read()))
w("crates/rtlc/tests/oracle_probe_parallel.rs", render(open(os.path.join(here, "harness_d.rs.txt")).read()))
import shutil
root = os.environ["WORKTREE"]
path = os.path.join(tree, "crates/rtlc/src/safety_definition_tests.rs")
shutil.copy(os.path.join(root, "crates/rtlc/src/safety_definition_tests.rs"), path)
open(path, "a").write(render(open(os.path.join(here, "harness_c.rs.txt")).read(), lib=True))
