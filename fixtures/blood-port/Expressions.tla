---- MODULE Expressions ----
\* Facts that TLC evaluates before it explores anything.
EXTENDS Integers, Sequences, FiniteSets, TLC
CONSTANTS a, b, Empty
VARIABLE x

RECURSIVE Sum(_), Gcd(_, _), Even(_), Odd(_)
Sum(S) == IF S = {} THEN 0 ELSE LET v == CHOOSE w \in S : TRUE IN v + Sum(S \ {v})
Gcd(m, n) == IF n = 0 THEN m ELSE Gcd(n, m % n)
Even(n) == IF n = 0 THEN TRUE ELSE Odd(n - 1)
Odd(n) == IF n = 0 THEN FALSE ELSE Even(n - 1)
factorial[n \in Nat] == IF n = 0 THEN 1 ELSE n * factorial[n - 1]
fibonacci[n \in 0..12] == IF n < 2 THEN n ELSE fibonacci[n - 1] + fibonacci[n - 2]
ackermann[m \in 0..2, n \in 0..9] ==
  IF m = 0 THEN n + 1 ELSE IF n = 0 THEN ackermann[m - 1, 1] ELSE ackermann[m - 1, ackermann[m, n - 1]]
Twice(F(_), v) == F(F(v))
Fold(F(_, _), start, s) ==
  LET go[i \in 0..Len(s)] == IF i = 0 THEN start ELSE F(go[i - 1], s[i]) IN go[Len(s)]
p \prec q == p[1] < q[1]
Unused(v, w) == v

