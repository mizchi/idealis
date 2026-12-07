#!/usr/bin/env python3
"""Grade the checker's error messages on a corpus of faulty models.

usage:
  grade_diagnostics.py collect CHECKER RUN_DIR
      Runs the checker on cases/<case>/model.ideal and writes
      RUN_DIR/outputs/<case>.txt: what a person or an agent sees. For a case
      whose check reports a runtime diagnostic, `witness <model> Declarations`
      is appended, since that is the documented way to get a path.
      Writes RUN_DIR/bundle/<case>/{model.ideal,intent.txt,checker-output.txt}
      for repairers (no reference fix, no case.json).
  grade_diagnostics.py grade CHECKER RUN_DIR
      Scores and writes RUN_DIR/diagnostics-grades.json (new file):
      - category: the output names the case's category (Syntax, Type, or the
        runtime kind declaration_violation / scope_exit).
      - line: a reported `file:LINE:COL` equals the line to fix in case.json.
        Runtime output has no line and scores 0.
      - repair: RUN_DIR/repairs/<repairer>/<case>.ideal parses, reports no
        diagnostic, `Declarations` holds, and every question of
        cases/<case>/fixed.ideal gets the same verdict.
      - rubric: RUN_DIR/rubric/<judge>.json maps case -> {what, where, why,
        how} as 0/1, filled by judges who read only the outputs.
"""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CASES = HERE / "cases"
RUNTIME = {"declaration_violation", "scope_exit"}
RUBRIC = ("what", "where", "why", "how")


def run(args: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(args, capture_output=True, text=True, timeout=120, stdin=subprocess.DEVNULL, check=False)


def verdicts(checker: str, path: Path) -> tuple[dict, list, str]:
    result = run([checker, str(path), "--checker", "rprob"])
    try:
        reports = json.loads(result.stdout)
    except json.JSONDecodeError:
        return {}, [], result.stderr.strip()
    answers = {r["question"]: r["answers"][0] for r in reports}
    kinds = sorted({d["kind"] for a in answers.values() for d in a.get("diagnostics", [])})
    return {q: a["verdict"] for q, a in answers.items()}, kinds, ""


def collect(checker: str, run_dir: Path) -> None:
    (run_dir / "outputs").mkdir(parents=True, exist_ok=False)
    for case in sorted(p for p in CASES.iterdir() if p.is_dir()):
        model = case / "model.ideal"
        result = run([checker, str(model), "--checker", "rprob"])
        text = f"$ idealis-check model.ideal --checker rprob\n{result.stdout}{result.stderr}"
        if any(kind in result.stdout for kind in RUNTIME):
            witness = run([checker, "witness", str(model), "Declarations"])
            text += f"\n$ idealis-check witness model.ideal Declarations\n{witness.stdout}{witness.stderr}"
        text = text.replace(str(model), "model.ideal")
        (run_dir / "outputs" / f"{case.name}.txt").write_text(text)
        bundle = run_dir / "bundle" / case.name
        bundle.mkdir(parents=True)
        shutil.copy(model, bundle / "model.ideal")
        (bundle / "intent.txt").write_text(json.loads((case / "case.json").read_text())["intent"] + "\n")
        (bundle / "checker-output.txt").write_text(text)


def grade(checker: str, run_dir: Path) -> None:
    cases = {}
    for case in sorted(p for p in CASES.iterdir() if p.is_dir()):
        truth = json.loads((case / "case.json").read_text())
        text = (run_dir / "outputs" / f"{case.name}.txt").read_text()
        label = {"syntax": "Syntax:", "type": "Type:"}.get(truth["category"], truth["category"])
        lines = {int(m) for m in re.findall(r"model\.ideal:(\d+):\d+:", text)}
        expected, _, error = verdicts(checker, case / "fixed.ideal")
        assert not error, f"{case.name} fixed: {error}"
        repairs = {}
        for directory in sorted(p for p in (run_dir / "repairs").glob("*") if p.is_dir()) if (run_dir / "repairs").exists() else []:
            path = directory / f"{case.name}.ideal"
            if not path.exists():
                repairs[directory.name] = {"ok": False, "reason": "missing"}
                continue
            given, kinds, error = verdicts(checker, path)
            ok = not error and not kinds and given.get("Declarations") == "holds" and all(
                given.get(q) == v for q, v in expected.items()
            )
            repairs[directory.name] = {"ok": ok, "reason": error or (",".join(kinds) if kinds else ("" if ok else "verdicts"))}
        cases[case.name] = {
            "category": truth["category"],
            "category_named": label in text,
            "line_correct": truth["line"] in lines,
            "reported_lines": sorted(lines),
            "repairs": repairs,
        }
    rubric = {}
    for path in sorted((run_dir / "rubric").glob("*.json")) if (run_dir / "rubric").exists() else []:
        rubric[path.stem] = json.loads(path.read_text())
    summary = {}
    for group in ("syntax", "type", "runtime"):
        names = [n for n, c in cases.items() if (c["category"] in RUNTIME) == (group == "runtime") and (group == "runtime" or c["category"] == group)]
        repairers = sorted({r for n in names for r in cases[n]["repairs"]})
        summary[group] = {
            "cases": len(names),
            "category_named": sum(cases[n]["category_named"] for n in names),
            "line_correct": sum(cases[n]["line_correct"] for n in names),
            "repair": {r: sum(cases[n]["repairs"][r]["ok"] for n in names) for r in repairers},
            "rubric": {j: {k: sum(rubric[j].get(n, {}).get(k, 0) for n in names) for k in RUBRIC} for j in rubric},
        }
    output = {"summary": summary, "cases": cases, "rubric": rubric}
    with (run_dir / "diagnostics-grades.json").open("x") as out:
        json.dump(output, out, ensure_ascii=False, indent=1)
        out.write("\n")
    print(json.dumps(summary, ensure_ascii=False, indent=1))


def main() -> int:
    if len(sys.argv) != 4 or sys.argv[1] not in ("collect", "grade"):
        print(__doc__, file=sys.stderr)
        return 2
    (collect if sys.argv[1] == "collect" else grade)(sys.argv[2], Path(sys.argv[3]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
