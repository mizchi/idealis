# 0184a: 有界変数消去を、1段目の経路を変えずに入れる

issue #205。[0184](0184-ralloy-variable-elimination.md)の消去は正しさと効果を満たしたが、速度が`hold`だった（[記録](../iterations/0184-ralloy-variable-elimination.md)）。`core`のcommandは1段目で決まり、消去は動かない。それでも`core-iff-implies`の確認組が1.271、`core-preds`が1.117になった。基準（baseline）は、0184と同じ26a3ef751。

## 0184との違い（結果を見る前に固定）

0184で1段目にも及んだ変更は2つだった。

- `Solver::new`が、消した変数の印`eliminated`を変数の数の長さで確保する。
- `decide`の全変数の走査が、変数ごとに`eliminated`も読む。

この計画では、どちらもやめる。

- `Solver::new`は`eliminated`を空のまま作る。`eliminate`が変数を1つでも消したときだけ、変数の数の長さで確保する。
- `decide`は、`eliminated`が空なら基準と同じ走査をする。空でないときだけ、印のある変数を飛ばす走査をする。

ほかは0184と同じにする。消去の手順と上限、workの数え方、2段目だけで呼ぶこと、入力の値から解を読むことは変えない。正しさのテスト、人工故障、効果と速度の条件と手順も変えない。

## 正しさ

0184と同じ。

- Red: 単体テスト`elimination_keeps_the_answer_and_the_frozen_values`が、基準の木ではcompileできない。
- `the_second_stage_answers_temporal_commands_as_the_first_does`が基準の木でも通る。
- Green: `just ralloy-test`・`just check`・`just wasm-test`・`just ralloy-contract`・`just alloy-test`・`just support-check-staged`。upstreamの再生でAlloyと食い違うモデルは0のまま。ratchetの一覧は減らない。
- 人工故障: 凍結した変数も消す、消した変数の分解を足さない、長さ1の分解を足さない、の3件をいずれもテストが検出する。

## 効果（決定的なwork）

`upstream_work`で、基準と候補の木の予算5,000,000と100,000,000の答えとworkを記録する。

- 予算100,000,000で、`buffer` #2・#4、`addressBook3d` #4のworkが、どれも基準より減る。
- 予算5,000,000で、基準で決まっていたcommandが`unknown`にならない。

消去の手順は0184と同じなので、workは0184と同じになると予想する。違えば記録する。

## 速度

手順と閾値は0184と同じ。0184のrunは使わず、新しく4 runを測る（`0184a-ralloy-r1`）。`core`の全ケースで、開発組と確認組の比がどちらも1.1以下。負荷の上限は3で、測り直しは2組まで。

## 判定

正しさと効果を満たし、速度の閾値を満たせば`adopt`。効果がないか、閾値を超えたケースがあれば`hold`として記録し、変更を外す。
