# 0141-time

[plan 0141](../../plans/0141-closed-constant-calls.md) の再現の時間と work の恒等式。`evals/experiments/closed-constants/time-0141.py` が、before（50c703bae の release の `idealis-core`、sha256 `891ea1a11b67eb2e5882a92098f28d8cff3d92207b2408924d05b39f28228f21`）、after（48d6b8833 の release、sha256 `5d1ed102fff031ff4c4c66c20fcb9f490e0ed80df8093ee0d28932c5e5ae7eeb`）、TLC（`tla2tools.jar` v1.7.4、sha256 `936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`、`-workers 1`、Temurin 21、Apalache v0.62.4 の `Variants.tla`、sha256 `d29b8c6b11703c69a0b930b2ef09aa3f16a82ef7a7b74aac276cdd9801f239b0`）を、3 つの入力ごとに 3 回、回ごとに順を入れ替えて流した。idealis は JSONL の `check-tla`（IR v2、1 worker）。値は子 process の user CPU と経過時間（`timings.json`）。host: Apple M5 Pro、load は 1 分平均で 3.0〜3.1（`load.txt`）。

## 時間（N = 30,000、K = 100）

| 入力 | before（user CPU、3 回の中央値） | after | TLC | work before → after |
| --- | ---: | ---: | ---: | ---: |
| `repro_const_op`（`v = A`） | 6.62 秒 | 2.76 秒 | 2.21 秒 | 173,760,770 → 118,800,608 |
| `repro_variant_tag`（`VariantTag(v) = "A"`） | 2.61 秒 | 2.53 秒 | 2.96 秒 | 92,760,470 → 91,800,502 |
| `repro_strings`（`A == "A"` など） | 2.52 秒 | 2.44 秒 | 2.03 秒 | 118,800,585 → 118,800,585 |

状態 120,001・生成 479,989 は 27 回すべてで同じ（TLC を含む）。after の `repro_const_op` は before の 0.42 倍、TLC の 1.25 倍で、issue の試作（2.70 秒）と近い。

## work の恒等式（`identity.json`）

| K | N | W_before(variant) − W_before(文字列) | W_after(variant) − W_after(文字列) |
| ---: | ---: | ---: | ---: |
| 50 | 10,000 | 9,320,085 | 23 |
| 50 | 30,000 | 27,960,085 | 23 |
| 100 | 10,000 | 18,320,185 | 23 |
| 100 | 30,000 | 54,960,185 | 23 |
| 200 | 10,000 | 36,320,385 | 23 |
| 200 | 30,000 | 108,960,385 | 23 |

after の差は K と N に依らず 23 で、before の差は K × N に比例して増える。文字列の対照の work は 6 つの大きさすべてで before と after が同じ。unit variant 1 つの最初の評価は、`A = A` を読む 1 状態の入力で 6 work 多い（c_A − 1 = 6）ので、plan の上限 12 × (c_A − 1) = 72 に収まる。

## 並列（`parallel.json`）

after の `repro_const_op` を 2・4 worker で流すと、状態 120,001・生成 479,989 で逐次と同じ。work も逐次と同じ 118,800,608 だった。
