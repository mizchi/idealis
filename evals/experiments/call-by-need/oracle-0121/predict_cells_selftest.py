import os
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
checker = os.path.join(here, "predict_cells.py")


def result(work, states=1):
    return f"ok status=complete reason=None states={states} generated=2 work={work} trace="


def oracle(name, predicted, work=40, exh="false"):
    probe = f"peak=1 total=1 h256=0 h128=0 exh={exh} memohits=1 saved=1 predicted={predicted} pub=own"
    return f"PROBE {name} | {result(work)} | {probe}\n"


def after(name, work, states=1):
    return f"PROBE {name} | {result(work, states)} | \n"


def run(left, right):
    with tempfile.TemporaryDirectory() as directory:
        paths = []
        for index, content in enumerate((left, right)):
            path = os.path.join(directory, f"{index}.log")
            with open(path, "w") as handle:
                handle.write("".join(content))
            paths.append(path)
        done = subprocess.run([sys.executable, checker, *paths], capture_output=True, text=True)
        return done.returncode, done.stdout.strip().splitlines()[-1]


cases = [
    ("prediction equals after", [oracle("a", 12)], [after("a", 12)], 0),
    ("prediction differs from after", [oracle("a", 12)], [after("a", 13)], 1),
    ("result differs while work agrees", [oracle("a", 12)], [after("a", 12, states=4)], 1),
    ("withheld prediction does not count as compared",
     [oracle("a", 12), oracle("b", "none", exh="true")], [after("a", 12), after("b", 5)], 0),
    ("only withheld predictions", [oracle("b", "none", exh="true")], [after("b", 5)], 1),
    ("compile refusal on both sides is skipped",
     [oracle("a", 12), "PROBE c | compile-error nesting\n"], [after("a", 12), "PROBE c | compile-error nesting\n"], 0),
    ("cell missing on the after side", [oracle("a", 12), oracle("b", 7)], [after("a", 12)], 1),
    ("oracle line without prediction fields",
     ["PROBE a | " + result(5) + " | peak=1 total=1 h256=0 h128=0 exh=false pub=own\n"], [after("a", 5)], 1),
    ("empty logs", [], [], 1),
]
failures = 0
for label, left, right, expected in cases:
    code, last = run(left, right)
    verdict = "ok" if (code == 0) == (expected == 0) else "WRONG"
    failures += verdict == "WRONG"
    print(f"{verdict}: {label}: exit {code}, expected {'0' if expected == 0 else 'nonzero'}: {last}")
print("self-test failures", failures)
sys.exit(1 if failures else 0)
