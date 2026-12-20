# 0170: rusmt で、整数の範囲を限らない帰納法の検査を試作する

[plan](../plans/0170-induction-rusmt.md)のとおり、[evals/experiments/induction-rusmt](../experiments/induction-rusmt/)に試作を作った。有限の sort の個体は scope の中で展開し、整数は範囲を限らない `Int` で表して、invariant の帰納性を rusmt で検査する。CTI は参照評価器で確かめ直す。採用は判断していない。

## 結果を見た後に直したこと

1回目の corpus 実行（`examples/`・`fixtures/` の 345 ファイル）の結果を見て、次を直した。直した後に同じ corpus で全体を実行し直した（下の数はすべて2回目）。

- **符号化の誤り。** `expect violated` の invariant と、構成が検査しない invariant を、すべての VC で仮定から外していた。そのため、その invariant 自身の操作の VC でも前の状態で仮定しておらず、前の状態が既にその invariant を破る CTI を返していた。帰納法の段では、検査する invariant 自身を常に前の状態で仮定するように直した。仮定に加えるのは、期待が `holds` の invariant だけにした（以前は「`violated` でない」で、構成が検査しない invariant も仮定していた）。CTI の検査し直しは、この誤りを確かめられない CTI として 5 モデルで示した。
- **検査し直しの誤り。** 構成が検査する性質を選ぶ（#283）モデルでは、その選択が検査し直しのモデルに残り、参照評価器が invariant を検査しなかった。選択と `unchecked` を外した。
- **rusmt の上限。** `and` / `or` の引数が 64 を超えると rusmt が拒否する（36件）。64 ずつ入れ子にした。
- **rusmt の予算。** 時間を待つモデルの VC が、VC ごとの work 200万では答えなかった。式を小さくし（等号の向きをそろえて重複を除く、二重否定と相補的な対の簡約、`if` の分岐のガードが排他的なら値が1つである制約を省く、複数の分岐を持つ整数値に補助の Int を1つ割り当てる）、予算を 2億にした。`fixtures/composition/timed-wait/wait.ideal` の `tick` の VC は、200万では予算切れ、2億では 2.4 秒で sat になる。

## 正しさ

| 基準                                                         | 2回目 |
| ------------------------------------------------------------ | ----: |
| 帰納的と答え、参照評価器が scope の中で破れると答えたもの    |     0 |
| 参照評価器が破れると答え、帰納的と答えたもの                 |     0 |
| 帰納的でないと答え、CTI を検査し直しで確かめられなかったもの |     0 |

人工故障（同じ corpus）:

| 故障                            | 確かめられない CTI が出た invariant | 帰納的と答え参照評価器が破れると答えたもの |
| ------------------------------- | ----------------------------------: | -----------------------------------------: |
| 代入されない変数の frame を外す |                                 158 |                                          0 |
| `Nat` の非負を外す              |                                  15 |                                          0 |

どちらも、CTI の検査し直しで検出した。これは2件の故障を検出できることを示すだけで、ほかの誤りがないことは示さない。

## 答えの内訳

345 ファイルのうち、単独で読めたのは 210 モデル。そのうち少なくとも1つの invariant が断片に入ったのは 113 モデル。読めないファイルは、型だけの部品と、複数のモデルを持つファイル。行は invariant と構成（構成を選ばない `(any)` と、各構成）の組（510 行）。

| 答え \ 参照評価器 | holds | violated | 構成なし（`(any)`） | その他 |
| ----------------- | ----: | -------: | ------------------: | -----: |
| inductive         |    70 |        0 |                   7 |      0 |
| relative          |    29 |        0 |                   1 |      0 |
| not-inductive     |    34 |       18 |                   6 |      1 |
| budget            |    52 |        1 |                   2 |      0 |
| rejected          |     5 |        0 |                   0 |      0 |
| unsupported       |   177 |       13 |                  20 |     11 |

- 「not-inductive / holds」の 34 行は、scope の中では成り立つが帰納的でない invariant。CTI の前の状態は scope の中で到達できない。invariant を強めれば帰納的になりうる。
- 「budget / violated」の1行は `watch.ideal` の `manyLosses`。帰納的とは答えていない。
- `rejected` の 5 行は、rusmt が差分制約に落とせない式（2つの変数の和など）。
- `unsupported` の理由（invariant と構成の組）: 対応しない形の関係（整数の集合を値に持つ関係、整数の範囲の sort など）87、`lo..hi` 25、`reachableFrom` 23、`#` 39、閉包 20、整数の集合 11、`choose` 9、`--` 7。

## #323 の動機

- `fixtures/composition/timed-wait/handshake.ideal` の `alternating` 構成で、`OwedIsPending` を整数の範囲を限らずに帰納的と答えた。`saturating` 構成では帰納的でないと答え、CTI（`sent = taken = 3` で `request`）を参照評価器で確かめた。
- `wait.ideal` の `GivesUpOnlyAfterRetrying` は、`real` 構成で帰納的でないと答えた。参照評価器は成り立つと答えるので、強める必要がある invariant。CTI は検査し直しで確かめた。
- `watch.ideal`（部品の合成）の6行はすべて予算切れ。
- 構成を選ばない `(any)` で帰納的と答えたのは 7 行（`fixtures/configs/limit.ideal` の `WithinLimit` など）。rel の値を固定せずに、すべての上限について帰納的と答えている。
- 帰納的と答えた 47 モデルのうち、整数の状態か rel を持つのは 19。

## 費用

3つの実行（基準と2つの人工故障）を並列にした全体の実時間は約 50 分。予算切れの VC は1つあたり数秒かかる（work 2億）。rusmt には節学習がなく、Boolean の分岐が増えると work が尽きる。予算切れの 55 行の多くは、個体を展開した関係が多いモデル（`worker-transfer`、`worker-deque`、`cancellation`）と、部品の合成。

## 判断

plan の基準では **adopt**。食い違いは0で、時間を待つモデルの invariant（`handshake.ideal` の `OwedIsPending`）を範囲を限らずに帰納的と答えた。`idealis-check` の検査として取り込む別の計画を立てる。その計画で扱う残りの課題:

- 予算切れ（55行）。rusmt に節学習を足すか、VC を分けるか。
- `lo..hi`・`#`・整数の集合など、断片の外の式。`lo..hi` は区間の制約に、`#` は有限の個体の数え上げに落とせるが、`#` は和なので差分制約の外。
- 帰納的でない invariant に、強める候補を示すかどうか。

## 再現

```sh
cargo build --release --manifest-path evals/experiments/induction-rusmt/Cargo.toml
find examples fixtures -name '*.ideal' | sort | while read f; do
  evals/experiments/induction-rusmt/target/release/idealis-induction-rusmt "$f" 2>/dev/null
done > base.jsonl
INDUCTION_MUTANT=frame …   # 人工故障
```

2回目の基準の実行は [runs/0170-base.jsonl](../experiments/induction-rusmt/runs/0170-base.jsonl)。
