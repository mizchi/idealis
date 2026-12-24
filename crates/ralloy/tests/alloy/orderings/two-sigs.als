-- Orders over two top-level signatures are both fixed (#206).
open util/ordering[A] as ao
open util/ordering[B] as bo
sig A { b: one B }
sig B {}
Monotone: run { all x: A - ao/last | bo/lt[x.b, (x.ao/next).b] } for 3
MonotoneTooMany: run { all x: A - ao/last | bo/lt[x.b, (x.ao/next).b] } for 3 but 4 A
FirstToFirst: check { (all x: A - ao/last | bo/lt[x.b, (x.ao/next).b]) implies ao/first.b = bo/first } for 3
SameSize: run { #A = #B and b in A one -> one B } for 3
