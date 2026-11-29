import getpass, hashlib, json, os, re, shutil, sys

S, W, R = os.environ["S"], os.environ["W"], os.environ["R"]
OUT = os.path.join(W, "evals/runs/0121-audit")
home = os.path.expanduser("~")
pairs = []
for line in open(os.path.join(S, "replace.tsv")):
    line = line.rstrip("\n")
    if "\t" in line:
        a, b = line.split("\t", 1)
        pairs.append((a, b))
pairs += [
    (os.path.join(os.environ.get("TMPDIR", "/tmp"), "scratch", "tools"), "<scratch>/tools"),
    (home + "/.local/share/mise", "<mise>"),
    (S, "<scratch>"),
    (W, "<after>"),
    (home, "<home>"),
]
pairs.sort(key=lambda p: -len(p[0]))


def sanitize(text):
    for a, b in pairs:
        text = text.replace(a, b)
    text = re.sub(r"/var/folders/[A-Za-z0-9_]+/[A-Za-z0-9_]+/T/", "<tmp>/", text)
    return text.replace(getpass.getuser(), "<user>")


def put(rel, content=None, src=None, binary=False):
    path = os.path.join(OUT, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if src is not None:
        if binary:
            shutil.copyfile(src, path)
            return
        content = open(src, errors="replace").read()
    open(path, "w").write(sanitize(content))


for sub in ("checks", "oracle", "paths", "sweep", "tlc", "faults", "stack", "wasm", "cli", "go", "parallel", "kernel", "memo-copy", "suite", "temporal", "tlc-diff", "safety", "evaluator-corpus"):
    shutil.rmtree(os.path.join(OUT, sub), ignore_errors=True)
os.makedirs(OUT, exist_ok=True)

put("commands.tsv", src=os.path.join(S, "commands.tsv"))
for name in ("tools.txt", "protected-before.txt", "protected-after-start.txt", "protected-after-end.txt", "snapshots.sha256", "frozen-end-nonok.txt"):
    put("checks/" + name, src=os.path.join(S, "checks", name))
put("checks/frozen-final.sha256", src=os.path.join(W, "target/0121-stage-t/frozen.sha256"))
for name in sorted(os.listdir(os.path.join(S, "runs/oracle"))):
    put("oracle/" + name, src=os.path.join(S, "runs/oracle", name))
put("oracle/oracle-0121.patch", src=os.path.join(W, "evals/experiments/call-by-need/oracle-0121.patch"))
put("oracle/oracle-0121-after.patch", src=os.path.join(W, "evals/experiments/call-by-need/oracle-0121-after.patch"))
put("paths/analysis.json", src=os.path.join(S, "runs/analysis-paths.json"))
put("paths/v1-skipped.txt", src=os.path.join(S, "runs/v1-skipped.txt"))
put("sweep/summary.json", src=os.path.join(S, "runs/sweep-summary.json"))
for name in ("results.json",):
    put("tlc/" + name, src=os.path.join(S, "runs/tlc-results.json"))
put("tlc/cases.json", src=os.path.join(S, "runs/tlc-cases.json"))
put("tlc/analysis.txt", src=os.path.join(S, "runs/tlc-analysis/analysis.txt"))
put("tlc/verdicts.tsv", src=os.path.join(S, "runs/tlc-analysis/verdicts.tsv"))
for name in sorted(os.listdir(os.path.join(S, "runs/faults"))):
    if name.endswith(".diff"):
        put("faults/" + name[:-5] + ".patch", src=os.path.join(S, "runs/faults", name))
put("faults/summary.txt", src=os.path.join(S, "runs/faults/summary.txt"))
put("stack/summary.txt", src=os.path.join(S, "runs/stack-summary.txt"))
put("wasm/summary.md", src=os.path.join(S, "runs/wasm-summary.md"))
put("cli/after.json", src=os.path.join(S, "runs/cli/after.json"))
put("go/after.txt", src=os.path.join(S, "logs/go-after-v1-31-v4-5.log"))
put("go/before.txt", src=os.path.join(S, "logs/go-before.log"))
for side in ("before", "after"):
    put(f"parallel/{side}.json", src=os.path.join(S, f"runs/parallel/{side}.json"))
put("kernel/summary.json", src=os.path.join(S, "runs/kernel/0121-kernel-summary/result.json"))
put("kernel/abba-1-summary.json", src=os.path.join(S, "runs/kernel/0121-abba-1-summary/result.json"))
put("kernel/manifest.json", src=os.path.join(S, "runs/kernel/0121-kernel/manifest.json"))
for m in ("observe", "copy-first", "partial-copy", "keys-uncounted", "temp-keys"):
    text = open(os.path.join(S, f"logs/memo-copy-{m}.log"), errors="replace").read()
    keep = "\n".join(l for l in text.splitlines() if l.startswith(("MEMOCOPY", "levels", "test ", "test result")))
    put(f"memo-copy/{m}.txt", keep + "\n")
put("suite/mutation.txt", src=os.path.join(S, "logs/s-mutation.log"))
put("evaluator-corpus/summary.json", src=os.path.join(W, "evals/runs/0121-corpus-summary/result.json"))
_t = json.load(open(os.path.join(W, "target/0121-audit-raw/0121-temporal-parity/result.json")))
put("temporal/summary.json", json.dumps({"status": _t["status"], "cases": _t["cases"], "commands": _t["commands"], "resultSha256": hashlib.sha256(open(os.path.join(W, "target/0121-audit-raw/0121-temporal-parity/result.json"), "rb").read()).hexdigest(), "rule": "every response of before native/Wasm and after native/Wasm is deep-equal (assertOracle, parsed values); raw response bytes were not compared in this record"}, indent=1) + "\n")
put("tlc-diff/summary.txt", content=open(os.path.join(S, "logs/tlc-diff-0121.log"), errors="replace").read().splitlines()[-1] + "\n")
put("safety/result.json", src=os.path.join(R, "0121-safety/result.json"))

print("assembled", OUT)
