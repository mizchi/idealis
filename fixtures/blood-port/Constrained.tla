---- MODULE Constrained ----
\* States and steps outside the constraints are checked, and not explored.
EXTENDS Naturals
VARIABLES x, y
Init == x \in 0 .. 1 /\ y = 0
Next == \/ x' = x + 1 /\ y' = y
        \/ y' = y + 1 /\ x' = x
        \/ x > 2 /\ x' = 0 /\ y' = 0
Few == x + y < 6
Level == x' > x => y' < 4
Bound == x <= 6 /\ y <= 6
====
