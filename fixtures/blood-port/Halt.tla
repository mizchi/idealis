---- MODULE Halt ----
\* A deadlock some steps away, with values of every kind in its last state.
EXTENDS Naturals, Sequences
CONSTANT m
VARIABLES step, bag
Init == step = 0 /\ bag = [kind |-> m, items |-> {}, pair |-> <<TRUE, "s">>]
Next == /\ step < 3 /\ step' = step + 1
        /\ bag' = [bag EXCEPT !.items = @ \cup {[v \in {step, step + 5} |-> v * 2]}, !.pair[1] = ~@]
====
