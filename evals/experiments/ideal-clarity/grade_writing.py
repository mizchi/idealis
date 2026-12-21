#!/usr/bin/env python3
"""Grade `.ideal` models written by readers against the reference models.

usage: grade_writing.py CHECKER RUN_DIR [SET]
  SET is a task directory beside this script (default: writing).
  RUN_DIR holds models/<reader>/<task>.ideal; writes RUN_DIR/writing-grades.json
  (new file). Each model gets SET/reference/hidden-<task>.ideal appended and
  is checked with rprob; every question of the reference (its own properties,
  the hidden ones and Declarations) must get the reference's verdict. A model
  that does not parse, or lacks a question, scores 0 for those questions.
  A task whose reference is a directory SET/reference/<task>/ is a project:
  the reader writes models/<reader>/<task>/, the hidden properties are
  appended to its system.ideal and model.project.json is checked.
"""

import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
WRITING = HERE / "writing"
TASKS = ["loans", "retry", "jobs", "access"]


PROJECT_TOP = "system.ideal"
PROJECT = "model.project.json"


def verdicts(checker: str, source: str) -> tuple[dict, str]:
    with tempfile.NamedTemporaryFile("w", suffix=".ideal", delete=False) as file:
        file.write(source)
        path = file.name
    try:
        return run(checker, path)
    finally:
        Path(path).unlink()


def project_verdicts(checker: str, task: str, directory: Path) -> tuple[dict, str]:
    # writing5 (0172): a composition is its root model, system.ideal, with
    # instance and connect; earlier sets check model.project.json.
    legacy = (WRITING / "reference" / task / PROJECT).exists()
    if not (directory / PROJECT_TOP).exists() or (legacy and not (directory / PROJECT).exists()):
        return {}, "missing"
    with tempfile.TemporaryDirectory() as scratch:
        copy = Path(scratch) / task
        shutil.copytree(directory, copy)
        top = copy / PROJECT_TOP
        top.write_text(combined(task, top.read_text()))
        return run(checker, str(copy / (PROJECT if legacy else PROJECT_TOP)))


def run(checker: str, path: str) -> tuple[dict, str]:
    try:
        result = subprocess.run(
            [checker, path, "--checker", "rprob"],
            capture_output=True,
            text=True,
            check=False,
            timeout=300,
        )
    except subprocess.TimeoutExpired:
        return {}, "timeout"
    try:
        reports = json.loads(result.stdout)
    except json.JSONDecodeError:
        return {}, result.stderr.strip().replace(path, "<model>").replace(str(Path(path).parent), "<dir>")
    return {r["question"]: r["answers"][0]["verdict"] for r in reports}, ""


def combined(task: str, model: str) -> str:
    hidden = (WRITING / "reference" / f"hidden-{task}.ideal").read_text()
    text = model.rstrip()
    # A model in braces (writing5, 0172) takes the hidden properties before
    # its closing brace; earlier sets append them.
    if text.endswith("}") and re.search(r"^\s*model\s+\w+\s*\{", text, re.M):
        return text[:-1].rstrip() + "\n" + hidden.rstrip() + "\n}\n"
    return model.rstrip("\n") + "\n" + hidden


def main() -> int:
    global WRITING, TASKS
    if len(sys.argv) not in (3, 4):
        print(__doc__, file=sys.stderr)
        return 2
    checker, run = sys.argv[1], Path(sys.argv[2])
    if len(sys.argv) == 4 and sys.argv[3] != "writing":
        WRITING = HERE / sys.argv[3]
        TASKS = sorted(path.stem.removeprefix("hidden-") for path in (WRITING / "reference").glob("hidden-*.ideal"))
    expected = {}
    for task in TASKS:
        reference = WRITING / "reference" / task
        if reference.is_dir():
            answers, error = project_verdicts(checker, task, reference)
        else:
            answers, error = verdicts(
                checker, combined(task, (WRITING / "reference" / f"{task}.ideal").read_text())
            )
        assert not error, f"reference {task}: {error}"
        expected[task] = answers
    total = sum(len(answers) for answers in expected.values())
    readers = {}
    for directory in sorted(path for path in (run / "models").iterdir() if path.is_dir()):
        tasks = {}
        for task in TASKS:
            if (WRITING / "reference" / task).is_dir():
                given, error = project_verdicts(checker, task, directory / task)
            else:
                path = directory / f"{task}.ideal"
                source = path.read_text() if path.exists() else ""
                given, error = verdicts(checker, combined(task, source)) if source else ({}, "missing")
            rows = {
                name: {"given": given.get(name), "expected": verdict, "correct": given.get(name) == verdict}
                for name, verdict in expected[task].items()
            }
            tasks[task] = {
                "error": error,
                "score": sum(row["correct"] for row in rows.values()),
                "questions": rows,
            }
        readers[directory.name] = {"score": sum(t["score"] for t in tasks.values()), "tasks": tasks}
    output = {"total": total, "expected": expected, "readers": readers}
    with (run / "writing-grades.json").open("x") as out:
        json.dump(output, out, ensure_ascii=False, indent=1)
        out.write("\n")
    for name, reader in readers.items():
        parts = ", ".join(f"{task} {t['score']}/{len(expected[task])}" for task, t in reader["tasks"].items())
        print(f"{name}: {reader['score']}/{total} ({parts})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
