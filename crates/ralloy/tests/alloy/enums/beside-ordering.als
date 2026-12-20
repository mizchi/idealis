open util/ordering[Time]
sig Time {}
enum Phase { Idle, Busy }
one sig Machine { phase: Time -> one Phase }
PhaseOrder: check { Idle.next = Busy and no Busy.next } for 3 Time, 0 Int
TimeHasNext: run { some t: Time | some t.next } for 3 Time, 0 Int
Advance: run { some t: Time | Machine.phase[t] = Idle and Machine.phase[t.next] = Busy } for 3 Time, 0 Int
NoStepPastBusy: run { some t: Time | Machine.phase[t] = Busy and some Machine.phase[t].next } for 3 Time, 0 Int
