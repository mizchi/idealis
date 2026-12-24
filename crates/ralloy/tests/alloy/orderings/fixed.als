-- util/ordering over a top-level signature: its scope is exact, and SAT
-- fixes the order to a chain of its atoms (Kodkod's breakTotalOrder, #206).
open util/ordering[Step]
sig Step { v: lone Val }
sig Val {}
FirstHasNext: run { some first.next } for 3
ChainCovers: check { Step in first.*next } for 4
NoCycle: check { no s: Step | s in s.^next } for 4
Total: check { all a, b: Step | a = b or lt[a, b] or lt[b, a] } for 4
LtTransitive: check { all a, b, c: Step | lt[a, b] and lt[b, c] implies lt[a, c] } for 3
SelfNext: run { some s: Step | s.next = s } for 3
ValuesChange: run { all s: Step - last | some s.v and s.v != s.next.v } for 3 but 2 Val
ValuesRise: run { some disj a, b: Step | lt[a, b] and some a.v and no b.v } for 3
LastIsMax: check { last = max[Step] and first = min[Step] } for 4
NoValuesAtFirst: run { no first.v and some last.v } for 3 but 1 Val
