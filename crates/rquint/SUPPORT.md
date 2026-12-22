# rquintの対応チェックリスト

チェック済みは、Quint CLIのJSON IR（`quint compile --target json`）を標準のTLA+とTLCの設定へ写し、rtlcで検査できる範囲。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] 平坦化した1 moduleの`var`・`val`・`def`・`action`・型定義。`init`・`step`と名前を指定した不変条件を`INIT`・`NEXT`・`INVARIANT`にする（0089）。
- [x] `translate_entry` は型検査済みの未平坦化 bundle の `main`・名前解決表と検査対象から、必要な定義のみを選ぶ。直接の修飾 import とその連鎖に対応し、同じ名前空間の同じ定義は一度だけリンクする。`init`・`step`・不変条件に直接指定する定義は引数なしに限るが、その定義からは引数付き定義を呼び出せる。`q::inv` は否定を含むコンパイル済みの不変条件を保つ（[統合テスト](tests/entry.rs)）。
- [x] `import M.name` は同じモジュールの指定した宣言だけを公開する。依存先は宣言元で解決し、途中で `import N.*` を経由しても呼び出し側の同名の定義と区別する。`import M.*` と重なる宣言は最後の import と照合し、一度だけリンクする。状態変数を持つモジュールからの値の個別 import は拒否する。型の個別 import と同じ葉の修飾 import が併存するときは、主モジュールと中間モジュールの未選択の定義も調べ、葉の状態を参照しないことを確かめる（[検査](tests/named_imports.rs)）。
- [x] `import M.*` は非修飾のコマンド根・状態変数を同じ修飾スコープに取り込む。同じ修飾スコープで同じモジュール・同じ別名に到達する経路は状態を共有し、異なる修飾では共有しない。main の `export M.*` は、先行する一意の `import M.*` と解決元を照合する。文書コメントや別の `import M as Other` があってもよい（[wildcard](tests/wildcards.rs)、[export](tests/main_export.rs)）。
- [x] main で一度だけ使う `import M(k = literal, ...).*` は、各定数を対応するリテラルで置き換える。注釈は `int`・`bool`・`str`、またはこれらを要素とする `Set`。集合の要素型には同じモジュールで直接これらの型を指す別名も使える（[検査](tests/instance_sets.rs)）。main の import グラフ内でのプロトタイプの再 import・再 export は対象外。到達しないモジュールの通常 import は名前を隠さなければ妨げにならない（[上書き](src/entry_instances.rs)、[共存](tests/instance_coexistence.rs)）。
- [x] 文字列値とインスタンスの文字列上書きは同じ TLA+ エスケープを使う。改ページ・タブ・改行・復帰・引用符・バックスラッシュを区別して保持し、対象外の文字はコードポイントを示して拒否する（[検査](tests/literal_encoding.rs)）。
- [x] 2集合以上の `tuples`、`indices`、`range`、`slice`、`replaceAt`、`Map` の空・非空の構成と重複 key の後勝ち。`set` は既存 key だけを更新し、欠けていれば評価エラーとなる。新規 key は `put` で挿入する（[検査](tests/collection_ops.rs)）。
- [x] 論理・整数・比較・`ite`、集合（和・積・差・`map`・`filter`・量化・`to`・`powerset`・`flatten`・`size`）、list（`nth`の0始まりの添字・`append`・`concat`・`head`・`tail`・`length`・`select`）、tuple、record、map（`mapBy`・`get`・`set`・`put`・`keys`）（0089）。
- [x] リストの `select` は条件に合う要素の順序と重複を保つ。平坦化したモジュールでも、ラムダ式とトップレベルの単項定義の両方を述語に使える（[検査](tests/collection_ops.rs)）。
- [x] 集合の `fold` は和集合や射影の結果が順序に依存しないと確認した場合に限って展開順を省ける。既定では一般の `fold` と `foldl` はローカル再帰で表す。`FoldOperators::Apalache` は `ApaFoldSet`・`ApaFoldSeqLeft` も使える。`q_` で始まる文字列、または追加するモジュール名・演算子名と同じ文字列が定義にあるときは、TLC の選択順を保つため標準出力のままにする。モデルの宣言が `Apalache` の公開演算子と衝突する場合も標準出力を保つ。main 自身が `Apalache` のときはこのオプションを拒否する（[検査](tests/fold_operators.rs)）。
- [x] 集合の和を取る畳み込みで、途中で定義した値も和の右辺も累積値に依存しない場合は、要素ごとの集合をまとめて和を取る（[検査](tests/collection_ops.rs)）。
- [x] 一つだけ修飾 import した葉モジュールの状態を一切参照しない場合は、main の未選択の定義とその依存先も調べてから状態変数を省く。定義の出力は選んだ根から到達する範囲に限る（[検査](tests/leaf_footprint.rs)）。
- [x] sum type はコンストラクタごとに異なる field の record とし、`match` は該当する payload を読む。異なる型の payload の集合でも照合できる。平坦化済みで unit variant だけの入力は従来の `[tag, value]` を使う（[検査](tests/variant_values.rs)）。`nondet`の`oneOf`は`\E`、`all`・`any`は`/\`・`\/`（0089）。
- [x] 型注釈のある演算子の仮引数には、1個以上の値を受け取る名前付きの演算子を渡せる。呼び出し先が大域の定義なら、引数の個数が合うラムダ式も渡せる。演算子を引数に取る演算子は引数として渡せない（[検査](tests/operator_arguments.rs)）。
- [x] 既定の出力は`Integers`・`Sequences`・`FiniteSets`・`TLC`だけを使い、ApalacheのmoduleやJVMを必要としない。依存はserde_jsonだけで、Wasmにもビルドできる。

- [x] `to_alloy`: 整数とunitのvariantの状態変数を持つモデルを、Alloy 6へ写してralloyのSATで有界に検査する（5 bitの整数・8 steps）。状態に依存しない式は変換時に評価し、bit幅に収まらない定数は拒否する（0095）。状態に依存する足し算・引き算・符号反転の桁あふれは`c_overflow`で検出し、反例があれば判定を未確定にする。状態に依存する掛け算は拒否する（0096）。

## 照合

- [x] 0044の6モデル・12件が、ApalacheのTLA+をTLCで検査した答え（判定と状態数）と一致する。同じ出力をTLC 1.8.0で検査しても一致する（0089）。
- [x] `to_alloy`で写せる0044の10件で、ralloyのSATとAlloy 6.2.0がTLCと一致する。SequenceFoldの2件は5 bitに収まらないので拒否する（0095）。
- [x] `Coverage.qnt`の事実が、Quint 0.33.1のsimulatorと同じ判定になる（0089）。

[評価0089](../../evals/iterations/0089-quint-ir-frontend.md)を参照。

## 非対応・対象外

- [ ] 明示していない `const`・`temporal`・`run` の定義、main の対応するワイルドカード以外の export、別名・式・複数の instance、到達した import 先の状態変数の一部だけを使う場合、省略する import の推移先が状態を持つ場合、他モジュールでの別名により import 元が曖昧な場合、Quintのrandom simulatorとREPL。
- [ ] 上に挙げていないopcode（`always`・`eventually`・`setOfMaps`など）。未知のopcodeは拒否する。
- [ ] SATの経路でのbool・record・map・listの状態変数、状態に依存するfold、掛け算・割り算の桁あふれの符号化。
- [ ] Quintの型検査と効果の検査。IRはQuintが検査した後のものとして読む。

## 制約と根拠

- [x] 未知の宣言・opcode・名前、`errors`を含むIR、指定した定義の不在はエラーにし、別の意味へ写さない。
- [x] TLC互換の判定は、rtlcの対応fragmentと予算の範囲に限る。

[公開境界と変換](src/lib.rs)、[照合テスト](tests/quint_generated.rs)を参照。
