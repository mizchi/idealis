---- MODULE Caches ----
EXTENDS Naturals
CONSTANTS Nodes, Values
VARIABLES state, line, memory
Init == /\ state = [n \in Nodes |-> "I"] /\ line = [n \in Nodes |-> 0] /\ memory = 0
Read(n) == /\ state[n] = "I" /\ \A m \in Nodes : state[m] # "M"
           /\ state' = [state EXCEPT ![n] = "S"] /\ line' = [line EXCEPT ![n] = memory]
           /\ UNCHANGED memory
Write(n, v) == /\ \A m \in Nodes : m # n => state[m] # "M"
               /\ state' = [m \in Nodes |-> IF m = n THEN "M" ELSE "I"]
               /\ line' = [line EXCEPT ![n] = v] /\ UNCHANGED memory
Flush(n) == /\ state[n] = "M" /\ memory' = line[n]
            /\ state' = [state EXCEPT ![n] = "S"] /\ UNCHANGED line
Drop(n) == /\ state[n] = "S" /\ state' = [state EXCEPT ![n] = "I"] /\ UNCHANGED <<line, memory>>
Next == \E n \in Nodes : Read(n) \/ Flush(n) \/ Drop(n) \/ \E v \in Values : Write(n, v)
Inv == \A n \in Nodes : state[n] = "S" => line[n] = memory
====
