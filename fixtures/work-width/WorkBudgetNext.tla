---- MODULE WorkBudgetNext ----
EXTENDS Integers
CONSTANTS N, K
VARIABLES a, b, c
Init == a = 0 /\ b = 0 /\ c = 0
Next == \/ a < N /\ (\A i \in 1..K : i >= 1) /\ a' = a + 1 /\ UNCHANGED <<b, c>>
        \/ b < N /\ (\A i \in 1..K : i >= 1) /\ b' = b + 1 /\ UNCHANGED <<a, c>>
        \/ c < N /\ (\A i \in 1..K : i >= 1) /\ c' = c + 1 /\ UNCHANGED <<a, b>>
Inv == a >= 0
====
