import json, subprocess, sys

core, base_inputs, output = sys.argv[1:4]
base = json.load(open(base_inputs))
cfg = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"


def module(name, defs, inv):
    return "\n".join([f"---- MODULE {name} ----", "EXTENDS Integers", "VARIABLE x", *defs, "Init == x \\in 0..255", "Next == UNCHANGED x", f"Inv == {inv}", "====", ""])


def chain(levels):
    steps = ["LET r0 == Base(n) IN"]
    steps += [f"LET r{i} == [a |-> r{i - 1}.a + r{i - 1}.b, b |-> r{i - 1}.b + r{i - 1}.a] IN" for i in range(1, levels + 1)]
    return ["Base(n) == [a |-> n, b |-> n + 1]", "Step(n) ==", *["  " + line for line in steps], f"  r{levels}.a"]


forward = [f"F{i}(a) == F{i + 1}(a)" for i in range(1, 40)] + ["F40(a) == LET v == a + 1 IN v + v"]
specs = [
    ("v2-let-miss", module("V2LetMiss", ["Op(p) == \\A i \\in 1..64 : LET v == i + p IN v >= 0"], "Op(x)")),
    ("v2-let-rekey", module("V2LetRekey", ["Op(a, b) == LET G(q) == LET r == q + 1 IN r + r IN G(a) + G(b)"], "\\A i \\in 1..64 : Op(x, x + i) >= 0")),
    ("v2-let-forward", module("V2LetForward", forward, "\\A i \\in 1..64 : F1(x + i) >= 0")),
    ("v2-let-chain", module("V2LetChain", [*chain(6).__iter__()], "Step(x) >= 0")),
]


def request(command):
    out = subprocess.run([core], input=json.dumps({"version": 1, "request": command}) + "\n", capture_output=True, text=True, check=True).stdout
    return json.loads(out.split("\n")[0])


added = []
for name, source in specs:
    compiled = request({"kind": "compile-tla", "source": source, "config": cfg, "irVersion": 2})
    assert compiled["kind"] == "compiled", (name, compiled)
    program = compiled["program"]
    bounds = {"maxDepth": 100000, "maxStates": 100000, "maxWork": 100000000}
    checked = request({"kind": "check-safety", "program": program, "bounds": bounds})
    result = checked["result"]
    assert result["status"] == "complete", (name, result)
    added.append({"name": name, "states": result["states"], "generated": result["generated"], "program": program, "source": source})
    print(name, result["states"], result["generated"], result["work"])
json.dump(base + added, open(output, "x"))
