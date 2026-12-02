# 上流 TLC モデルテストを CI で再検査する

参照は `tlaplus/tlaplus` の v1.7.4（`5a47802b5c391f59ecdd44117981f4ff8c0656ba`）の `test-model` と同版 jar。追跡対象の全 .cfg を対象にし、同名 .tla または上流テストで参照先を確認できた別名 .tla と組にする。対応先不明の設定と設定なしのモジュールもインベントリに残す。原本を変更せず、同じ設定を TLC と idealis IR v2 の native/Wasm に渡す。参照の設定がシミュレーション用の場合も、実行条件は単一 worker の TLC モデル検査。Java 側の追加引数、実装内部、分散動作はこの比較の外に置く。

16 shard に分け、全設定を安定した順序で割り当てる。TLC は Java 21、1 worker、seed 16、512 MiB、1ケース25秒。native/Wasm は maxStates 100000、maxDepth 10000、maxWork 50000000、各25秒。試行を重ねて性能値には使わない。状態と生成の計数は完全探索で比較し、違反は種別と参照が出す不変条件名・trace 長を照合する。拒否、空、予算切れ、参照失敗、実行環境エラー、実装間の不一致を残す。完全探索の合格から区別する。

[#171](https://github.com/mizchi/idealis/issues/171) の2件は、事前試行で観測した組み合わせを既知差分として扱う。別の結果が出た場合は元の観測を上書きしない。基準の DieHardTLA と DoInitFunctorInvariant は、TLC との比較に加えて既知の結果を検査する。初回の全件実行は監査として差分を保存し、網羅性、対照、JVM/実行ファイルの起動、native/Wasm の応答整合を CI で検査する。

各 run はコミット、設定の対応表、ハッシュ、全ケースの生出力と判定を artifact に残す。集約は manifest、担当 shard と結果の重複・欠落を検査する。再検査は Actions の再実行、または同じ参照・成果物・設定から単一ケースを指定して行う。

初回の疎通で固定 jar が上流の Java override の class ファイルを自動ロードし、公開 jar に含まれないテストクラスで停止した。配布 jar の条件に合わせ、作業コピーから Java override のソースとバイナリを外す。.tla と .cfg はそのまま使う。[tlaplus/tlaplus#964](https://github.com/tlaplus/tlaplus/issues/964)