ASSUME /\ 7 \div 2 = 3 /\ (-7) \div 2 = -4 /\ (-7) % 2 = 1 /\ 7 % 2 = 1
ASSUME /\ 2 ^ 10 = 1024 /\ (-2) ^ 3 = -8 /\ 5 ^ 0 = 1 /\ 0 ^ 5 = 0
ASSUME /\ 2147483647 > 0 /\ -2147483647 - 1 < 0 /\ 3 .. 2 = {} /\ -1 .. 1 = {0, 1, -1}
ASSUME /\ Sum(1 .. 10) = 55 /\ Gcd(12, 18) = 6 /\ Even(10) /\ ~Odd(10)
ASSUME /\ factorial[5] = 120 /\ fibonacci[12] = 144 /\ ackermann[2, 3] = 9
ASSUME /\ Twice(LAMBDA v : v * 3, 2) = 18 /\ Fold(+, 0, <<1, 2, 3>>) = 6
ASSUME Fold(LAMBDA s, v : Append(s, v * v), <<>>, <<1, 2, 3>>) = <<1, 4, 9>>
ASSUME /\ <<1, 5>> \prec <<2, 0>> /\ ~(<<2, 0>> \prec <<1, 5>>)
ASSUME Unused(1, Head(<<>>)) = 1
ASSUME /\ {1, 2} \cup {2, 3} = {1, 2, 3} /\ {1, 2} \cap {2, 3} = {2} /\ {1, 2} \ {2, 3} = {1}
ASSUME /\ SUBSET {1, 2} = {{}, {1}, {2}, {1, 2}} /\ UNION {{1}, {2, 3}, {}} = {1, 2, 3}
ASSUME /\ Cardinality(SUBSET (1 .. 5)) = 32 /\ Cardinality({{1, 2}, {2, 1}}) = 1
ASSUME /\ {v \in 1 .. 6 : v % 2 = 0} = {2, 4, 6} /\ {v * v : v \in -2 .. 2} = {0, 1, 4}
ASSUME {v + w : v \in 1 .. 2, w \in {10, 20}} = {11, 12, 21, 22}
ASSUME {v - w : <<v, w>> \in (1 .. 2) \X (1 .. 2)} = {-1, 0, 1}
ASSUME /\ 5 \in Nat /\ -5 \notin Nat /\ -5 \in Int /\ "s" \in STRING /\ TRUE \in BOOLEAN
ASSUME /\ <<1, 2>> \in Seq(Nat) /\ <<1, -2>> \notin Seq(Nat) /\ <<>> \in Seq({})
ASSUME /\ 5 \in (IF a = b THEN {} ELSE Nat) /\ <<4>> \in (CASE a = b -> {} [] OTHER -> Seq(Nat))
ASSUME /\ {1, 2} \in SUBSET Nat /\ {-1} \notin SUBSET Nat /\ {} \in SUBSET Nat
ASSUME /\ [v \in 1 .. 2 |-> v] \in [1 .. 2 -> Nat] /\ [v \in 1 .. 2 |-> v] \notin [1 .. 3 -> Nat]
ASSUME /\ [n |-> 1, s |-> "a"] \in [n : Nat, s : STRING] /\ [n |-> 1] \notin [n : Nat, s : STRING]
ASSUME /\ <<1, "a", TRUE>> \in Nat \X STRING \X BOOLEAN /\ <<1, 2>> \notin Nat \X {3}
ASSUME /\ Cardinality([1 .. 3 -> {0, 1}]) = 8 /\ Cardinality([n : 1 .. 3, s : {"a", "b"}]) = 6
ASSUME [1 .. 2 -> {0, 1}] = {<<0, 0>>, <<0, 1>>, <<1, 0>>, <<1, 1>>}
ASSUME /\ [v \in {} |-> v] = <<>> /\ [v \in 1 .. 3 |-> v * 2] = <<2, 4, 6>> /\ DOMAIN <<7, 8>> = {1, 2}
ASSUME /\ [n |-> 1, m |-> 2] = [m |-> 2, n |-> 1] /\ DOMAIN [n |-> 1, m |-> 2] = {"n", "m"}
ASSUME /\ [n |-> 1].n = 1 /\ [n |-> 1]["n"] = 1 /\ [v \in {"n"} |-> 1] = [n |-> 1]
ASSUME [v \in 1 .. 2, w \in 1 .. 2 |-> v * 10 + w][2, 1] = 21
ASSUME [<<v, w>> \in (1 .. 2) \X (1 .. 2) |-> v - w][<<2, 1>>] = 1
ASSUME [<<1, 2>> EXCEPT ![1] = @ + 5, ![2] = @ * 3, ![1] = @ + 1] = <<7, 6>>
ASSUME [[n |-> <<1, 2>>, m |-> 0] EXCEPT !.n[2] = @ + 1, !.m = 9] = [n |-> <<1, 3>>, m |-> 9]
ASSUME [<<1, 2>> EXCEPT ![2] = [<<5, 6>> EXCEPT ![1] = @ + 1]] = <<1, <<6, 6>>>>
ASSUME [<<3, 4>> EXCEPT ![1] = [v \in 1 .. 2 |-> @ + v]] = <<<<4, 5>>, 4>>
ASSUME /\ Append(<<1>>, 2) = <<1, 2>> /\ <<1>> \o <<2, 3>> = <<1, 2, 3>> /\ <<>> \o <<>> = <<>>
ASSUME /\ Head(<<1, 2>>) = 1 /\ Tail(<<1, 2>>) = <<2>> /\ Len(<<1, 2>>) = 2
ASSUME /\ SubSeq(<<1, 2, 3, 4>>, 2, 3) = <<2, 3>> /\ SubSeq(<<1, 2>>, 2, 1) = <<>>
ASSUME SelectSeq(<<1, 2, 3, 4>>, LAMBDA v : v > 2) = <<3, 4>>
ASSUME /\ (1 :> "x" @@ 2 :> "y") = <<"x", "y">> /\ (1 :> 5 @@ 1 :> 6)[1] = 5
ASSUME (CHOOSE v \in 1 .. 9 : v * v > 10) = 4
ASSUME (CHOOSE <<v, w>> \in (1 .. 3) \X (1 .. 3) : v + w = 5) = <<2, 3>>
ASSUME (CHOOSE s \in SUBSET (1 .. 3) : Cardinality(s) = 2) = {1, 2}
ASSUME (CASE FALSE -> 1 [] 1 = 1 -> 2 [] TRUE -> 3) = 2
ASSUME (CASE FALSE -> 1 [] OTHER -> 4) = 4
ASSUME LET n == 3 m(v) == v + n k == m(n) IN k * m(1) = 24
ASSUME LET v == 1 IN LET w == v + 1 IN LET go(u) == u + v + w IN go(10) = 13
ASSUME /\ (FALSE => 1 = Head(<<>>)) /\ (TRUE \/ Head(<<>>) = 1) /\ ~(FALSE /\ Head(<<>>) = 1)
ASSUME /\ (TRUE <=> 1 = 1) /\ (FALSE <=> 1 = 2) /\ ~(TRUE <=> 1 = 2)
ASSUME (\A v, w \in 1 .. 3 : v + w = w + v) /\ (\E v \in 1 .. 3, w \in 4 .. 6 : v + w = 9)
ASSUME /\ (\A v \in {} : FALSE) /\ ~(\E v \in {} : TRUE)
ASSUME \A <<v, w>> \in {<<1, 2>>, <<3, 4>>} : w = v + 1
ASSUME /\ a # b /\ a # 1 /\ a # "a" /\ a \in {a, b} /\ a \notin {1, 2} /\ {a, 1} \cap {b, 1} = {1}
ASSUME /\ a \notin Nat /\ Empty = {} /\ Cardinality({a, b, a}) = 2
ASSUME /\ {{1}, {}} \cup {{1, 2}} = {{1, 2}, {}, {1}} /\ {<<1>>, <<>>} # {<<1>>}
ASSUME /\ IsFiniteSet({1}) /\ PrintT("printed") /\ Assert(TRUE, "never")
ASSUME {1, 2} \subseteq 1 .. 3 /\ ~({1, 4} \subseteq 1 .. 3)

Init == x = 0
Next == x' = (x + 1) % 3
Small == x \in 0 .. 2
====
