---- MODULE tuple_sets ----
EXTENDS Integers, Sequences, FiniteSets

VARIABLES s, t

Init == s = 0 /\ t = 0

Next == \/ s < 60 /\ s' = s + 1 /\ t' = t
        \/ t < 60 /\ t' = t + 1 /\ s' = s

Inv == \A i \in 0..3000 :
  /\ Cardinality({<<i, s>>, <<i + 1, t>>, <<s, t>>, <<t, i>>}) >= 1
  /\ Len(<<s, t, i, s + t, i + 1>>) = 5
====
