# 0136-tlc

[plan 0136](../../plans/0136-let-values.md) の TLC の対照。TLC（ログの表示は `TLC2 Version 2.19`、rev 5a47802。plan が固定する 1.7.4 の revision）を、各入力の `.tla` と `.cfg`（`INIT Init`、`NEXT Next`、`INVARIANT Inv`、`CHECK_DEADLOCK FALSE`。temporal は `SPECIFICATION Spec`・`PROPERTY Prop`）で 1 回ずつ流した。ディレクトリごとに入力とログがある。ログの絶対パスは placeholder に置き換えた。

| 入力 | TLC の結果（生成 / 異なる状態） | Rust のテストの期待 |
| --- | --- | --- |
| `Chain_previous_D1`・`D4`・`D8`、`Chain_two_levels_D4`・`D10` | 2 / 1（不変条件は成り立つ） | `states=1 generated=2`（work は plan の `19 + 8D`） |
| `NextRead` | 3 / 3 | `states=3 generated=3` |
| `PrimeBoth` | 4 / 4 | `states=4 generated=4` |
| `EnabledLet` | 4 / 4 | `states=4 generated=4` |
| `StateRead` | 4 / 3 | `states=3 generated=4` |
| `PrimedEnabled` | 4 / 3 | `states=3 generated=4` |
| `TemporalLet` | 5 / 4（性質が成り立つ） | `states=4 generated=5` |
| `RecursiveLet`・`BoundCapture`・`TwoOrigins`・`AtCapture`・`TwoUses`・`UnreadError`・`LazyLet`・`Big256`・`Big257`・`Membership`・`Capturefree` | 2 / 1 | `states=1 generated=2` |

参照した LET の評価エラー（`CHOOSE` と `Assert`）は、TLC の文言と rtlc の文言が違うので、基準（af420a4de）の出力と比べている。selector fold の対照（`ApaFoldSet`）は Apalache の operator で TLC では流せないので、値 16 の代わりに 9（`LET r == e.value + n IN r + 1` の 7 + 1 + 1）を手で確かめ、work は基準と比べた。
