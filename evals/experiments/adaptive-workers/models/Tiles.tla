---- MODULE Tiles ----
EXTENDS Naturals
CONSTANT N
VARIABLES board, hole
Init == board = [i \in 0..N |-> i] /\ hole = 0
Move(i) == (i = hole + 1 \/ hole = i + 1 \/ i = hole + 3 \/ hole = i + 3) /\ board' = [board EXCEPT ![hole] = board[i], ![i] = board[hole]] /\ hole' = i
Next == \E i \in 0..N : Move(i)
Inv == board[hole] = 0
====
