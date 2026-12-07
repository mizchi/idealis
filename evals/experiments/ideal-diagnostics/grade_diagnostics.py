#!/usr/bin/env python3
"""Grade the checker's error messages on corpora of faulty models.

usage:
  grade_diagnostics.py collect CHECKER RUN_DIR [--mode baseline|explain] [--split]
  grade_diagnostics.py grade CHECKER RUN_DIR [--split]

Corpora: cases/ (development) and, with --split, also holdout/ (held out).

collect --mode baseline (0159): the output is `CHECKER model --checker rprob`;
  a runtime diagnostic adds `witness model Declarations`.
collect --mode explain (0163): people see `explain model` (text), agents see
  `explain model --format json`.
Without --split, RUN_DIR/bundle/<case>/ holds model.ideal, intent.txt and
  checker-output.txt for both repairers and judges (0159).
With --split, RUN_DIR/bundle-ai/<case>/ holds model.ideal and
  checker-output.txt (no intent) for repairers, and RUN_DIR/bundle-human/<case>/
  adds intent.txt for judges. RUN_DIR/outputs/<case>.{human,ai}.txt keep both.

grade scores and writes RUN_DIR/diagnostics-grades.json (new file):
  - category: the output names the case's category (baseline: Syntax:,
    Type:, declaration_violation, scope_exit; explain: the phase).
  - line: a reported `model.ideal:LINE:COL` (or a JSON line) equals the line
    to fix in case.json.
  - repair: RUN_DIR/repairs/<repairer>/<case>.ideal parses, reports no
    diagnostic, `Declarations` holds, and every question of
    <corpus>/<case>/fixed.ideal gets the same verdict.
  - rubric: RUN_DIR/rubric/<judge>.json maps case -> {what, where, why, how}.
"""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CORPORA = {"cases": HERE / "cases", "holdout": HERE / "holdout"}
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


def cases(split: bool) -> list[tuple[str, Path]]:
    names = ["cases", "holdout"] if split else ["cases"]
    return [(name, case) for name in names for case in sorted(p for p in CORPORA[name].iterdir() if p.is_dir())]


def baseline_output(checker: str, model: Path) -> str:
    result = run([checker, str(model), "--checker", "rprob"])
    text = f"$ idealis-check model.ideal --checker rprob\n{result.stdout}{result.stderr}"
    if any(kind in result.stdout for kind in RUNTIME):
        witness = run([checker, "witness", str(model), "Declarations"])
        text += f"\n$ idealis-check witness model.ideal Declarations\n{witness.stdout}{witness.stderr}"
    return text.replace(str(model), "model.ideal")


def explain_output(checker: str, model: Path, form: str) -> str:
    args = [checker, "explain", str(model)] + (["--format", "json"] if form == "json" else [])
    result = run(args)
    command = "idealis-check explain model.ideal" + (" --format json" if form == "json" else "")
    return f"$ {command}\n{result.stdout}{result.stderr}".replace(str(model), "model.ideal")


def collect(checker: str, run_dir: Path, mode: str, split: bool) -> None:
    (run_dir / "outputs").mkdir(parents=True, exist_ok=False)
    for _, case in cases(split):
        model = case / "model.ideal"
        intent = json.loads((case / "case.json").read_text())["intent"] + "\n"
        if mode == "baseline":
            human = ai = baseline_output(checker, model)
        else:
            human, ai = explain_output(checker, model, "text"), explain_output(checker, model, "json")
        if not split:
            (run_dir / "outputs" / f"{case.name}.txt").write_text(human)
            bundle = run_dir / "bundle" / case.name
            bundle.mkdir(parents=True)
            shutil.copy(model, bundle / "model.ideal")
            (bundle / "intent.txt").write_text(intent)
            (bundle / "checker-output.txt").write_text(human)
            continue
        (run_dir / "outputs" / f"{case.name}.human.txt").write_text(human)
        (run_dir / "outputs" / f"{case.name}.ai.txt").write_text(ai)
        for kind, text, with_intent in (("ai", ai, False), ("human", human, True)):
            bundle = run_dir / f"bundle-{kind}" / case.name
            bundle.mkdir(parents=True)
            shutil.copy(model, bundle / "model.ideal")
            if with_intent:
                (bundle / "intent.txt").write_text(intent)
            (bundle / "checker-output.txt").write_text(text)


