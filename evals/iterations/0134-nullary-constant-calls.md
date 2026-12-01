# 0134 定数の引数なし呼び出しを再利用する

#136 に続き、#126 の引数・capture のない定数 LET を扱った。同種の呼び出し内では、成功した小さい値を検査中の Arena に保存する。静的な定義要約で状態と字句環境への依存を除き、prime、ENABLED、temporal atom では従来どおり評価する。hit にも1 workを課金する。 [計画](../plans/0134-nullary-constant-calls.md)

| 入力                           |    基準 work |     候補 work |
| ------------------------------ | -----------: | ------------: |
| V3 14段                        |       32,772 |            34 |
| V3 22段                        |    8,388,612 |            50 |
| V3 35段、maxWork 1,000         | bounded/work |  76、complete |
| sharing-work 60段、maxWork 256 | bounded/work | 128、complete |

Rust v2 の1状態・2生成は成立時に一致。必要 work より1少ない予算は bounded/work のまま。frontend の37段拒否と、引数・EXCEPT・prime・ENABLED を含む対照を確認した。TS/Rust frontend と native/Wasm の契約テストは1,198件が通過した。
