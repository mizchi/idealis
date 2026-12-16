#!/usr/bin/env python3
"""Time one model per checker and question, or a corpus per model (issue #287).

usage:
  timings.py questions CHECKER MODEL OUT.tsv   one run per checker x question
  timings.py corpus BEFORE AFTER OUT.tsv [ROOT ...]  `--checker all` per model (directory or file), both in turn
  timings.py diff OUT.tsv                       corpus models >5% and >0.2 s slower
  timings.py answers BEFORE.json AFTER.json     `--checker all` answers that differ

Runs are sequential so that the wall times do not share the machine. OUT is
created, never overwritten.
"""

import json
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CHECKERS = ["reference", "explicit", "sat", "rprob"]
CORPUS = ["examples", "fixtures"]
SUFFIXES = (".ideal", ".model", ".project.json")
TIMEOUT = 1800


def timed(args: list[str]) -> tuple[float, subprocess.CompletedProcess]:
    start = time.perf_counter()
    try:
        result = subprocess.run(args, capture_output=True, text=True, timeout=TIMEOUT, stdin=subprocess.DEVNULL, check=False)
    except subprocess.TimeoutExpired:
        result = subprocess.CompletedProcess(args, -1, "", "timeout")
    return time.perf_counter() - start, result


def questions(checker: str, model: Path) -> list[str]:
    report = json.loads(subprocess.run([checker, "capabilities", str(model)], capture_output=True, text=True, check=True).stdout)
    return [q["question"]["name"] for q in report["questions"]]


def answers(stdout: str) -> str:
    try:
        reports = json.loads(stdout)
    except json.JSONDecodeError:
        return "no-json"
    cells = []
    for report in reports:
        for a in report.get("answers", []):
            kinds = ",".join(sorted({d["kind"] for d in a.get("diagnostics", [])}))
            cells.append(f"{a.get('verdict')}/{(a.get('coverage') or {}).get('kind')}/{kinds}")
    return ";".join(cells)


def run_questions(checker: str, model: Path, out: Path) -> None:
    with out.open("x") as handle:
        handle.write("checker\tquestion\tseconds\tanswer\n")
        for name in CHECKERS:
            for question in questions(checker, model):
                seconds, result = timed([checker, str(model), "--checker", name, "--question", question])
                line = f"{name}\t{question}\t{seconds:.2f}\t{answers(result.stdout)}"
                print(line, flush=True)
                handle.write(line + "\n")
                handle.flush()


def corpus_models(roots: list[str]) -> list[Path]:
    found = []
    for root in roots:
        if (ROOT / root).is_file():
            found.append(ROOT / root)
            continue
        for file in sorted((ROOT / root).rglob("*")):
            if file.is_file() and file.name.endswith(SUFFIXES) and "/target/" not in str(file) and "node_modules" not in str(file):
                found.append(file)
    return found


def run_corpus(before: str, after: str, out: Path, roots: list[str]) -> None:
    """Both binaries on each model in turn, so that both see the same load."""
    with out.open("x") as handle:
        handle.write("model\tbefore\tafter\texit_before\texit_after\n")
        for model in corpus_models(roots or CORPUS):
            old, old_result = timed([before, str(model), "--checker", "all"])
            new, new_result = timed([after, str(model), "--checker", "all"])
            line = f"{model.relative_to(ROOT)}\t{old:.3f}\t{new:.3f}\t{old_result.returncode}\t{new_result.returncode}"
            print(line, flush=True)
            handle.write(line + "\n")
            handle.flush()


def diff(path: Path) -> int:
    rows = [line.split("\t") for line in path.read_text().splitlines()[1:]]
    slower = 0
    for model, old, new, *_ in rows:
        a, b = float(old), float(new)
        if b > a * 1.05 and b - a > 0.2:
            print(f"slower: {model} {a:.2f}s -> {b:.2f}s")
            slower += 1
    exits = [row[0] for row in rows if row[3] != row[4]]
    for model in exits:
        print(f"exit differs: {model}")
    total = (sum(float(row[1]) for row in rows), sum(float(row[2]) for row in rows))
    print(f"{len(rows)} models, {slower} slower; total {total[0]:.1f}s -> {total[1]:.1f}s")
    return 0


def cells(path: Path) -> dict[tuple[str, str], tuple]:
    found = {}
    for report in json.loads(path.read_text()):
        for a in report.get("answers", []):
            found[(report["question"], a["checker"])] = (
                a.get("verdict"),
                (a.get("coverage") or {}).get("kind"),
                tuple(sorted({d["kind"] for d in a.get("diagnostics", [])})),
            )
    return found


def compare_answers(before: Path, after: Path) -> int:
    old, new = cells(before), cells(after)
    differ = [key for key in sorted(set(old) | set(new)) if old.get(key) != new.get(key)]
    for key in differ:
        print(f"differs: {key[0]} {key[1]}: {old.get(key)} -> {new.get(key)}")
    print(f"{len(set(old) | set(new))} answers, {len(differ)} differ")
    return 1 if differ else 0


def main() -> int:
    args = sys.argv[1:]
    if len(args) == 4 and args[0] == "questions":
        run_questions(args[1], Path(args[2]), Path(args[3]))
    elif len(args) >= 4 and args[0] == "corpus":
        run_corpus(args[1], args[2], Path(args[3]), args[4:])
    elif len(args) == 2 and args[0] == "diff":
        return diff(Path(args[1]))
    elif len(args) == 3 and args[0] == "answers":
        return compare_answers(Path(args[1]), Path(args[2]))
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
