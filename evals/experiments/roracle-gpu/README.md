# WebGPUの行列積の計測

[`@mizchi/idealis/oracle`](../../../crates/roracle/README.md#jsとwasmから使う)で、GPUの処理を区間ごとに計測する例。同じ行列積の2つのshaderを、CPUで求めた積と照合してから比べる。片方は右の行列をそのまま列方向に読み、もう片方は転置して行方向に読む。

```sh
just oracle-gpu .artifacts/roracle-gpu
cargo run --manifest-path crates/roracle-cli/Cargo.toml -- report .artifacts/roracle-gpu/device.json
```

WebGPUを使えるGPUとChromiumが必要なので、CIでは実行しない。アダプターがなければ計測せずに失敗する。固定した時刻での検査は[gpu.rs](../../../crates/roracle/tests/gpu.rs)が担当する。

| 区間       | 時計 | 範囲                           |
| ---------- | ---- | ------------------------------ |
| `submit`   | host | コマンドの作成と投入           |
| `device`   | gpu  | compute passの開始から終了まで |
| `wait`     | host | 投入した処理の完了待ち         |
| `readback` | host | 結果の読み戻し                 |
| `total`    | host | 投入から読み戻しまで           |

`device.json`は`device`、`total.json`は`total`で較正と速度比を計算した別々の計測。pipelineの作成と入力の転送は、どちらにも含まない。1つのpassでdispatchを繰り返すので、`device`には周回の間の同期も入る。

`timestamp-query`のない環境では`device`を記録せず、`device.json`のstatusは`unknown`になる。CPU側の時間では代用しない。GPUの計数器は呼び出しの間で値が戻ることがあった（Apple GPU、Chromium 159）ため、`device`の起点は呼び出しごとに取り、異なる呼び出しの時刻は比べられない。

実行条件には、アダプター・backend・実機かsoftwareか・時刻の取得方法・ブラウザの版を保存する。
