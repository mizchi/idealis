# モデルの変異体と照合の判別力 (`idealis mutate`)

照合が「何でも通す」ものでないことを確かめるには、壊したモデルで照合を流し、食い違いが出ることを見る。`idealis mutate` はこの負の対照を、有限モデル artifact (`modelt.finite-model` v1) に対する機械的な変異で作る。変異体ごとに [`idealis drive`](stdio-driver.md) と同じ照合を流し、殺した数を数える。

数字が示すのは**照合の判別力**だけである。人工的に壊したモデルを殺せても、実装の未知のバグを見つけたことにはならない。

モデル自身の性質がモデルの変更をどれだけ検出するかを測るには、`.ideal` のソースの操作と初期状態を変える `idealis-check mutate` を使う（[idealis-check の README](../crates/idealis-check/README.md#measure-what-the-properties-pin-down)）。

```sh
idealis mutate list counter.json                         # 変異体と分類
idealis mutate list counter.json --witnesses             # 分類の根拠になる trace も出す
idealis mutate show counter.json 'observation:s0.t0#0'   # 変異体のモデル JSON (drive --model にそのまま渡せる)
idealis mutate run counter.json -- perl driver.pl        # edge-cover で各変異体を照合
idealis mutate run counter.json --property --seed 1 --cases 64 --max-length 16 -- perl driver.pl
idealis mutate run counter.json --max-mutants 20 --mutant-seed 3 --min-score 0.9 --report out.json -- perl driver.pl
```

## 変異の演算子

演算子はコンパイル済みのグラフ (初期状態・遷移先・観測) だけを変える。そのため、どの frontend から作った artifact にも同じように使える。`violations` は変えない。

| 演算子        | id の形                                             | 内容                                                                     |
| ------------- | --------------------------------------------------- | ------------------------------------------------------------------------ |
| `initial`     | `initial:i<k>->s<j>`                                | 初期エントリ k の状態を、別の状態 j に変える。初期観測はそのまま         |
| `observation` | `observation:i<k>#<c>`、`observation:s<i>.t<j>#<c>` | 初期観測、または遷移の観測を、別の観測値 (候補 c) に変える               |
| `drop`        | `drop:s<i>.t<j>`                                    | 遷移を 1 本消す                                                          |
| `redirect`    | `redirect:s<i>.t<j>->s<x>`                          | 遷移先を別の状態 x に変える。観測はそのまま                              |
| `swap`        | `swap:s<i>.t<j>.t<u>`                               | 同じ状態の遷移 j と、その後で観測が異なる最初の遷移 u の観測を入れ替える |

- `s<i>` は `states` の i 番目、`t<j>` はその状態の j 番目の遷移、`i<k>` は `initial` の k 番目。id は同じ artifact と同じ `--max-candidates` に対して安定する。
- 候補の数は位置ごとに `--max-candidates` (既定 3) で打ち切る。候補の順は決まっている。
  - `initial`: 元の初期状態から幅優先で近い状態、残りは artifact 順。
  - `redirect`: 遷移元自身 (自己ループ)、同じ状態の他の遷移先、初期状態、残りは artifact 順。
  - `observation`: 同じ状態の他の遷移の観測、遷移先から出る遷移の観測、初期観測、残りはモデル全体の出現順。
- `--operators drop,redirect` のように選べる。

遷移を非決定的にする (同じ action に別の遷移を足す) 演算子は入れていない。モデルが許す観測が増えるだけなので、元のモデルに合う Driver では決して殺せず、下の `undetectable` に必ず分類されるため。

## 分類 (等価な変異体の扱い)

照合 (idealis-core の逐次照合) は、ここまでの観測と矛盾しないモデル状態の集合を追う。次の action をどの状態も実行できなければ case は `invalid` で終わり、ホストはその action を Driver に送らない。実行できる状態があるのに観測を許す遷移が無ければ `mismatch` になる。

元のモデルに合う SUT は、元のモデルが matched にする trace しか出さない。そこで各変異体を、元のモデルと変異体の状態集合の組を有限グラフ上で探索して、次の 4 つに分ける。

| class             | 意味                                                                                                                                                                    |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `distinguishable` | 元のモデルが matched、変異体が mismatch にする trace がある (`witnessSteps` にその長さ、`--witnesses` で trace 自体)。そういう SUT の振る舞いを照合が引き出せれば殺せる |
| `undetectable`    | 元のモデルとは判定が違う trace があるが、どれも変異体側では `invalid` (action を拒む) になる。元のモデルに合う Driver では殺せない                                      |
| `equivalent`      | すべての trace で同じ判定になる (到達できない部分だけを変えた場合など)                                                                                                  |
| `unknown`         | `--max-pairs` (既定 100000) を使い切って決まらなかった。等価かもしれない                                                                                                |

- `equivalent` と `undetectable` は照合を流さず `excluded` とし、得点の分母から外す。殺したことにも、生き残ったことにもしない。
- `unknown` は照合を流す。生き残ったら `totals.possiblyEquivalent` に数える。
- 探索は、元のモデルで到達できる状態集合を 1 度だけ求め、変異体ごとに「変えた状態を含む集合」(初期の変異なら reset) から先だけを調べる。両方の集合が同じ組は以後も同じ振る舞いになるので辿らない。
- 決定的なモデルで遷移を消すと、その action を拒むだけなので `undetectable` になる。これは `idealis drive` が「SUT がモデルより多くを受け付ける」ことを検出しないという、照合の性質を表している。

## `mutate run`

1. 元のモデルで同じ照合を流す (baseline)。matched / passed でなければ、変異体を 1 つも流さず status `baseline-failed`、終了コード 2。元のモデルを通らない照合の数字は意味を持たないため。
2. `distinguishable` と `unknown` の変異体を、`--mutant-seed` (既定 1) の xorshift32 で並べ替えた順に流す。`--max-mutants N` で打ち切った残りは `not-run`。
3. 変異体ごとに新しい Driver プロセスを起動し、`hello` の `model` は元のモデル名のまま送る。

| outcome    | 意味                                                                                                                    |
| ---------- | ----------------------------------------------------------------------------------------------------------------------- |
| `killed`   | 照合が mismatch / failed で終わった (終了コード 1 相当)。`mismatch` に食い違いを残す                                    |
| `survived` | 照合が matched / passed で終わった                                                                                      |
| `invalid`  | 照合が判定に至らなかった (Driver の失敗、`--property` の exhausted など)。`error` / `status` に理由。殺したことにしない |
| `not-run`  | 予算で打ち切った                                                                                                        |
| `excluded` | `equivalent` / `undetectable`                                                                                           |

- `score` は `killed / (killed + survived)`。分母が 0 なら `null`。
- status は `complete` (全部流した)、`bounded` (`not-run` がある)、`empty` (得点の分母が 0)、`baseline-failed`。
- 終了コードは `complete` で 0、`--min-score X` を下回ったら 1、`bounded` / `empty` / `baseline-failed` と、モデル・Driver の起動の失敗は 2。
- 照合の選択肢 (`--edge-cover` / `--property ...` / `--replay` / `--timeout`) は `drive` と同じ。結果 JSON (`idealis.mutation-report` v1) は stdout と `--report` に書く。
- `--concurrent` は扱わない (下の対象外を参照)。

## 測定例 (テストの fixture)

`crates/idealis-cli/tests/mutate_cli.rs` が使う上限 3 のカウンタ (`counter.json`、遷移 10 本) と、それに合う Driver (`tests/drivers/counter.pl`) での値。全部で 82 変異体、うち `drop` の 10 個が `undetectable`、残り 72 個が `distinguishable`。

| 照合                                                                         | killed | survived | score |
| ---------------------------------------------------------------------------- | -----: | -------: | ----: |
| `--edge-cover`                                                               |     49 |       23 |  0.68 |
| `--property --seed 1 --cases 64 --max-length 4`                              |     60 |       12 |  0.83 |
| 同上、inc / dec が `"ok"` しか返さないモデルと Driver (`counter-acked.json`) |     54 |       18 |  0.75 |
| `--property --seed 1 --cases 64 --max-length 16`                             |     72 |        0 |  1.00 |

- edge-cover で生き残った 23 個はすべて `redirect`。edge-cover は変異体のグラフ上で「遷移元への最短経路 + その遷移」を作るので、遷移先を変えた遷移の後の振る舞いを確かめる case が作られにくい。
- 観測の粒度を落とした Driver (書き込みの応答を `"ok"` にする) は、短い property では生き残りが増える (`redirect` 9 → 15)。edge-cover ではどちらも 49 / 23 で差が出なかった。
- 短い property で生き残った `observation` の 3 個は、状態 3 の `read` の変異。届くには inc を 3 回続けた後の read (長さ 4) が要り、この seed の 64 case には含まれなかった。
- 非決定的な `coin.json` (表と裏) に、常に表を出す Driver を当てると、裏の分岐の変異体は `distinguishable` なのに生き残る。照合が引き出せない振る舞いは殺せない。

これらはいずれも人工的な変異体の数で、実装のバグを見つけた数ではない。

## 対象外

- `--concurrent` の変異体。並行の照合は確率的で、全 action が全到達状態で実行できることを要求するため、`drop` などの変異体はその前提を壊す。生き残りと「たまたま競合が起きなかった」ことの区別も要る。
- Driver 側の変異 (書き込みを捨てる、設定を 0 にする など)。SUT と Driver の言語に依存する。
- 変異体の並列実行と、経過時間による予算。予算は再現できる `--max-mutants` だけにしている。
