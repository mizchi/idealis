# 上流 TLC のモデル監査

GitHub Actions の **TLC upstream model audit** で、TLC 1.7.4 の `test-model` を16 shard に分けて実行する。関連ファイルを変更する PR で起動し、既定ブランチに入った後は Actions の **Run workflow** から再実行できる。上流の .cfg ごとに、元の .tla・.cfg を TLC と idealis native/Wasm に渡す。上流のシミュレーション設定も TLC の1 worker のモデル検査で実行する。設定のないモジュールと、対応する .tla が特定できない設定は manifest に記録する。

`tlc-upstream-summary` に全設定の判定、各 `tlc-upstream-shard-*` に実行結果と生ログ、`tlc-upstream-bundle` に参照入力、実行ファイル、検査条件、ハッシュが入る。既知差分は [#171](https://github.com/mizchi/idealis/issues/171) の事前観測と一致した場合だけタグ付けする。新しい差分・未対応・予算切れ・参照失敗は別の判定で集計する。ワークフローの成功は全 shard が完了し、対照が一致し、native/Wasm 間の不一致や実行異常がなかったことを表す。

TLC の時相違反と idealis の deadlock が競合した場合は、同じ設定で TLC を `-lncheck final` でも実行する。追加実行が deadlock・trace 長・両計数で一致した場合は `violation-order` と記録し、両方の TLC 出力を保存する。

単一ケースを再検査するには、artifact の `audit-bundle.tar.gz` を展開し、manifest の idealis コミットの checkout と Java 21 から実行する。

```sh
just tlc-upstream-case /path/to/bundle java AssignmentNext.cfg .artifacts/tlc-upstream-assignment
```

[測定条件と対象範囲](../../plans/tlc-upstream-audit.md)
