# 0137 評価器が結果に使わない一時的な Vec と String を確保しない

[#164](https://github.com/mizchi/idealis/issues/164)の 5 か所を、[plan](../plans/0137-temporary-allocations.md)に従って af420a4de（origin/main）の上で変えた。値・状態・生成・work・エラーの文言は変えていない。IR・wire・`contracts.ts`・両 frontend・v1 も変えていない。変えたのは `crates/rtlc/src/safety_expressions.rs` と `safety_values.rs` だけ。

## 変えたもの

- `eval_variant_tag`: `Arena::entries` で `Vec` を作るのをやめ、`Arena::sole_key`（要素が 1 つの関数の key を返す。関数でない値は同じエラー）で読む。
- `Arena::comparable`: 集合・関数の組を `Vec` に集めずに走査する。比較の順序と、最初に等しくない組で止まる点は同じ。
- `eval_set_or_tuple`、`Arena::tuple`: 要素数で `with_capacity` する。
- `visit_bindings`、`eval_comprehension`: 束縛の段の `locals` を `with_capacity(len + 1)` で 1 回に確保する。関数の comprehension は key が 1 つなら slice から直接読む。
- `eval_record`: フィールド名を `Arena::string_ref(&str)` で引く。hit は確保も課金もせず、新しい文字列だけ `to_owned` して課金する（`string` と同じ）。`result` は `with_capacity`。

## 証拠

- Red（[0137-red](../runs/0137-red/README.md)、[0137-red-2](../runs/0137-red-2/README.md)）: 確保の回数のテスト 8 件が、意図した理由（確保の回数が before の定数から減らない）で失敗した。work の表明と値・エラーの対照 2 件は基準で通った。最初の Red のあとに 2 件のテストを直した（plan の追記）。
- Green（[0137-green](../runs/0137-green/README.md)）: 10 件が通った。確保の削減は、`VariantTag` 128、集合の順序づけ 66 ずつ、tuple 256、集合 128、入れ子の束縛 128、関数 256、record 381。
- 時間（[0137-time](../runs/0137-time/README.md)）: `tagged_union` の user CPU は中央値で 18.19 秒から 15.91 秒（0.87）。`tuple_sets` は 14.26 秒と 14.24 秒（平均）で、揺れ（load が 8〜16）より差が小さく、分離できなかった。状態・生成・work は同じ。
- Criterion（[0137-kernel](../runs/0137-kernel/README.md)）: 36 関数、before / after / after / before、3 回。再現する後退（3 回のうち 2 回で 10% 超）はなかった。足したセル `v2-tuple-sets`（0.815〜0.916）と `v2-variant-tag`（0.867〜0.894）が速くなった。
- 検査（[0137-checks](../runs/0137-checks/README.md)）: 下の「持ち主の判断」の 1 件を除いて通った。

## 持ち主の判断が要る点

既存のテスト `crates/rtlc/tests/call_by_need_sharing.rs` の `calls_without_arguments_or_captures_allocate_as_often_as_before` が失敗する。引数のない呼び出し N 個の集合の評価が `Vec` を 1 回で確保するので、固定している確保の回数が 32 個で 364 から 358、64 個で 630 から 622 に減った。減る方向の変化で、work・状態・生成・status は同じ。「既存のテストは変えない」の条件に従い、定数 `BEFORE_ALLOCATIONS_ARGUMENT_FREE`（`[(32, 364), (64, 630)]`）は変えていない。`[(32, 358), (64, 622)]` に置き換えれば通る。置き換えるか、`eval_set_or_tuple` の `with_capacity` だけを外すかを決める。

## レビューの追記

PR #166 のレビューの指摘（`freeze-0137.sh`）: `find` が何も見つけないと `binary` が空になるが、`printf '%s\n'` が 1 行を出すので件数の検査を通り、出力の directory を作ってから `cp` で失敗した。指摘のとおりだったので、件数の検査の前に空の選択を拒否する `test -n` を足した。空の選択で、直す前は終了コード 1 で出力の directory が残り、直した後は終了コード 1 で作られない。複数の一致は今までどおり拒否する。測定の run と結果は変えていない（この script は before / after の凍結にだけ使い、凍結は直す前の script で済んでいる）。
