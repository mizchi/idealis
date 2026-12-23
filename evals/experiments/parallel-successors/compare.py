"""Compares two idealis-core executables on the same check-tla requests.

    compare.py BASE NEW random SEED SECONDS
    compare.py BASE NEW fixtures DIRECTORY PART PARTS
    compare.py BASE NEW repeats

`random` checks generated models with 1, 2 and 4 workers and with cuts of work,
states and depth. `fixtures` checks every .tla of a checkout with the .cfg
files next to it that share its name, as IR v1 and v2. `repeats` asks NEW 40
times for each of many budgets, where the workers race for the last work.

A completed or violated search must agree in everything but `work`, which may
not grow. NEW must also complete with exactly the `work` that it reported, stop
with one less, and give the same answer twice when it cuts a search at its work
budget. The searches that report another `work` than one worker does are
counted, not refused: every worker pays for the first use of a set that a later
membership test reuses.
With --allow-less-work one worker may report less work than BASE (plan 0180).
Exits with 1 and writes the first differences to standard output if any differ,
if an executable crashes or if nothing was compared.
"""

import argparse
import collections
import glob
import hashlib
import json
import os
import random
import subprocess
import sys
import time


class Core:
    def __init__(self, path):
        self.path = path
        self.start()

    def start(self):
        self.process = subprocess.Popen(
            [self.path], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True)

    def __call__(self, request):
        try:
            self.process.stdin.write(json.dumps({"version": 1, "request": request}) + "\n")
            self.process.stdin.flush()
            line = self.process.stdout.readline()
        except BrokenPipeError:
            line = ""
        if line:
            return json.loads(line)
        self.process.wait()
        self.start()
        return {"kind": "crash"}


