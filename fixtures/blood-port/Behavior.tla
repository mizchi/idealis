---- MODULE Behavior ----
\* A specification as one formula, and properties of its steps.
EXTENDS Naturals
VARIABLES hour, mode
vars == <<hour, mode>>
Init == hour \in 1 .. 3 /\ mode = "run"
Tick == mode = "run" /\ hour' = (hour % 12) + 1 /\ UNCHANGED mode
Stop == mode = "run" /\ hour = 12 /\ mode' = "off" /\ UNCHANGED hour
Rest == mode = "off" /\ UNCHANGED vars
Next == Tick \/ Stop \/ Rest
Spec == /\ Init /\ [][Next]_vars /\ WF_vars(Tick) /\ \A m \in {"run"} : SF_mode(mode = m /\ Stop)
Safe == hour \in 1 .. 12
AlwaysSafe == []Safe
Forward == [][hour' = hour + 1 \/ (hour = 12 /\ hour' = 1)]_hour
Everything == AlwaysSafe /\ Forward
StartsLow == hour < 4
====
