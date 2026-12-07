# 0146: law の例の評価の費用を、モデル検査と分けて測り直す

[0145](0145-law-examples.md) は対照と追加の検出の条件を満たしたが、費用の条件「`law-check` の合計が1秒以下」を 1.165 秒で満たさず `hold` だった（[0145の記録](../iterations/0145-law-examples.md)）。その時間のほとんどは claim のモデル検査で、law 化の前後の `spec-check` の差（1.619 秒と 1.616 秒）は揺れの幅に収まっていた。指標が、例の評価ではなく既存のモデル検査の費用を含めていたことになる。この計画は、例の評価だけの費用を、モデル検査と分けて測る。

0145 の後に `AckMatchesDelivery` の式を強めた（5f2172982）。0145 の変異の分析は変更前の式で行い、元の式で一致しなかった例を1件外していた。同じ条件で、現在の木の変異の分析も取り直す。

基準は 5f2172982（`feat/spec-law`）。実装の変更はなく、計測のコードだけを足す。

## 計測のコード

置き場所は `evals/experiments/law-examples/`。

- `strip`: spec から `rejects` / `admits` の塊を機械的に除いた版を作る。law・claim・authority・limits は残すので、除いた版の law は `uncalibrated` になる。除いた版は commit せず、計測のたびに一時ディレクトリへ生成し、除いた塊の数を記録する。
- `cost`: release build の `idealis-check` を一時ディレクトリへ複製して凍結し、`law-check SPEC --max-states 200000` を、除いた版（B）と元の版（C）で交互に実行する。
- ランナーに `--timing` を足す。spec を読み込んでモデルを解決した後に、law ごとの `evaluate_law_examples` だけを、warmup 100回の後に 1,000回実行し、中央値を出す。プロセスの起動、spec とモデルの読み込み、claim のモデル検査を含まない。
- 負荷の記録: 計測の間、1分の負荷平均（`sysctl -n vm.loadavg`）を2秒ごとに記録し、`load.json` に保存する。

## 費用（結果を見る前に固定）

### 測るもの

- 対象は 0145 と同じ2つの spec（`fixtures/law-examples/library/spec.ideal`、`examples/model-patterns/worker-microblog/spec.ideal`）と7件の law。
- CLI の差: spec ごとに B→C→C→B の4 run。各 run は20回実行し、その中央値を取る。各 run の前に1回実行して捨てる。spec ごとの差 `d = median(C の2 run の中央値) − median(B の2 run の中央値)` を求め、2つの spec の合計を `d_total` とする。B の2 run の中央値の差を揺れの幅として並べて記録する。
- プロセス内の時間: `--timing` の law ごとの中央値と、7件の合計。

### 閾値

次の2つをどちらも満たせば、費用の条件を満たす。

- プロセス内の時間: 7件の合計が 10 ms 以下。
- CLI の差: `d_total` が 50 ms 以下。

### 負荷の扱い

- 4 run のどれかで、記録した1分の負荷平均の最大が8を超えたら、その組は判定に使わず記録だけに残す。測り直しは2組まで。判定は、打ち切りに当たらなかった最初の組で行う。
- この規則と閾値は、測定の前に決めたものから変えない。

### 観測（probe。採否の証拠にしない）

microblog の各 law の例を名前を変えて10倍・100倍に複製した版で、プロセス内の時間が例の数にほぼ比例するかを見る。

## 変異の分析の取り直し（結果を見る前に固定）

- 0145 と同じランナー、同じ演算子、同じケース（`fixtures/law-examples/cases.json`）を、現在の木で実行する。例は 0145 で commit したものから変えない。
- 条件は 0145 と同じ。対照がすべて期待どおり（分析に使う例が元の式で `matched`、期待を入れ替えると全例が一致しない、scope 外の原子は `invalid`）、7件のうち3件以上で追加検出が1以上。
- 0145 で外した1件の例が、現在の木では外れない（`excludedExamples` が空）ことも記録する。外れた場合は、その事実と理由を記録し、条件の判定は変えない。
- 結果は 0145 の表と並べるが、0145 の数を書き換えない。

## 判定（結果を見る前に固定）

- `adopt`: 費用の条件と、変異の分析の条件をどちらも満たす。採用として次を行う。
  - 4 crate の `SUPPORT.md` から「採用判断前」を外す。
  - `docs/specification.md` に `law` の書き方と、`law-check` の出力（例の判定、wrong-law、uncalibrated、導出する limits）を書く。
  - 0145 の調査で使った文献（TanStack Oracles、bend の `LAWS.bend`、AUnit、Jahangirova ら、Beer ら、Zave と Jackson など）を `docs/` に移す。
  - `uncalibrated` は警告のまま、`--require-calibration` も任意のままにする。既定でエラーにするかは別の判断として扱う。
- `hold`: どちらかの条件を満たさない。文法と評価器は試作のまま残し、満たさなかった条件と値を記録する。
- `reject`: 対照のどれかが失敗し、この計画の範囲で直せない。
- 人工的な式の変異の検出は、実際の仕様の誤りの発見に数えない。0145 で例が示した `AckMatchesDelivery` の食い違いは、実際の仕様で見つかった1件として別に記録する。

## 範囲外

- `witness`（非空虚性）、law 単位の `reviewed` と `stale`、`owns` と gap 分析。
- 人の書き手による例との比較。
- authority の構造化（`{ source, decided }`）。
- lasso の例（`leads_to` / `eventually`）。
