import json, os, re, subprocess, sys, tempfile

before_core, after_core, java, jar, output = sys.argv[1:6]
jar = os.path.abspath(jar)
java = os.path.abspath(java) if os.sep in java else java
directory = os.path.dirname(os.path.abspath(__file__))
name = "call_args"
runs = 3
os.mkdir(output)
source = open(os.path.join(directory, name + ".tla")).read()
config = open(os.path.join(directory, name + ".cfg")).read()
bounds = {"maxDepth": 4294967295, "maxStates": 10000000, "maxWork": 9007199254740991}
request = json.dumps({"version": 1, "request": {"kind": "check-tla", "source": source, "config": config, "bounds": bounds, "irVersion": 2}}) + "\n"


def core(binary):
    process = subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    process.stdin.write(request)
    process.stdin.close()
    out = process.stdout.read()
    _, status, usage = os.wait4(process.pid, 0)
    assert status == 0, status
    result = json.loads(out.split("\n")[0])["result"]
    return usage.ru_utime, {key: result[key] for key in ("status", "states", "generated", "work")}


def tlc():
    with tempfile.TemporaryDirectory() as work:
        for suffix in (".tla", ".cfg"):
            open(os.path.join(work, name + suffix), "w").write(open(os.path.join(directory, name + suffix)).read())
        process = subprocess.Popen([java, "-XX:+UseParallelGC", "-cp", jar, "tlc2.TLC", "-workers", "1", "-cleanup", "-config", name + ".cfg", name + ".tla"], cwd=work, stdout=subprocess.PIPE, text=True)
        out = process.stdout.read()
        _, status, usage = os.wait4(process.pid, 0)
    assert status == 0, (status, out)
    found = re.search(r"([\d,]+) states generated, ([\d,]+) distinct states found", out)
    version = re.search(r"TLC2 Version (\S+)", out)
    return usage.ru_utime, {"status": "complete", "states": int(found.group(2).replace(",", "")), "generated": int(found.group(1).replace(",", "")), "version": version.group(1)}


rows = []
for index in range(runs):
    order = [("before", lambda: core(before_core)), ("after", lambda: core(after_core)), ("tlc", tlc)]
    for side, measure in order if index % 2 == 0 else order[::-1]:
        seconds, result = measure()
        rows.append({"run": index, "side": side, "user_seconds": round(seconds, 2), **result})
        print(rows[-1], flush=True)
json.dump(rows, open(os.path.join(output, "timings.json"), "x"), indent=2)
