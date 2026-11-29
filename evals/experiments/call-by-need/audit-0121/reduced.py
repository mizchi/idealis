import hashlib, json, os

W, R = os.environ["W"], os.environ["R"]


def tree(path):
    files = []
    for dirpath, _, names in os.walk(path):
        for name in names:
            p = os.path.join(dirpath, name)
            if os.path.islink(p):
                continue
            files.append((os.path.relpath(p, path), os.path.getsize(p), hashlib.sha256(open(p, "rb").read()).hexdigest()))
    files.sort()
    combined = hashlib.sha256("\n".join(f"{a} {c}" for a, _, c in files).encode()).hexdigest()
    return {"files": len(files), "bytes": sum(b for _, b, _ in files), "digest": combined}


out = {
    "note": "Outputs removed from evals/runs/0121-* after the summaries were taken; the originals are under target/0121-audit-raw (git-ignored local material). digest = sha256 over 'relative path sha256' lines of the sorted files.",
    "removedFromRuns": {name: tree(os.path.join(W, "evals/runs", name)) for name in ("0121-corpus", "0121-tlc-diff", "0121-temporal-parity")},
    "rawDirectory": {},
}
for entry in sorted(os.listdir(R)):
    p = os.path.join(R, entry)
    out["rawDirectory"][entry] = tree(p) if os.path.isdir(p) else {"files": 1, "bytes": os.path.getsize(p), "digest": hashlib.sha256(open(p, "rb").read()).hexdigest()}
json.dump(out, open(os.path.join(W, "evals/runs/0121-audit/reduced.json"), "w"), indent=1)
print(json.dumps(out["removedFromRuns"]))