def named(category: str, text: str) -> bool:
    labels = {"syntax": ("Syntax:", '"phase": "syntax"', "syntax error"), "type": ("Type:", '"phase": "type"', "type error")}
    if category in labels:
        return any(label in text for label in labels[category])
    return category in text


def lines(text: str) -> set[int]:
    found = {int(m) for m in re.findall(r"model\.ideal:(\d+):\d+", text)}
    found |= {int(m) for m in re.findall(r'"line":\s*(\d+)', text)}
    return found


def grade(checker: str, run_dir: Path, split: bool) -> None:
    graded = {}
    for corpus, case in cases(split):
        truth = json.loads((case / "case.json").read_text())
        if split:
            texts = [(run_dir / "outputs" / f"{case.name}.{kind}.txt").read_text() for kind in ("human", "ai")]
        else:
            texts = [(run_dir / "outputs" / f"{case.name}.txt").read_text()]
        expected, _, error = verdicts(checker, case / "fixed.ideal")
        assert not error, f"{case.name} fixed: {error}"
        repairs = {}
        directories = sorted(p for p in (run_dir / "repairs").glob("*") if p.is_dir()) if (run_dir / "repairs").exists() else []
        for directory in directories:
            path = directory / f"{case.name}.ideal"
            if not path.exists():
                repairs[directory.name] = {"ok": False, "reason": "missing"}
                continue
            given, kinds, error = verdicts(checker, path)
            ok = not error and not kinds and given.get("Declarations") == "holds" and all(
                given.get(q) == v for q, v in expected.items()
            )
            reason = error or (",".join(kinds) if kinds else ("" if ok else "verdicts"))
            repairs[directory.name] = {"ok": ok, "reason": reason.replace(str(path), "<repair>")}
        graded[case.name] = {
            "corpus": corpus,
            "category": truth["category"],
            "category_named": [named(truth["category"], text) for text in texts],
            "line_correct": [truth["line"] in lines(text) for text in texts],
            "reported_lines": [sorted(lines(text)) for text in texts],
            "repairs": repairs,
        }
    rubric = {}
    for path in sorted((run_dir / "rubric").glob("*.json")) if (run_dir / "rubric").exists() else []:
        rubric[path.stem] = json.loads(path.read_text())
    summary = {}
    for corpus in ("cases", "holdout") if split else ("cases",):
        for group in ("syntax", "type", "runtime"):
            names = [
                n for n, c in graded.items()
                if c["corpus"] == corpus and (c["category"] in RUNTIME if group == "runtime" else c["category"] == group)
            ]
            repairers = sorted({r for n in names for r in graded[n]["repairs"]})
            summary[f"{corpus}/{group}"] = {
                "cases": len(names),
                "category_named": [sum(graded[n]["category_named"][i] for n in names) for i in range(len(graded[names[0]]["category_named"]))] if names else [],
                "line_correct": [sum(graded[n]["line_correct"][i] for n in names) for i in range(len(graded[names[0]]["line_correct"]))] if names else [],
                "repair": {r: sum(graded[n]["repairs"][r]["ok"] for n in names) for r in repairers},
                "rubric": {j: {k: sum(rubric[j].get(n, {}).get(k, 0) for n in names) for k in RUBRIC} for j in rubric},
            }
    output = {"summary": summary, "cases": graded, "rubric": rubric}
    with (run_dir / "diagnostics-grades.json").open("x") as out:
        json.dump(output, out, ensure_ascii=False, indent=1)
        out.write("\n")
    print(json.dumps(summary, ensure_ascii=False, indent=1))


def main() -> int:
    args = sys.argv[1:]
    split = "--split" in args
    args = [a for a in args if a != "--split"]
    mode = "baseline"
    if "--mode" in args:
        index = args.index("--mode")
        mode = args[index + 1]
        del args[index : index + 2]
    if len(args) != 3 or args[0] not in ("collect", "grade") or mode not in ("baseline", "explain"):
        print(__doc__, file=sys.stderr)
        return 2
    command, checker, run_dir = args[0], args[1], Path(args[2])
    if command == "collect":
        collect(checker, run_dir, mode, split)
    else:
        grade(checker, run_dir, split)
    return 0


if __name__ == "__main__":
    sys.exit(main())
