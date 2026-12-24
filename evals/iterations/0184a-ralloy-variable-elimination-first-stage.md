# 0184a: 有界変数消去を、1段目の経路を変えずに入れる

[plan](../plans/0184a-ralloy-variable-elimination-first-stage.md)のとおり実装して測った。判定は`hold`。正しさと効果は0184と同じく満たしたが、速度の閾値を1ケースが超えた。変更は外し、`Solver`の決定と後戻りを基準と同じにする版を[0184b](../plans/0184b-ralloy-variable-elimination-fixed-values.md)で測る。

## 変更（d94f11253。外した）

0184の変更に、計画の2点を加えた。

- `Solver::new`は`eliminated`を空で作る。`eliminate`が1つでも消したときだけ、変数の数の長さの印を入れる。
- `decide`は、`eliminated`が空なら基準と同じ走査をする。空でなければ、印のある変数を飛ばす。

## 正しさ

- Red: 基準（26a3ef751）の`cdcl.rs`に、この枝の単体テスト`elimination_keeps_the_answer_and_the_frozen_values`だけを入れた。`eliminate`と`eliminated`がなく、compileできなかった。
- `the_second_stage_answers_temporal_commands_as_the_first_does`は、0184で基準の木でも通ることを確かめた（137 command・instance 51）。候補でも同じ数で通った。
- Green: `just ralloy-test`・`just check`・`just wasm-test`・`just ralloy-contract`・`just alloy-test`・`just support-check-staged`がすべて通った（exit 0を確かめた）。upstreamの再生でAlloyと食い違うモデルは0のまま。ratchetの一覧は変わらない。
- 人工故障: 0184と同じ3件を候補の`cdcl.rs`に1件ずつ入れ、0184と同じテストが検出した。

## 効果（決定的なwork）

基準の木と候補の木（d94f11253）で`upstream_work`を走らせ直した（[記録](../runs/0184a-ralloy-work/manifest.json)）。4つの出力は、0184の出力とbyte単位で同じだった。消去の手順が同じで、消した変数を飛ばす決定の順も同じだからである。効果の条件は0184と同じく満たした（`buffer` #2は32,919,270→16,360,672、#4は11,356,557→5,266,826、`addressBook3d` #4は14,378,438→8,165,083。予算5,000,000で答えの変わったcommandはない）。

## 速度

baselineは0184と同じ凍結したbinary、candidateはd94f11253の木のbinaryである。新しく4 runを測った。測定中の1分の負荷平均の最大は0.98・0.99・1.00・0.93で、上限3に当たらず、測り直しはしていない（[r1](../runs/0184a-ralloy-r1-comparison/result.json)）。

| ケース             | baseline | candidate |       開発組 |       確認組 |
| ------------------ | -------: | --------: | -----------: | -----------: |
| `core-dag-closure` | 135.6 µs |  150.3 µs |        1.109 |        1.047 |
| `core-dense-graph` | 149.4 µs |  158.3 µs |        1.060 |        0.999 |
| `core-iff-implies` |  33.4 µs |   33.8 µs |        1.013 |        0.924 |
| `core-preds`       |  21.8 µs |   21.7 µs |        0.996 |        1.047 |
| ほかの9ケース      |          |           | 0.924〜1.035 | 0.961〜1.025 |

0184で超えた`core-iff-implies`と`core-preds`は、両組とも1.1以下になった。代わりに`core-dag-closure`の開発組が1.109で、閾値を超えた。

`core-dense-graph`は、0184と0184aのどちらでも、4 runのうち2番目（candidateの開発組）が最も遅かった。`core-dag-closure`は、0184aでは2番目（150.3 µs）が最も遅かったが、0184では4番目（baselineの確認組、148.1 µs）が最も遅く、2番目は140.5 µsだった。0184aでは、1段目の経路の違いは`decide`の分岐1つと`satisfy`の分岐1つだけである。この遅れが変更によるものか、runの順やbinaryの配置によるものかは、この測定からは区別できない（推測で、確かめていない）。計画の手順では、負荷が上限を超えていないので測り直さない。

各runのCriterionの出力とlogは、READMEのとおりcommitせず、消したファイルの数・バイト数・digestを`reduced.json`に残した。

## 次

- [0184b](../plans/0184b-ralloy-variable-elimination-fixed-values.md): `Solver`に印を持たせず、消した変数にtrailの外で段0の値を与える。どの節にも現れない変数なので、値は解に影響しない。`Solver::new`・`decide`・`backjump`は基準と同じになり、1段目で変わるのは`satisfy`の分岐1つだけになる。
