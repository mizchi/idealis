---- MODULE Assumed ----
EXTENDS Naturals
CONSTANT Size
VARIABLE x
ASSUME Size > 0
ASSUME Size > 10
Init == x = 0
Next == x' = x
====
