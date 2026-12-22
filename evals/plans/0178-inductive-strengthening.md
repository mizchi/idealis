# 0178: 補題を足して `inductive` の relative を減らす

0177 の後、corpus の `relative` は 78 個（54 ファイル）だった。relative は、ほかの invariant を仮定すれば成り立つが、仮定した invariant のどれかが帰納的と示せていないという答え。同じファイルの帰納的でない invariant は 61 個で、そのうち 20 個は参照評価器でも破れる（モデルに意図して入れた誤り）。残りの 41 個は参照評価器では保たれるのに、単独では帰納的でない。これを補題で強めて示す（mizchi の選択、2026-12-23）。

## 方法

Houdini 法を使う。候補の補題の集合と、仮定する invariant（`expect holds` のもの）の集合から始める。初期状態で破れるものと、遷移の後で破れるものを、矛盾がなくなるまで落とす。残った集合は初期状態で成り立ち、遷移で保たれるので、そこに残った invariant は帰納的と示されたことになる。候補の選び方は証明の健全性に関わらない。

- 候補は、原子の間の可変の関係の各行（事前状態で変数を持つ行）を文字とする 1 文字の節と 2 文字の節。`replyPending` に `Old` があれば `stored` にも `Old` がある、のような含意と排他を表す。
- 行が 64 を超えるモデルでは試さない。
- 新しい答え `strengthened`: 補題と合わせて帰納的と示した invariant。使った補題は invariant ごとに `.ideal` の式で返す。補題なしで示したものは今までどおり `inductive`。
- 強化は、帰納的でない invariant があるモデルだけで試す。

## 判定基準（結果を見る前に固定）

- `crates/idealis-check/tests/inductive.rs` に、単独では not-inductive で、補題で `strengthened` になる invariant（upload の `VisibleWasStored` と同じ形）と、参照評価器で破れるので `strengthened` にならない invariant を加える。
- corpus で、`strengthened` と答えた invariant が参照評価器の `violated` と食い違う数が 0。返した補題も、参照評価器ですべて保たれる。
- 41 個のうち `strengthened` になった数と、relative から `strengthened` になった数を記録する。採用の閾値は置かず、数と費用を記録する。
- corpus 全体の時間の増加を記録する（0177 の最後は 99 秒）。
- `just check` が通る。

## 対象外

- 整数や record・列の値を含む補題。
- 補題を最小にすること（返す補題は Houdini で残ったもの全部か、その縮小）。

## 結果（1 回目、2026-12-23）

corpus は 0177 と同じ集め方（release、1 ファイル 120 秒、`--max-work 20000000`）。invariant は 397 個（#384 の除算の fixture で 2 個増えた）。

| 答え          | 0177 の最後 | 1 回目 |
| ------------- | ----------- | ------ |
| inductive     | 181         | 181    |
| strengthened  | -           | 106    |
| relative      | 78          | 14     |
| not-inductive | 123         | 81     |
| budget        | 4           | 4      |
| unsupported   | 9           | 11     |

- `strengthened` の 106 個のうち、参照評価器で `violated` のものは 0。返した補題は重複を除いて 162 個で、それぞれを invariant としてモデルに足して参照評価器で問うと、すべて `holds`（式として読めないものも 0）。
- 対象の 41 個（参照評価器で保たれるが単独では帰納的でない）のうち 28 個が `strengthened`、13 個が not-inductive のまま。参照評価器で破れる 20 個はすべて not-inductive のまま。
- 答えの移り変わりは、not-inductive から `strengthened` が 42 個、relative から `strengthened` が 64 個。
- 補題の数は invariant あたり中央値 2、最大 15。Houdini で残った節は upload で 62 個あり、多重度などで成り立つものが大半だったので、半分ずつから 1 個ずつへ外しても帰納的なままのものを外す縮小を加えた（上限 200 回の求解）。upload の `VisibleWasStored` は `Old in replyPending implies Old in stored` を含む 7 個になった。
- corpus 全体は 99 秒から 108 秒。unsupported の 2 個の増加は #384 の fixture（定数で決まらない除数）で、この計画とは関係しない。

## 結果（2 回目、2026-12-23）

1 回目で残った 13 個を調べると、どれも Houdini は最後まで回り、必要な補題が候補の外にあった。次の 3 つを足した。

- 欄が原子の record と、原子の列の値の行（`(Primary -> Receipt { body: A, issuedAs: V1 }) in old`、`Queue[] in queue`）。
- 関係やキーが空でないことを 1 文字にしたもの（`some favored`、`some Primary.captured`）。行で書くと原子の数だけの長さの節が要る `notified implies some favored` を 2 文字で書ける。
- Bool の関係は `notified` と `(not notified)` で書く。比較の `notified = true` は `implies` と並べると括弧が要る型エラーになった（参照評価器で 30 個の補題が読めなかったことで分かった）。

列の値の行を一度に候補へ入れると、channel（`Waiters` の値が 40 通り）で Houdini の後に残る節が多く、縮小が上限で止まって補題が 366 個になった。原子の行と空でないことで先に探し、示せなかった invariant にだけ record と列の行を足す 2 段にして、10 個になった。縮小も、2 文字の節を 1 文字の節を固定して減らしてから 1 文字の節を減らす 2 段にした（一度に半分ずつ外すと、後半の 1 文字の節がまとめて外れ、同じことを言う 2 文字の節が残った）。

計測の変更: corpus の出力を 20,000 文字で切っていたため、補題の多い channel の JSON が壊れ、補題の確認から漏れていた。4,000,000 文字にした。invariant は 402 個（#385 の record をキーにする fixture で増えた。その 5 個は inductive が関係の形を扱えず unsupported）。

| 答え          | 1 回目 | 2 回目 |
| ------------- | ------ | ------ |
| inductive     | 181    | 181    |
| strengthened  | 106    | 119    |
| relative      | 14     | 13     |
| not-inductive | 81     | 69     |
| budget        | 4      | 4      |
| unsupported   | 11     | 16     |

- `strengthened` の 119 個のうち参照評価器で `violated` は 0。補題は重複を除いて 245 個で、すべて参照評価器で `holds`、読めないものは 0。inductive と relative の突き合わせも食い違い 0。
- 対象の 41 個のうち 36 個が `strengthened`（1 回目の 28 個に 8 個を加えた）。残る 5 個は half-open・decoder-membership・deadline・delivery-revision・graph-version-reuse。delivery-revision は整数の欄（revision）が要る。
- 補題の数は中央値 2、最大 20。補題が 0 個の `strengthened` が 24 個あり、どれも示せない invariant（参照評価器で破れるもの）を仮定から外せば補題なしで成り立つもの。
- corpus 全体は 108 秒から 128 秒（計測中のロードアベレージは 11 から 14、ファイルごとに 3 秒以上増えたのは sum-closure と receipt-frontier だけ）。
