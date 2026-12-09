# 読み手 C のレビュー（0156）

## 1. 課題ごとの迷いと決め方

### V4 review.ideal
- 決まり→guard/update: 提出 `guard { is(status, Draft) }` → `InReview(r)`。承認・差し戻し `guard { is(status, InReview) }`。修正 `guard { is(status, Rejected), revisions < 2 }` → `Draft()`・`revisions + 1`。
- 迷い: 承認で「審査していた人」をどう引き継ぐか。`approve()` は引数を増やせない。CHEATSHEET「値を扱う」の「`Delivered(payload(status, Shipped))` は型エラー…引数を増やせないときは値の `if` で分ける」に従い `if { status = InReview(R1) } then Approved(R1) else Approved(R2)` とした。ここは明確で助かった。ただ Reviewer が増えると腕が増える。
- 引数なしタグの書き方は Shipment 例の `Ready()` に合わせて `Draft()`・`Rejected()`。
- `Decided` は「公平性の選び方」(2) に従った。審査中の間 `approve` を無効にできるのは状態を審査中から出す `reject` だけなので `weak approve` で足りると判断。
- `EventuallyApproved` の判定は violated と考えた。`reject` は公平性なしでも起き得るので、差し戻し×3（修正2回）で有効な操作がなくなり止まる。根拠は「有効な操作がなくなって止まった実行は、どの公平性も満たす」。
- 範囲外を避けるため `revisions < 2`（CHEATSHEET 自動保存の段落の `revision < 2`）。

### V5 entry.ideal
- `rel allowed: Person -> some Room`。CHEATSHEET の表に「`some` だけでも、空の設定は除かれる」とほぼ同じ例があり迷わなかった。
- 入る: `r in p.allowed, no p.inside, no inside.r`。出る: `inside - p -> Room`（join の向きの段落の「キー `u` の行をすべて消す」）。
- `SomeoneLockedOut` は unreachable と判断（`some` で除かれる）。`reachable` は「どれかの設定で」成り立てばよいとあるが、除かれた設定は「どれか」に入らないと読んだ。ここは推測を含む。
- `sig` と `entity` のどちらでもよいと読み、説明が要らないので `sig`。

### V6 charger.ideal
- arrive `c not in waiting, c not in charging`、plugIn `c in waiting, #charging < 2`（`#A < 2` に `scope Int` は要らないとの記述）、unplug `c in charging`。
- `Charges`: plugIn(c) は他車が先につなぐと無効になるので `strong plugIn(*)`、空きを作る unplug は自分以外に無効にされないので `weak unplug(*)`。選び方 (2)(3)(4) をそのまま適用。
- `ChargesWeak`: violated。空いた瞬間に去った車が arrive→plugIn し、plugIn(c) がずっと有効にはならない。`toggle/serve` の例と同じ形。
- `ChargesGroup`: violated。「`a` だけだと、ほかの引数の組で起き続ければ足りる」。
- `ChargesNoUnplug`: violated。unplug に仮定がなく満車で止まり続けられる。
- 迷い: `arrive` に公平性がないのに C1 の再来訪が反例に使えるか。「`with` に挙げていない操作には仮定がない…ほかの操作だけが繰り返し起きる実行も反例になり得る」で、使えると判断。

## 2. 書くうえで不明瞭・不足だった点

| 場所 | 迷った点 | 重要度 |
|---|---|---|
| CHEATSHEET「値を扱う」 | payload を構築子へ渡せない代替が値の `if` だけ。enum が大きいと腕が列挙になる。`some r: Reviewer \| ...` で書けるのか不明 | 中 |
| CHEATSHEET 宣言表 `rel` | `reachable` が「どれかの設定で」とあるが、多重度で除かれた設定を前提にした reachable がどうなるか（unreachable か empty か）明記なし | 中 |
| CHEATSHEET 公平性 | 「判定は書く人が考える」型で、止まった状態と公平性のない操作の両方が反例に使える点が、例1つ（toggle）でしか示されない | 低 |
| CHEATSHEET 判定の語 | モデル中に期待判定を書く場所（`expect` 等）があるか不明。コメントで残した | 低 |
| ideal-tutorial | `//` コメントがモデル本体の任意位置に書けるかは entity の前の例しかない | 低 |
| CHEATSHEET `scope` | enum と `sig` が混在するモデルで `scope` に enum を書く必要がないことの例がない | 低 |

## 3. 変更提案

**資料** 公平性の段落に「止まり方」の一覧を足す。
- before: 「有効な操作がなくなって止まった実行は、どの公平性も満たす」
- after: 「反例になる実行は3種類: (a) 仮定のない操作が起きずに止まり続ける (b) 有効な操作がなくなって止まる (c) 仮定のない操作も含めた循環で対象の操作が断続的にしか有効にならない（`weak` では防げない）」

**資料** `rel` の行に追記。
- before: 「`reachable` はどれかの設定で成り立てばよい」
- after: 「`reachable` は `fact` と多重度を満たす設定のどれかで成り立てばよい。多重度で除かれる設定（`some` に対する空集合など）だけで成り立つ条件は `unreachable`」

**資料** payload の段落に、引数のない操作で値を引き継ぐ汎用形を示す。
- before: 「引数を増やせないときは値の `if` で分ける」
- after: 「…値の `if` で分ける。メンバーが多いときは、追加の内部操作を作らず、`approve()` を変えずに済む書き方として ○○ を使う」（現状の代替があれば明記、なければ backlog へ）

**診断** `Delivered(payload(...))` の型エラー（`expected one Carrier`）に「値の `if` か、値を引数で受けて guard で照合する」とヒントを出す。

**構文** 期待判定を性質に添える `invariant X expect holds { … }` のような記法か、`// expect:` を `--expect` へ読む規約があると、判定を書き手が考える課題で意図を残せる。
