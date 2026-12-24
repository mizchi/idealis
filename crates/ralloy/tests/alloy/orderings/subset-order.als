-- An order over a signature with a subset signature: SAT leaves it free
-- (#206).
open util/ordering[R]
sig R {}
sig S in R {}
SubsetFirst: run { first in S and last not in S } for 3
SubsetLast: run { last in S and first not in S } for 3
SubsetMiddle: run { S = first.next } for 3
