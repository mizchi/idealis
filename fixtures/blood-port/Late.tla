---- MODULE Late ----
\* An argument that depends on what is being chosen has a new value for each choice.
EXTENDS Naturals
VARIABLES x, y
Start(p) == (x = 1 \/ x = 2 \/ x = 3) /\ y = p
Init == Start(x * 10)
Move(p, q) == (x' = 1 \/ x' = 2) /\ p /\ y' = q
Next == Move(x' # x, x' * 10 + x)
Match == y >= 10
====
