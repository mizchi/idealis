---- MODULE Votes ----
EXTENDS Naturals, FiniteSets
CONSTANT N
VARIABLES vote, round, decided
P == 1..N
Quorums == {Q \in SUBSET P : 2 * Cardinality(Q) > N}
Init == vote = [p \in P |-> 0] /\ round = 1 /\ decided = {}
Cast(p) == vote[p] < round /\ vote' = [vote EXCEPT ![p] = round] /\ UNCHANGED <<round, decided>>
Decide == (\E Q \in Quorums : \A p \in Q : vote[p] = round) /\ decided' = decided \cup {round} /\ UNCHANGED <<vote, round>>
Advance == round < 4 /\ round' = round + 1 /\ UNCHANGED <<vote, decided>>
Next == Decide \/ Advance \/ \E p \in P : Cast(p)
Inv == decided \subseteq 1..4
====
