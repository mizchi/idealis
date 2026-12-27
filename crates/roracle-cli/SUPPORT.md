# roracle-cliの対応範囲

## 対応

- [x] suiteのreferenceと複数の実装を外部プロセスとして1つずつ起動し、JSONLでcaseを順に送って照合する。shellは通さない。
- [x] 起動失敗・不正JSON・未知のID・重複・欠落・時間切れ・異常終了を区別し、どれかがあれば全体を`error`にする。
- [x] 準備完了までの起動時間、IPC込みの往復時間、実装が返した処理時間を別の項目に記録する。
- [x] 保存した記録の検査を済ませてから、referenceを起動せずに実装だけを再実行する。
- [x] 保存したCheckReport・RunReport・BenchReport・MeasuredReportと、付随する実行条件をHTML・Markdown・GitHub Actions向けに表示する。statusと観測の矛盾は拒否する。
- [x] 2つのbenchのreportの回帰判定をJSONか表で出力し、合格・回帰・照合失敗・判定保留を終了コードで分ける。

## 非対応・対象外

- [ ] 外部プロセスの並列実行、再起動、sandbox、環境変数の制限。プロセスは呼び出し元の権限と環境で動く。
- [ ] 外部プロセスの処理時間を使った速度比。benchは`roracle`のAPIで測る。
- [ ] 時間切れのとき、実装が起動した子孫プロセスの終了。
- [ ] crates.ioへの公開。

## 制約と根拠

- [x] 応答は1行16 MiBまで。標準エラーは末尾4 KiBだけを残す。
- [x] 複数roundの集計と比較器の登録はCLIでは扱わず、`roracle`のAPIを使う。

[README](README.md)、[プロセス](src/process.rs)、[report](src/report.rs)、[表示形式](src/render.rs)、[プロセスのテスト](tests/process.rs)、[表示のテスト](tests/render.rs)を参照。
