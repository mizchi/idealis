---- MODULE BoundedBuffer ----
EXTENDS Naturals, Sequences
CONSTANT N
VARIABLES buffer, produced, consumed
Init == buffer = <<>> /\ produced = 0 /\ consumed = 0
Put == Len(buffer) < 6 /\ \E v \in 2..4 : buffer' = Append(buffer, v) /\ produced' = (produced + 1) % N /\ UNCHANGED consumed
Take == buffer # <<>> /\ buffer' = Tail(buffer) /\ consumed' = (consumed + 1) % N /\ UNCHANGED produced
Next == Put \/ Take
Inv == Len(buffer) <= 6 /\ (produced - consumed - Len(buffer)) % N = 0
====
