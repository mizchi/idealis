---- MODULE Traffic ----
EXTENDS Naturals
VARIABLES north, east, light, timer, passed
Init == north = 0 /\ east = 0 /\ light = 0 /\ timer = 0 /\ passed = 0
Next == \/ north < 11 /\ north' = north + 1 /\ UNCHANGED <<east, light, timer, passed>>
        \/ east < 11 /\ east' = east + 1 /\ UNCHANGED <<north, light, timer, passed>>
        \/ timer < 6 /\ timer' = timer + 1 /\ UNCHANGED <<north, east, light, passed>>
        \/ timer = 6 /\ timer' = 0 /\ light' = 1 - light /\ UNCHANGED <<north, east, passed>>
        \/ light = 0 /\ north > 0 /\ north' = north - 1 /\ passed' = (passed + 1) % 16
           /\ UNCHANGED <<east, light, timer>>
        \/ light = 1 /\ east > 0 /\ east' = east - 1 /\ passed' = (passed + 1) % 16
           /\ UNCHANGED <<north, light, timer>>
Inv == north <= 11 /\ east <= 11 /\ light \in {0, 1} /\ timer <= 6
====
