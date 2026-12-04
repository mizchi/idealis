import hashlib, json, os, re, shutil, subprocess, sys, tempfile, time

before_core, after_core, java, jar, variants, output = sys.argv[1:7]
jar = os.path.abspath(jar)
java = os.path.abspath(java) if os.sep in java else java
variants = os.path.abspath(variants)
assert hashlib.sha256(open(variants, "rb").read()).hexdigest() == "d29b8c6b11703c69a0b930b2ef09aa3f16a82ef7a7b74aac276cdd9801f239b0", "Variants.tla does not match the pinned SHA-256"
directory = os.path.dirname(os.path.abspath(__file__))
models = ["repro_const_op", "repro_variant_tag", "repro_strings"]
runs = 3
sweep = [(k, n) for k in (50, 100, 200) for n in (10000, 30000)]
workers = (2, 4)
bounds = {"maxDepth": 4294967295, "maxStates": 10000000, "maxWork": 9007199254740991}
os.mkdir(output)


def source(name, k=100, n=30000):
    text = open(os.path.join(directory, name + ".tla")).read()
    text = re.sub(r"(?m)^K == \d+$", f"K == {k}", text)
    return re.sub(r"(?m)^N == \d+$", f"N == {n}", text)


def config(name):
    return open(os.path.join(directory, name + ".cfg")).read()


def core(binary, command):
    started = time.perf_counter()
    process = subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    process.stdin.write(json.dumps({"version": 1, "request": command}) + "\n")
    process.stdin.close()
    out = process.stdout.read()
    _, status, usage = os.wait4(process.pid, 0)
    wall = time.perf_counter() - started
    assert status == 0, status
    return usage.ru_utime, wall, json.loads(out.split("\n")[0])


def check(binary, name, k=100, n=30000):
    seconds, wall, reply = core(binary, {"kind": "check-tla", "source": source(name, k, n), "config": config(name), "bounds": bounds, "irVersion": 2})
    result = reply["result"]
    return seconds, wall, {key: result[key] for key in ("status", "states", "generated", "work")}


def tlc(name):
    with tempfile.TemporaryDirectory() as work:
        open(os.path.join(work, name + ".tla"), "w").write(source(name))
        open(os.path.join(work, name + ".cfg"), "w").write(config(name))
        shutil.copyfile(variants, os.path.join(work, "Variants.tla"))
        started = time.perf_counter()
        process = subprocess.Popen([java, "-XX:+UseParallelGC", "-cp", jar, "tlc2.TLC", "-workers", "1", "-cleanup", "-config", name + ".cfg", name + ".tla"], cwd=work, stdout=subprocess.PIPE, text=True)
        out = process.stdout.read()
        _, status, usage = os.wait4(process.pid, 0)
        wall = time.perf_counter() - started
    assert status == 0, (status, out)
    found = re.search(r"([\d,]+) states generated, ([\d,]+) distinct states found", out)
    version = re.search(r"TLC2 Version (\S+)", out)
    return usage.ru_utime, wall, {"status": "complete", "states": int(found.group(2).replace(",", "")), "generated": int(found.group(1).replace(",", "")), "version": version.group(1)}


timings = []
for name in models:
    for index in range(runs):
        order = [("before", lambda: check(before_core, name)), ("after", lambda: check(after_core, name)), ("tlc", lambda: tlc(name))]
        for side, measure in order if index % 2 == 0 else order[::-1]:
            seconds, wall, result = measure()
            timings.append({"model": name, "run": index, "side": side, "user_seconds": round(seconds, 2), "wall_seconds": round(wall, 2), **result})
            print(timings[-1], flush=True)
json.dump(timings, open(os.path.join(output, "timings.json"), "x"), indent=2)

identity = []
for k, n in sweep:
    for name in ("repro_const_op", "repro_strings"):
        for side, binary in (("before", before_core), ("after", after_core)):
            _, _, result = check(binary, name, k, n)
            identity.append({"k": k, "n": n, "model": name, "side": side, **result})
            print(identity[-1], flush=True)
json.dump(identity, open(os.path.join(output, "identity.json"), "x"), indent=2)

parallel = []
compiled = core(after_core, {"kind": "compile-tla", "source": source("repro_const_op"), "config": config("repro_const_op"), "irVersion": 2})[2]
assert compiled["kind"] == "compiled", compiled
for count in workers:
    _, _, reply = core(after_core, {"kind": "check-safety-parallel", "program": compiled["program"], "bounds": bounds, "workers": count})
    result = reply["result"]
    parallel.append({"workers": count, **{key: result[key] for key in ("status", "states", "generated", "work")}})
    print(parallel[-1], flush=True)
json.dump(parallel, open(os.path.join(output, "parallel.json"), "x"), indent=2)
