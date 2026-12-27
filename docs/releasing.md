# 配布と公開

バージョンは npm / Cargo とも `0.0.2`。crates.io には6 crate の `0.0.1` がある（commit `0d2fca126`）。npm には未公開で、`v0.0.1` タグもまだない。

```sh
just package
```

`.artifacts/packages/` に npm `.tgz`、Cargo `.crate`、standalone Wasm、Wasm の SHA256/ABI manifest を作る。package-test は一時的な別 consumer に archive を導入し、ソルバーを入れない TS/Wasm、CLI の終了コード0/1/2、Cargo の offline build/run を検査する。consumer-result.json に結果を残す。

npm の files はライブラリ、CLI、Wasm、docs に限定する。eval の原本・run・test や開発用 binary を同梱しない。`fast-check`、`tla-ts`、`z3-solver`、`fflate` は optional peer dependency。コアの導入には不要で、使用する adapter に応じて導入する。

## 初回の registry 登録

初回の crates.io 公開は、[PR #128](https://github.com/mizchi/idealis/pull/128) を取り込んだ `main` の clean checkout で行う。`just check`、`just wasm-test`、`just package` を済ませ、初回公開権限のある短期限の crates.io API トークンを `cargo login` で登録する。公開順は `roracle → rtla → rtlc → rtla-compiler → rusmt → ralloy`。

```sh
set -e
cargo login
for crate in roracle rtla rtlc rtla-compiler rusmt ralloy; do
  cargo publish --dry-run --locked --registry crates-io --manifest-path "crates/$crate/Cargo.toml"
  cargo publish --locked --registry crates-io --manifest-path "crates/$crate/Cargo.toml"
done
```

`rtla-compiler` は `rtla` と `rtlc` が索引に載ってから検証する。`ralloy` の開発時依存は `roracle`。途中で止まったら crates.io で登録状況を確認し、同じ checkout から最初の未公開 crate へ進む。全6件の公開後に `cargo logout` し、crate ごとの設定で GitHub Actions Trusted Publisher に `mizchi`、`idealis`、`release.yml`、environment `release` を登録する。 [crates.io Trusted Publishing](https://crates.io/docs/trusted-publishing)

初回 npm publish と Trusted Publisher の登録もアカウント所有者が行う。pack と consumer 検証を済ませてから実行する。

```sh
npm login --auth-type=web
npm publish .artifacts/packages/mizchi-idealis-0.0.1.tgz --access public --tag next
npm trust github @mizchi/idealis --repo mizchi/idealis --file release.yml --env release --allow-publish -y
npm trust list @mizchi/idealis
```

`npm trust` は npm 11.15+ と2FAが必要。GitHub の `release` environment は `v*` タグからのデプロイを許可し、タグは ruleset で保護する。初回の registry 公開を済ませたあとの `v0.0.1` タグは、検証と GitHub Release の作成を実行する。 [npm Trusted Publishing](https://docs.npmjs.com/trusted-publishers/)

## v0.0.2 のタグを push する前に

[release.yml](../.github/workflows/release.yml) は crates.io、npm、GitHub Release の順に公開する。次が済んでいないと、一部だけ公開した状態で止まる。

- 6 crate の Trusted Publisher を crates.io に登録する
- `0d2fca126` から作った `0.0.1` を npm へ手動で公開し、Trusted Publisher を登録する。パッケージがないと OIDC では公開できない
- GitHub に `release` environment を作り、`v*` タグからのデプロイだけを許可する

CHANGELOG は `v0.0.1` を境に分かれる。タグがない間は、一時的な clone で `0d2fca126` に `v0.0.1` を付けて生成する。

## 次回以降

ルートの `package.json`、`packages/idealis/package.json`、`crates/*/Cargo.toml` の version を同じ新しい値にし、内部依存の version と Cargo.lock を更新する。リリースノートの要約を `.github/releases/v<version>.md` に用意し、タグを作る前に CHANGELOG を生成する。

```sh
GITHUB_TOKEN="$(gh auth token)" git-cliff --tag v0.0.2 --output CHANGELOG.md
```

`v<version>` の push で [release.yml](../.github/workflows/release.yml) が起動する。タグ、npm、Cargo のバージョン一致と配布物を検査し、OIDC で6 crate と npm パッケージを公開する。npm の pre-release は `next`、安定版は `latest`。最後に要約と CHANGELOG の該当節を GitHub Release に載せ、Wasm と archives を添付する。Actions に長期の registry トークンを登録する手順は不要。

公開済みバージョンの中身を修正する場合は、新しいバージョンを割り当てる。

crates.io の公開途中で止まった場合は、同じタグのワークフローを再実行する。公開済み crate は、yank されておらず Cargo archive の VCS 情報がタグのコミットと crate のパスに一致する場合に再利用する。登録情報の取得や公開でエラーが出た場合は停止する。

registry への公開後に GitHub Release の作成だけが失敗した場合は、6 crate と npm の登録状況を確認し、既存タグに検証済みの配布物とリリースノートを添付する。

## CI の分割粒度

PR と `main` への push では、4 つの検証ジョブを並列に実行する。各ジョブの結果は `verification-evidence-<ジョブ ID>` に保存する。

| ジョブ ID | 検査                                                                                                  |
| --------- | ----------------------------------------------------------------------------------------------------- |
| `sdk`     | SDK、Connect bindings、各 crate の lint・単体テスト、mutation                                         |
| `wasm`    | native / Wasm の release ビルド、ホスト・ソルバーの統合テスト、配布物の consumer、usable の評価と再生 |
| `model`   | portable core、TLC 差分検査、safety / temporal                                                        |
| `go`      | Go adapter の race テスト、3 言語の実装照合、非同期履歴の評価と再生                                   |

`model` と `go` は先行ジョブ `portable-build` が渡す同一の native / Wasm バイナリを使う。先行ジョブは crates・ビルド定義・Rust ツールチェーン・ランナーイメージが一致すれば保存済みのバイナリを使い、一致しなければビルドする。TLC の結果キャッシュは `model` だけが復元・保存し、チェッカーのビルドが一致する検査結果を再利用する。CI の Node は共通 setup でパッチまで固定する。`sdk`、`wasm`、Lean の `cache-proof` は先行ジョブと並列に開始する。

同じコミットで TLC 結果の再利用による時間差を測るには、CI の手動実行で `reuse_tlc_results` をオン・オフして比較する。オフにすると空の結果ディレクトリから開始し、run 内で得た結果はその run 内で再利用する。

4800件の portable 評価、runtime 性能評価、4 runner の cloud sharding はそれぞれ workflow_dispatch で残す。重い評価を明示的に実行でき、sharding の manifest / 欠落・衝突検出も保持する。PR で runner を prepare → shard → merge と3段階待つ構造を外した。GitHub の割当待ちそのものを短縮する保証ではない。

`rtlc`の分離後は`rtlc-<version>.crate`と`idealis-core-<version>.crate`を同梱する。packageは一時workspaceで両者を同時検証し、Cargoの一時registryで依存を解決する。展開したarchiveのconsumerは未公開のrtlcを`[patch.crates-io]`でローカルへ結び、rtlc単独の依存graphにidealis-coreが入らないことも確認する。通常のrepoは独立manifestのままとし、native/Wasm targetの位置を変更しない。この処理はCargo registryへのpublishではない。

`rtla`は独立した`rtla-<version>.crate`、`rtla.wasm`、SHA256/ABI manifestを追加する。同じ一時workspaceで4つのcrateを検証し、parser単独consumerの依存graphにrtlc/idealis-coreが入らないことを確認する。npmでは`@mizchi/idealis/rtla.wasm`を解決し、solverがない別consumerで解析する。registry初回登録は上の手動手順を使い、package検証からpublishは実行しない。

`rtla-compiler`のarchiveはrtlaのASTをrtlcのIRへ変換する。idealis-core consumerは未公開のrtla・rtla-compiler・rtlcを`[patch.crates-io]`で解決し、ソースからのコンパイルと検査も実行する。parserとcheckerの単独consumerは従来の独立性を検査する。

`rusmt`は5つ目の独立crate。`rusmt-<version>.crate`、`rusmt.wasm`、`rusmt-manifest.json`を配布物に加える。rusmtのarchiveだけを別ディレクトリへ展開し、SAT、UNSAT、unknown、未対応を検査する。依存graphへidealis-core、rtla、rtlc、Z3が入らないことも確認する。npmのSMT backendへの接続は追加していない。

`ralloy`は6つ目の独立crate。`ralloy-<version>.crate`、`ralloy.wasm`、`ralloy-manifest.json`を加える。archiveだけを別consumerへ展開し、2-cycleの反例、予算切れ、不整合なfact、未対応構文を検査する。依存graphに他のidealis crateやZ3が含まれないこと、Wasmにホストimportがないことも確認する。npmには`@mizchi/idealis/alloy`と`@mizchi/idealis/ralloy.wasm`を含め、別consumerで探索と固定instanceの照合を検査する。汎用backendやCLIにはまだ接続していない。

`idealis-cli` は `idealis-connect` を使う JSONL 実行口で、それぞれの crate archive を配布する。`idealis-connect` はarchiveと`idealis-connect.wasm`、SHA256/ABI manifestを配布し、npmへ`./testing`と`./testing.wasm`を加える。`roracle`は`./oracle`と`./oracle.wasm`をnpmへ加える。`roracle-cli`と`roracle-ffi`は配布せず、releaseの対象にも含めない。別consumerで生成・縮小・再生・差分比較、Rustのstateful counter、依存graphの独立性とホストimport不要を検査する。registry publishはpackage検証から実行しない。
