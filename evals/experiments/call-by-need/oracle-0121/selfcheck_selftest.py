import os
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
checker = os.path.join(here, "selfcheck.py")

own = "ok status=complete reason=None states=1 generated=2 work=5"
more_work = "ok status=complete reason=None states=1 generated=2 work=9"
other_verdict = "ok status=bounded reason=work states=1 generated=2 work=5"
hit = (
    "peak=301 total=301 h256=3 h128=0 exh=false "
    "pub=hit:error code=protocol message=Safety evaluation nesting exceeds 256"
)
more_generated = "ok status=complete reason=None states=1 generated=7 work=5"
other_shape = "ok status=complete reason=None states=4 generated=9 depth=3 work=77"
other_trace = "ok status=complete reason=None states=1 generated=2 work=5 trace=[Int(\"1\")]"
hit_cut_complete = (
    "peak=301 total=301 h256=3 h128=0 exh=false "
    "pub=cut(hitWork=None):ok status=complete reason=None states=1 generated=2 depth=0 work=5"
)
clean = "peak=3 total=3 h256=0 h128=0 exh=false pub=own"
predicted_clean = "peak=3 total=3 h256=0 h128=0 exh=false memohits=2 saved=9 predicted=11 pub=own"
predicted_none = "peak=3 total=3 h256=0 h128=0 exh=true memohits=2 saved=9 predicted=none pub=own"
refusal = "err code=protocol message=Safety evaluation nesting exceeds 256"


def line(name, *parts):
    return "PROBE " + " | ".join([name, *parts]) + "\n"


def run(real, oracle):
    with tempfile.TemporaryDirectory() as directory:
        paths = []
        for index, content in enumerate((real, oracle)):
            path = os.path.join(directory, f"{index}.log")
            with open(path, "w") as handle:
                handle.write("".join(content))
            paths.append(path)
        completed = subprocess.run(
            [sys.executable, checker, *paths], capture_output=True, text=True
        )
        return completed.returncode, completed.stdout.strip()


cases = [
    ("agreeing cells", [line("a", own), line("b", refusal)],
     [line("a", own, clean), line("b", own, hit)], 0),
    ("check response without a probe on the oracle side", [line("a", own)],
     [line("a", own)], 1),
    ("same log on both sides", [line("a", own), line("b", refusal)],
     [line("a", own), line("b", refusal)], 1),
    ("compile refusal on both sides without a probe",
     [line("a", "compile-error nesting exceeds 40")],
     [line("a", "compile-error nesting exceeds 40")], 0),
    ("compile refusal differing between the sides",
     [line("a", "compile-error nesting exceeds 40")],
     [line("a", "compile-error other")], 1),
    ("compile refusal on the oracle side, check response on the real side",
     [line("a", own)], [line("a", "compile-error nesting exceeds 40")], 1),
    ("probe part with memo prediction fields", [line("a", own)],
     [line("a", own, predicted_clean)], 0),
    ("probe part with an unavailable prediction", [line("a", own)],
     [line("a", own, predicted_none)], 0),
    ("probe part with a malformed prediction", [line("a", own)],
     [line("a", own, predicted_clean.replace("predicted=11", "predicted=blue"))], 1),
    ("probe part with a prediction cut short", [line("a", own)],
     [line("a", own, "peak=3 total=3 h256=0 h128=0 exh=false memohits=2 pub=own")], 1),
    ("oracle side has no cells", [line("a", own)], [], 1),
    ("real side has no cells", [], [line("a", own, clean)], 1),
    ("both sides empty", [], [], 1),
    ("cell missing on the oracle side", [line("a", own), line("b", own)],
     [line("a", own, clean)], 1),
    ("cell missing on the real side", [line("a", own)],
     [line("a", own, clean), line("b", own, clean)], 1),
    ("same cell, different response", [line("a", refusal)],
     [line("a", own, clean)], 1),
    ("hit published as a different response", [line("a", own)],
     [line("a", own, hit)], 1),
    ("probe line cannot be parsed", [line("a", own)], [line("a", own, "garbage")], 1),
    ("only truncated lines on both sides", ["PROBE truncated\n"], ["PROBE truncated\n"], 1),
    ("truncated line next to valid cells", [line("a", own), "PROBE truncated\n"],
     [line("a", own, clean)], 1),
    ("probe line without a response", ["PROBE a\n"], ["PROBE a\n"], 1),
    ("probe part with the wrong fields", [line("a", own)],
     [line("a", own, "peak=1 total=1")], 1),
    ("duplicate cell on the real side, mismatch first", [line("a", refusal), line("a", own)],
     [line("a", own, clean)], 1),
    ("duplicate cell on the oracle side, match first",
     [line("a", own)], [line("a", own, clean), line("a", refusal, clean)], 1),
    ("sequential cell differing only in work", [line("a", more_work)],
     [line("a", own, clean)], 1),
    ("parallel cell differing only in work", [line("parallel-a", more_work)],
     [line("parallel-a", own, clean)], 0),
    ("parallel cell differing in verdict", [line("parallel-a", other_verdict)],
     [line("parallel-a", own, clean)], 1),
    ("parallel cell differing in error message", [line("parallel-a", refusal)],
     [line("parallel-a", "err code=protocol message=other", clean)], 1),
    ("empty response on both sides", ["PROBE a | \n"], ["PROBE a | \n"], 1),
    ("empty response on the real side only", ["PROBE a | \n"], [line("a", own, clean)], 1),
    ("empty response in front of a probe part", [line("a", own)], [line("a", "", clean)], 1),
    ("parallel messages differing after work=",
     [line("parallel-a", "err code=protocol message=unexpected work=blue")],
     [line("parallel-a", "err code=protocol message=unexpected work=red", clean)], 1),
    ("sequential messages differing after work=",
     [line("a", "err code=protocol message=unexpected work=blue")],
     [line("a", "err code=protocol message=unexpected work=red", clean)], 1),
    ("parallel messages equal and containing work=",
     [line("parallel-a", "err code=protocol message=unexpected work=red")],
     [line("parallel-a", "err code=protocol message=unexpected work=red", clean)], 0),
    ("depth-hit parallel cell differing only in generated",
     [line("parallel-a", more_generated)],
     [line("parallel-a", own, hit_cut_complete)], 0),
    ("depth-hit parallel cell differing in states, depth and work",
     [line("parallel-a", other_shape)],
     [line("parallel-a", own, hit_cut_complete)], 0),
    ("depth-hit parallel cell differing in the trace",
     [line("parallel-a", other_trace)],
     [line("parallel-a", own, hit_cut_complete)], 1),
    ("depth-hit parallel cell differing in the verdict",
     [line("parallel-a", other_verdict)],
     [line("parallel-a", own, hit_cut_complete)], 1),
    ("depth-hit parallel cell published as an error, real differs in message",
     [line("parallel-a", "err code=protocol message=other")],
     [line("parallel-a", own, hit)], 1),
    ("depth-hit sequential cell differing only in generated",
     [line("a", more_generated)], [line("a", own, hit_cut_complete)], 1),
    ("parallel cell without a hit differing only in generated",
     [line("parallel-a", more_generated)], [line("parallel-a", own, clean)], 1),
]
failures = 0
for label, real, oracle, expected in cases:
    code, output = run(real, oracle)
    verdict = "ok" if (code == 0) == (expected == 0) else "WRONG"
    if verdict == "WRONG":
        failures += 1
    print(f"{verdict}: {label}: exit {code}, expected {'0' if expected == 0 else 'nonzero'}: {output.splitlines()[-1]}")
print("self-test failures", failures)
sys.exit(1 if failures else 0)
