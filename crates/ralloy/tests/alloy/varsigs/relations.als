-- A quantified relation and a field over a union, beside a var signature
-- (issue #207): a run's `some r: V -> T` is a relation of the first state,
-- while a field's range holds in every state.
sig T {}
var sig V {}
sig S { u: lone (T + V) }
SkolemFirstState: run { some r: V -> T | some r and after no V } for 2 but 3 steps
SkolemKeepsRow: run { some r: V -> T | some r and after (no V and some r) } for 2 but 3 steps
SkolemAll: check { all r: V -> T | r in V -> T } for 2 but 3 steps
SkolemAllLater: check { all r: V -> T | always (r in V -> T) } for 2 but 3 steps
UnionColumnLeaves: run { some S.u & V and after no V } for 2 but 3 steps
UnionColumnKept: check { always (S.u in T + V) } for 2 but 3 steps
UnionColumnStatic: run { some S.u & T and after no V } for 2 but 3 steps
