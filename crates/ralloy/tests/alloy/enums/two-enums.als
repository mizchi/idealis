enum A { A1, A2, A3 }
enum B { B1, B2 }
Joined: check { A1.next = A2 and A2.next = A3 and B1.next = B2 and no B2.next } for 0 Int
Backward: check { A3.prev = A2 and B2.prev = B1 } for 0 Int
NotWrapped: run { some x: A | x.next = A1 } for 0 Int
