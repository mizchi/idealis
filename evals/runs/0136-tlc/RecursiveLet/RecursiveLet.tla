---- MODULE RecursiveLet ----
EXTENDS Integers
VARIABLE x
RECURSIVE F(_)
F(n) == LET r == n + 1 IN IF n = 0 THEN r ELSE F(n - 1) + r + r
Init == x = 0
Next == x' = x
Inv == F(3) = 19
====
