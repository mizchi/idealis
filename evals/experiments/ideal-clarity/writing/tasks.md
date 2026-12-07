# `.ideal` を書く課題

4つの課題それぞれで、`.ideal` のモデルを1ファイル書く。名前（モデル、`enum` とその要素、`var`、`behavior` とその引数、性質）は指定どおりにする。採点では、書いたモデルの末尾に、指定した名前だけを使う性質を足して検査器にかけ、正しいモデルと同じ判定になるかを見る。指定にない `var` や `behavior` を足してよいが、指定した名前の意味を変えない。

## W1 貸出（ファイル名 `loans.ideal`）

- `model Loans`
- `enum Book = B1 | B2`、`enum Member = M1 | M2`
- `var loans`: 本ごとに、借りている会員を高々1人持つ関係（`Book` から `Member`）
- 初期状態: どの本も貸し出されていない。
- `behavior borrow(b: Book, m: Member)`: 貸し出されていない本 `b` を会員 `m` に貸す。
- `behavior giveBack(b: Book)`: 貸し出されている本 `b` を返す。返した後、`b` は誰にも貸し出されていない。
- `behavior transfer(b: Book, m: Member)`: 貸し出されている本 `b` の借り手を、今の借り手と異なる会員 `m` に替える。ほかの本の貸出は変えない。
- 性質:
  - `invariant OneBorrower`: どの本も借り手は高々1人。成り立つ（`holds`）。
  - `reachable SameMemberBoth`: 同じ会員が `B1` と `B2` の両方を借りている状態。到達できる（`reachable`）。
- `scope steps = 6`

## W2 再試行（ファイル名 `retry.ideal`）

- `model Retry`
- `enum Phase = Idle | Trying | Failed | Done`
- `var phase`: ちょうど1つの `Phase`。`var attempts`: ちょうど1つの整数。
- 初期状態: `phase` は `Idle`、`attempts` は 0。
- `behavior start()`: `Idle` のときだけ、`Trying` にする。`attempts` は変えない。
- `behavior fail()`: `Trying` のときだけ。`attempts` を1増やす。増やした結果が 3 なら `phase` を `Failed` に、そうでなければ `Trying` のままにする。
- `behavior succeed()`: `Trying` のときだけ、`Done` にする。
- `behavior reset()`: `Failed` のときだけ、`Idle` にして `attempts` を 0 に戻す。
- 性質:
  - `invariant NeverOverThree`: `attempts` は 3 以下。成り立つ（`holds`）。
  - `reachable GivesUp`: `phase` が `Failed`。到達できる（`reachable`）。
- 整数の範囲は 0 から 3。`steps` は 8。

## W3 仕事の処理（ファイル名 `jobs.ideal`）

- `model Jobs`
- `enum Job = J1 | J2`
- `var pending`、`var done`: `Job` の集合。`var online`: ちょうど1つの `Bool`。
- 初期状態: `pending` と `done` は空、`online` は `true`。
- `behavior submit(j: Job)`: `j` が `pending` にも `done` にもないとき、`pending` に加える。
- `behavior work(j: Job)`: `online` で、`j` が `pending` にあるとき、`j` を `pending` から `done` へ移す。
- `behavior toggle()`: `online` を反転する。いつでも実行できる。
- 性質（3つとも「`J1` が `pending` にあるなら、いずれ `J1` が `done` に入る」）:
  - `leads_to Finishes`: `work` と `toggle` に、この性質が成り立つのに必要な公平性を、この性質だけに付ける。成り立つ（`holds`）。
  - `leads_to FinishesWithoutFairness`: 公平性を何も仮定しない。成り立たない（`violated`）。
  - `leads_to FinishesWeakOnly`: `work` の各引数と `toggle` に弱い公平性だけを仮定する。判定は書く人が考える。
- `scope steps = 6`

## W4 権限（ファイル名 `access.ideal`）

- `model Access`
- `enum User = U1 | U2`、`enum Group = Admin | Staff`
- `var memberOf`: 利用者ごとに、属するグループの集合（`User` から `Group`）。`var revoked`: 権限を取り消された利用者の集合。
- 初期状態: どの利用者もグループに属さず、誰も取り消されていない。
- `behavior join(u: User, g: Group)`: 取り消されていない `u` が、まだ属していない `g` に加わる。
- `behavior leave(u: User, g: Group)`: `u` が属している `g` から抜ける。`u` のほかのグループとほかの利用者は変えない。
- `behavior revoke(u: User)`: まだ取り消されていない `u` を取り消し、`u` をすべてのグループから外す。
- 性質:
  - `invariant RevokedHaveNoGroups`: 取り消された利用者はどのグループにも属さない。成り立つ（`holds`）。
  - `reachable TwoAdmins`: `Admin` に属する利用者が2人いる状態。到達できる（`reachable`）。
- `scope steps = 6`
