# idealis-syntax の対応範囲

- [x] Idealis のモデルソースを読み、名前・型・式を確認して検査済みモデルにする。[構文と型検査](src/syntax.rs) · [単独利用の試験](tests/source.rs)
- [x] ソース位置、用語 ID の束縛、更新分岐のソース情報を保持する。外部で構築したモデルも同じ型検査に通せる。[公開 API](src/lib.rs)
- [x] ソースの `description = { en: """...""", ja: "..." }` を位置つきのメタデータとして読む。[構文の試験](tests/source.rs)
- [x] `specification` のドメイン、コンテキスト、用語、ルールと参照を構文解析する。[仕様の構文](src/syntax/specification.rs)
- [x] `specification` の `law` と、その `rejects` / `admits` の状態（`state`）・遷移（`step`）の例を構文解析する（0145）。[仕様の構文](src/syntax/specification.rs)
- [x] 用語辞書の構文と用語間の参照を検査する。[辞書構文](src/syntax/vocabulary.rs)
- [x] カンマで区切るリストの末尾のカンマ、`enum`・`variant` の先頭と末尾の `|`、`all`・`some` の複数の束縛（入れ子の量化に展開）を受け付ける（0164）。[表記の試験](tests/surface.rs)
- [x] `sum(x: S | e)` を読む。`S` は atom の sort か atom の集合の式、`e` は束縛ごとに整数1つ。`S` の atom の sort を記録し、算術の範囲検査では `S` の sort の atom 数と `e` の範囲から和の上下界を求める（0166）。[型と範囲の試験](tests/sum.rs)
- [x] 性質の `expect holds|violated|reachable|unreachable` を読み、性質の種類と合わない期待を構文エラーにする。既定の期待を `Model::expected` で返す（0164）。[表記の試験](tests/surface.rs)
- [x] `config NAME { 固定, scope … } expect { 性質 判定 }` を読み、固定する名前（`rel` か列挙型のメンバーの `Member.rel`）、全メンバーの固定、構成名の重複、期待の性質と判定を位置つきで検査する。固定は構成ごとの範囲で型検査し、`Model::configured` が構成を下ろしたモデルを返す（0166）。[構成の試験](../idealis-check/tests/configs.rs)
- [x] 単項の `var` と `rel` に値（record・variant・sequence）の集合を持てる。個体から値の集合への二項関係は型エラーのまま（0166）。[回帰試験](../idealis-check/tests/model_gaps.rs)
- [x] 宣言より前に書いたレコードのリテラルを読む。合成で後ろに結合される取り込み先のレコードも作れる（0166）。[回帰試験](../idealis-check/tests/model_gaps.rs)
- [x] 二つ以上の `enum` が同じメンバー名を宣言できる。比較・所属・代入・フィールド・ペイロード・集合演算の期待する型で解決し、決まらない使用は両方の `enum` 名を出す型エラーにする。検査済みモデルでは `Enum_Member` の内部名の個体になる（0166）。[回帰試験](../idealis-check/tests/model_gaps.rs)
- [x] `model` の行より前に書いた型（`enum`・`type`・`sequence`・`variant`・`record`・`data`・`sig`・`entity`）をそのモデルの宣言として読む。ほかの宣言はその位置で構文エラーにする。複数のモデルを書いたファイルの共有の型を受け付けるため（#248）。[構文の試験](tests/shared.rs)
- [x] `behavior b(引数) includes a(実引数), c(…) { … }` を読み、型検査の後に、取り込んだ操作のガードと更新を書いた順に連言として展開する。実引数は取り込む側の引数か `enum` のメンバー。同じ変数への2回の代入、引数の数・型の不一致、未知の操作、循環、取り込まれた操作の名前の `fairness`・`transition` での使用をエラーにする。取り込まれた操作は単独の操作ではなくなり、検査済みモデルに `includes` は残らない（#247）。[構文の試験](tests/includes.rs) · [検査器の比較](../idealis-check/tests/includes.rs)

- [ ] 検査器への変換とホスト言語の型生成。[アダプター](../idealis-model/SUPPORT.md)