class Models:
    """States of two small integers, a set and a record. Actions guard on some
    of them, bind values and call operators; constants are cheap or costly."""

    def __init__(self, seed):
        self.random = random.Random(seed)

    def integer(self, depth, bound):
        r = self.random
        if depth <= 0 or r.random() < 0.35:
            return r.choice(["x", "y", "x", "y", "0", "1", "2", "3", "K", "Three"] + bound * 2)
        a, b = self.integer(depth - 1, bound), self.integer(depth - 1, bound)
        return r.choice([
            f"(({a} + {b}) % 4)",
            f"(IF {self.boolean(depth - 1, bound)} THEN {a} ELSE {b})",
            f"Cardinality({self.set(depth - 1, bound)})",
            f"Add({a}, {b})",
            f"(LET q == {a} IN (q + q) % 4)",
            "r.a",
            f"[k \\in 0..3 |-> (k + {a}) % 4][{b}]",
            f"Pick({self.set(depth - 1, bound)})",
            f"Tab[{a}]",
            f"Dom({a})",
            f"Id({a})",
        ])

    def set(self, depth, bound):
        r = self.random
        if depth <= 0 or r.random() < 0.3:
            return r.choice(["s", "0..3", "{0,1}", "{x,y}", "S0", "0..x", "0..y", "(x..y)"])
        a, b = self.set(depth - 1, bound), self.set(depth - 1, bound)
        v = f"v{depth}"
        return r.choice([
            f"({a} \\cup {b})",
            f"({a} \\cap {b})",
            f"({a} \\ {b})",
            f"{{{v} \\in {a} : {self.boolean(depth - 1, bound + [v])}}}",
            f"{{{self.integer(depth - 1, bound + [v])} : {v} \\in {a}}}",
            f"{{{self.integer(depth - 1, bound)}, {self.integer(depth - 1, bound)}}}",
        ])

    def boolean(self, depth, bound):
        def integer():
            return self.integer(depth - 1, bound)

        def members():
            return self.set(depth - 1, bound)

        kind = self.random.randrange(9 if depth > 0 else 3)
        v = f"w{depth}"
        if kind == 0:
            return f"({integer()} <= {integer()})"
        if kind == 1:
            return f"({integer()} = {integer()})"
        if kind == 2:
            return f"({integer()} \\in {members()})"
        if kind == 3:
            return f"({members()} \\subseteq {members()})"
        if kind == 4:
            return f"(\\E {v} \\in {members()} : {self.boolean(depth - 1, bound + [v])})"
        if kind == 5:
            return f"(~{self.boolean(depth - 1, bound)})"
        if kind == 6:
            return f"({self.boolean(depth - 1, bound)} \\/ {self.boolean(depth - 1, bound)})"
        if kind == 7:
            return '(r.b \\in {"red", "blue"})'
        return f'({{r}} \\cup {{[a |-> {integer()}, b |-> "red"]}} = {{r}})'

    def record(self, bound):
        r = self.random
        tag = r.choice(["r.b", '"red"', '"blue"'])
        return r.choice([
            "r",
            f"[a |-> {self.integer(1, bound)}, b |-> {tag}]",
            f"[r EXCEPT !.a = {self.integer(1, bound)}]",
        ])

    def assignments(self, bound):
        r = self.random

        def assign(name, value, domain):
            if r.random() < 0.25:
                return f"{name}' = {name}"
            if r.random() < 0.35:
                return f"{name}' \\in {domain()}"
            return f"{name}' = {value()}"

        def integer():
            return self.integer(2, bound)

        return " /\\ ".join([
            assign("x", integer, lambda: r.choice(
                ["0..3", "0..y", "0..x", f"{{{self.integer(1, bound)},1}}"])),
            assign("y", integer, lambda: r.choice(
                ["0..3", "{0,1}", f"{{{self.integer(1, bound)}}}"])),
            assign("s", lambda: self.set(2, bound), lambda: "{s,{0,1}}"),
            assign("r", lambda: self.record(bound), lambda: f"{{{self.record(bound)},r}}"),
        ])

    def bound_call(self):
        r = self.random
        domain = r.choice(["0..1", "0..2", "0..x", "1..2"])
        return f"\\E k \\in 0..3 : k < {r.randint(1, 3)} /\\ \\E m \\in {domain} : Act(m)"

    def action(self):
        r = self.random
        kind = r.randrange(8)
        if kind == 0:
            return self.assignments([])
        if kind == 1:
            return f"{self.boolean(2, [])} /\\ {self.assignments([])}"
        if kind == 2:
            assigned = self.assignments(["k"] if r.random() < 0.4 else [])
            return f"\\E k \\in 0..{r.randint(0, 4)} : {self.boolean(1, ['k'])} /\\ {assigned}"
        if kind == 3:
            return self.bound_call()
        if kind == 4:
            return (f"\\E k \\in 0..2 : \\E m \\in {self.set(1, ['k'])} : "
                    f"{self.assignments(['k', 'm'])}")
        if kind == 5:
            # Disabled or enabled by one variable alone: its reads repeat.
            return f"{r.choice(['x', 'y'])} {r.choice(['>', '=', '#'])} {r.randint(0, 3)} /\\ {self.assignments([])}"
        if kind == 6:
            # A costly constant that the workers may meet first.
            return f"{r.choice(['x', 'y'])} \\in {r.choice(['HS', 'HN'])} /\\ {self.assignments([])}"
        return f"Act({self.integer(1, [])})"

    def model(self):
        r = self.random
        actions = [self.action() for _ in range(r.randint(1, 3))]
        if r.random() < 0.25:
            actions = [self.bound_call() for _ in range(r.randint(2, 3))]
        names = [f"A{index}" for index in range(len(actions))]
        invariant = r.choice([
            self.boolean(3, []),
            self.boolean(2, []),
            f"(\\A q \\in S0 : q + x + y <= {r.randint(4, 9)})",
            f"(~(x = {r.randint(0, 3)} /\\ y = {r.randint(0, 3)} /\\ Cardinality(s) = {r.randint(1, 4)}))",
            "(\\A q \\in s : Tab[q] \\in 0..3)",
            f"(\\A q \\in 0..3 : HT[q] + x + y <= {r.randint(5, 10)})",
            f"(\\A q \\in 0..3 : x + y > {r.randint(0, 5)} => HT[q] >= 0)",
            "(x \\in HS \\/ y \\in HS)",
            f"(x > {r.randint(0, 2)} => Cardinality(HS \\cup s) <= 5)",
            "({q + 10*x + 100*y : q \\in 0..4} # {})",
            "TRUE",
        ])
        three = r.choice([
            "1 + 2", "Cardinality({1,2,3})", "CHOOSE i \\in 0..5 : i > 2 /\\ i < 4",
            "Cardinality({i \\in 0..9 : i % 4 = 1})",
            "IF \\A i \\in 0..2 : \\E j \\in 0..3 : j > i THEN 3 ELSE 0",
            "Tab[1] + 3 - Tab[1]",
        ])
        wide = [9, 60, 300]
        definitions = "\n".join(f"{name} == {action}" for name, action in zip(names, actions))
        choices = " \\/ ".join(names)
        source = f"""---- MODULE M ----
EXTENDS Integers, FiniteSets, TLC
CONSTANT K
VARIABLES x, y, s, r
Three == {three}
S0 == {{v \\in 0..3 : v # {r.randint(0, 3)}}}
Tab == [v \\in 0..3 |-> (v * {r.randint(1, 3)}) % 4]
HT == [i \\in {{v \\in 0..{r.choice(wide)} : v <= 3}} |-> i]
HS == {{v \\in 0..{r.choice(wide)} : v <= {r.randint(1, 3)}}}
HN == {{Three}} \\cup {{HT[v] : v \\in HS}}
Id(a) == LET b == a IN b
Add(a, b) == (a + b) % 4
Pick(t) == IF t = {{}} THEN 0 ELSE CHOOSE v \\in t : \\A w \\in t : v <= w
Rec(a) == IF a = 0 THEN [red |-> 1] ELSE IF a = 1 THEN [green |-> 1] ELSE [blue |-> a]
Dom(a) == LET z == Rec(a) IN IF "red" \\in DOMAIN z THEN 0 ELSE IF "green" \\in DOMAIN z THEN 1 ELSE 2
Act(p) == {self.assignments(["p"])}
Init == x \\in 0..{r.randint(0, 3)} /\\ y \\in 0..{r.randint(0, 3)} /\\ s = {{}} /\\ r = [a |-> 0, b |-> "red"]
{definitions}
Next == {choices}
Inv == {invariant}
Con == {self.boolean(2, [])}
===="""
        constraint = "CONSTRAINT Con\n" if r.random() < 0.2 else ""
        config = (f"CONSTANT K = {r.randint(0, 3)}\nINIT Init\nNEXT Next\nINVARIANT Inv\n{constraint}"
                  f"CHECK_DEADLOCK {r.choice(['TRUE', 'FALSE'])}")
        return source, config


