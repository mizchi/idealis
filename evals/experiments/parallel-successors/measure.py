"""Times two idealis-core executables on six models, alternating between them.

    RUNS=5 measure.py BASE NEW [MODEL.WORKERS ...]

Prints the median of RUNS runs (5 by default), the range, the largest resident set and whether
the responses agree in everything but `work`. Run it on an otherwise idle
machine. The models are those of plan 0179; `noinv` is `twophase` without its
invariant.
"""

import json
import os
import statistics
import subprocess
import sys
import time

TWO_PHASE = r"""---- MODULE T ----
EXTENDS Naturals, FiniteSets
CONSTANT RM
VARIABLES rmState, tmState, tmPrepared, msgs
Init == rmState = [r \in RM |-> "working"] /\ tmState = "init" /\ tmPrepared = {} /\ msgs = {}
RcvPrepared(r) == tmState = "init" /\ [type |-> "Prepared", rm |-> r] \in msgs /\ tmPrepared' = tmPrepared \cup {r} /\ UNCHANGED <<rmState, tmState, msgs>>
TMCommit == tmState = "init" /\ tmPrepared = RM /\ tmState' = "committed" /\ msgs' = msgs \cup {[type |-> "Commit", rm |-> 0]} /\ UNCHANGED <<rmState, tmPrepared>>
TMAbort == tmState = "init" /\ tmState' = "aborted" /\ msgs' = msgs \cup {[type |-> "Abort", rm |-> 0]} /\ UNCHANGED <<rmState, tmPrepared>>
Prepare(r) == rmState[r] = "working" /\ rmState' = [rmState EXCEPT ![r] = "prepared"] /\ msgs' = msgs \cup {[type |-> "Prepared", rm |-> r]} /\ UNCHANGED <<tmState, tmPrepared>>
ChooseAbort(r) == rmState[r] = "working" /\ rmState' = [rmState EXCEPT ![r] = "aborted"] /\ UNCHANGED <<tmState, tmPrepared, msgs>>
RcvCommit(r) == [type |-> "Commit", rm |-> 0] \in msgs /\ rmState' = [rmState EXCEPT ![r] = "committed"] /\ UNCHANGED <<tmState, tmPrepared, msgs>>
RcvAbort(r) == [type |-> "Abort", rm |-> 0] \in msgs /\ rmState' = [rmState EXCEPT ![r] = "aborted"] /\ UNCHANGED <<tmState, tmPrepared, msgs>>
Next == TMCommit \/ TMAbort \/ \E r \in RM : RcvPrepared(r) \/ Prepare(r) \/ ChooseAbort(r) \/ RcvCommit(r) \/ RcvAbort(r)
Consistent == \A a, b \in RM : ~(rmState[a] = "aborted" /\ rmState[b] = "committed")
===="""

COUNTERS = r"""---- MODULE C ----
EXTENDS Naturals
VARIABLES a, b, c, d
Init == a = 0 /\ b = 0 /\ c = 0 /\ d = 0
Next == \/ a' = (a + 1) % 24 /\ UNCHANGED <<b, c, d>>
        \/ b' = (b + 1) % 24 /\ UNCHANGED <<a, c, d>>
        \/ c' = (c + 1) % 24 /\ UNCHANGED <<a, b, d>>
        \/ d' = (d + 1) % 24 /\ UNCHANGED <<a, b, c>>
Inv == a + b + c + d < 100
===="""

QUEUE = r"""---- MODULE Q ----
EXTENDS Naturals, Sequences
VARIABLES q1, q2, last
Init == q1 = <<>> /\ q2 = <<>> /\ last = 0
Send == \E v \in 1..3 : Len(q1) < 5 /\ q1' = Append(q1, v) /\ UNCHANGED <<q2, last>>
Move == Len(q1) > 0 /\ Len(q2) < 4 /\ q2' = Append(q2, Head(q1)) /\ q1' = Tail(q1) /\ UNCHANGED last
Recv == Len(q2) > 0 /\ last' = Head(q2) /\ q2' = Tail(q2) /\ UNCHANGED q1
Next == Send \/ Move \/ Recv
Inv == Len(q1) <= 5 /\ \A i \in 1..Len(q2) : q2[i] \in 1..3
===="""

