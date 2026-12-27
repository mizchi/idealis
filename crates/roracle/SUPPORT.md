# roracleの対応範囲

## 対応

- [x] Rustの`#[test]`から使うgroup・case・reference・test_function登録とassert_matched。
- [x] genericな入力・観測、PartialEqによる等値と有限許容値集合、serdeのreport保存。
- [x] matched/mismatch/invalid/unknown/errorの区別、空suite・空許容値・重複IDの非成功扱い。
- [x] 比較の集約（重い順にerror・mismatch・unknown・invalid・matched、空はinvalid）を`spec/models/roracle-report.ideal`に記述し、比較0〜3件の156通りで実装がモデルの事実を満たすことをテストで照合する（0093）。
- [x] 観測の組から比較の結果を出す`compare`を`spec/models/roracle-compare.ideal`に記述し、値{0, 1}の上の観測9種の組81通りで照合する（0094）。
- [x] 保存入力と保存referenceを使い、reference callbackを呼ばないreplay。ID・件数・保存判定の整合性検査。
- [x] referenceと速度baselineの分離、preflight後のwarmup・全測定呼び出しの照合と失敗時の全速度比無効化。
- [x] 固定sample/iteration、予定呼び出し数予算、開始順回転と逆順、raw ns・実行順・mean/median/min/max・median比の保存。
- [x] nativeのInstantとWasmで使うhost clock。ゼロ・逆行・累積ns overflowをunknownへする。
- [x] 既定buildはserde/serde_jsonだけに依存する独立crate。native単独consumerとWasmの差分・再生・host clock経路。

- [x] version 1の収集済みJSON観測batchを同じOracleGroupへ通すdispatchと同じ全応答を返すdispatch_json、native JSONLとホストimport不要のWasm ABI。入力16 MiB・4096 cases・256 implementations、空・重複・観測数のずれを拒否する。

- [x] JSON観測の借用と直接bytes serialization、Wasm出力bufferの再利用。Value/bytes・単独/32 cases/入れ子/unknownのCriterionベンチ。JSON objectのkey順は保証しない。

- [x] wire専用visitorによる観測payloadの直接deserialize。公開Observationのserdeに対し、kind/field・順序・重複・null・数値・2要素sequenceの受理/拒否と保持した観測を検査する。公開型と全reportは保ち、不正variantの詳細診断文は固定しない。

- [x] dispatch_valueでcanonical JSON Valueを同じRequestとOracleGroupへ通す。16 MiBのcanonical serialization sizeとparser相当の入れ子制限を検査し、過深入力は再帰dropを避ける。dispatch_value_to_jsonは同じ検査を通し、全応答をJSON文字列へ直接出力する。bytesとの全report比較と拒否入力を検査する。

- [x] 開発用typescript featureのtypescript::definitionsでRustのrequest/report型からTS宣言を生成する。既定buildはts-rsやNode bindingを要求しない。生成型はobject形式を表し、serdeの実行時制約やlegacy sequenceの全受理範囲をTS型だけで表さない。

- [x] `compare_with`による比較規則の置き換え。絶対・相対・ULPの浮動小数点誤差、集合・多重集合、RGBA画像、任意の述語をcheck・bench・replayで共用する。比較器のID・版・設定をversion 2のreportに記録し、異なる比較器でのreplayを実装の実行前に拒否する。
- [x] 失敗ごとのcase・入力・実装・phase・sample・iteration・期待値・観測をcheck・stream・bench・replayから取り出す`failures`。文字列とバイト列の最初の相違位置と抜粋、`assert_matched`とCLIの`--diagnose`での表示。
- [x] caseを逐次取り出し、保持方針と打ち切りを別々に指定する`check_stream`。保持しない観測はcaseごとに破棄し、集約と件数には含める。部分的な記録をreplay用に変換しない。
- [x] 実装が返す総nsと周回数を使う`measured_function`と`bench_measured`。周回数の較正、呼び出し全体と実装内部の時間の記録と選択、0 ns・0周・逆行・予算超過での速度比の無効化。
- [x] replayの検証は保存reportを複製しない。JSONへ保存した有限の`f64`は同じbit列へ戻る。
- [x] caseに付けたサイズと処理量による、サイズ別の時間・スループット・隣のサイズからの変化。
- [x] 名前と時計を持つ区間の記録。指定した区間だけを速度比に使い、取得できない区間をほかの時計で代用しない。
- [x] 同じsampleどうしの速度比の中央値とMAD、seedを固定したbootstrap区間。失敗や条件の違うroundを除いて理由を残す。
- [x] 過去のreportとの比較。改善・回帰・判定保留・比較不能・照合失敗・追加・削除を区別し、全実装の同時悪化も示す。
- [x] JSの実装と時計を登録するadapter。固定した時計ではRust版と同じMeasuredReportになり、Node.jsとChromiumの照合・再実行はnativeの結果と一致する。
- [x] ホストが渡した実行条件の保存と、目的別の条件差。従来のreportも読める。
- [x] 同じ実装・同じ種類の失敗を再現する反例の保存と、referenceを呼ばない再実行。

## 非対応・対象外

- [ ] PBTの生成器・縮小・seed互換。idealis-connectの`roracle` featureの役割であり、このcrateでは提供しない。
- [ ] solverやcheckerの内蔵、自動的な観測の正規化、任意言語のbinding。
- [ ] 統計検定・Criterion互換のrunner/proc macro、並列測定やsharding。
- [ ] callbackのtimeout・panic捕捉・プロセス隔離、共有可変入力の検出、保存データの真正性検証。

- [ ] 比較器の述語そのものの同一性、`measured_function`が申告した時間・周回数・照合した出力の検証。

## 制約と根拠

- [x] referenceが正しいことや実装との独立性はホストが確認する。照合一致は実行した入力と射影した観測の範囲。
- [x] 測定は関数呼び出しと出力構築を含み、比較と出力破棄は含まない。初期化を含めるかはadapterが決めscopeへ記録する。
- [x] 集約はerror > mismatch > unknown > invalid > matched。非成功の保存値も保持し、replayは保存判定を再計算する。

[README](README.md)、[比較とreport](src/report.rs)、[groupとreplay](src/group.rs)、[測定](src/bench.rs)、[比較器](src/comparator.rs)、[診断](src/diagnose.rs)、[逐次照合](src/stream.rs)、[内部計測](src/measured.rs)、[統計](src/statistics.rs)、[サイズ別](src/workload.rs)、[区間](src/spans.rs)、[回帰検出](src/regression.rs)、[実行条件](src/provenance.rs)、[反例](src/counterexample.rs)、[JSON境界](src/wire.rs)、[観測visitor](src/wire_observation.rs)、[Wasm ABI](src/wasm.rs)、[挙動テスト](tests/oracle.rs)、[比較器のテスト](tests/comparator.rs)、[診断のテスト](tests/diagnostics.rs)、[逐次照合のテスト](tests/stream.rs)、[内部計測のテスト](tests/measured.rs)、[集計のテスト](tests/analysis.rs)、[反例のテスト](tests/counterexample.rs)、[区間のテスト](tests/gpu.rs)、[複製回数のテスト](tests/replay_clones.rs)、[bytes互換テスト](tests/bytes.rs)、[Criterion](benches/wire.rs)を参照。

Value境界の根拠は[Valueテスト](tests/value.rs)。TS宣言の原本は[型生成](src/typescript.rs)、再生成の入口は[example](examples/typescript.rs)。napi-rs bindingはworkspaceのeval試作で、このcrateの配布bindingには含まない。
