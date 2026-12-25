---- MODULE Base ----
EXTENDS Naturals
CONSTANT Size
VARIABLE cell
LOCAL Step(v) == (v + 1) % Size
Advance == cell' = Step(cell)
ASSUME Size > 0
====
