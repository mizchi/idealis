---- MODULE Mailboxes ----
EXTENDS Naturals
CONSTANT N
VARIABLES sent, seen, clock
P == 1..N
Init == sent = {} /\ seen = [p \in P |-> 0] /\ clock = 0
Send(p) == clock < 5 /\ clock' = clock + 1 /\ sent' = sent \cup {[from |-> p, at |-> clock]} /\ UNCHANGED seen
Receive(p) == \E m \in sent : m.from # p /\ m.at >= seen[p] /\ seen' = [seen EXCEPT ![p] = m.at + 1] /\ UNCHANGED <<sent, clock>>
Next == \E p \in P : Send(p) \/ Receive(p)
Inv == \A p \in P : seen[p] <= clock
====
