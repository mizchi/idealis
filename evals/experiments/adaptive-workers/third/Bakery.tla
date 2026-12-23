---- MODULE Bakery ----
EXTENDS Naturals
CONSTANTS Procs, Max
VARIABLES ticket, place
Init == ticket = [p \in Procs |-> 0] /\ place = [p \in Procs |-> "idle"]
Above(p) == {n \in 1..Max : \A q \in Procs : ticket[q] < n}
Take(p) == /\ place[p] = "idle"
           /\ \E n \in Above(p) : ticket' = [ticket EXCEPT ![p] = n]
           /\ place' = [place EXCEPT ![p] = "wait"]
Enter(p) == /\ place[p] = "wait"
            /\ \A q \in Procs : q = p \/ ticket[q] = 0 \/ ticket[p] < ticket[q]
            /\ place' = [place EXCEPT ![p] = "in"] /\ UNCHANGED ticket
Leave(p) == /\ place[p] = "in"
            /\ place' = [place EXCEPT ![p] = "idle"] /\ ticket' = [ticket EXCEPT ![p] = 0]
Next == \E p \in Procs : Take(p) \/ Enter(p) \/ Leave(p)
Inv == \A p, q \in Procs : (p # q /\ place[p] = "in") => place[q] # "in"
====
