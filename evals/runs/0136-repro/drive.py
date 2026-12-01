import hashlib, json, subprocess, sys, time

BEFORE, AFTER, OUT = sys.argv[1:4]
HERE = __file__.rsplit("/", 1)[0]
CONFIG = open(f"{HERE}/inputs/Repro.cfg").read()
PLAN = [(4, 3, 3), (5, 3, 3), (6, 3, 1), (7, 3, 1)]


def run(binary, text):
    request = {
        "version": 1,
        "request": {
            "kind": "check-tla",
            "source": text,
            "config": CONFIG,
            "bounds": {"maxDepth": 4294967295, "maxStates": 10000000, "maxWork": 9007199254740991},
            "irVersion": 2,
        },
    }
    started = time.monotonic()
    done = subprocess.run([binary], input=json.dumps(request) + "\n", capture_output=True, text=True)
    elapsed = time.monotonic() - started
    reply = json.loads(done.stdout.strip().splitlines()[-1])
    return done.returncode, elapsed, reply.get("result", reply)


with open(OUT, "x") as out:
    for depth, after_runs, before_runs in PLAN:
        text = open(f"{HERE}/inputs/Repro_let_D{depth}.tla").read()
        digest = hashlib.sha256(text.encode()).hexdigest()
        for label, binary, count in (("after", AFTER, after_runs), ("before", BEFORE, before_runs)):
            for rep in range(1, count + 1):
                code, elapsed, result = run(binary, text)
                row = {
                    "depth": depth, "binary": label, "rep": rep, "exit": code,
                    "status": result.get("status"), "reason": result.get("reason"),
                    "states": result.get("states"), "generated": result.get("generated"),
                    "work": result.get("work"), "seconds": round(elapsed, 3), "sourceSha256": digest,
                }
                out.write(json.dumps(row) + "\n")
                out.flush()
