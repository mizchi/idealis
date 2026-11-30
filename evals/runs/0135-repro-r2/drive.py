import hashlib, json, re, subprocess, sys, time

BEFORE, AFTER, OUT = sys.argv[1], sys.argv[2], sys.argv[3]

HEAD = "---- MODULE {name} ----\nEXTENDS Integers, Apalache\n\nN == {n}\n"
SET_AS_FUN = "T == SetAsFun({{ <<i, i + 1>> : i \\in 0..N }})\n"
FUNCTION = "T == [ i \\in 0..N |-> i + 1 ]\n"
TAIL = "\nVARIABLE x\n\nInit == x = 0\n\nNext == \\E d \\in 1..3 : x < {limit} /\\ x' = T[x] + d - 1\n\nInv == x \\in 0..N + 3\n====\n"
CONFIG = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n"

CASES = [("Repro", n, SET_AS_FUN, "N") for n in (100, 200, 400)]
CASES += [("ReproFew", n, SET_AS_FUN, "10") for n in (100, 200, 400)]
CASES += [("ReproFixed", 400, FUNCTION, "N")]


def source(name, n, definition, limit):
    return HEAD.format(name=name, n=n) + definition.format() + TAIL.format(limit=limit)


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
    return done, time.monotonic() - started


def decode(stdout):
    lines = stdout.strip().splitlines()
    if not lines:
        return None
    try:
        reply = json.loads(lines[-1])
    except json.JSONDecodeError:
        return None
    result = reply.get("result", reply) if isinstance(reply, dict) else None
    return result if isinstance(result, dict) else None


with open(OUT, "x") as out:
    for name, n, definition, limit in CASES:
        text = source(name, n, definition, limit)
        for rep in (1, 2, 3):
            for label, binary in (("before", BEFORE), ("after", AFTER)):
                done, elapsed = run(binary, text)
                result = decode(done.stdout)
                row = {
                    "case": name, "n": n, "binary": label, "rep": rep, "exit": done.returncode,
                    "seconds": round(elapsed, 3),
                    "sourceSha256": hashlib.sha256(text.encode()).hexdigest(),
                }
                if result is None:
                    row["decoded"] = False
                    row["stdout"] = done.stdout
                    row["stderr"] = done.stderr
                else:
                    row.update({
                        "decoded": True,
                        "status": result.get("status"), "reason": result.get("reason"),
                        "states": result.get("states"), "generated": result.get("generated"),
                        "work": result.get("work"),
                    })
                out.write(json.dumps(row) + "\n")
                out.flush()
                if result is None or done.returncode != 0:
                    sys.exit(1)
