-- An order over an extends child: SAT leaves it free (#206).
open util/ordering[C]
sig P {}
sig C extends P {}
sig D extends P {}
ChildChain: run { some D and first != last } for 3 but 2 C
ChildTotal: check { all a, b: C | a != b implies (lt[a, b] or lt[b, a]) } for 3 but 2 C
ChildLast: run { first.next = last and one D } for 3 but 2 C
ChildTooMany: run { some disj a, b, c: C | lt[a, b] and lt[b, c] } for 3 but 2 C
