import os, re, sys
S = sys.argv[1]
faults = sys.argv[2:]
for f in faults:
    print("==", f)
    for part in ("lib", "rtlc-tests", "compiler"):
        path = f"{S}/logs/fault-{f}-{part}.log"
        text = open(path, errors="replace").read()
        failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", text, re.M)))
        passed = sum(int(n) for n in re.findall(r"(\d+) passed", text))
        compile_error = "error[E" in text or "could not compile" in text
        reasons = []
        for name in failed:
            m = re.search(r"---- " + re.escape(name) + r" stdout ----\n(.*?)\n\n", text, re.S)
            first = ""
            if m:
                lines = [l for l in m.group(1).split("\n") if l.strip()]
                first = " | ".join(lines[:3])[:240]
            reasons.append((name, first))
        print(f"  {part}: passed={passed} failed={len(failed)} compile_error={compile_error}")
        for name, first in reasons:
            print(f"    FAIL {name}: {first}")
