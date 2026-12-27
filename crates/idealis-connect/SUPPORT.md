# idealis-connectの対応チェックリスト

チェック済みは有限生成器からの生成・評価・縮小・再生・差分比較。SUTとテストランナーはホストが所有する。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] 有限状態機械のGeneratorとxorshift32-v1のseedによる操作列生成。長さ・終端・受理条件を扱う。任意の tla feature は具体グラフから安全に射影し、有限モデルの生成・実 Driver の照合・縮小に接続する。Rust では `tla::FiniteModel` と保存した反例の全操作列 `Report::counterexample_actions`（`Option<Vec<tla::Value>>`）を公開する。
- [x] Session::propertyでEvaluate/Doneのeffectを返し、correlation ID付きの評価を受け取る。
- [x] matched、signature付きmismatch、invalid、unknown、errorを区別する。
- [x] 同じ失敗signatureを保つ操作削除と再現確認。受理条件を満たす単一削除に対するminimalと予算切れのboundedを区別する。
- [x] 保存Caseの全actionsを使う再生。seedからの再生成ではなく、期待signatureの非再現をerrorにする。
- [x] 許容観測集合と各targetの差分比較。対象の多数決をオラクルにしない。
- [x] Scheduleのactorごとの順序を保つ操作列と有限Generatorへの変換。
- [x] version付きCase、JSONのsafe integer、protocol/resource上限とwork予算。
- [x] 構造の上限 `Limits` (case の action 数・セッションの case 数・Generator の状態数と遷移数・trial 記録) を Plan / shrink / replay と wire の `limits` で設定する。既定値は従来値、固定の上限 `Limits::CEILING` を超える値と 0 は拒否する。超過は `limit` (name / configured / actual / ceiling) 付きの resource error で、変更方法を message に含める。
- [x] serde/serde_jsonを使う独立Rustライブラリ、nativeのEngine::dispatchとホストimport不要のWasm ABI v1。
- [x] `roracle` featureによる、OracleGroupを使った生成と、ホストが列挙した候補での任意の型の入力の縮小。同じ実装・同じ種類の失敗だけを採用し、別種の失敗とreferenceの失敗を分けて数える。

## 非対応・対象外

- [ ] 生成器によるscalar値の縮小、任意の高階Strategy、Proptest/fast-checkのStrategyやseedとの互換性。
- [ ] thread/awaitの自動計装、ブロッキング、weak memoryのモデル化、SUTの自動実行。
- [ ] 外部solverの内蔵、任意言語の静的検証、PBTのpassedからのモデル完全探索の証明。
- [ ] 一つのruntime内の並列セッション。workerごとに別runtimeを使う。

## 制約と根拠

- [x] 上限の超過を切り詰めて passed / complete にしない。生成や SUT 実行の前に error にする。
- [x] passedは指定数の有効caseが正常だった意味。invalidだけならexhausted、work不足ならinconclusiveとする。
- [x] unknownの縮小候補がある場合にminimalとせず、異なるsignatureや非再現を成功へ変換しない。
- [x] Scheduleは1〜8 actor、合計128操作、最大1024状態。構築費用はSessionのwork予算外で、構造上限で制限する。

[README](README.md)、[Session](src/session.rs)、[縮小](src/shrink.rs)、[差分比較](src/compare.rs)、[Schedule](src/schedule.rs)、[評価](../../evals/iterations/0036-testing-core.md)を参照。
