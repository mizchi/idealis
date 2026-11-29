import re
import sys

FORMS = {
    "V1": lambda size: 3 * size + 7,
    "V2": lambda size: 17 * size + 15,
    "V3": lambda size: 2 ** (size + 1) + 4,
    "V4": lambda size: 137 * size + 15,
    "sharing-work": lambda size: 2 ** (size + 2) + 4,
}
SIZES = {"V1": 6, "V2": 6, "V3": 6, "V4": 6, "sharing-work": 10}
LINE = re.compile(
    r"PROBE predicted (?P<name>\S+) \| (?P<response>.*?)(?: \| (?P<probe>peak=.*|))?"
)
WORK = re.compile(r"ok status=complete .* work=(?P<work>\d+)")
PREDICTED = re.compile(r"exh=(?P<exh>\w+) memohits=(?P<hits>\d+) saved=(?P<saved>\d+) predicted=(?P<predicted>\w+)")


def expected(name):
    family, _, size = name.rpartition("-")
    return FORMS[family](int(size))


def names():
    return [f"{family}-{size}" for family, last in SIZES.items() for size in range(1, last + 1)]


def load(path):
    cells = {}
    problems = []
    for number, line in enumerate(open(path), 1):
        if not line.startswith("PROBE predicted "):
            continue
        found = LINE.fullmatch(line.rstrip("\n"))
        if found is None:
            problems.append(f"UNPARSED {path}:{number}")
            continue
        name = found.group("name")
        if name in cells:
            problems.append(f"DUPLICATE {name}")
            continue
        cells[name] = (found.group("response"), found.group("probe"))
    return cells, problems


def main(argv):
    if len(argv) != 3:
        print("usage: predict_compare.py ORACLE.log AFTER.log", file=sys.stderr)
        return 2
    oracle, problems = load(argv[1])
    after, more = load(argv[2])
    problems += more
    rows = []
    for name in names():
        if name not in oracle or name not in after:
            problems.append(f"MISSING {name}")
            continue
        response, probe = oracle[name]
        measured = WORK.fullmatch(after[name][0])
        base = WORK.fullmatch(response)
        fields = PREDICTED.search(probe or "")
        if measured is None or fields is None:
            problems.append(f"UNPARSED cell {name}")
            continue
        formula = expected(name)
        real = int(measured.group("work"))
        predicted = fields.group("predicted")
        if predicted == "none":
            if fields.group("exh") != "true":
                problems.append(f"NO PREDICTION {name} although the budget was not exhausted")
                continue
            verdict = "predicted none (before exhausted its budget)"
            agrees_prediction = None
        else:
            agrees_prediction = int(predicted) == formula
            verdict = "predicted equals formula" if agrees_prediction else "PREDICTION DIFFERS FROM FORMULA"
            if not agrees_prediction:
                problems.append(f"DISAGREE {name} predicted {predicted} formula {formula}")
            if real != int(predicted):
                problems.append(f"AFTER DIFFERS FROM PREDICTION {name} after {real} predicted {predicted}")
        if real != formula:
            problems.append(f"AFTER DIFFERS FROM FORMULA {name} after {real} formula {formula}")
        rows.append((name, base.group("work") if base else "?", predicted, formula, real, verdict))
    print("cell | before work | predicted | formula | after work | verdict")
    for row in rows:
        print(" | ".join(str(item) for item in row))
    for problem in problems:
        print(problem)
    print("cells", len(rows), "problems", len(problems))
    return 1 if problems or not rows else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
