---- MODULE Capturefree ----
EXTENDS Integers
VARIABLE x
Cl == 1 + 2
St == x + 1
Op(n) == Cl + Cl + St + St + n
Z == Cl + Cl + St + St
Init == x = 0
Next == x' = x
Inv == Op(x) >= 0 /\ Z > 0
====
