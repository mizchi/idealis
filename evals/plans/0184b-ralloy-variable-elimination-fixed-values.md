# 0184b: 消した変数に段0の値を与え、Solverの決定と後戻りを変えない

issue #205。[0184](0184-ralloy-variable-elimination.md)と[0184a](0184a-ralloy-variable-elimination-first-stage.md)の消去は、正しさと効果を満たしたが、どちらも速度が`hold`だった。0184aでは`core-iff-implies`と`core-preds`は1.1以下に戻り、`core-dag-closure`の開発組が1.109になった。0184aで1段目の経路に残った違いは、`decide`の分岐（消した変数の印が空か）と、`satisfy`の分岐（2段目か）の2つだけである。基準（baseline）は、0184と同じ26a3ef751。

## 0184aとの違い（結果を見る前に固定）

- `Solver`に、消した変数の印を持たせない。`Solver::new`・`decide`・`backjump`・`propagate`・`analyze`は、基準とbyte単位で同じソースにする。
- `eliminate`は、消した変数に段0の値（偽）を、trailに積まずに与える。値・段・理由の配列だけを書く。消した変数は、残った節にも、それらから学習する節にも現れない。そのため、値は伝播にも衝突にも使われず、後戻りでも消えない。決定はその変数を選ばない（値が決まっているため）。
- `eliminate`は`#[inline(never)]`にして、呼ぶ側（`satisfy`）に展開させない。
- `eliminate`は、消した変数の数を返す。単体テストはこの数で、消去が起きたことを確かめる。

ほかは0184と同じにする。消去の手順と上限、workの数え方、2段目だけで呼ぶこと、入力の値から解を読むことは変えない。

健全性: 0184と同じ。消した変数の値は、元の節集合の解に延ばすときに選び直せばよい。解として読むのは入力の値だけである。

## 正しさ

0184と同じ。

- Red: 単体テスト`elimination_keeps_the_answer_and_the_frozen_values`が、基準の木ではcompileできない。
- `the_second_stage_answers_temporal_commands_as_the_first_does`は、基準の木でも通る（0184で確かめた）。
- Green: `just ralloy-test`・`just check`・`just wasm-test`・`just ralloy-contract`・`just alloy-test`・`just support-check-staged`。upstreamの再生でAlloyと食い違うモデルは0のまま。ratchetの一覧は減らない。
- 人工故障: 凍結した変数も消す、消した変数の分解を足さない、長さ1の分解を足さない、の3件をいずれもテストが検出する。

## 効果（決定的なwork）

`upstream_work`で、基準と候補の木の予算5,000,000と100,000,000の答えとworkを記録する。

- 予算100,000,000で、`buffer` #2・#4、`addressBook3d` #4のworkが、どれも基準より減る。
- 予算5,000,000で、基準で決まっていたcommandが`unknown`にならない。

決定の順は0184と同じになる（消した変数を飛ばすか、値が決まっているかの違いだけ）ので、workは0184と同じになると予想する。違えば記録する。

## 速度

手順と閾値は0184と同じ。0184と0184aのrunは使わず、新しく4 runを測る（`0184b-ralloy-r1`）。baselineは0184と同じ凍結したbinaryを使う。`core`の全ケースで、開発組と確認組の比がどちらも1.1以下。負荷の上限は3で、測り直しは2組まで。

## 判定

正しさと効果を満たし、速度の閾値を満たせば`adopt`。効果がないか、閾値を超えたケースがあれば`hold`として記録し、変更を外す。`hold`のときは、測定の揺れ（同じbinaryどうしの比）を測る計画を、次に立てる。
