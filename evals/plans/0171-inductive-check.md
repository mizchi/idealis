# 0171: 帰納法の検査を `idealis-check inductive` に取り込む

## 仮説

[0170](0170-induction-rusmt.md)の試作は plan の基準で adopt になった。符号化・VC・CTI の検査し直しを `idealis-check` に移し、`inductive` コマンドとして出せば、0170 と同じ答えを、利用者が実験 crate を作らずに得られる。

## 変更

- `crates/idealis-check/src/inductive/` に、0170 の `encode.rs` と `recheck.rs` を移す。人工故障の切り替え（`INDUCTION_MUTANT`）は移さない。
- 答えは 0170 と同じ7種類にする。ただし、参照評価器が確かめない CTI と、整数を 256 以内に限ると CTI が見つからない場合は `error` とし、`not-inductive` に数えない。
- `--config` がなければ、構成の rel を固定せずに検査する（0170 の `(any)`）。
- 終了コードは、すべて `inductive` なら 0、確かめた CTI があれば 1、それ以外は 2。invariant のないモデルは `unsupported` で 2。

## 判定基準（結果を見る前に固定）

- `crates/idealis-check/tests/inductive.rs` で、0170 の結果のうち次を再現する。
  - `handshake.ideal` の `alternating` で `OwedIsPending` が `inductive`、`saturating` で `not-inductive`（CTI の手は `request`）。
  - `saturate.ideal` の `NeverSaturated` が `not-inductive`（0170 で直した、invariant 自身を仮定する誤り）。
- 予算切れ（`--max-work 1`）が `inductive` にならない。
- `#` を使う invariant が `unsupported` で、理由を返す。
- `just check` が通る。

## 対象外

- 予算切れを減らす工夫（rusmt の節学習、VC の分割）と、断片の外の式（`#`、`lo..hi`、整数の集合）。
- invariant を強める候補を示すこと。
