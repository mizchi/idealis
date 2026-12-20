sig Root {}
abstract sig Kind {}
abstract sig Group extends Kind {}
one sig X, Y extends Group {}
one sig Z extends Kind {}
lone sig Spare extends Kind {}
Everything: run { some Root and Kind = X + Y + Z + Spare } for 1 Root, 0 Int
WithoutSpare: run { no Spare and some Root } for 1 Root, 0 Int
TwoRoots: run { some disj a, b: Root | a in Root } for 1 Root, 0 Int
