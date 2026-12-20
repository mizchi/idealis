enum E { E1, E2 }
sig Node { next: lone Node }
OwnField: run { some n: Node | some n.next } for 2 Node, 0 Int
EnumNext: check { E1.next = E2 and no E2.next } for 2 Node, 0 Int
NodeNextStaysNodes: check { all n: Node | n.next in Node } for 2 Node, 0 Int
