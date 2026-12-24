# 0184: SATの2段目で、CNFのゲートの変数を有界変数消去で消す

[plan](../plans/0184-ralloy-variable-elimination.md)のとおり実装して測った。判定は`hold`。正しさと効果は満たしたが、速度の閾値を2ケースが超えた。変更は外し、1段目の経路を基準と同じに保つ版を[0184a](../plans/0184a-ralloy-variable-elimination-first-stage.md)で測り直す。

## 変更（3552f67f7。外した）

- CDCLに`eliminate`を足した。計画のとおり、段0で伝播してから、回路の入力でない変数をSatELite式の有界変数消去で消す。分解の数が元の節の数を超えず、長さ20以下の変数だけを消す。正と負の出現数の積が400を超える変数は試さない。
- `Solver`に、消した変数の印`eliminated`（変数の数の長さ）を足した。`decide`は、印のある変数を飛ばす。
- 0144aの2段目（対称性を断つ段）の`satisfy`だけで`eliminate`を呼んだ。
- example `upstream_work`を足した。upstreamの全commandの答えとworkを、JSONの行で出す。

## 正しさ

- Red: `cdcl.rs`の新しい単体テスト`elimination_keeps_the_answer_and_the_frozen_values`は、基準の木では`eliminate`がなくcompileできなかった。
- 新しいテスト`the_second_stage_answers_temporal_commands_as_the_first_does`は、基準の木でも通った（137 command・instance 51）。最初の版は、skolemのあるcommand（`varsigs/relations`の`SkolemFirstState`）でinstanceの検査がprotocol errorになった。テストが、commandごとのmodule（skolemの関係を含む）でなく、元のmoduleを使っていたためである。commandごとのmoduleを使うように直した。
- Green: 次がすべて通った（exit 0を確かめた）。
  - `just ralloy-test`
  - `just check`
  - `just wasm-test`
  - `just ralloy-contract`
  - `just alloy-test`
  - `just support-check-staged`

  upstreamの再生でAlloyと食い違うモデルは0のまま。ratchetの一覧は変わらない。

- 人工故障（候補の木の`cdcl.rs`に1件ずつ入れた）: 3件とも検出した。

  | 故障                       | 検出したテスト                                                          |
  | -------------------------- | ----------------------------------------------------------------------- |
  | 凍結した変数も消す         | 単体テスト、時相の2段目のテスト、対称性を初めから断つcorpusの差分テスト |
  | 消した変数の分解を足さない | 単体テスト、時相の2段目のテスト、対称性を初めから断つcorpusの差分テスト |
  | 長さ1の分解を足さない      | 単体テスト（corpusの2つのテストは通る）                                 |

## 効果（決定的なwork）

[記録](../runs/0184-ralloy-work/manifest.json)は、`upstream_work`を基準の木（26a3ef751に同じexampleだけを入れた木）と候補の木（3552f67f7）で走らせた出力である。

予算100,000,000では、3つのcommandのworkがどれも減った。

| command            |       基準 |       候補 | 答え               |
| ------------------ | ---------: | ---------: | ------------------ |
| `buffer` #2        | 32,919,270 | 16,360,672 | `NoCounterexample` |
| `buffer` #4        | 11,356,557 |  5,266,826 | `NoCounterexample` |
| `addressBook3d` #4 | 14,378,438 |  8,165,083 | `NoCounterexample` |

予算5,000,000では、答えの変わったcommandはなかった。上の3つは両方の木で`unknown`のままである。

参考（判定には使わない）: 予算5,000,000で両方の木が決める126 commandのworkの合計は、31,148,385から26,425,582になった。workが減ったのは21 command、増えたのは20 commandである。増えたうち大きいのは、`chord` #15（167,284→700,294）と`hotel3` #0（183,936→533,341）だった。予算100,000,000では、129 commandの合計が89,802,650から56,218,163になった。

## 速度

baselineは26a3ef751の木、candidateは3552f67f7の木で、どちらもbenchのbinaryをbuildして凍結した（sha256は各runの`manifest.json`）。4 runの前に1分の負荷平均が1を下回るのを待った。測定中の最大は0.98・0.99・1.08・0.95で、上限3に当たらず、測り直しはしていない（[r1](../runs/0184-ralloy-r1-comparison/result.json)）。

| ケース             | baseline | candidate |       開発組 |       確認組 |
| ------------------ | -------: | --------: | -----------: | -----------: |
| `core-iff-implies` |  33.9 µs |   36.2 µs |        1.068 |        1.271 |
| `core-preds`       |  21.7 µs |   22.7 µs |        1.045 |        1.117 |
| `core-pigeonhole`  |  40.1 µs |   43.2 µs |        1.078 |        1.097 |
| `core-dense-graph` | 153.1 µs |  165.9 µs |        1.083 |        1.020 |
| ほかの9ケース      |          |           | 0.966〜1.042 | 0.920〜1.040 |

`core-iff-implies`と`core-preds`の確認組が1.1を超えた。`core`のcommandは1段目で決まり（probeで6,000 work以下）、`eliminate`は動かない。それでも、候補は開発組でもほとんどのケースで遅かった。1段目でも変わったのは、`Solver::new`が`eliminated`を確保することと、`decide`の全変数の走査が変数ごとに`eliminated`も読むことである。走査は決定のたびに行うので、小さな問題では後者が効くと考える（推測で、確かめていない）。

各runのCriterionの出力とlogは、READMEのとおりcommitせず、消したファイルの数・バイト数・digestを`reduced.json`に残した。

## 次

- [0184a](../plans/0184a-ralloy-variable-elimination-first-stage.md): 同じ消去を、1段目の経路を基準と同じに保って測り直す。`eliminated`は`eliminate`が確保し、何も消していなければ`decide`は基準と同じ走査をする。
