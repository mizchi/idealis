# `.ideal` を書く課題（タグ付きの状態、固定の設定、取り合い）

3つの課題それぞれで、`.ideal` のモデルを1ファイル書く。名前（モデル、型とその要素、`var`、`rel`、`behavior` とその引数、性質）は指定どおりにする。各操作がいつ実行でき、何を変えるかは書いていない。業務の決まりから決める。

採点では、書いたモデルの末尾に、指定した名前だけを使う性質を足して検査器にかけ、正しいモデルと同じ判定になるかを見る。足す性質には、決まりを守る状態だけに着くか、操作が決まりどおりに状態を変えるかを問うものがある。指定にない `var` や `behavior` を足してよいが、指定した名前の意味を変えない。

## V4 文書の審査（ファイル名 `review.ideal`）

- `model Review`
- `enum Reviewer = R1 | R2`
- `variant Status = Draft | InReview(Reviewer) | Approved(Reviewer) | Rejected`
- `var status`: ちょうど1つの `Status`。`var revisions`: 修正した回数（ちょうど1つの0以上の整数）。
- `behavior submit(r: Reviewer)`、`behavior approve()`、`behavior reject()`、`behavior revise()`
- 決まり:
  - 初めは下書きで、修正した回数は 0。
  - 下書きだけを提出でき、提出するときに審査する人を一人決める。
  - 審査中の文書だけを承認または差し戻しできる。承認すると、その文書を審査していた人が承認した人になる。
  - 差し戻された文書は修正して下書きに戻せる。修正は2回まで。
- 性質:
  - `invariant WithinRevisions`: 修正した回数は2以下。成り立つ（`holds`）。
  - `reachable ApprovedAfterRevision`: 1回修正した後に承認された状態。到達できる（`reachable`）。
  - `leads_to Decided`: 審査中なら、いずれ審査中でなくなる。成り立つのに必要な公平性を、この性質だけに付ける。成り立つ（`holds`）。
  - `eventually EventuallyApproved`: いずれ承認される。`submit`・`approve`・`revise` に弱い公平性を、この性質だけに付ける。判定は書く人が考える。
- 整数の範囲は 0 から 2。`steps` は 8。

## V5 入館（ファイル名 `entry.ideal`）

- `model Entry`
- 個体の型 `Person`、`Room`（`enum` ではない。人と部屋はそれぞれ2つ）
- `rel allowed`: 人ごとに、入ってよい部屋の集合。運用中は変わらない。どの人も少なくとも1つの部屋に入ってよい。
- `var inside`: 人ごとに、今いる部屋（高々1つ）。
- `behavior enter(p: Person, r: Room)`、`behavior leave(p: Person)`
- 決まり:
  - 初めは誰も部屋にいない。
  - 入ってよい部屋にだけ入れる。どこかの部屋にいる人は、出るまでほかの部屋に入れない。
  - 1つの部屋には同時に1人しかいられない。
  - 部屋にいる人は出られる。出てもほかの人の居場所は変わらない。
- 性質:
  - `invariant OnlyAllowed`: どの人も、入ってよい部屋にしかいない。成り立つ（`holds`）。
  - `invariant OnePerRoom`: どの部屋にも高々1人。成り立つ（`holds`）。
  - `reachable BothInside`: 2人ともどこかの部屋にいる。到達できる（`reachable`）。
  - `reachable SomeoneLockedOut`: 入ってよい部屋が1つもない人がいる。判定は書く人が考える。
- `steps` は 5。

## V6 充電器の取り合い（ファイル名 `charger.ideal`）

- `model Charger`
- `enum Car = C1 | C2 | C3`
- `var waiting`: 充電を待っている車の集合。`var charging`: 充電中の車の集合。
- `behavior arrive(c: Car)`、`behavior plugIn(c: Car)`、`behavior unplug(c: Car)`
- 決まり:
  - 初めは誰も待っておらず、誰も充電していない。
  - 待っても充電してもいない車が来て、待ちに加わる。
  - 充電器は2台。空きがあれば、待っている車がつないで充電を始める（待ちから外れる）。
  - 充電中の車は外して去る。去った車はまた来られる。
- 性質（4つとも「車 `c` が待っているなら、いずれ `c` が充電中になる」。`leads_to 名前(c: Car)`）:
  - `Charges`: 成り立つのに必要な公平性を、この性質だけに付ける。成り立つ（`holds`）。
  - `ChargesWeak`: `plugIn` と `unplug` の各引数に弱い公平性だけを付ける。判定は書く人が考える。
  - `ChargesGroup`: `plugIn` に（引数ごとではない）強い公平性、`unplug` の各引数に弱い公平性を付ける。判定は書く人が考える。
  - `ChargesNoUnplug`: `plugIn` の各引数に強い公平性だけを付ける。判定は書く人が考える。
- 性質（ほか）:
  - `invariant AtMostTwo`: 充電中は2台以下。成り立つ（`holds`）。
  - `invariant NotBoth`: 待ちと充電中の両方にいる車はない。成り立つ（`holds`）。
  - `reachable AllBusy`: 2台が充電中で、待っている車がいる。到達できる（`reachable`）。
- `steps` は 8。
