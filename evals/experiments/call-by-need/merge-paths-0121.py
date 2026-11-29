import glob, json, os, sys

directory = sys.argv[1]
for side in ["before", "oracle", "after", "oracle-after"]:
    parts = sorted(glob.glob(os.path.join(directory, f"{side}.*.json")))
    if not parts:
        continue
    merged = {"side": side, "count": 0, "duplicateSourceMismatches": [], "cases": {}, "selfCheck": None, "parts": []}
    for part in parts:
        data = json.load(open(part))
        assert data["side"] == side
        for name, row in data["cases"].items():
            assert name not in merged["cases"], name
            merged["cases"][name] = row
        merged["duplicateSourceMismatches"] += data["duplicateSourceMismatches"]
        merged["parts"].append(os.path.basename(part))
    merged["count"] = len(merged["cases"])
    with open(os.path.join(directory, f"{side}.json"), "x") as out:
        json.dump(merged, out)
    print(side, merged["count"], merged["parts"])
