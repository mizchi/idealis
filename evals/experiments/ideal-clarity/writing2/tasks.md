# `.ideal` を書く課題（要件だけを示す版）

3つの課題それぞれで、`.ideal` のモデルを1ファイル書く。名前（モデル、`enum` とその要素、`sequence`、`var`、`behavior` とその引数、性質）は指定どおりにする。各操作がいつ実行でき、何を変えるかは書いていない。業務の決まりから決める。

採点では、書いたモデルの末尾に、指定した名前だけを使う性質を足して検査器にかけ、正しいモデルと同じ判定になるかを見る。足す性質には、決まりを守る状態だけに着くか、操作が決まりどおりに状態を変えるかを問うものがある。指定にない `var` や `behavior` を足してよいが、指定した名前の意味を変えない。

## V1 窓口の待ち列（ファイル名 `queue.ideal`）

- `model Queue`
- `enum Ticket = T1 | T2 | T3`、`sequence Line = Ticket, max = 2`
- `var line`: 待っている券の並び（`one Line`、先頭が次に呼ばれる）。`var served`: 呼ばれた券の集合。
- `behavior join(t: Ticket)`、`behavior serve()`、`behavior leave(t: Ticket)`
- 決まり:
  - 初めは誰も並んでおらず、誰も呼ばれていない。
  - 列に並べるのは2枚まで。新しい券は最後尾に付く。
  - 同じ券が列に2度並ぶことはない。呼ばれた券はもう並べない。
  - `serve` は先頭の券を呼ぶ。呼ばれた券は列から外れ、呼ばれた券に入る。
  - `leave` は並んでいる券が列から抜ける。残りの券の順は変えない。抜けた券はまた並べる。
- 性質:
  - `invariant NoDuplicates`: 列に同じ券が2度現れない。成り立つ（`holds`）。
  - `invariant ServedNotWaiting`: 呼ばれた券は列にない。成り立つ（`holds`）。
  - `reachable Full`: 列に2枚並んでいる。到達できる（`reachable`）。
- 整数の範囲は 0 から 3。`steps` は 6。

## V2 座席の仮押さえ（ファイル名 `seats.ideal`）

- `model Seats`
- `enum Seat = S1 | S2`、`enum Customer = C1 | C2`
- `var held`: 仮押さえ（席ごとに押さえている客は高々1人）。`var booked`: 予約（席ごとに予約した客は高々1人）。
- `behavior hold(s: Seat, c: Customer)`、`behavior confirm(s: Seat, c: Customer)`、`behavior release(s: Seat)`
- 決まり:
  - 初めはどの席も押さえられておらず、予約もない。
  - 押さえられるのは、押さえられても予約されてもいない席だけ。
  - 一人の客が同時に押さえられる席は1つ。予約済みの席は押さえの数に入らない。
  - 確定できるのは、その席を押さえている本人だけ。確定すると、押さえはその客の予約に変わる。
  - 押さえられている席は、誰でも解放できる。解放しても予約は変わらない。
- 性質:
  - `invariant NoDoubleBooking`: 押さえられている席と予約された席は重ならない。成り立つ（`holds`）。
  - `invariant OneHoldPerCustomer`: どの客も押さえている席は高々1つ。成り立つ（`holds`）。
  - `reachable BothBookedBySame`: 一人の客が両方の席を予約している。到達できる（`reachable`）。
- `steps` は 6。

## V3 利用回数の上限（ファイル名 `quota.ideal`）

- `model Quota`
- `enum Client = A | B`
- `var used`: 客ごとに、今の時間枠で使った回数（どの客にもちょうど1つの0以上の整数）。
- `behavior request(c: Client)`、`behavior tick()`
- 決まり:
  - 初めは全員の回数が 0。
  - 一つの時間枠で、一人が要求できるのは2回まで。要求すると、その客の回数だけが1増える。
  - `tick` は時間枠の切り替えで、いつでも起こりうる。全員の回数を 0 に戻す。
- 性質:
  - `invariant WithinLimit`: どの客の回数も2以下。成り立つ（`holds`）。
  - `reachable Throttled`: 回数が2の客がいる。到達できる（`reachable`）。
  - `leads_to EventuallyAllowed`: `A` の回数が2なら、いずれ2未満になる。成り立つのに必要な公平性を、この性質だけに付ける。成り立つ（`holds`）。
  - `leads_to NoFairness`: `EventuallyAllowed` と同じ前件と後件で、公平性を何も仮定しない。成り立たない（`violated`）。
- 整数の範囲は 0 から 2。`steps` は 6。
