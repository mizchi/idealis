-- A one child raises a parent scoped 0 (ScopeComputer.computeLowerBound).
sig P {}
one sig C extends P {}
Raised: run {} for 1 but 0 P
RaisedToOne: run { #P = 1 } for 1 but 0 P
