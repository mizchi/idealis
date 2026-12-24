---- MODULE Philosophers ----
EXTENDS Naturals
CONSTANT N
VARIABLES pc, fork
P == 0..N-1
Right(p) == (p + 1) % N
Init == pc = [p \in P |-> "think"] /\ fork = [p \in P |-> FALSE]
First(p) == pc[p] = "think" /\ ~fork[p] /\ fork' = [fork EXCEPT ![p] = TRUE] /\ pc' = [pc EXCEPT ![p] = "one"]
Second(p) == pc[p] = "one" /\ ~fork[Right(p)] /\ fork' = [fork EXCEPT ![Right(p)] = TRUE] /\ pc' = [pc EXCEPT ![p] = "eat"]
Done(p) == pc[p] = "eat" /\ pc' = [pc EXCEPT ![p] = "think"] /\ fork' = [fork EXCEPT ![p] = FALSE, ![Right(p)] = FALSE]
Next == \E p \in P : First(p) \/ Second(p) \/ Done(p)
Inv == \A p \in P : pc[p] = "eat" => pc[Right(p)] # "eat"
====
