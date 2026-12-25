---- MODULE Later ----
VARIABLE x
Init == x = 0
Next == Act(x)
Act(p) == x' = p
Safe == x = 0
====
