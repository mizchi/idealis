---- MODULE Hanoi ----
EXTENDS Naturals, Sequences
VARIABLE pegs
Init == pegs = <<<<1, 2, 3, 4, 5, 6, 7, 8>>, <<>>, <<>>>>
Move(a, b) == /\ a # b /\ pegs[a] # <<>>
              /\ pegs[b] # <<>> => Head(pegs[a]) < Head(pegs[b])
              /\ pegs' = [pegs EXCEPT ![a] = Tail(pegs[a]), ![b] = <<Head(pegs[a])>> \o pegs[b]]
Next == \E a, b \in 1..3 : Move(a, b)
Inv == Len(pegs[1]) + Len(pegs[2]) + Len(pegs[3]) = 8
====
