import json
import sys

KINDS = ("value", "function")
BUCKETS = ("le128", "le256", "le512", "over512")


def strip_probe(line):
    marker = line.rfind(',"probe":')
    return line if marker < 0 else line[:marker] + "}"


def load(path):
    return [line.rstrip("\n") for line in open(path) if line.strip()]


def main(argv):
    responses = load(argv[0])
    names = load(argv[1]) if len(argv) > 1 and argv[1] != "-" else [f"request-{i}" for i in range(len(responses))]
    after = load(argv[2]) if len(argv) > 2 else None
    assert len(names) == len(responses), (len(names), len(responses))
    if after is not None:
        assert len(after) == len(responses), (len(after), len(responses))
    refused = []
    totals = {kind: {key: 0 for key in ("decisions", "recorded", "mismatches", "notFlat") + BUCKETS} for kind in KINDS}
    cells = {"base": 0, "forks": 0, "mergedIntoBase": 0}
    for index, (name, line) in enumerate(zip(names, responses)):
        try:
            reply = json.loads(line)
            report = reply["probe"]["memoDecision"]
        except (ValueError, KeyError, TypeError):
            refused.append((name, "missing measurement"))
            continue
        decisions = sum(report[kind]["decisions"] for kind in KINDS)
        if decisions == 0:
            refused.append((name, "zero decisions"))
        if after is not None and strip_probe(line) != after[index]:
            refused.append((name, "response differs from the after response"))
        for kind in KINDS:
            for key in totals[kind]:
                totals[kind][key] += report[kind][key]
        for key in cells:
            cells[key] += report["registeredCells"][key]
        used = report["value"]["mismatches"] + report["function"]["mismatches"]
        print(
            f"{name}: value={report['value']['decisions']} function={report['function']['decisions']} "
            f"mismatches={used} cells base={report['registeredCells']['base']} "
            f"forks={report['registeredCells']['forks']} merged={report['registeredCells']['mergedIntoBase']}"
        )
    for kind in KINDS:
        print(kind, json.dumps(totals[kind]))
    print("registeredCells", json.dumps(cells))
    mismatches = sum(totals[kind]["mismatches"] for kind in KINDS)
    for name, reason in refused:
        print(f"REFUSED {name}: {reason}")
    if refused:
        return 2
    if mismatches:
        print(f"MISMATCH total {mismatches}")
        return 1
    print("ok: 0 mismatches")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
