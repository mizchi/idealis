abstract sig A {}
sig B, C extends A {}
OneC: run { some C } for 3 but 2 B, 0 Int
TwoC: run { some disj x, y: C | x in C } for 3 but 2 B, 0 Int
ParentGiven: run { some disj x, y: C | x in C } for 3 but 3 A, 1 B, 0 Int
NoRoomForC: run { some C } for 2 but 3 B, 0 Int
