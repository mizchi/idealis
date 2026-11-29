import re
import sys

PROBE = re.compile(r"(?P<name>[^|]+?) \| (?P<response>.*?)(?: \| (?P<probe>peak=.*|))?")
OK = re.compile(
    r"ok status=(?P<status>\S+) reason=(?P<reason>\S+) states=(?P<states>\d+) generated=(?P<generated>\d+)"
    r"(?: depth=\d+)? work=(?P<work>\d+)(?: trace=(?P<trace>.*))?"
)
PREDICTED = re.compile(r"memohits=\d+ saved=\d+ predicted=(?P<predicted>\d+|none)")


def load(path):
    cells = {}
    problems = []
    for number, line in enumerate(open(path), 1):
        if not line.startswith("PROBE "):
            continue
        found = PROBE.fullmatch(line[6:].rstrip("\n"))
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
        print("usage: predict_cells.py ORACLE.log AFTER.log", file=sys.stderr)
        return 2
    oracle, problems = load(argv[1])
    after, more = load(argv[2])
    problems += more
    checked = 0
    withheld = 0
    refused = 0
    for name in sorted(set(oracle) ^ set(after)):
        problems.append(f"MISSING {name}")
    for name, (response, probe) in oracle.items():
        if name not in after:
            continue
        if response.startswith("compile-error ") and not probe:
            refused += 1
            continue
        found = PREDICTED.search(probe or "")
        if found is None:
            problems.append(f"NO PREDICTION FIELDS {name}")
            continue
        if found.group("predicted") == "none":
            withheld += 1
            continue
        real = OK.fullmatch(after[name][0])
        base = OK.fullmatch(response)
        if real is None or base is None:
            problems.append(f"NOT A RESULT {name}: after {after[name][0][:60]}")
            continue
        checked += 1
        predicted = int(found.group("predicted"))
        for field in ("status", "reason", "states", "generated", "trace"):
            if real.group(field) != base.group(field):
                problems.append(f"RESULT DIFFERS {name} {field}: before {base.group(field)} after {real.group(field)}")
        if int(real.group("work")) != predicted:
            problems.append(f"WORK DIFFERS {name}: predicted {predicted}, after {real.group('work')}")
    for problem in problems:
        print(problem)
    print("predicted cells compared", checked, "withheld", withheld, "compile refusals", refused, "problems", len(problems))
    return 1 if problems or checked == 0 else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