class Comparison:
    def __init__(self, base, new, less_work=False):
        self.less_work = less_work
        self.base, self.new = Core(base), Core(new)
        self.requests = self.different = self.unrepeatable = self.uneven = self.gap = 0
        self.outcomes, self.reduced = collections.Counter(), collections.Counter()
        self.most = 0.0

    def check(self, source, config, version, workers, **bounds):
        request = dict(kind="check-tla", source=source, config=config, irVersion=version,
                       workers=workers, bounds=bounds)
        before, after = self.base(request), self.new(request)
        self.requests += 1
        old, new = before.get("result", {}), after.get("result", {})
        safe = before.get("kind") == after.get("kind") == "safety"
        reason = "/" + old["reason"] if old.get("reason") else ""
        self.outcomes[old.get("status", before["kind"]) + reason] += 1
        if "crash" in (before["kind"], after["kind"]):
            same = False
        elif safe and old["reason"] == "work":
            # Before 0181 several workers cut at varying positions, and NEW may
            # need less work than BASE.
            same = (workers > 1 or self.less_work or before == after)
            same &= new["work"] <= bounds["maxWork"]
            if self.new(request) != after:
                self.unrepeatable += 1
                same = False
        elif safe:
            def rest(result):
                return {key: value for key, value in result.items() if key != "work"}

            same = rest(old) == rest(new)
            if workers == 1 and not self.less_work:
                same &= old["work"] == new["work"]
            elif old["status"] == "complete":
                same &= new["work"] <= old["work"]
                self.most = max(self.most, new["work"] / max(1, old["work"]))
            self.reduced[workers] += new["work"] < old["work"]
        else:
            same = before == after
        if not same:
            self.different += 1
            if self.different <= 3:
                print(json.dumps({"request": request, "base": before, "new": after}))
        return after

    def report(self, label):
        print(label, "requests", self.requests, "different", self.different,
              "unrepeatable", self.unrepeatable, "work reduced", dict(self.reduced),
              "highest work ratio", round(self.most, 5),
              "other work than one worker", self.uneven, "by at most", self.gap)
        for outcome, count in self.outcomes.most_common():
            print("  ", outcome, count)
        if self.requests == 0:
            sys.exit("nothing was compared")
        sys.exit(self.different > 0)


