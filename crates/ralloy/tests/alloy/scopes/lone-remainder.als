abstract sig A {}
lone sig L extends A {}
sig B extends A {}
TwoB: run { some disj x, y: B | x in B } for 3 but 0 Int
ThreeB: run { some disj x, y, z: B | x in B } for 3 but 0 Int
ThreeBWithoutL: run { no L and (some disj x, y, z: B | x in B) } for 3 but 0 Int
