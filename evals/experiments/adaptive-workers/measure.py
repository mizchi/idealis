"""Compares several workers with one, before and after plan 0182.

    RUNS=15 measure.py BASE NEW models [NAME ...]
    RUNS=15 measure.py BASE NEW first [NAME ...]
    RUNS=15 measure.py BASE NEW second [NAME ...]
    RUNS=15 measure.py BASE NEW third [NAME ...]

`models` are the inputs that chose the thresholds. `first` are the files in the
first table of the plan, relative to the root of the repository, `second` those
in `models/` and `third` those in `third/`. BASE and NEW run with 2 and 4
workers and NEW with one, in turns; inputs of less than 50 ms run three times as
often. Prints the shortest times as ratios to one worker and to BASE, and
whether the criteria of the plan hold. The shortest, because medians of equal
runs differed by 13 %. Run it on an otherwise idle machine.
"""

import collections
import json
import os
import pathlib
import re
import sys

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "parallel-successors"))
import measure  # noqa: E402

GRID = r"""---- MODULE S ----
EXTENDS Naturals
VARIABLES a, b, c
Init == a = 0 /\ b = 0 /\ c = 0
Next == \/ a' = (a + 1) % SIDE /\ UNCHANGED <<b, c>>
        \/ b' = (b + 1) % SIDE /\ UNCHANGED <<a, c>>
        \/ c' = (c + 1) % SIDE /\ UNCHANGED <<a, b>>
Inv == \A i \in 1..3 : a + b + c < 10000
===="""

COSTS = r"""---- MODULE S ----
EXTENDS Naturals
VARIABLES a, b, c
Init == a = 0 /\ b = 0 /\ c = 0
G(x) == \A q \in 1..GUARD : x + q > 0
Next == \/ G(a + b) /\ a' = (a + 1) % SIDE /\ UNCHANGED <<b, c>>
        \/ G(b + c) /\ b' = (b + 1) % SIDE /\ UNCHANGED <<a, c>>
        \/ G(c + a) /\ c' = (c + 1) % SIDE /\ UNCHANGED <<a, b>>
Inv == \A q \in 1..INVARIANT : a + b + c + q < 10000
===="""

PLAIN = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE"
MODELS = {name: measure.MODELS[name] for name in ("counters", "queue", "lamport", "noinv")}
MODELS |= {f"grid{side}": (GRID.replace("SIDE", str(side)), PLAIN) for side in (8, 16, 32, 64)}
for managers in (3, 4, 5, 6):
    source, config = measure.MODELS["twophase"]
    chosen = ",".join(map(str, range(1, managers + 1)))
    MODELS[f"two{managers}"] = source, re.sub(r"\{.*\}", "{" + chosen + "}", config)
for side in (12, 40):
    for guard, invariant in ((1, 1), (4, 1), (16, 1), (1, 32)):
        source = COSTS.replace("SIDE", str(side)).replace("GUARD", str(guard))
        MODELS[f"s{side}g{guard}i{invariant}"] = (
            source.replace("INVARIANT", str(invariant)), PLAIN)


def request(source, config, workers, **bounds):
    return json.dumps({"version": 1, "request": dict(
        kind="check-tla", source=source, config=config, irVersion=2, workers=workers,
        bounds=bounds)}) + "\n"


def model_requests(*names):
    bounds = dict(maxDepth=200, maxStates=2_000_000, maxWork=4_000_000_000)
    for name in names or MODELS:
        yield name, lambda workers, name=name: request(*MODELS[name], workers, **bounds)


def file_requests(paths, **bounds):
    for config in map(pathlib.Path, paths):
        stems = [one for one in config.parent.glob("*.tla") if config.stem.startswith(one.stem)]
        source = max(stems, key=lambda one: len(one.stem)).read_text(errors="replace")
        text = config.read_text()
        yield config.stem, lambda workers, s=source, c=text: request(s, c, workers, **bounds)


def first_requests(*names):
    plan = (HERE.parents[1] / "plans/0182-adaptive-workers.md").read_text()
    table = plan.split("## 確認用の入力")[1].split("\n## ")[0]
    paths = re.findall(r"^\| `(\S+\.cfg)`", table, re.M)
    paths = [one for one in paths if not names or pathlib.Path(one).stem in names]
    return file_requests(paths, maxDepth=200, maxStates=60_000, maxWork=15_000_000)


def folder_requests(folder, *names):
    paths = [one for one in sorted((HERE / folder).glob("*.cfg")) if not names or one.stem in names]
    return file_requests(paths, maxDepth=1000, maxStates=300_000, maxWork=400_000_000)


def main(base, new, mode, *rest):
    requests = dict(
        models=model_requests, first=first_requests,
        second=lambda *names: folder_requests("models", *names),
        third=lambda *names: folder_requests("third", *names))[mode](*rest)
    failures = 0
    for name, line in requests:
        times, memory = collections.defaultdict(list), collections.defaultdict(float)
        runs = int(os.environ.get("RUNS", 15))
        done = 0
        while done < runs * (3 if done and min(times[new, 1]) < 50 else 1):
            turns = [(new, 1), (base, 2), (new, 2), (base, 4), (new, 4)]
            for path, workers in turns if done % 2 else turns[::-1]:
                took, resident, result = measure.run(path, line(workers))
                times[path, workers].append(took)
                memory[path, workers] = max(memory[path, workers], resident)
            done += 1
        best = {key: min(value) for key, value in times.items()}
        one = best[new, 1]
        for workers in (2, 4):
            before, after = best[base, workers], best[new, workers]
            space = memory[new, workers] / memory[base, workers]
            broken = [reason for reason, holds in (
                ("slower than both", after <= 1.10 * max(one, before)),
                ("still slower than one worker", before <= 1.20 * one or after <= 1.10 * one),
                ("lost its gain", before > 0.80 * one or after <= 1.10 * before),
                ("memory", space <= 1.10)) if not holds]
            failures += bool(broken)
            print(f"{name:20}.{workers} {result['states']:7} one {one:7.1f} ms  before x{before / one:.2f}"
                  f"  after x{after / one:.2f}  after/before x{after / before:.2f}  rss x{space:.2f}",
                  ", ".join(broken) or "ok", flush=True)
    print("failures", failures)


if __name__ == "__main__":
    main(*sys.argv[1:])
