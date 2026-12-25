# 宣言の順序

名前を使う位置と宣言する位置の組み合わせ 123 件と、TLC v1.7.4 に同梱の SANY の判定（受理 48、拒否 75）。2026-12-25 に `tla2tools.jar`（revision `5a47802`）で採取した。

[cases.json](cases.json) の各要素は次の値を持つ。

- `modules`: モジュール名とソース。`Order` がルート。
- `sany.verdict`: `accepted` または `refused`。
- `sany.message` / `module` / `line`: 拒否したときの最初の診断と、その位置。

採り直すときは、`modules` を 1 件ずつ空のディレクトリに `<名前>.tla` として書き出し、そこで次を実行する。SANY は拒否しても終了コード 0 を返すので、`*** Errors:` の有無で判定する。

```bash
java -Xmx256m -cp tla2tools.jar tla2sany.SANY Order.tla
```

`crates/rtla-compiler/tests/declaration_order.rs` が、拒否 75 件をすべて拒否すること、診断の行が SANY と同じこと、受理 48 件を拒否しないことを検査する。順序とは別の制限で拒否する受理入力は、同じテストに名前と理由を並べてある。
