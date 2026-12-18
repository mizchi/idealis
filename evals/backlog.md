# 次の評価

0009〜0011では [TLA safety の Rust backend](iterations/0009-rust-safety.md) を追加した。初回は大きいモデルで改善がなく、profile に基づく literal decode と状態の連続格納で、ring10万状態は同時測定の tla-ts に対し native 約2.9倍 / Wasm 約2.2倍となった。0012 では state の set / function / record / sequence、有限量化、liveness / fairness を追加し、原文の Channel でも検査する。[0012〜0014 の結果](iterations/0012-collections-temporal.md) では整数比較と intern hash を改善したが、集合・関数・小さい temporal モデルは tla-ts が速い条件も残る。次は EXCEPT / 正規化 / 積グラフの費用を profile で分ける。generic TS Model の BFS や全 TLA+ の移植は未完了。

0008では [非同期履歴と再利用・探索](iterations/0008-async-tuning.md) を検査した。未確定操作を含む履歴、反復利用向け handle、trace buffer、optional な preflight / 依存縮小を採用する。feedback は drop の検出が増えたが fifo が後退し、生成費用も増えたため実験のまま残す。次の確認用 seed は261以降とする。

0005では [実バグ・有限モデル・縮小・ホスト・配布](iterations/0005-usable-core.md) を検査した。async-mutex の過去バグ1件で追加価値を確認した。batch の利用を採用し、既定 TS は維持する。次は別の実対象、Driver の作業時間、モデルを保持する handle / cache の費用を測る。

0004では TS / Rust の適合性・再生コアの意味論を照合した。[結果と収集処理の失敗](iterations/0004-portable-core.md) を参照。次は記録なしの同条件で JSON 転送・正規化・state の往復費用を測り、batch / handle / 有限 IR の効果を比較する。BFS・縮小器の共有はその後に評価する。

| 仮説                                           | 根拠                                    | 比較するもの                                                                                           | 状態     |
| ---------------------------------------------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------ | -------- |
| 発見後の縮小で長い反例の調査費用を減らせる     | 0002で反例長が増えた                    | 0005では20反例を4操作へ縮小。長い実対象と調査時間は今後比較                                            | 一部確認 |
| 人工故障での追加検出が実プロジェクトにも移る   | 初回は人工例のみだった                  | 0005の既知の async-mutex 修正前後で確認。別対象・作業時間を追加                                        | 1件確認  |
| 操作関係の feedback が同予算で追加検出を増やす | pilot の novelty 方式は検出が少なかった | 0008で alternating と比較。drop +5 / fifo -1、生成費用は約3.6倍。汎用 happens-before coverage は未実装 | 保留     |

新しい仮説の実行前に `plans/` へ条件を記録する。確認用 seed 21〜40は0001、41〜60は0002で使用済み。CI での反復は再現・回帰確認であり、新たな独立した確認実験に数えない。

0003で追加された課題:

- 完全な幅を優先する計画と、部分的でも有用な深さまで進めて反例を探す計画の比較。
- Rust より表形式への変更が大きかったため、有限表を作れない大きいモデルで IR / value store / hashing のどこが支配的かを測る。
- hash による shard 配置と、実測コストを使う配置の比較。cloud runner の起動・転送・再試行の費用も含める。

0023で残った課題:

- Wasmのscalar counterで起動込み中央値3.944→4.822秒、ringで0.268→0.286秒。評価器のhot pathとコード生成をprofileし、複合値の改善を保ったまま後退を解消できるか確認する。
- 候補bufferとbatch規則の独立した寄与。全体の改善と分け、専有ホストで交互に測る。
- canonical化後のinvariant検査が逐次部分となる。高コストなinvariantを持つモデルで、重複排除後の並列評価を比較する。

0024のprofile後:

- functionのintern検索findがWasm/nativeで残る。値の完全比較と一重保持を保ち、lookup/probeと値配列比較の費用を分ける。
- 整数位置checkはfunctionで改善したが、短いdomainのchannels最大8ではleafのみの段階より遅い。domain幅別のlookup sweepで適用範囲を確認する。
- Wasm scalarは今回counterで約8%、ringで約6%短縮した。以前の後退を全条件で解消したとの判定にはせず、operator評価に残る費用を調べる。

0168（依存型の考え方で方針を扱う）で分けた次の経路:

- 0106 の帰納法の VC を Lean に出し、z3 が `relative`・未確定と答えた義務や、強めた不変条件の証明を Lean のカーネルで閉じる。有限の `holds`、SMT の帰納的、Lean の証明済みを別の答えにし、整数の意味（`scope Int` と ℤ）を変換の契約に書く。スコープの外でだけ破れる故障（[Bank.lean](../formal/rmodel/Bank.lean) の上限4→5 と同じ形）で、有限検査との差を測る。
- 0168 の結果を見て、TypeScript（ブランド型）と Go（非公開のフィールド）の証拠型、方針の名前ごとの証拠、値で添字付けた型（`FeeFor(amount)`）を別の計画にする。
