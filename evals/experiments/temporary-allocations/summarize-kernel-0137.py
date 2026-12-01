import json, os, statistics, sys

root, output = sys.argv[1:3]
runs = sorted(name for name in os.listdir(root) if name.startswith("kernel-"))


def cells(run):
    base = os.path.join(root, run, "0", "criterion")
    names = []
    for directory, _, files in os.walk(base):
        if os.path.basename(directory) == "new" and "estimates.json" in files:
            names.append(os.path.relpath(os.path.dirname(directory), base))
    return sorted(names)


def median_ns(run, index, cell):
    path = os.path.join(root, run, str(index), "criterion", cell, "new", "estimates.json")
    return json.load(open(path))["median"]["point_estimate"]


table = {}
for run in runs:
    for cell in cells(run):
        before = statistics.median([median_ns(run, 0, cell), median_ns(run, 3, cell)])
        after = statistics.median([median_ns(run, 1, cell), median_ns(run, 2, cell)])
        table.setdefault(cell, {})[run] = (before / 1e6, after / 1e6, after / before)
with open(output, "x") as out:
    out.write("cell\t" + "\t".join(f"{run} before_ms\tafter_ms\tratio" for run in runs) + "\n")
    for cell, row in sorted(table.items()):
        out.write(cell + "\t" + "\t".join(f"{row[run][0]:.4f}\t{row[run][1]:.4f}\t{row[run][2]:.3f}" for run in runs) + "\n")
