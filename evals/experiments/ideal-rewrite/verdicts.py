#!/usr/bin/env python3
"""Record or compare the verdicts of models before and after a rewrite (plan 0164).

usage:
  verdicts.py record CHECKER OUT.json [ROOT ...]
  verdicts.py compare BEFORE.json AFTER.json [--map OLD=NEW ...]

record runs `CHECKER MODEL --checker all` on every model under the roots
(.ideal, .model, .project.json; default: the plan's targets) and stores, per
model, each question's verdict and coverage kind per checker, the diagnostic
kinds, and the sha256 of `CHECKER generate MODEL ir`. A model that does not
load stores its error. OUT.json is created, never overwritten.

compare matches models by relative path (or --map) and lists every question
whose verdicts differ. A model only in AFTER is listed as not in BEFORE: it was
never compared, so record a new BEFORE that includes it. Exit 1 if any
verdict differs, a model is missing, or a model is not in BEFORE.
"""

import hashlib
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
TARGETS = [
    "examples/model-patterns",
    "spec/models",
    "spec/toolchain.ideal",
    "fixtures",
    "evals/experiments/ideal-clarity",
]
SUFFIXES = (".ideal", ".model", ".project.json")
TIMEOUT = 600


def models(roots: list[str]) -> list[Path]:
    found = []
    for root in roots:
        path = ROOT / root
        candidates = [path] if path.is_file() else sorted(path.rglob("*"))
        for file in candidates:
            if file.is_file() and file.name.endswith(SUFFIXES) and "/target/" not in str(file):
                found.append(file)
    return found


def run(args: list[str]) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=TIMEOUT, stdin=subprocess.DEVNULL, check=False)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(args, -1, "", "timeout")


def record_one(checker: str, model: Path) -> tuple[str, dict]:
    name = str(model.relative_to(ROOT))
    result = run([checker, str(model), "--checker", "all"])
    try:
        reports = json.loads(result.stdout)
    except json.JSONDecodeError:
        error = (result.stderr or result.stdout).strip().replace(str(model), "<model>")
        return name, {"error": error.splitlines()[0] if error else f"exit {result.returncode}"}
    questions = {}
    for report in reports:
        answers = {}
        for answer in report.get("answers", []):
            answers[answer["checker"]] = {
                "verdict": answer.get("verdict"),
                "coverage": (answer.get("coverage") or {}).get("kind"),
                "diagnostics": sorted({d["kind"] for d in answer.get("diagnostics", [])}),
            }
        unsupported = sorted(u.get("checker", "") for u in report.get("unsupported", []))
        questions[report["question"]] = {"answers": answers, "unsupported": unsupported}
    ir = run([checker, "generate", str(model), "ir"])
    digest = hashlib.sha256(ir.stdout.encode()).hexdigest() if ir.returncode == 0 else None
    return name, {"questions": questions, "ir": digest}


def record(checker: str, out: Path, roots: list[str]) -> None:
    targets = models(roots or TARGETS)
    with ThreadPoolExecutor(max_workers=8) as pool:
        results = dict(pool.map(lambda m: record_one(checker, m), targets))
    with out.open("x") as handle:
        json.dump(results, handle, ensure_ascii=False, indent=1, sort_keys=True)
        handle.write("\n")
    errors = sum("error" in r for r in results.values())
    print(f"{len(results)} models, {errors} without verdicts")


def verdicts(entry: dict) -> dict:
    if "error" in entry:
        return {"<load>": "error"}
    return {
        q: {c: (a["verdict"], a["coverage"], tuple(a["diagnostics"])) for c, a in v["answers"].items()}
        for q, v in entry["questions"].items()
    }


def compare(before: Path, after: Path, mapping: dict[str, str]) -> int:
    old, new = json.loads(before.read_text()), json.loads(after.read_text())
    differences = 0
    for name, entry in sorted(old.items()):
        target = mapping.get(name, name)
        if target not in new:
            print(f"missing: {name} -> {target}")
            differences += 1
            continue
        a, b = verdicts(entry), verdicts(new[target])
        for question in sorted(set(a) | set(b)):
            if a.get(question) != b.get(question):
                print(f"differs: {name} {question}: {a.get(question)} -> {b.get(question)}")
                differences += 1
    targets = {mapping.get(name, name) for name in old}
    unmatched = sorted(name for name in new if name not in targets)
    for name in unmatched:
        print(f"not in BEFORE: {name}")
    print(f"{len(old)} models compared, {differences} differences, {len(unmatched)} not in BEFORE")
    return 1 if differences or unmatched else 0


def main() -> int:
    args = sys.argv[1:]
    if len(args) >= 3 and args[0] == "record":
        record(args[1], Path(args[2]), args[3:])
        return 0
    if len(args) >= 3 and args[0] == "compare":
        mapping = {}
        rest = args[3:]
        while rest[:1] == ["--map"]:
            old, new = rest[1].split("=", 1)
            mapping[old] = new
            rest = rest[2:]
        return compare(Path(args[1]), Path(args[2]), mapping)
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
