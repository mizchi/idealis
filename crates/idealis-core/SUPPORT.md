# idealis-coreの対応チェックリスト

チェック済みは共通の値・有限モデル・観測をつなぐホスト機能。検査エンジンの再実装とは区別する。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] SafetyProgramのprepare/check/batch/releaseをnative/Wasmで扱う。batchは1〜256 jobの独立したbounds/optionsと結果・errorを指定順に返し、未知・解放済みhandleや不正requestを拒否する。[再利用の契約](../../docs/prepared-safety.md)を参照。
- [x] source APIとnative/Wasmのcompile-tla / check-tlaで`irVersion`を明示指定できる。省略・明示1はv1、明示2はexpression定義を共有するv2を生成・実行する。明示2でもmodule連結・設定置換を扱う。syntaxVersionでRust parserの優先順位表を選ぶ。

- [x] Sessionのeffect/responseでModelとDriverを呼び出し、観測がモデルの許す候補に含まれるか照合する。
- [x] 保存Traceの再生と、matched / mismatch / invalidの区別。effect IDの不一致を拒否する。
- [x] version付きFiniteModelの読み込み・検査・準備と、観測付き遷移表への履歴照合。
- [x] FiniteModelの圧縮形式 (version 2: `values` / `labels` の表と index の edge) を読み込み時に展開し、version 1 と同じグラフ・判定にする。範囲外 index、tuple の長さ違い、未知の field を拒否する。書き出しは version 1 のまま。gzip などの圧縮転送は扱わない。[共有 fixture](../../fixtures/finite-model/cases.json) と [展開の試験](tests/finite_encodings.rs) を参照。
- [x] 有限モデルに対する並行履歴の検査。unknown/cancelと確定したreturn/failを区別し、予算切れを成功にしない。
- [x] 状態付きmodel handleを再利用するprotocol。
- [x] 操作列の削除・依存を扱う縮小候補。SUTで同じ失敗が残るかの判断は呼び出し側が担当する。
- [x] SimulationHostの時計・乱数・通信・永続化とHostTapeの再生。
- [x] `compile_tla` と Wasm のコンパイル要求は `rtla-compiler` のソース入力を呼び、対応 fragment を native/Wasm で検査する。
- [x] optionalなsymmetry.modelValuesを運び、Rust frontendとrtlcの限定SYMMETRYをnative/Wasmで扱う。適用形状・safety限定と宣言の前提はrtlcへ委譲し、一般の対称性証明やVIEWとは区別する。
- [x] check-safetyのoptionalなoptionsでworkers・symmetryActions・partialOrderをRustへ渡す。既存JSONは省略でき、未知のfieldと不正なworker数を拒否する。Wasmは逐次。`workers`は使ってよいworker数の上限で、並列にする得のない層は逐次で展開する（check-tla・check-quint・check-safety-parallelも同じ）。限定した削減の前提・fallback・計数と最短反例の制限はrtlcへ委譲する。
- [x] native check-quintで、Quintのbundle（`quint compile --target json --flatten=false`が書くファイル）をrquintの`translate_entry_with_folds`（Apalacheのfold演算子）でTLA+と設定へ下ろし、check-tlaと同じcompileと探索（`workers`を含む）へ渡す。`checkDeadlock`は必須で設定の`CHECK_DEADLOCK`に写す。rquintの拒否はrquintの文言のprotocol errorで返す。応答は同じbundleのrquint出力に対するcheck-tlaと一致し、`fixtures/quint-generated`の6モデルでTLCの記録と状態数・生成数・判定が一致する。[試験](tests/check_quint.rs)と[計画](../../evals/plans/0167-check-quint.md)を参照。
- [x] native check-tlaの省略可能な`workers`でcheck-safety-parallelと同じ並列探索を使う。省略時は逐次で応答は変わらず、不正なworker数はcheck-safety-parallelと同じ拒否になる。Wasmでは指定を拒否する。
- [x] compile-tla / check-tlaのmodulesへ明示した追加source集合を渡す。modulesを省略した既存要求と、要求間で異なる同名moduleを区別する。ファイルシステムへ依存しない。
- [x] model-value tagを含むportable値の正規化とnative/Wasmへの輸送。JSのfromPortableValueはmodel valueをtag付きobjectで返し、文字列へ変換しない。
- [x] rtlcのSafetyProgram / SafetyResult / Value / CoreError等の再export。
- [x] check-safety-coverageでSafetyCoverageReportをnative/Wasmへ返す。通常のsafety応答とは別のopt-in要求で、逐次のbranch計数とworkの内訳を保持する。
- [x] version 1のnative JSONLとホストimport不要のWasm境界。
- [x] check-safety-incremental / incremental-safetyでrtlcの状態別Next cacheを入出力し、merge-safety-expansionsで同一namespaceのsnapshotを統合する。Init・property・constraintsの再検査、保持状態数上限とhit/miss/writeを引き継ぐ。分散BFSやqueueのcheckpoint再開は行わない。
- [x] check-safety-incrementalのenabledは省略時false。無効ならcacheを更新せず通常探索の結果と0のcache計数を返す。有効化にはenabled: trueを明示する。

- [x] safety IR v2の定義共有・caller lexical frame付き遅延引数をrtlcで検証・実行する。request envelopeとWasm ABIはversion 1のままで、v2へ自動再試行しない。

## 非対応・対象外

- [ ] すべてのTLA+構文、独自のSMT求解、TLA+/SMTの汎用相互変換。
- [ ] OS/process/networkへの自動障害注入、実thread/awaitの自動計装、weak memoryのモデル化。
- [ ] Rust内での任意SUTのI/Oや各テストランナーの所有。
- [ ] 一致した有限履歴だけからの一般的なrefinement証明やliveness保証。
- [ ] 任意言語の埋め込みinvariantの注釈抽出・検証条件生成。

## 制約と根拠

- [x] モデルやDriverの効果は呼び出し側が評価する。Wasmコア自身はホストのI/O・時計・threadを要求しない。
- [x] 未完了・無効・予算切れを適合性の成功に読み替えない。

[README](README.md)、[protocolとSession](src/lib.rs)、[有限モデル](src/finite.rs)、[履歴](src/history.rs)、[ホスト](src/host.rs)、[回帰](tests/rtlc.rs)、[共有オラクル](../../docs/shared-oracle.md)を参照。

- [x] 明示v2の非共有anonymous expression/action/temporal frameを扱い、callerのbinder・old・引数を遅延参照する。入口と引数要求へ各1 workを課金し、v1・既存上限を維持する。sourceのLET内の`@`はcompilerがlowerする。

[追加対応と独立比較](../../evals/iterations/0070-tla-coverage.md)を参照。構文受理・有限実行・証明の検証を区別する。

- [x] 明示v2の再帰action定義とStep callをnative/Wasmのcompile/check経路で扱う。Rust compilerとrtlcへ委譲し、入力拒否・boundedと違反を区別する。ブラウザでホストimportやcross-origin isolationなしに実行する。

- [x] 明示v2のsource level検査、alias/actualを通る遅延関数観測、非再帰actionとtemporal templateの共有をRust compiler/rtlcへ委譲する。native/Wasmの完全応答、入力拒否・評価エラー・boundedを区別し、Chromiumでもホストimportとcross-origin isolationなしで実行する。
