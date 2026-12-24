---- MODULE Replaced ----
\* Constants that the configuration gives as values, operators and other definitions.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Nodes, None, Limit, Combine(_, _), Range
VARIABLES owner, count
Init == owner = None /\ count = [n \in Nodes |-> 0]
Numbers == Nat
Take(n) == owner = None /\ owner' = n /\ UNCHANGED count
Give == /\ owner # None
        /\ count' = [count EXCEPT ![owner] = Combine(@, 1)]
        /\ count'[owner] \in Numbers
        /\ owner' = None
Next == Give \/ \E n \in Nodes : Take(n)
TypeOK == owner \in Nodes \cup {None} /\ count \in [Nodes -> Range]
SmallRange == 0 .. Limit
Plus(m, k) == m + k
SmallNat == 0 .. 3
====
