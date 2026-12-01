import json, subprocess, sys

core, base_inputs, output = sys.argv[1:4]
base = json.load(open(base_inputs))
cfg = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"

tuple_sets = "\n".join([
    "---- MODULE V2TupleSets ----",
    "EXTENDS Integers, Sequences, FiniteSets",
    "VARIABLES s, t",
    "Init == s = 0 /\\ t = 0",
    "Next == \\/ s < 6 /\\ s' = s + 1 /\\ t' = t",
    "        \\/ t < 6 /\\ t' = t + 1 /\\ s' = s",
    "Inv == \\A i \\in 0..300 :",
    "  /\\ Cardinality({<<i, s>>, <<i + 1, t>>, <<s, t>>, <<t, i>>}) >= 1",
    "  /\\ Len(<<s, t, i, s + t, i + 1>>) = 5",
    "====",
    "",
])
variant_tag = "\n".join([
    "---- MODULE V2VariantTag ----",
    "EXTENDS Integers, FiniteSets, Apalache, Variants",
    "VARIABLES ev, k",
    "Init == ev = Variant(\"First\", 0) /\\ k = 0",
    "Next == \\/ k < 30 /\\ ev' = (IF k % 2 = 0 THEN Variant(\"Second\", k) ELSE Variant(\"First\", k)) /\\ k' = k + 1",
    "Inv == \\A i \\in 0..300 : VariantTag(ev) # \"Other\" /\\ i >= 0",
    "====",
    "",
])
specs = [("v2-tuple-sets", tuple_sets), ("v2-variant-tag", variant_tag)]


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
