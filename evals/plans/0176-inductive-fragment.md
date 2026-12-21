# 0176: `inductive` の断片に閉包・`withoutKeys`・個数を加える

mizchi の判断（2026-12-22）で、SMT の軸のうち invariant の検査を先に広げる。0171 で取り込んだ `idealis-check inductive` は、`examples/`・`fixtures/` の単独で読めるモデルの invariant の約半分に `unsupported` と答える。対象外の理由のうち、有限の個体の上の式で、整数の差分制約（rusmt が解ける形）に落とせるものから加える。

## 変更前の計測（2026-12-22、`--max-work 20000000`）

invariant を持つ 234 ファイルのうち、単独で読めて答えが出た 208 ファイル、387 個の invariant。

| 答え            | 数  |
| --------------- | --- |
| `inductive`     | 51  |
| `relative`      | 22  |
| `not-inductive` | 50  |
| `budget`        | 67  |
| `rejected`      | 6   |
| `unsupported`   | 191 |

`unsupported` の理由で多いもの: `reachableFrom` 26、`Count`（式の中の `#`）21、`closure` 20、`#` の比較 15、列や record の値を持つ関係 約 46、`choose` 9、範囲 `lo..hi` 8、`withoutKeys` 7、整数の集合 7。

## 変更

- `closure(r)`: 有限の個体どうしの二項関係について、自分との結合を繰り返して二乗し、節点の数に届くまで和をとる。各段の行の有無は補助の Bool 変数に置く。
- `reachableFrom(roots, r)`: `roots + roots.closure(r)`。参照評価器と同じく、開始点を含む。
- `withoutKeys(r, keys)`: キーが `keys` にない行だけを残す。
- `#e`（式の中と比較の両方）: `e` の行がすべて有限の個体の組なら、補助の整数 `c` を置き、「ちょうど j 行ある」ときに `c = j` とする（j = 0..行の数）。「少なくとも j 行」は逐次の数え上げの Bool 変数で表す。整数の差分制約の外に出ない。整数を含む集合の `#` は対象外のまま。

## 判定基準（結果を見る前に固定）

- `crates/idealis-check/tests/inductive.rs` に、各構成で `inductive` になる invariant と、参照評価器が違反と答えるため `not-inductive`（確かめた CTI）になる invariant を加える。
- corpus で、変更後に `inductive` または `relative` と答えた invariant のうち、参照評価器が `violated` と答えるものが 0（食い違い 0）。
- `not-inductive` の CTI は従来どおり参照評価器で確かめたものだけ（確かめられなければ `error`）。
- 上の4つの理由による `unsupported` が corpus から消える。
- `budget` が増えた分は記録する。増えても不採用の理由にはしないが、増えた invariant を列挙する。
- `just check` が通る。

## 対象外

- 列・record の値を持つ関係、`choose`、`lo..hi`、整数の集合、整数を含む集合の `#`。
- 予算切れを減らす工夫。

## 計測中に変えたこと

- 最初の計測で、閉包を持つ例は Bool の場合分けだけで rusmt の予算を使い切った（3 節点の例で 2 億 work）。rusmt の分岐探索は節学習を持たない。rusmt に `Problem::solve_cdcl`（ralloy の CDCL と差分制約の Bellman-Ford、負の閉路を否定する節を足して解き直す）を加え、`inductive` はこれで解く。`solve` と JSON プロトコルは変えない。
- 80 節点の閉包で、集合の結合による二乗が `n^4` の項を作り、work の外で止まった。閉包は節点の行列で二乗し、`n^3` × 段数が 100 万を超える閉包は `a closure over N nodes` の `unsupported` にした。
- 参照評価器との突き合わせで、`inductive` が `violated` と食い違う invariant が 3 つあった（`fixtures/named-members/` の 2 ファイル）。`--config` のない検査がモデル自身の scope だけを見て、構成ごとの scope（個体の数）を見ていなかった。以前は `#` が対象外で表に出ていなかった。構成の scope ごとに検査し、invariant ごとに最も弱い答えを採るようにした。

## 結果（2026-12-22、`--max-work 20000000`、ファイルごとに 120 秒で打ち切り）

単独で読めて答えが出た invariant は 395 個（変更前は 387 個。変更前に出力が読めなかったファイルが答えを返すようになった分の差で、内訳は追っていない）。

| 答え            | 変更前 | 変更後 |
| --------------- | ------ | ------ |
| `inductive`     | 51     | 125    |
| `relative`      | 22     | 60     |
| `not-inductive` | 50     | 90     |
| `budget`        | 67     | 0      |
| `rejected`      | 6      | 12     |
| `unsupported`   | 191    | 108    |

- 参照評価器との食い違い: `inductive`・`relative` と答えた 115 ファイルの invariant で、参照評価器が `violated` と答えたものは 0。時相の性質があってモデル全体を断られたファイルは、invariant ごとに `--question` で問い直した。
- 打ち切りは 0、最も遅いファイルは 21 秒。
- 残る `unsupported`: 列・record の値を持つ関係 78、`choose` 9、`lo..hi` 8、整数の集合 7、閉包の上限 6。
- 増えた `rejected`: 個数の数え上げの補助変数が rusmt の宣言の上限 4096 を超えるもの 6、差分制約の外 6。
- 判定: 4 つの理由による `unsupported` は corpus から消え、食い違いは 0。採用する。
