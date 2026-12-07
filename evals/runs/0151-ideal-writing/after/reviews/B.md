# 読者 B のレビュー（業務アプリのバックエンド開発者、形式手法は初めて）

## 1. 課題ごとに迷った点と決め方

### W1 loans
- 借り手の削除: `loans - (b -> Member)`。チートシート「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」をそのまま当てはめた。
- 借り手の付け替え: `loans ++ (b -> m)`。「`r ++ k -> v` は右辺に現れるキーの行を左辺から除いてから右辺を加える」を根拠にした。
- `OneBorrower` を `all b: Book | lone b.loans` と書いた。条件の前に `lone` を置けることは、「集合についての条件」の表には `no A` しか載っておらず、結合の強さの表の 7 行目と例 `worker-deque/last-task.ideal` で確かめた。
- `enum` に `scope Book = …` が要るかどうか。「各メンバーが一つの個体になる」とあるので、不要と判断した。

### W2 retry
- 「増やした結果が 3 なら」の書き方。`update` の右辺は操作前の値を読むので、`phase = if { attempts = 3 } …` と書くと増やす前の値で比べてしまう。「`update` の先頭で `let nextRevision = revision + 1`」を根拠に `let next = attempts + 1` を置き、`next = 3` で分岐した。
- `scope Int = 0..3, steps = 8` は例 `worker-retry.ideal` の書き方に合わせた。

### W3 jobs
- 公平性は「公平性の選び方」の (1)〜(4) に沿って決めた。`work` を有効にする条件 `online` は `toggle` が崩せるので `strong`、引数ごとに必要なので `work(*)`、`online` を作るのは `toggle` なので `weak toggle`。結果は `with { strong work(*) weak toggle }`。
- `FinishesWeakOnly` は `violated` と予想した。根拠は「`weak serve` はずっと有効な操作にしか効かないので、`toggle` だけが起き続ける実行が反例になり」。
- 引数のない `leads_to` の書き方は「`leads_to Served with { … } { 前件 } { 後件 }`」に従った。ガードのない `behavior toggle()` も同じ例にある。
- `//` コメントを書けることはチュートリアルの「説明を複数行・複数言語で書く」にしか載っていない。勘で使った。

### W4 access
- `revoke` での行の削除は W1 と同じく `memberOf - (u -> Group)`。不変条件の `no revoked.memberOf` はチートシートにほぼ同じ文があった。
- `TwoAdmins` は `#memberOf.Admin = 2` と書くかで迷った。この書き方に `scope Int` が要るかどうかが書かれていないので、`U1 in memberOf.Admin, U2 in memberOf.Admin` にして避けた（推測）。

## 2. 分かりにくい点・足りない点

| 場所 | 内容 | 重大度 |
|---|---|---|
| チートシート「集合についての条件」の表 | `no A` はあるが、`lone A`・`one A`・`some A` を条件に書けることが表にない。結合の強さの表から推測するしかない | 中 |
| チートシート「整数と真偽値の状態」、`#A` | `#A = 2` のような要素数の比較に `scope Int` が要るか、範囲外になるかが不明 | 中 |
| チートシート「条件と代入の区切り」 | 「右辺は操作前の値」はあるが、「更新後の値で分岐したい」ときの定番（`let`）が離れた節（「一つの操作内で更新値を選ぶ」）にしかない | 中 |
| 宣言に反する更新 | `lone` で宣言した関係に `invariant … lone …` を書く意味（宣言違反の状態は評価されないので、いつも `holds` になるのか）が分からない | 低 |
| コメント構文 | `//` がチュートリアルの説明文の節にしかない | 低 |
| 公平性 | 「公平性の選び方」はとても役に立った。ただ、`weak` と `strong` のどちらも成り立つときに軽い方を選んでよいかが書かれていない | 低 |

## 3. 変更の提案

**資料 1（集合についての条件の表）**
- before: `` `no A` 空、`#A` 集合の要素数 ``
- after: `` `no A` 空、`some A` 1個以上、`lone A` 0か1個、`one A` ちょうど1個（例 `all b: Book | lone b.loans`）、`#A` 集合の要素数 ``

**資料 2（条件と代入の区切りの節の末尾に追記）**
- before: （なし）
- after: 「更新後の値で分岐するときは、`let next = attempts + 1` で束縛し、`attempts = next`、`phase = if { next = 3 } then Failed else Trying` と書く。`if { attempts = 3 }` は増やす前の値を読む。」

**資料 3（`#` の説明に追記）**
- before: `` `#A` 集合の要素数 ``
- after: `` `#A` 集合の要素数。`#A = 2` のような比較に `scope Int` が要るか（要らないか）を明記する ``

**診断 1**
- before: `lone` で宣言した関係について、同じ制約の `invariant` を黙って `holds` にする。
- after: 「この invariant は宣言 `loans: Book -> lone Member` と同じ制約です。宣言違反は `Declarations` が報告します」という情報診断を出す。

**診断 2**
- before: `weak a` を指定した操作のガードを、ほかの操作が無効にできても何も出ない。
- after: 「`work` のガード `online` は `toggle` が false にします。`strong` を検討してください」という助言を出す。

**構文 1**
- before: `online = if { online } then false else true`
- after: 値の否定 `online = not online` を認める。今は「`not` は条件にだけ書け、値には書けない」ため、反転を書くのが回りくどい。
