---- MODULE DupKey ----
EXTENDS Integers, Apalache
T == SetAsFun({ <<1, 2>>, <<1, 3>>, <<2, 4>> })
VARIABLE x
Init == x = 0
Next == x' = IF x = 0 THEN 2 ELSE T[1]
Inv == x \in 0..9
====
