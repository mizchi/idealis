---- MODULE call_args ----
EXTENDS Integers, Sequences, FiniteSets
VARIABLES s, t
Pick(rec, seq, set) == rec.a + rec.b + Len(seq) + Cardinality(set)
Init == s = 0 /\ t = 0
Next == \/ s < 150 /\ s' = s + 1 /\ t' = t
        \/ t < 150 /\ t' = t + 1 /\ s' = s
Inv == \A i \in 0..400 :
  Pick([a |-> s + i * 2 - 1, b |-> t + (s * t + i) \div 3, c |-> IF s > t THEN s - t ELSE t - s],
       <<s, t, i, s + t + i>>,
       {s, t, i}) >= 0
====