LAMPORT = r"""---- MODULE L ----
EXTENDS Naturals
CONSTANT P
VARIABLES pc, num, seen
Max(S) == CHOOSE m \in S : \A k \in S : k <= m
Init == pc = [p \in P |-> "idle"] /\ num = [p \in P |-> 0] /\ seen = [p \in P |-> {}]
Take(p) == pc[p] = "idle" /\ LET n == Max({num[q] : q \in P}) + 1 IN n <= 6 /\ num' = [num EXCEPT ![p] = n] /\ pc' = [pc EXCEPT ![p] = "wait"] /\ UNCHANGED seen
Look(p) == pc[p] = "wait" /\ \E q \in P \ (seen[p] \cup {p}) : (num[q] = 0 \/ num[p] < num[q] \/ (num[p] = num[q] /\ p < q)) /\ seen' = [seen EXCEPT ![p] = @ \cup {q}] /\ UNCHANGED <<pc, num>>
Enter(p) == pc[p] = "wait" /\ seen[p] = P \ {p} /\ pc' = [pc EXCEPT ![p] = "crit"] /\ UNCHANGED <<num, seen>>
Exit(p) == pc[p] = "crit" /\ pc' = [pc EXCEPT ![p] = "idle"] /\ num' = [num EXCEPT ![p] = 0] /\ seen' = [seen EXCEPT ![p] = {}]
Next == \E p \in P : Take(p) \/ Look(p) \/ Enter(p) \/ Exit(p)
Mutex == \A p, q \in P : p # q => ~(pc[p] = "crit" /\ pc[q] = "crit")
===="""

ROWS = r"""---- MODULE seq_sets ----
EXTENDS Integers, Sequences, FiniteSets
VARIABLES a, b
Rows(x) == {<<i, x, i + x>> : i \in 0..250}
Init == a = 0 /\ b = 0
Next == \/ a < 100 /\ a' = a + 1 /\ b' = b
        \/ b < 100 /\ b' = b + 1 /\ a' = a
Inv == /\ Rows(a) # Rows(a + 1)
       /\ Cardinality(Rows(a) \cup Rows(b)) >= 25
       /\ Rows(a) \cap Rows(b + 1000) = {}
===="""

MODELS = {
    "noinv": (TWO_PHASE, "CONSTANT RM = {1,2,3,4,5,6,7}\nINIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE"),
    "twophase": (TWO_PHASE, "CONSTANT RM = {1,2,3,4,5,6,7}\nINIT Init\nNEXT Next\nINVARIANT Consistent\nCHECK_DEADLOCK FALSE"),
    "counters": (COUNTERS, "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE"),
    "queue": (QUEUE, "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE"),
    "lamport": (LAMPORT, "CONSTANT P = {1,2,3,4}\nINIT Init\nNEXT Next\nINVARIANT Mutex\nCHECK_DEADLOCK FALSE"),
    "seqsets": (ROWS, "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE"),
}


def request(model, workers):
    source, config = MODELS[model]
    bounds = dict(maxDepth=200, maxStates=2_000_000, maxWork=4_000_000_000)
    return json.dumps({"version": 1, "request": dict(
        kind="check-tla", source=source, config=config, irVersion=2, workers=workers,
        bounds=bounds)}) + "\n"


def run(executable, line):
    start = time.perf_counter()
    process = subprocess.Popen([executable], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    process.stdin.write(line.encode())
    process.stdin.close()
    response = json.loads(process.stdout.read())["result"]
    _, status, usage = os.wait4(process.pid, 0)
    process.returncode = status
    return (time.perf_counter() - start) * 1000, usage.ru_maxrss / 1024, response


def main(base, new, *selected):
    for name in selected or [f"{model}.{k}" for model in MODELS for k in (1, 2, 4)]:
        model, workers = name.rsplit(".", 1)
        line = request(model, int(workers))
        results = {base: [], new: []}
        for index in range(int(os.environ.get("RUNS", 5))):
            for executable in ((base, new) if index % 2 else (new, base)):
                results[executable].append(run(executable, line))
        times = [[one[0] for one in results[path]] for path in (base, new)]
        memory = [max(one[1] for one in results[path]) for path in (base, new)]
        before, after = (dict(results[path][0][2]) for path in (base, new))
        steady = all(one[2] == results[path][0][2] for path in (base, new) for one in results[path])
        work = after.pop("work") / before.pop("work")
        old, now = map(statistics.median, times)
        print(f"{name:11} {old:6.0f} -> {now:6.0f} ms x{now / old:.2f}",
              f"[{min(times[0]):.0f}-{max(times[0]):.0f}] [{min(times[1]):.0f}-{max(times[1]):.0f}]",
              f"rss {memory[0]:.0f} -> {memory[1]:.0f} MiB x{memory[1] / memory[0]:.2f}",
              f"work x{work:.6f}", after["status"], after["states"],
              "same" if steady and before == after else "DIFFERENT", flush=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
