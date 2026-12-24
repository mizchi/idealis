---- MODULE Starts ----
EXTENDS Naturals
CONSTANT N
VARIABLES x, y
Init == x \in 0..N /\ y \in 0..N
Next == x' = (x * 3 + y) % (N + 1) /\ y' = (y * 5 + 1) % (N + 1)
Inv == \A k \in 0..3 : x + k <= N + 3
====
