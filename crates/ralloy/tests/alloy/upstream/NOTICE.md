# Alloy の同梱モデル

Alloy Analyzer 6.2.0 のリリースに同梱されたモデルの複製。ralloy の互換性テスト（`tests/alloy_oracle.rs` の `upstream_agrees_with_alloy`）の入力として、内容を変えずに置く。

- 出典: <https://github.com/AlloyTools/org.alloytools.alloy> のタグ `v6.2.0`（commit `59ba2033993449d483d54acad0e11a7bbf20354f`）
- `models/`: `org.alloytools.alloy.extra/extra/models/` の `book/` と `examples/` の `.als`（可視化のテーマ `.thm` は除いた）
- `util/`: `org.alloytools.alloy.core/src/main/resources/models/util/` の `.als`（Alloy の組み込み module）
- ライセンス: 出典のリポジトリの [LICENSE](LICENSE)（Apache License 2.0 の本文に、現時点では MIT である旨の注記がある）と、リリースに同梱される [LICENSE-Alloy.txt](LICENSE-Alloy.txt)（MIT）を、そのまま複製した。

各ファイルの sha256 と、Alloy 6.2.0 の答えを記録した時の条件は `../upstream.provenance.json` にある。
