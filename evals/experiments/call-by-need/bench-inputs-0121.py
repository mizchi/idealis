import json, os, subprocess, sys

core, base_inputs, cases_0120, chain_source, output = sys.argv[1:6]
base = json.load(open(base_inputs))
cfg = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"
rng = "0..255"


def module(name, defs, init, inv):
    return "\n".join([f"---- MODULE {name} ----", "EXTENDS Integers", "VARIABLE x", *defs, f"Init == x \\in {rng}", "Next == UNCHANGED x", f"Inv == {inv}", "====", ""])


hit = module("V2Hit", ["L0(a) == a", *[f"L{i}(a) == L{i-1}(a * a)" for i in range(1, 11)]], None, "L10(1) = 1")
miss = module("V2CallMiss", [*[f"D{i} == {i}" for i in range(1, 65)], "Body == \\A v \\in {" + ", ".join(f"D{i}" for i in range(1, 65)) + "}: v >= 0"], None, "Body /\\ x >= 0")
rekey = module("V2CallRekey", ["Body == \\A i \\in 1..64: LET v == i + x IN v + v = 2 * (i + x)"], None, "Body")


def large_module(name, defs, inv, init="1..5000"):
    return "\n".join([f"---- MODULE {name} ----", "EXTENDS Integers, FiniteSets", "VARIABLE x", *defs, f"Init == x = {init}", "Next == UNCHANGED x", f"Inv == {inv}", "====", ""])


large_argument = large_module("V2LargeArgument", ["H(t) == Cardinality(t) > 0"], "\\A i \\in 1..64 : H(x)")
large_argument_paid = large_module("V2LargeArgumentPaid", ["Id(p) == p", "H(t) == Cardinality(t) > 0"], "\\A i \\in 1..64 : H(Id(x))")
nested_argument = large_module("V2NestedArgument", ["H(t) == Cardinality(t) > 0"], "\\A i \\in 1..64 : H(x)", "{[a |-> i, b |-> i] : i \\in 1..100}")
function_argument = large_module("V2FunctionArgument", ["F(r) == Cardinality(r.a) > 0"], "\\A i \\in 1..64 : F([a |-> x, b |-> x])")
cases = {c["name"]: c for c in json.load(open(cases_0120))}
hop = cases["hop-40"]
chain = cases["chain-N50"]
specs = [
    ("v2-hit", hit, cfg),
    ("v2-call-miss", miss, cfg),
    ("v2-call-rekey", rekey, cfg),
    ("v2-forward", hop["source"], hop["config"]),
    ("v2-no-repeat", chain["source"], chain["config"]),
    ("v2-large-argument", large_argument, cfg),
    ("v2-large-argument-paid", large_argument_paid, cfg),
    ("v2-nested-argument", nested_argument, cfg),
    ("v2-function-argument", function_argument, cfg),
]


def request(command):
    out = subprocess.run([core], input=json.dumps({"version": 1, "request": command}) + "\n", capture_output=True, text=True, check=True).stdout
    return json.loads(out.split("\n")[0])


added = []
for name, source, config in specs:
    compiled = request({"kind": "compile-tla", "source": source, "config": config, "irVersion": 2})
    assert compiled["kind"] == "compiled", (name, compiled)
    program = compiled["program"]
    bounds = {"maxDepth": 100000, "maxStates": 100000, "maxWork": 100000000}
    checked = request({"kind": "check-safety", "program": program, "bounds": bounds})
    result = checked["result"]
    assert result["status"] == "complete", (name, result)
    added.append({"name": name, "states": result["states"], "generated": result["generated"], "program": program, "source": source})
    print(name, result["states"], result["generated"], result["work"])
json.dump(base + added, open(output, "x"))
