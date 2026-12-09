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

- [ ] 検査器への変換とホスト言語の型生成。[アダプター](../idealis-model/SUPPORT.md)