def compare_random(comparison, seed, seconds):
    models, end = Models(seed), time.time() + seconds
    r = models.random
    while time.time() < end:
        source, config = models.model()
        version = r.choice([1, 2, 2, 2])
        limits = dict(maxDepth=30, maxStates=3000, maxWork=600_000)
        single = comparison.check(source, config, version, 1, **limits)
        if single.get("kind") != "safety":
            continue
        work, states = single["result"]["work"], single["result"]["states"]
        for workers in (2, 4):
            full = comparison.check(source, config, version, workers, **limits).get("result")
            if full is None:
                continue
            if full["status"] == "complete":
                if full["work"] != work:
                    comparison.uneven += 1
                    comparison.gap = max(comparison.gap, abs(full["work"] - work))
                for exact, status in ((full["work"], "complete"), (full["work"] - 1, "bounded")):
                    if exact:
                        cut = comparison.check(source, config, version, workers,
                                               **{**limits, "maxWork": exact})
                        if cut["result"]["status"] != status:
                            comparison.different += 1
                            print("not", status, "at", exact, json.dumps([source, config, workers]))
            cuts = [dict(maxWork=r.randint(1, work + 1)) for _ in range(2)]
            cuts += [dict(maxStates=r.randint(1, max(2, states))), dict(maxDepth=r.randint(0, 5))]
            for cut in cuts:
                comparison.check(source, config, version, workers, **{**limits, **cut})
    comparison.report(f"random seed {seed}")


def compare_fixtures(comparison, directory, part, parts):
    pairs = {}
    for module in sorted(glob.glob(os.path.join(directory, "**/*.tla"), recursive=True)):
        if "node_modules" in module or not os.path.isfile(module):
            continue
        source = open(module, errors="replace").read()
        prefix = os.path.basename(module)[:-4].split("-")[0]
        configs = sorted(glob.glob(os.path.join(os.path.dirname(module), "*.cfg")))
        for path in [path for path in configs if os.path.basename(path).startswith(prefix)][:12]:
            config = open(path, errors="replace").read()
            pairs.setdefault(hashlib.sha1((source + "\0" + config).encode()).digest(),
                             (source, config))
    selected = list(pairs.values())[part::parts]
    for source, config in selected:
        for version in (1, 2):
            for workers in (1, 2, 4):
                comparison.check(source, config, version, workers, maxDepth=8, maxStates=2000,
                                 maxWork=300_000, maxTemporalNodes=5000)
    comparison.report(f"fixtures {len(selected)} of {len(pairs)} pairs")


REPEATED = r"""---- MODULE Levels ----
EXTENDS Integers
VARIABLES x, y
Init == x \in 0..255 /\ y = 0
Next == y < 4 /\ y' = y + 1 /\ x' = x
Inv == (\A q \in 0..(IF x < 128 THEN 1 ELSE 40) : q >= 0) /\ [a |-> y] \in [a : 0..9]
===="""


def compare_repeats(comparison):
    def ask(work, workers):
        comparison.requests += 1
        return comparison.new(dict(
            kind="check-tla", source=REPEATED, irVersion=2, workers=workers,
            config="INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE",
            bounds=dict(maxDepth=100, maxStates=5000, maxWork=work)))

    for workers in (2, 4):
        full = ask(10_000_000, workers)["result"]["work"]
        for work in range(full // 5, full + 20_000, 997):
            first = ask(work, workers)
            comparison.outcomes[first["result"]["status"]] += 1
            if any(ask(work, workers) != first for _ in range(39)):
                comparison.different += 1
                comparison.unrepeatable += 1
                print("varying answers at", work, "with", workers, "workers")
    comparison.report("repeats")


def main():
    parser = argparse.ArgumentParser(usage=__doc__)
    parser.add_argument("--allow-less-work", action="store_true")
    parser.add_argument("base")
    parser.add_argument("new")
    parser.add_argument("mode", choices=["random", "fixtures", "repeats"])
    parser.add_argument("rest", nargs="*")
    options = parser.parse_args()
    comparison = Comparison(options.base, options.new, options.allow_less_work)
    if options.mode == "random":
        seed, seconds = options.rest
        compare_random(comparison, int(seed), float(seconds))
    elif options.mode == "fixtures":
        directory, part, parts = options.rest[0], *map(int, options.rest[1:])
        if not os.path.isdir(directory) or not 0 <= part < parts:
            parser.error("fixtures needs a directory and 0 <= PART < PARTS")
        compare_fixtures(comparison, directory, part, parts)
    else:
        compare_repeats(comparison)


if __name__ == "__main__":
    main()
