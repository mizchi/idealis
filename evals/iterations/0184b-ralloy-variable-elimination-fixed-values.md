# 0184b: 消した変数に段0の値を与え、Solverの決定と後戻りを変えない

[plan](../plans/0184b-ralloy-variable-elimination-fixed-values.md)のとおり実装して測った。判定は`adopt`。正しさと効果は0184・0184aと同じく満たし、速度は`core`の13ケースすべてで、開発組と確認組の比が1.1以下だった。

## 変更（84bc63e82）

0184の変更（3552f67f7）から、`Solver`の`eliminated`をなくした。

- `eliminate`は、消した変数に値（偽）を与える。段は0、理由はなしで、trailには積まない。消した変数は、残った節にも学習する節にも現れないので、伝播・衝突・後戻りに使われない。値が決まっているので、`decide`はその変数を選ばない。
- `Solver::new`・`decide`・`backjump`・`propagate`・`analyze`は、基準（26a3ef751）とbyte単位で同じソースである。基準の`cdcl.rs`から消した行は、moduleの説明の2行だけである。
- `eliminate`は`#[inline(never)]`で、消した変数の数を返す。単体テストは、この数で消去が起きたことを確かめる。
- 消去の手順と上限、workの数え方、0144aの2段目だけで呼ぶこと、入力の値から解を読むことは、0184と同じ。

## 正しさ

- Red: 基準の`cdcl.rs`に、この枝の単体テスト`elimination_keeps_the_answer_and_the_frozen_values`だけを入れた。`Solver`に`eliminate`がなく（E0599）、compileできなかった。
- `the_second_stage_answers_temporal_commands_as_the_first_does`は、0184で基準の木でも通ることを確かめた（137 command・instance 51）。
- Green: 次がすべて通った（exit 0を確かめた）。upstreamの再生でAlloyと食い違うモデルは0のまま。ratchetの一覧は変わらない。
  - `just ralloy-test`
  - `just check`
  - `just wasm-test`
  - `just ralloy-contract`
  - `just alloy-test`
  - `just support-check-staged`
- 人工故障（候補の木の`cdcl.rs`に1件ずつ入れた）: 0184と同じ3件を、0184と同じテストが検出した。

  | 故障                       | 検出したテスト                                                          |
  | -------------------------- | ----------------------------------------------------------------------- |
  | 凍結した変数も消す         | 単体テスト、時相の2段目のテスト、対称性を初めから断つcorpusの差分テスト |
  | 消した変数の分解を足さない | 単体テスト、時相の2段目のテスト、対称性を初めから断つcorpusの差分テスト |
  | 長さ1の分解を足さない      | 単体テスト（corpusの2つのテストは通る）                                 |

## 効果（決定的なwork）

基準の木と候補の木（84bc63e82）で`upstream_work`を走らせ直した（[記録](../runs/0184b-ralloy-work/manifest.json)）。予想のとおり、4つの出力は0184の出力とbyte単位で同じだった。決定は、消した変数を飛ばすか、値の決まった変数として飛ばすかの違いだけで、同じ順になる。

| command            |       基準 |       候補 | 答え               |
| ------------------ | ---------: | ---------: | ------------------ |
| `buffer` #2        | 32,919,270 | 16,360,672 | `NoCounterexample` |
| `buffer` #4        | 11,356,557 |  5,266,826 | `NoCounterexample` |
| `addressBook3d` #4 | 14,378,438 |  8,165,083 | `NoCounterexample` |

予算100,000,000で、3つのcommandのworkがどれも減った。予算5,000,000で答えの変わったcommandはない。3つとも、予算5,000,000では両方の木で`unknown`のままである。#205の目標（`buffer` #2と#4を5,000,000 work以内に決める）には、まだ届かない。

## 速度

baselineは0184と同じ凍結したbinary（sha256 `b0e9cb24…`）、candidateは84bc63e82の木のbinaryである。新しく4 runを測った。測定中の1分の負荷平均の最大は0.67・0.84・0.93・0.97で、上限3に当たらず、測り直しはしていない（[r1](../runs/0184b-ralloy-r1-comparison/result.json)）。

| ケース             | baseline | candidate |       開発組 |       確認組 |
| ------------------ | -------: | --------: | -----------: | -----------: |
| `core-dense-graph` | 170.2 µs |  149.4 µs |        0.878 |        1.034 |
| `core-quantifiers` |  16.5 µs |   16.9 µs |        1.025 |        0.898 |
| `core-iff-implies` |  37.8 µs |   37.4 µs |        0.989 |        0.894 |
| `core-dag-closure` | 136.3 µs |  132.1 µs |        0.969 |        1.006 |
| ほかの9ケース      |          |           | 0.948〜1.017 | 0.960〜1.013 |

すべてのケースで、両組の比が1.1以下だった。

同じbinaryどうしでも、runによって1割近く違うケースがあった。`core-quantifiers`のbaselineは、開発組の95%区間が16.4〜16.7 µs、確認組が17.7〜19.3 µsだった。`core-iff-implies`のcandidateは、開発組が36.9〜37.7 µs、確認組が33.2〜33.9 µsだった。0184と0184aの`hold`も、この揺れによる可能性がある。ただし確かめていないので、両計画の判定は変えない。

各runのCriterionの出力とlogは、READMEのとおりcommitせず、消したファイルの数・バイト数・digestを`reduced.json`に残した。

## 次

#205は閉じない。`buffer` #2は16,360,672 workで、5,000,000の3倍を超える。#4は5,266,826 workで、あと少しである。

- LBDに基づく再始動を計画する。0184の前の試作（LBD再始動だけ）では、#2が22.9Mに減り、ほかは変わらなかった。消去の上で測り直す。
- 時相の演算子の変換をメモ化する計画を、その次に立てる。
