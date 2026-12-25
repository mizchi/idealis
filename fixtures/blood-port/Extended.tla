---- MODULE Extended ----
\* Definitions, variables and assumptions of another module; its LOCAL ones stay there.
EXTENDS Base, Sequences
VARIABLE log
Step(v) == Append(v, cell)
Init == cell = 0 /\ log = <<>>
Next == Advance /\ (IF Len(log) < 3 THEN log' = Step(log) ELSE log' = Tail(log))
Safe == Len(log) <= 3 /\ cell < Size
====
