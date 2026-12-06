"""Plan 0146: the cost of a law's examples apart from claim model checking.

usage: python3 evals/experiments/law-examples/cost.py <out-dir>

<out-dir> must not exist yet: a run is never overwritten.

Run from the repository root after release builds of
crates/idealis-check and evals/experiments/law-examples/rust. Both binaries
are copied to a temporary directory first, so the measured binaries stay
frozen. For every specification, a version without its `rejects` / `admits`
blocks (B) and the original (C) are written to temporary directories next
to copies of the sibling .ideal files, and `law-check` is run in the order
B, C, C, B. Each run is one discarded execution and 20 timed executions.
The 1-minute load average is recorded every 2 seconds. A set whose maximum
load exceeds 8 is kept but not used; at most two more sets are measured.
"""

import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time

SPECS = [
    ("library", "fixtures/law-examples/library/spec.ideal"),
    ("microblog", "examples/model-patterns/worker-microblog/spec.ideal"),
]
MAX_STATES = "200000"
SAMPLES = 20
ORDER = ["B", "C", "C", "B"]
LOAD_LIMIT = 8.0
MAX_SETS = 3
SCALES = [1, 10, 100]

CHECK = "crates/idealis-check/target/release/idealis-check"
EVAL = "evals/experiments/law-examples/rust/target/release/idealis-law-examples-eval"
CASES = "fixtures/law-examples/cases.json"

EXAMPLE = re.compile(r'^[ \t]*(rejects|admits)[ \t]+"', re.M)


def strip(text):
    """Remove every `rejects "..." { ... }` / `admits "..." { ... }` block."""
    out, pos, count = [], 0, 0
    for match in EXAMPLE.finditer(text):
        if match.start() < pos:
            continue
        i = text.index('"', match.end())  # closing quote of the name
        i = text.index("{", i)
        depth = 0
        while True:
            c = text[i]
            if c == '"':
                i = text.index('"', i + 1)
            elif c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    break
            i += 1
        end = i + 1
        if end < len(text) and text[end] == "\n":
            end += 1
        out.append(text[pos : match.start()])
        pos = end
        count += 1
    out.append(text[pos:])
    return "".join(out), count


def prepare(work, name, spec):
    """Write B (stripped) and C (original) copies; return their spec paths."""
    source = os.path.dirname(spec)
    paths, stripped = {}, 0
    for variant in ("B", "C"):
        target = os.path.join(work, name, variant)
        os.makedirs(target)
        for entry in os.listdir(source):
            if entry.endswith(".ideal"):
                shutil.copy(os.path.join(source, entry), target)
        path = os.path.join(target, os.path.basename(spec))
        if variant == "B":
            with open(spec) as f:
                text, stripped = strip(f.read())
            with open(path, "w") as f:
                f.write(text)
        paths[variant] = path
    return paths, stripped


class LoadWatch:
    def __init__(self):
        self.samples, self._stop = [], threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _run(self):
        while not self._stop.is_set():
            raw = subprocess.run(
                ["sysctl", "-n", "vm.loadavg"], capture_output=True, text=True
            ).stdout
            self.samples.append({"t": time.time(), "load1": float(raw.split()[1])})
            self._stop.wait(2)

    def __enter__(self):
        self._thread.start()
        return self

    def __exit__(self, *_):
        self._stop.set()
        self._thread.join()


def law_check(binary, spec):
    start = time.perf_counter()
    done = subprocess.run(
        [binary, "law-check", spec, "--max-states", MAX_STATES],
        capture_output=True,
        text=True,
    )
    return time.perf_counter() - start, done.returncode, done.stdout


def statuses(stdout):
    """The overall status, each law's status and its example count."""
    try:
        report = json.loads(stdout)
    except json.JSONDecodeError:
        return None
    return {
        "status": report.get("status"),
        "laws": {
            rule["id"]: {
                "status": rule.get("status"),
                "examples": rule["law"]["examples"]["status"],
                "count": len(rule["law"]["examples"]["examples"]),
            }
            for rule in report.get("rules", [])
            if rule.get("law") is not None
        },
    }


def measure_set(binary, prepared):
    runs = []
    with LoadWatch() as watch:
        for name, (paths, _) in prepared.items():
            for variant in ORDER:
                law_check(binary, paths[variant])  # discarded
                times, codes = [], set()
                start = time.time()
                for _ in range(SAMPLES):
                    seconds, code, stdout = law_check(binary, paths[variant])
                    times.append(seconds)
                    codes.add(code)
                runs.append(
                    {
                        "spec": name,
                        "variant": variant,
                        "median": statistics.median(times),
                        "times": times,
                        "exitCodes": sorted(codes),
                        "statuses": statuses(stdout),
                        # Wall-clock bounds of the timed executions, to
                        # align with the load samples in load.json.
                        "start": start,
                        "end": time.time(),
                    }
                )
    max_load = max(s["load1"] for s in watch.samples)
    per_spec = {}
    for name in prepared:
        b = [r["median"] for r in runs if r["spec"] == name and r["variant"] == "B"]
        c = [r["median"] for r in runs if r["spec"] == name and r["variant"] == "C"]
        per_spec[name] = {
            "b": statistics.median(b),
            "c": statistics.median(c),
            "d": statistics.median(c) - statistics.median(b),
            "bSpread": abs(b[0] - b[1]),
        }
    return {
        "runs": runs,
        "load": watch.samples,
        "maxLoad": max_load,
        "used": max_load <= LOAD_LIMIT,
        "perSpec": per_spec,
        "dTotal": sum(s["d"] for s in per_spec.values()),
    }


def main():
    out = sys.argv[1]
    # A run is never overwritten: a retry needs a new output directory.
    os.makedirs(out)
    frozen = tempfile.mkdtemp(prefix="law-cost-bin-")
    check = shutil.copy(CHECK, os.path.join(frozen, "idealis-check"))
    evaluator = shutil.copy(EVAL, os.path.join(frozen, "idealis-law-examples-eval"))
    work = tempfile.mkdtemp(prefix="law-cost-spec-")
    prepared = {name: prepare(work, name, spec) for name, spec in SPECS}

    sets, decided = [], None
    for _ in range(MAX_SETS):
        measured = measure_set(check, prepared)
        sets.append(measured)
        print(
            f"set {len(sets)}: maxLoad {measured['maxLoad']:.2f} "
            f"dTotal {measured['dTotal'] * 1000:.1f} ms",
            file=sys.stderr,
        )
        if measured["used"]:
            decided = len(sets) - 1
            break

    timing = {}
    for scale in SCALES:
        done = subprocess.run(
            [evaluator, "--timing", CASES, "--scale", str(scale)],
            capture_output=True,
            text=True,
            check=True,
        )
        timing[str(scale)] = json.loads(done.stdout)

    with open(os.path.join(out, "load.json"), "x") as f:
        json.dump([s["load"] for s in sets], f, indent=1)
        f.write("\n")
    for s in sets:
        del s["load"]
    result = {
        "plan": "0146",
        "samples": SAMPLES,
        "order": ORDER,
        "maxStates": int(MAX_STATES),
        "loadLimit": LOAD_LIMIT,
        "strippedBlocks": {name: p[1] for name, p in prepared.items()},
        "sets": sets,
        "decidedSet": decided,
        "timing": timing,
    }
    with open(os.path.join(out, "cost.json"), "x") as f:
        json.dump(result, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
