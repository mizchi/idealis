enum Only { Solo }
OneMember: check { first = Solo and last = Solo and no Solo.next and no Solo.prev } for 0 Int
NothingAfter: run { some nexts[Solo] } for 0 Int
