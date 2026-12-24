---- MODULE ReadersWriters ----
EXTENDS Naturals, FiniteSets
CONSTANT N
VARIABLES readers, writers, waiting
P == 1..N
Init == readers = {} /\ writers = {} /\ waiting = {}
Wait(p) == p \notin readers \cup writers \cup waiting /\ waiting' = waiting \cup {p} /\ UNCHANGED <<readers, writers>>
Read(p) == p \in waiting /\ writers = {} /\ readers' = readers \cup {p} /\ waiting' = waiting \ {p} /\ UNCHANGED writers
Write(p) == p \in waiting /\ writers = {} /\ readers = {} /\ writers' = {p} /\ waiting' = waiting \ {p} /\ UNCHANGED readers
Leave(p) == p \in readers \cup writers /\ readers' = readers \ {p} /\ writers' = writers \ {p} /\ UNCHANGED waiting
Next == \E p \in P : Wait(p) \/ Read(p) \/ Write(p) \/ Leave(p)
Inv == Cardinality(writers) <= 1 /\ (writers = {} \/ readers = {})
====
