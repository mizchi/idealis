import json, os, subprocess, sys, time

before_core, after_core, directory, output = sys.argv[1:5]
runs = 3
models = ["tuple_sets", "tagged_union"]
os.mkdir(output)


def request(name):
    source = open(os.path.join(directory, name + ".tla")).read()
    config = open(os.path.join(directory, name + ".cfg")).read()
    bounds = {"maxDepth": 4294967295, "maxStates": 10000000, "maxWork": 9007199254740991}
    return json.dumps({"version": 1, "request": {"kind": "check-tla", "source": source, "config": config, "bounds": bounds, "irVersion": 2}}) + "\n"


def run(core, name):
    process = subprocess.Popen([core], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    process.stdin.write(request(name))
    process.stdin.close()
    out = process.stdout.read()
    _, status, usage = os.wait4(process.pid, 0)
    assert status == 0, (name, status)
    result = json.loads(out.split("\n")[0])["result"]
    return usage.ru_utime, {key: result[key] for key in ("status", "states", "generated", "work")}


rows = []
for name in models:
    for index in range(runs):
        order = (("before", before_core), ("after", after_core))
        for side, core in order if index % 2 == 0 else order[::-1]:
            seconds, result = run(core, name)
            rows.append({"model": name, "run": index, "side": side, "user_seconds": round(seconds, 2), **result})
            print(rows[-1], flush=True)
json.dump(rows, open(os.path.join(output, "timings.json"), "x"), indent=2)
