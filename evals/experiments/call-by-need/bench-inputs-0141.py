import json, subprocess, sys

core, base_inputs, output = sys.argv[1:4]
base = json.load(open(base_inputs))
cfg = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"


def module(name, defs, inv, next_="UNCHANGED x"):
    return "\n".join([f"---- MODULE {name} ----", "EXTENDS Integers, FiniteSets", "VARIABLE x", *defs, "Init == x \\in 0..255", f"Next == {next_}", f"Inv == {inv}", "====", ""])


closed = "C == Cardinality({" + ", ".join(str(i) for i in range(1, 17)) + "})"
state = "C == Cardinality({" + ", ".join(str(i) for i in range(1, 16)) + ", x - x + 16})"
operator = "Op(n) == \\A i \\in 1..64 : i + C + n > 0"
miss_state = "Body == \\A v \\in {" + ", ".join(f"D{i}" for i in range(1, 65)) + "}: v >= x - x"
specs = [
    ("v2-closed-operator", module("V2ClosedOperator", [closed, operator], "Op(x)")),
    ("v2-closed-root", module("V2ClosedRoot", [closed], "x >= 0", "x' = x /\\ \\A i \\in 1..64 : i + C > 0")),
    ("v2-closed-state", module("V2ClosedState", [state, operator], "Op(x)")),
    ("v2-call-miss-state", module("V2CallMissState", [*[f"D{i} == {i}" for i in range(1, 65)], miss_state], "Body /\\ x >= 0")),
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
