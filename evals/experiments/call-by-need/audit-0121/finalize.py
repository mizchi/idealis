import hashlib, os, sys

OUT = os.path.join(os.environ["W"], "evals/runs/0121-audit")
sums = []
for dirpath, _, files in os.walk(OUT):
    for f in files:
        if f == "SHA256SUMS":
            continue
        p = os.path.join(dirpath, f)
        sums.append(f"{hashlib.sha256(open(p, 'rb').read()).hexdigest()}  {os.path.relpath(p, OUT)}")
sums.sort(key=lambda l: l.split("  ", 1)[1])
open(os.path.join(OUT, "SHA256SUMS"), "w").write("\n".join(sums) + "\n")
print(len(sums), "files")
