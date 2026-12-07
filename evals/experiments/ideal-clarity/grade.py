#!/usr/bin/env python3
"""Grade `.ideal` reading-quiz responses against the checker's own verdicts.

The truth is computed by running idealis-check on the quiz models, so no
answer key is stored where a reader could find it.

usage: grade.py CHECKER RUN_DIR
  RUN_DIR holds responses/<reader>.json; writes RUN_DIR/grades.json (new file).
"""

import json
import subprocess
import sys
from pathlib import Path

QUIZ = Path(__file__).resolve().parent / "quiz"
QUESTIONS = {
    "Q1": ("retry.ideal", "RetryPreservesEffect"),
    "Q2": ("retry.ideal", "LostAfterCommit"),
    "Q3": ("retry-union.ideal", "RetryPreservesEffect"),
    "Q4": ("retry-duplicate.ideal", "RetryPreservesEffect"),
    "Q5": ("outbox.ideal", "CommittedIsRecoverable"),
    "Q6": ("outbox-weak-send.ideal", "QueuedEventuallyDelivered"),
    "Q7": ("outbox-keep-pending.ideal", "BothFinalized"),
    "Q8": ("outbox-keep-sent.ideal", "QueuedEventuallyDelivered"),
    "Q9": ("semaphore.ideal", "HeadGetsCapacity"),
    "Q10": ("semaphore-no-grant.ideal", "HeadGetsCapacity"),
    "Q11": ("semaphore-no-capacity.ideal", "EachPermitHasOneHolder"),
    "Q12": ("semaphore.ideal", "HeavyWaitingWithOneFree"),
}
CHOICE = "Q4"


def truth(checker: str) -> dict:
    answers = {}
    for key, (model, question) in QUESTIONS.items():
        result = subprocess.run(
            [checker, "witness", str(QUIZ / model), question],
            capture_output=True,
            text=True,
            check=False,
        )
        try:
            report = json.loads(result.stdout)
        except json.JSONDecodeError:
            answers[key] = "d" if key == CHOICE else "error"
            continue
        verdict = report.get("verdict")
        if key == CHOICE:
            diagnosed = any(
                entry.get("kind") == "declaration_violation"
                for entry in report.get("diagnostics", [])
            )
            if verdict == "violated":
                answers[key] = "a"
            elif verdict == "holds":
                answers[key] = "c" if diagnosed else "b"
            else:
                answers[key] = "unknown"
        else:
            answers[key] = verdict
    return answers


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    checker, run = sys.argv[1], Path(sys.argv[2])
    expected = truth(checker)
    readers = {}
    for path in sorted((run / "responses").glob("*.json")):
        response = json.loads(path.read_text())
        rows = {}
        for key in QUESTIONS:
            given = str(response.get(key, {}).get("answer", "")).strip().lower()
            rows[key] = {"given": given, "expected": expected[key], "correct": given == expected[key]}
        readers[path.stem] = {
            "score": sum(row["correct"] for row in rows.values()),
            "questions": rows,
        }
    output = {"total": len(QUESTIONS), "expected": expected, "readers": readers}
    with (run / "grades.json").open("x") as out:
        json.dump(output, out, ensure_ascii=False, indent=1)
        out.write("\n")
    for name, reader in readers.items():
        print(f"{name}: {reader['score']}/{len(QUESTIONS)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
