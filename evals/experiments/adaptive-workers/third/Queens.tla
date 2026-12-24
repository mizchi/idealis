---- MODULE Queens ----
EXTENDS Naturals, Sequences
CONSTANT N
VARIABLE rows
Init == rows = <<>>
Fits(c) == \A i \in 1..Len(rows) :
    /\ rows[i] # c
    /\ rows[i] + (Len(rows) + 1 - i) # c
    /\ c + (Len(rows) + 1 - i) # rows[i]
Next == /\ Len(rows) < N
        /\ \E c \in 1..N : Fits(c) /\ rows' = Append(rows, c)
Inv == Len(rows) <= N
====
