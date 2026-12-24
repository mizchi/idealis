---- MODULE Window ----
EXTENDS Naturals, Sequences
CONSTANTS Last, Size, Room
VARIABLES base, sent, wire, got, acks
Init == base = 0 /\ sent = 0 /\ wire = <<>> /\ got = 0 /\ acks = <<>>
Send == /\ sent < Last /\ sent < base + Size /\ Len(wire) < Room
        /\ sent' = sent + 1 /\ wire' = Append(wire, sent) /\ UNCHANGED <<base, got, acks>>
Lose == /\ wire # <<>> /\ wire' = Tail(wire) /\ UNCHANGED <<base, sent, got, acks>>
Receive == /\ wire # <<>> /\ Len(acks) < Room /\ wire' = Tail(wire)
           /\ got' = IF Head(wire) = got THEN got + 1 ELSE got
           /\ acks' = Append(acks, got') /\ UNCHANGED <<base, sent>>
Ack == /\ acks # <<>> /\ acks' = Tail(acks)
       /\ base' = IF Head(acks) > base THEN Head(acks) ELSE base
       /\ UNCHANGED <<sent, wire, got>>
Again == /\ base < sent /\ wire = <<>> /\ sent' = base /\ UNCHANGED <<base, wire, got, acks>>
Next == Send \/ Lose \/ Receive \/ Ack \/ Again
Inv == base <= got /\ got <= Last
====
