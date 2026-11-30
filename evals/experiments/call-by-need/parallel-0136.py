import json, subprocess, sys

core, output = sys.argv[1:3]
CONFIG = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"


def source(levels, n):
    steps = ["LET r0 == Base(n) IN"]
    steps += [f"LET r{i} == [a |-> r{i - 1}.a + r{i - 1}.b, b |-> r{i - 1}.b + r{i - 1}.a] IN" for i in range(1, levels + 1)]
    return "\n".join([
        "---- MODULE Repro ----",
        "EXTENDS Integers",
        "VARIABLE x",
        "Base(n) == [a |-> n, b |-> n + 1]",
        "Init == x = 0",
        "Step(n) ==",
        *["  " + line for line in steps],
        f"  r{levels}.a % 7",
        "",
        f"Next == \\E n \\in 0..{n} : x < 3 /\\ x' = x + (Step(n) % 2) + 1",
        "Inv == x \\in 0..10",
        "====",
        "",
    ])


def request(command):
    done = subprocess.run([core], input=json.dumps({"version": 1, "request": command}) + "\n", capture_output=True, text=True, check=True)
    return json.loads(done.stdout.split("\n")[0])


compiled = request({"kind": "compile-tla", "source": source(4, 1000), "config": CONFIG, "irVersion": 2})
assert compiled["kind"] == "compiled", compiled
bounds = {"maxDepth": 64, "maxStates": 100000, "maxWork": 2**53 - 1}
rows = []
sequential = request({"kind": "check-safety", "program": compiled["program"], "bounds": bounds})["result"]
rows.append({"workers": 1, **{k: sequential[k] for k in ("status", "reason", "states", "generated", "work")}})
for workers in (2, 4):
    reply = request({"kind": "check-safety-parallel", "program": compiled["program"], "bounds": bounds, "workers": workers})
    result = reply["result"]
    rows.append({"workers": workers, **{k: result[k] for k in ("status", "reason", "states", "generated", "work")}})
with open(output, "x") as out:
    for row in rows:
        out.write(json.dumps(row) + "\n")
        print(row)
