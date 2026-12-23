---- MODULE TokenRing ----
EXTENDS Naturals
CONSTANT N
VARIABLES want, token
P == 0..N-1
Init == want = [p \in P |-> FALSE] /\ token = 0
Ask(p) == want' = [want EXCEPT ![p] = TRUE] /\ token' = token
Pass == ~want[token] /\ token' = (token + 1) % N /\ want' = want
Serve == want[token] /\ want' = [want EXCEPT ![token] = FALSE] /\ token' = (token + 1) % N
Next == Pass \/ Serve \/ \E p \in P : Ask(p)
Inv == token \in P
====
