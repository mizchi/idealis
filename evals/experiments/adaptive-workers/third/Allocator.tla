---- MODULE Allocator ----
EXTENDS Naturals, FiniteSets
CONSTANTS Clients, Resources
VARIABLES wants, holds
Init == wants = [c \in Clients |-> {}] /\ holds = [c \in Clients |-> {}]
Free == Resources \ UNION {holds[c] : c \in Clients}
Request(c, S) == /\ wants[c] = {} /\ holds[c] = {} /\ S # {}
                 /\ wants' = [wants EXCEPT ![c] = S] /\ UNCHANGED holds
Grant(c, r) == /\ r \in wants[c] /\ r \in Free
               /\ holds' = [holds EXCEPT ![c] = @ \cup {r}]
               /\ wants' = [wants EXCEPT ![c] = @ \ {r}]
Return(c, r) == /\ r \in holds[c]
                /\ holds' = [holds EXCEPT ![c] = @ \ {r}] /\ UNCHANGED wants
Next == \E c \in Clients : \/ \E S \in SUBSET Resources : Request(c, S)
                           \/ \E r \in Resources : Grant(c, r) \/ Return(c, r)
Inv == \A c, d \in Clients : c # d => holds[c] \cap holds[d] = {}
====
