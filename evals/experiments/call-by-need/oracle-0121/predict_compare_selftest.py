import os
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
checker = os.path.join(here, "predict_compare.py")
sys.path.insert(0, here)
import predict_compare

FORMS = predict_compare.FORMS
NAMES = predict_compare.names()


def oracle_line(name, predicted=None, exh="false", work=1000):
    value = predict_compare.expected(name) if predicted is None else predicted
    return (
        f"PROBE predicted {name} | ok status=complete reason=None states=1 generated=2 work={work}"
        f" | peak=1 total=1 h256=0 h128=0 exh={exh} memohits=1 saved=1 predicted={value} pub=own\n"
    )


def after_line(name, work=None):
    value = predict_compare.expected(name) if work is None else work
    return f"PROBE predicted {name} | ok status=complete reason=None states=1 generated=2 work={value} | \n"


def run(oracle, after):
    with tempfile.TemporaryDirectory() as directory:
        paths = []
        for index, content in enumerate((oracle, after)):
            path = os.path.join(directory, f"{index}.log")
            with open(path, "w") as handle:
                handle.write("".join(content))
            paths.append(path)
        completed = subprocess.run(
            [sys.executable, checker, *paths], capture_output=True, text=True
        )
        return completed.returncode, completed.stdout.strip().splitlines()[-1]


def good(replace=None):
    oracle, after = [], []
    for name in NAMES:
        oracle.append((replace or {}).get(("o", name)) or oracle_line(name))
        after.append((replace or {}).get(("a", name)) or after_line(name))
    return oracle, after


cases = []
cases.append(("every cell agrees", *good(), 0))
cases.append(("a prediction differs from the formula", *good({("o", "V1-3"): oracle_line("V1-3", predicted=17)}), 1))
cases.append(("after differs from the prediction and the formula", *good({("a", "V2-2"): after_line("V2-2", work=50)}), 1))
missing = good()
cases.append(("a cell is missing on the oracle side", [l for l in missing[0] if " V3-4 " not in l], missing[1], 1))
cases.append(("no prediction although the budget was not exhausted", *good({("o", "V4-6"): oracle_line("V4-6", predicted="none")}), 1))
cases.append(("no prediction when before exhausted its budget", *good({("o", "V4-6"): oracle_line("V4-6", predicted="none", exh="true")}), 0))
cases.append(("both logs empty", [], [], 1))
cases.append(("after log empty", good()[0], [], 1))
failures = 0
for label, oracle, after, expected in cases:
    code, last = run(oracle, after)
    verdict = "ok" if (code == 0) == (expected == 0) else "WRONG"
    failures += verdict == "WRONG"
    print(f"{verdict}: {label}: exit {code}, expected {'0' if expected == 0 else 'nonzero'}: {last}")
print("self-test failures", failures)
sys.exit(1 if failures else 0)
