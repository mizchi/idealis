-- An order over a signature with an extends child: SAT leaves it free
-- (#206).
open util/ordering[P]
sig P {}
sig C extends P {}
FirstInChild: run { first in C and last not in C } for 3
LastInChild: run { last in C and first not in C } for 3
MiddleOnly: run { C = first.next } for 3
ChildIsSuffix: check { (all p: C | p.next in C) implies (no C or last in C) } for 3
