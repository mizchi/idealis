# 標準モジュールの公開名

演算子を使えるモジュールと使えないモジュールの組み合わせ 489 件と、TLC v1.7.4 に同梱の SANY の判定。2026-12-25 に `tla2tools.jar`（revision `5a47802`）で採取した。`Apalache` を読む 3 件には、`node dist/scripts/prepare-tlc-modules.js` が取得する固定版を使った。

[imports.json](imports.json) は 38 個の式と 8 通りの `EXTENDS` の 304 件（受理 96、拒否 208）。

- `expression`: `A == <式>` として、`EXTENDS` の行の次に置く。
- `accepted` / `refused`: SANY が受理・拒否した `EXTENDS` の並び。`""` は `EXTENDS` の行が無いことを表す。
- `message` / `column`: 拒否したときの最初の診断と、その列。

[cases.json](cases.json) は取り込み方、同名の自前の定義、式の中の位置、名前の綴りを変えた 185 件（受理 76、拒否 109）。各要素の `modules` はモジュール名とソースで、`Order` がルート。`sany` に判定と、拒否したときの最初の診断とその位置を持つ。

採り直すときは、1 件ずつ空のディレクトリに `<名前>.tla` として書き出し、そこで次を実行する。SANY は拒否しても終了コード 0 を返すので、`*** Errors:` の有無で判定する。

```bash
java -Xmx256m -DTLA-Library=<Apalache.tla のディレクトリ> -cp tla2tools.jar tla2sany.SANY Order.tla
```

`crates/rtla-compiler/tests/standard_names.rs` が、受理と拒否を照合し、位置を示す診断は行と列も比べる。別の制限で拒否する受理入力と、位置の無い診断になる拒否入力は、同じテストに並べてある。
