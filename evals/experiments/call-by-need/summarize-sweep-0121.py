import glob, json, os, re, sys

root = sys.argv[1]
rows = []
for sweep in sorted(os.listdir(root)):
    for side in sorted(os.listdir(os.path.join(root, sweep))):
        for path in sorted(glob.glob(os.path.join(root, sweep, side, "*.json"))):
            cell = json.load(open(path))
            name = os.path.basename(path)[:-5]
            termination = cell["termination"]
            reply = json.loads(cell["reply"]) if cell.get("reply") else None
            result = reply.get("result") if isinstance(reply, dict) else None
            rss = []
            rss_path = path[:-5] + ".rss"
            if os.path.exists(rss_path):
                rss = [int(m) for m in re.findall(r"(\d+)\s+maximum resident set size", open(rss_path).read())]
            probe = reply.get("probe") if isinstance(reply, dict) else None
            rows.append({
                "sweep": sweep, "side": side, "cell": name, "stage": cell["stage"], "maxWork": cell["maxWork"],
                "termination": termination["kind"] if termination["kind"] != "exit" else f"exit {termination['status']}",
                "kind": reply.get("kind") if isinstance(reply, dict) else None,
                "status": result.get("status") if result else None,
                "reason": result.get("reason") if result else None,
                "states": result.get("states") if result else None,
                "generated": result.get("generated") if result else None,
                "work": result.get("work") if result else None,
                "message": reply.get("message") if isinstance(reply, dict) and reply.get("kind") == "error" else None,
                "maxRssBytes": max(rss) if rss else None,
                "rssMeasurements": len(rss),
                "hits": (probe["hits256"] + probe["hits128"]) if probe else None,
                "budgetExhausted": probe.get("budgetExhausted") if probe else None,
            })
out = sys.argv[2]
with open(out, "x") as f:
    json.dump(rows, f, indent=1)
print(len(rows), "cells;", sum(1 for r in rows if r["maxRssBytes"] is None), "without RSS")
