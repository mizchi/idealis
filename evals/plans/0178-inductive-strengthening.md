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

## 結果（3 回目、2026-12-23）

2 回目で残った 5 個について、それぞれ別のサブエージェントが、モデルの写しに補題を手で足して示せる形を探し、参照評価器で確かめた（リポジトリは編集しない）。

| モデル              | 示すのに要った補題                                   | 候補との差                                       |
| ------------------- | ---------------------------------------------------- | ------------------------------------------------ |
| delivery-revision   | `some winner implies some accepted`                  | 整数の欄を持つ record の関係に空でない文字がない |
| deadline            | `outcome` が Idle か Pending なら `releaseCount = 0` | 整数の文字がない                                 |
| half-open           | Open のあいだ `r.pending` は `generation` と異なる   | 原子ごとでは 3 文字の節                          |
| graph-version-reuse | `capturedGeneration = generation` を含む節           | 3〜4 文字の節                                    |
| decoder-membership  | sealed かつ sent なら promised                       | 3 文字の節                                       |

前の 3 つに当たる文字を足した。

- 空でない文字を、値が書けない（整数を含む）関係にも作る。値の中の整数は状態ごとの項（`|pre.accepted.revision|`）なので、pre と post の行は整数の位置を同じとみなして突き合わせる。
- 整数の変数と `scope Int` の各定数の等式（定数が 4 個まで）。2 つの変数の比較は組の数が行を上回るので入れない。
- キーで引いた値や関係と、同じ原子の sort の変数の等式（`First.pending = generation`）。キーどうしの組は入れない。

整数と等式の文字は、行が 64 に収まる分だけ足す。収まらないときに探索ごと諦めると、これまで補題が見つかっていたモデルが示せなくなるため。

| 答え          | 2 回目 | 3 回目 |
| ------------- | ------ | ------ |
| inductive     | 181    | 181    |
| strengthened  | 119    | 123    |
| relative      | 13     | 13     |
| not-inductive | 69     | 65     |
| budget        | 4      | 4      |
| unsupported   | 16     | 19     |

- invariant は 405 個（別の作業で増えた fixture の 3 個は unsupported）。
- 答えが変わったのは 4 個で、すべて not-inductive から strengthened。half-open・deadline・delivery-revision と、対象外だった partition-restart の PublishedRowBelongsToCurrentCheckpoint。
- `strengthened` 123 個で参照評価器で `violated` は 0。補題は 294 個ですべて `holds`。inductive と relative の突き合わせの食い違いも 0。
- ファイルごとの時間の増加は最大 4 秒（decoder-membership、receipt-frontier、delivery-ticket-watermark）。corpus 全体は 149 秒。
- 残る graph-version-reuse と decoder-membership は 3 文字以上の節が要る。候補の数が文字数の 3 乗で増えるため、入れるなら費用を先に測る。

## 結果（4 回目、2026-12-23）

残る 2 個（graph-version-reuse、decoder-membership）は 3 文字以上の節が要る。

まず 3 文字の節をすべて候補にして測った。graph-version-reuse は 46 行で候補が 125,672 節になり、示せたが 169 秒かかった。decoder-membership は 10 分で終わらなかったので止めた。採らない。

代わりに、2 文字までの Houdini の後で、まだ示せない invariant の CTI を IC3 と同じ手順で塞ぐ段を足した。

1. Houdini の節と対象の invariant を仮定した CTI を求め、その pre の状態の文字を cube にする。
2. cube に初期状態がなく、cube の外の状態から 1 歩で入れないなら、後ろの文字（空でないことや比較）から順に、外しても同じことが言えるものを外し、否定を節として足す。後ろから外すのは、行の所属の文字を残して読みやすくするため。
3. 外の状態から入れるなら、その状態の cube を先に塞ぐ（深さ 8 まで）。初期状態が cube に入るか、解が出ないなら、その invariant を諦める。
4. 足した節で除かれた cube は塞ぎ直さない。これがないと同じ節を何度も足していた。

1 個の invariant に塞ぐ cube は 64 まで。1 個が示せたら、その節を使って残りを試し直す（decoder-membership は NoDroppedLegacyReply を先に示してから SafeRetirement が示せた）。この段では値どうしの等式の文字を使わない。使うと cube の大半が等式になり、補題が読めず、64 の上限内で示せなかった。

示せたかは、足した節とすべての仮定を合わせた条件が成り立たないことで判定し、足した節はどれも初期状態で成り立つことを確かめているので、cube の文字が状態を粗くしか表さないことは結論の健全性に影響しない。

| 答え          | 3 回目 | 4 回目 |
| ------------- | ------ | ------ |
| inductive     | 181    | 181    |
| strengthened  | 123    | 127    |
| relative      | 13     | 12     |
| not-inductive | 65     | 62     |
| budget        | 4      | 4      |
| unsupported   | 19     | 21     |

- invariant は 407 個（別の作業で増えた fixture の 2 個は unsupported）。
- 答えが変わったのは 4 個: decoder-membership の 2 個、graph-version-reuse と、対象外だった graph-version の PublishedMatchesCurrentGraph。
- 1 回目で残った 13 個はすべて `strengthened` になった。対象の 41 個もすべて。
- `strengthened` 127 個で参照評価器で `violated` は 0。補題は 330 個ですべて `holds`。突き合わせの食い違いも 0。補題の書き方（1 文字の側の括弧を外した）を変えた後、3 文字以上の補題を持つ 3 ファイルの 48 個も確かめ直し、すべて `holds`。
- decoder-membership の補題はサブエージェントが手で見つけた形と同じ `(Original in sent and Original in taken) implies Original in promised` を含む。
- 時間の増加はファイルごとに最大 5 秒（sum-closure）。corpus 全体は 162 秒（計測中のロードアベレージは 4 から 8）。
