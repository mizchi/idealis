# roracle-ffiの対応範囲

## 対応

- [x] 版・入力・出力領域・エラー・計測値を定めたCヘッダーと、同じ配置のRust型。
- [x] 出力領域は呼び出し側が所有し、必要な容量の通知を受けて上限まで広げる。
- [x] 観測の取得と内部計測値の受け渡しを分け、呼び出し全体の時間も`roracle`の`Call`で比べる。
- [x] 空入力・NUL・不正なUTF-8・容量不足・失敗後の再利用で、前の結果が次に混ざらない。
- [x] CとZigの実装を同じ入力でRustの基準実装と照合する。

## 非対応・対象外

- [ ] Bloodの実装例。手元とCIにcompilerがなく、検証していない。
- [ ] 領域外への書き込み、unwind、ハング、共有状態の検出。必要なら`roracle-cli`で別プロセスにする。
- [ ] 入力の構造化、非同期の呼び出し、並列の呼び出し、Windowsでの検証。
- [ ] crates.ioへの公開。

## 制約と根拠

- [x] CIではCの例だけを検査する。Zigの例は`just roracle-ffi-zig-test`で手元のcompilerを使って検査する。

[README](README.md)、[ヘッダー](include/roracle_ffi.h)、[adapter](src/lib.rs)、[テスト](tests/native.rs)を参照。
