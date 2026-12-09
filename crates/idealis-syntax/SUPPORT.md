# idealis-syntax の対応範囲

- [x] Idealis のモデルソースを読み、名前・型・式を確認して検査済みモデルにする。[構文と型検査](src/syntax.rs) · [単独利用の試験](tests/source.rs)
- [x] ソース位置、用語 ID の束縛、更新分岐のソース情報を保持する。外部で構築したモデルも同じ型検査に通せる。[公開 API](src/lib.rs)
- [x] ソースの `description = { en: """...""", ja: "..." }` を位置つきのメタデータとして読む。[構文の試験](tests/source.rs)
- [x] `specification` のドメイン、コンテキスト、用語、ルールと参照を構文解析する。[仕様の構文](src/syntax/specification.rs)
- [x] `specification` の `law` と、その `rejects` / `admits` の状態（`state`）・遷移（`step`）の例を構文解析する（0145）。[仕様の構文](src/syntax/specification.rs)
- [x] 用語辞書の構文と用語間の参照を検査する。[辞書構文](src/syntax/vocabulary.rs)
- [x] カンマで区切るリストの末尾のカンマ、`enum`・`variant` の先頭と末尾の `|`、`all`・`some` の複数の束縛（入れ子の量化に展開）を受け付ける（0164）。[表記の試験](tests/surface.rs)
- [x] 性質の `expect holds|violated|reachable|unreachable` を読み、性質の種類と合わない期待を構文エラーにする。既定の期待を `Model::expected` で返す（0164）。[表記の試験](tests/surface.rs)
- [x] `config NAME { 固定, scope … } expect { 性質 判定 }` を読み、固定する名前（`rel` か列挙型のメンバーの `Member.rel`）、全メンバーの固定、構成名の重複、期待の性質と判定を位置つきで検査する。固定は構成ごとの範囲で型検査し、`Model::configured` が構成を下ろしたモデルを返す（0166）。[構成の試験](../idealis-check/tests/configs.rs)

- [ ] 検査器への変換とホスト言語の型生成。[アダプター](../idealis-model/SUPPORT.md)
