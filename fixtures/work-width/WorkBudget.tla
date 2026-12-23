---- MODULE WorkBudget ----
EXTENDS Integers
CONSTANTS N, K
VARIABLES a, b, c
Init == a = 0 /\ b = 0 /\ c = 0
Next == \/ a < N /\ a' = a + 1 /\ UNCHANGED <<b, c>>
        \/ b < N /\ b' = b + 1 /\ UNCHANGED <<a, c>>
        \/ c < N /\ c' = c + 1 /\ UNCHANGED <<a, b>>
Inv == \A i \in 1..K : a + i >= 1
====
