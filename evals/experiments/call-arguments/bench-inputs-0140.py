import json, subprocess, sys

core, base_inputs, output = sys.argv[1:4]
base = json.load(open(base_inputs))
cfg = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"

call_args = "\n".join([
    "---- MODULE V2CallArgs ----",
    "EXTENDS Integers, Sequences, FiniteSets",
    "VARIABLES s, t",
    "Pick(rec, seq, set) == rec.a + rec.b + Len(seq) + Cardinality(set)",
    "Init == s = 0 /\\ t = 0",
    "Next == \\/ s < 6 /\\ s' = s + 1 /\\ t' = t",
    "        \\/ t < 6 /\\ t' = t + 1 /\\ s' = s",
    "Inv == \\A i \\in 0..300 :",
    "  Pick([a |-> s + i * 2 - 1, b |-> t + (s * t + i) \\div 3, c |-> IF s > t THEN s - t ELSE t - s],",
    "       <<s, t, i, s + t + i>>,",
    "       {s, t, i}) >= 0",
    "====",
    "",
])
specs = [("v2-call-args", call_args)]


def request(command):
    out = subprocess.run([core], input=json.dumps({"version": 1, "request": command}) + "\n", capture_output=True, text=True, check=True).stdout
    return json.loads(out.split("\n")[0])


added = []
for name, source in specs:
    compiled = request({"kind": "compile-tla", "source": source, "config": cfg, "irVersion": 2})
    assert compiled["kind"] == "compiled", (name, compiled)
    program = compiled["program"]
    checked = request({"kind": "check-safety", "program": program, "bounds": {"maxDepth": 100000, "maxStates": 100000, "maxWork": 100000000}})
    result = checked["result"]
    assert result["status"] == "complete", (name, result)
    added.append({"name": name, "states": result["states"], "generated": result["generated"], "program": program, "source": source})
    print(name, result["states"], result["generated"], result["work"])
json.dump(base + added, open(output, "x"))
