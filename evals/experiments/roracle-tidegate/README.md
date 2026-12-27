# Tidegateの画像と座標の照合

[blood_libs](https://github.com/mizchi/blood_libs)のゲームTidegateで、[`roracle`](../../../crates/roracle/README.md)の画像と浮動小数点数の比較器、保存と再実行を確かめる（[#471](https://github.com/mizchi/idealis/issues/471)の検証項目3）。referenceはネイティブ版の描画で、同じBloodのゲームをWasmとWebGPUで動かした画像と比べる。

## 条件

許容値は結果を見る前に決めた。画像はblood_libsの`.e2e/tidegate.mjs`と同じ値を使う。

- 画像: 960x540のうち、HUDを除く中央の336行。RGBの差が2を超える画素は10%まで、平均差は3まで。元のスクリプトは境界値を不合格、`roracle`は合格とする
- 座標: 251 tick分のx・y・zと、集めた石の数・勝敗。全bitの一致を要求する
- 場面: `engine/replay.blood`と同じ入力の0・95・120 tick

描画環境は、ネイティブがwgpu-native v29.0.1.1（Metal）、ブラウザがChromium 159のSwiftShaderとMetal。blood_libsは`96f7907`、Bloodは0.0.25、GPUはApple metal-3。

## 結果

| 環境        | tick | 差が2を超えた画素 | 平均差 |
| ----------- | ---: | ----------------: | -----: |
| SwiftShader |    0 |            1.025% |  0.127 |
| SwiftShader |   95 |            1.078% |  0.197 |
| SwiftShader |  120 |            0.993% |  0.212 |
| Metal       |    0 |            0.024% |  0.003 |
| Metal       |   95 |            0.268% |  0.025 |
| Metal       |  120 |            0.089% |  0.013 |

- 6枚すべてが一致した。SwiftShaderの0 tickは、`.e2e/tidegate.mjs`が出した値とも同じになる
- 最も大きい差をそのまま上限にすると一致し、上限をf64の1段階だけ下げると不一致になる
- 別のtickの画像は、6枚すべて不一致になる。HUDを含む全画面でも不一致になる
- SwiftShaderとの照合を保存し、ネイティブの描画を呼ばずにMetalの画像で再実行しても一致する。許容値を変えた再実行は拒否する
- 座標は251 tickすべてで全bitが一致した。1つの値を1 ULPだけ変えると、そのtickだけが不一致になる

画像はJSONの数値の配列として保存するので、6枚で46 MBになる（元のPNGは約0.7 MB）。多くの画像を照合するときは、`check_stream`で保持する観測を絞る。

## 変更した条件

最初の撮影では95・120 tickの4枚が不一致になった（差が2を超えた画素は19〜21%）。描画は直前の位置と現在の位置を補間する。ネイティブの`--shot`は現在の位置を描くが、ブラウザは時計の端数で補間するので、1 tick前の位置を描いていた。ブラウザの時計を0.999 tick進め、tickを増やさずに補間の位置をそろえて撮り直した。許容値は変えていない。動き出す前だけを比べる`.e2e/tidegate.mjs`では、この差は出ない。

## 実行

Tidegateをビルドしたblood_libsのcheckoutが要る。CIでは実行しない。`metal`はmacOSだけで動く。

```sh
# blood_libsで
just engine-web
for tick in 0 95 120; do just engine-shot $tick && cp dist/wgpu/tidegate.png INPUT/native-$tick.png; done
# idealisで
node evals/experiments/roracle-tidegate/capture.ts BLOOD_LIBS INPUT
cargo run --release --locked --manifest-path evals/experiments/roracle-tidegate/Cargo.toml -- INPUT report.json
```

`INPUT/native.trace`は、`engine/main.blood`へ一時的に次の分岐を足し、標準エラーを保存して作った。

```text
} else if args.contains("--trace") {
    for t in 0..251u64 {
        g.reset()
        replay(mut g, t)
        let p = g.player.center
        let won = if g.won { 1u32 } else { 0u32 }
        std.sys.Stdio.eprintln("${p.x.to_bits()} ${(p.y - config().half.y).to_bits()} ${p.z.to_bits()} ${g.collected} $won")
    }
```
