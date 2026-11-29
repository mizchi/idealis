import collections
import re
import sys

PROBE = re.compile(
    r"peak=(?P<peak>\d+) total=(?P<total>\d+) h256=(?P<h256>\d+) h128=(?P<h128>\d+)"
    r" exh=(?P<exh>\w+)"
    r"(?: memohits=(?P<memohits>\d+) saved=(?P<saved>\d+) predicted=(?P<predicted>\d+|none))?"
    r" pub=(?P<pub>.*)"
)
LINE = re.compile(r"(?P<response>.*?)(?: \| (?P<probe>peak=.*|))?")
ERR = re.compile(r"err code=(?P<code>\S+) message=(?P<message>.*)")
OK = re.compile(
    r"ok status=(?P<status>\S+) reason=(?P<reason>\S+) states=(?P<states>\d+)"
    r" generated=(?P<generated>\d+)(?: depth=(?P<depth>\d+))? work=(?P<work>\S+)"
    r"(?: trace=(?P<trace>.*))?"
)
CUT = re.compile(r"cut\(hitWork=(?:None|Some\(\d+\))\):(?P<response>.*)")
HIT = re.compile(r"hit:error (?P<rest>code=\S+ message=.*)")


REFUSAL_PREFIX = "compile-error "


def parse_response(text):
    if text.startswith("err "):
        found = ERR.fullmatch(text)
        return None if found is None else ("err", found.groupdict())
    if text.startswith("ok "):
        found = OK.fullmatch(text)
        return None if found is None else ("ok", found.groupdict())
    return ("raw", {"text": text})


def load(path):
    cells = collections.OrderedDict()
    problems = []
    for number, line in enumerate(open(path), 1):
        if not line.startswith("PROBE "):
            continue
        text = line.rstrip("\n")
        body = text[6:]
        where = f"{path}:{number}"
        if body.strip().lower().startswith("truncated"):
            problems.append(f"TRUNCATED {where}: {text[:80]}")
            continue
        name, separator, rest = body.partition(" | ")
        if not name.strip() or not separator:
            problems.append(f"UNPARSED line {where}: {text[:80]}")
            continue
        split = LINE.fullmatch(rest)
        response = split.group("response") if split else rest
        probe = split.group("probe") if split else None
        if not response.strip():
            problems.append(f"EMPTY response {name} ({where})")
            continue
        parsed = parse_response(response)
        if parsed is None:
            problems.append(f"UNPARSED response {name} ({where}): {response[:80]}")
            continue
        if probe and PROBE.fullmatch(probe) is None:
            problems.append(f"UNPARSED probe {where}: {probe[:80]}")
            continue
        if name in cells:
            problems.append(f"DUPLICATE {name} ({where})")
            continue
        cells[name] = (response, parsed, probe or None)
    return cells, problems


def is_parallel(name):
    return name.startswith("parallel-")


def published_response(published):
    if published == "own":
        return None
    hit = HIT.fullmatch(published)
    if hit:
        return f"err {hit.group('rest')}"
    cut = CUT.fullmatch(published)
    return cut.group("response") if cut else False


KEYS_BY_RULE = {
    "full": None,
    "without-work": ("kind", "status", "reason", "states", "generated", "depth", "trace", "code", "message", "text"),
    "verdict": ("kind", "status", "reason", "trace", "code", "message", "text"),
}


def view(parsed, rule):
    kind, fields = parsed
    merged = {"kind": kind, **fields}
    keys = KEYS_BY_RULE[rule]
    return merged if keys is None else {key: merged.get(key) for key in keys}


def compare(real, oracle, problems):
    if not real or not oracle:
        problems.append(f"empty side: real {len(real)} cells, oracle {len(oracle)} cells")
    for name in sorted(set(real) ^ set(oracle)):
        side = "real only" if name in real else "oracle only"
        problems.append(f"MISSING {name} ({side})")
    hits = 0
    compared = 0
    for name, (own, own_parsed, probe) in oracle.items():
        if name not in real:
            continue
        compared += 1
        measured, measured_parsed, _ = real[name]
        if probe is None:
            if not own.startswith(REFUSAL_PREFIX):
                problems.append(f"NO PROBE {name} oracle response {own[:80]}")
            elif own != measured:
                problems.append(f"DIFF compile {name} {own} {measured}")
            continue
        fields = PROBE.fullmatch(probe)
        hit = int(fields.group("h256")) + int(fields.group("h128")) > 0
        expected, expected_parsed = own, own_parsed
        if hit:
            hits += 1
            replaced = published_response(fields.group("pub"))
            if replaced is None:
                pass
            elif replaced is False:
                problems.append(f"UNPARSED published {name}: {fields.group('pub')[:80]}")
                continue
            else:
                expected = replaced
                expected_parsed = parse_response(expected)
                if expected_parsed is None:
                    problems.append(f"UNPARSED published response {name}: {expected[:80]}")
                    continue
        if not is_parallel(name):
            rule = "full"
        elif hit:
            rule = "verdict"
        else:
            rule = "without-work"
        if view(expected_parsed, rule) != view(measured_parsed, rule):
            problems.append(f"MISMATCH {name}\n  real {measured}\n  oracle {expected}")
    if compared == 0:
        problems.append("zero cells compared")
    return compared, hits, problems


def main(argv):
    if len(argv) != 3:
        print("usage: selfcheck.py REAL.log ORACLE.log", file=sys.stderr)
        return 2
    real, real_problems = load(argv[1])
    oracle, oracle_problems = load(argv[2])
    compared, hits, problems = compare(real, oracle, real_problems + oracle_problems)
    for problem in problems:
        print(problem)
    print("cells", compared, "with hits", hits, "problems", len(problems))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
