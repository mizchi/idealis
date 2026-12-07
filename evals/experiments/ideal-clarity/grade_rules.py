#!/usr/bin/env python3
"""Grade `.ideal` rules-quiz responses against the checker's own answers.

usage: grade_rules.py CHECKER RUN_DIR
  RUN_DIR holds rules/<reader>.json; writes RUN_DIR/rules-grades.json (new file).
"""

import json
import subprocess
import sys
from pathlib import Path

RULES = Path(__file__).resolve().parent / "rules"
QUESTIONS = {
    "R1": ("gate.ideal", "BothKeys", "reference"),
    "R2": ("window.ideal", "ServedWeak", "rprob"),
    "R3": ("window.ideal", "ServedStrong", "rprob"),
    "R4": ("chain.ideal", "Last", "reference"),
    "R5": ("chain.ideal", "Last", "sat"),
    "R6": ("tag.ideal", "MarkKeepsTag", "reference"),
    "R7": ("tag.ideal", "OneLabel", "reference"),
}


def check(checker: str, model: str, question: str, engine: str, expect=None):
    args = [checker, str(RULES / model), "--checker", engine, "--question", question]
    if expect:
        args += ["--expect", expect]
    result = subprocess.run(args, capture_output=True, text=True, check=False)
    answer = json.loads(result.stdout)[0]["answers"][0]
    return result.returncode, answer


def truth(checker: str) -> dict:
    answers = {}
    for key, (model, question, engine) in QUESTIONS.items():
        answers[key] = check(checker, model, question, engine)[1]["verdict"]
    code, answer = check(checker, "tag.ideal", "MarkKeepsTag", "explicit", "holds")
    diagnosed = any(
        entry.get("kind") == "declaration_violation"
        for entry in answer.get("diagnostics", [])
    )
    answers["R8"] = {0: "a" if diagnosed else "b", 1: "c", 3: "d"}.get(code, "other")
    return answers


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    checker, run = sys.argv[1], Path(sys.argv[2])
    expected = truth(checker)
    readers = {}
    for path in sorted((run / "rules").glob("*.json")):
        response = json.loads(path.read_text())
        rows = {}
        for key in expected:
            given = str(response.get(key, {}).get("answer", "")).strip().lower()
            rows[key] = {"given": given, "expected": expected[key], "correct": given == expected[key]}
        readers[path.stem] = {"score": sum(row["correct"] for row in rows.values()), "questions": rows}
    output = {"total": len(expected), "expected": expected, "readers": readers}
    with (run / "rules-grades.json").open("x") as out:
        json.dump(output, out, ensure_ascii=False, indent=1)
        out.write("\n")
    for name, reader in readers.items():
        print(f"{name}: {reader['score']}/{len(expected)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
