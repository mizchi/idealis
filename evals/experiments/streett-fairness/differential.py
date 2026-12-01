import concurrent.futures
import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path


def check(source, output, baseline, candidate, java, tlc_jar):
    source_copy = output / source.name
    source_text = source.read_text()
    source_copy.write_text(source_text)
    config = "SPECIFICATION Spec\nPROPERTIES Prop\nCHECK_DEADLOCK FALSE\n"
    cfg = output / f"{source.stem}.cfg"
    cfg.write_text(config)
    tlc = subprocess.run(
        [
            java, "-Xmx512m", "-XX:+UseParallelGC", "-cp", tlc_jar, "tlc2.TLC",
            "-deadlock", "-lncheck", "final", "-workers", "1", "-metadir",
            output / f"{source.stem}.states", "-config", cfg, source_copy,
        ],
        capture_output=True,
        text=True,
        timeout=40,
    )
    (output / f"{source.stem}.tlc.log").write_text(tlc.stdout + tlc.stderr)
    counts = re.findall(r"(\d+) states generated, (\d+) distinct states found", tlc.stdout)
    statuses = {0: "complete", 13: "liveness-violation"}
    assert counts and tlc.returncode in statuses, (source.stem, tlc.returncode)
    generated, states = map(int, counts[-1])
    verdict = statuses[tlc.returncode]
    observations = {}
    for ir_version in (1, 2):
        request = json.dumps({
            "version": 1,
            "request": {
                "kind": "check-tla",
                "source": source_text,
                "config": config,
                "irVersion": ir_version,
                "bounds": {
                    "maxDepth": 100,
                    "maxStates": 10000,
                    "maxWork": 20000000,
                    "maxTemporalNodes": 100000,
                },
            },
        })
        for variant, binary in (("baseline", baseline), ("candidate", candidate)):
            completed = subprocess.run(
                [binary], input=request, capture_output=True, text=True, check=True, timeout=30,
            )
            case = f"{source.stem}-v{ir_version}-{variant}"
            (output / f"{case}.json").write_text(completed.stdout)
            reply = json.loads(completed.stdout)
            assert reply["kind"] == "safety", (case, reply)
            result = reply["result"]
            assert result["status"] == verdict and result["reason"] is None, (case, result)
            assert (result["states"], result["generated"]) == (states, generated), (case, result)
            observations[case] = result["work"]
    return source.stem, {"status": verdict, "states": states, "generated": generated, "work": observations}


def main(args):
    if len(args) != 6:
        raise SystemExit("usage: differential.py BASELINE CANDIDATE JAVA TLC_JAR CORPUS NEW_OUTPUT_DIR")
    baseline, candidate, java, tlc_jar, corpus, output = (Path(arg).resolve() for arg in args)
    sources = sorted(corpus.glob("C*.tla"))
    if not sources:
        raise SystemExit(f"No generated TLA modules in {corpus}")
    output.mkdir()
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        observations = dict(pool.map(
            lambda source: check(source, output, baseline, candidate, java, tlc_jar),
            sources,
        ))
    (output / "results.json").write_text(json.dumps(observations, indent=2) + "\n")
    print(Counter(case["status"] for case in observations.values()), "each in both IR versions")


if __name__ == "__main__":
    main(sys.argv[1:])
