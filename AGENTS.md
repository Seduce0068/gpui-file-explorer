<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# AGENTS.md — gpui-file-explorer

共通規約はグローバル `~/.agents/AGENTS.md` を継承する。本ファイルは `Seduce0068/gpui-file-explorer` 固有のワークスペース構成・依存管理・検証ルールを記述する。

## ワークスペース構成

仮想 Cargo ワークスペース（ルート `Cargo.toml`）とフロントエンド補助ディレクトリで構成される。

- `core/` (`gpui-file-explorer-core`): ファイル操作・ドメインロジック（`wasm32-unknown-unknown` 対応）
- `app/` (`gpui-file-explorer`): GPUI デスクトップ本体
- `poc/`: 実験・検証用クレート
- `win32/` (`gfe-win32`): Windows Win32 / Shell 統合 FFI クレート
- `pwa/`: Web / PWA 補助 UI（`pwa/sw.js`, `pwa/main.js`, `pwa/main.test.js`）

## 依存・ツールチェーン・ライセンス規約

- **単一ルート `Cargo.lock` 規約**: `Cargo.lock` の正本はリポジトリルートのみ。`app/` や `poc/` などサブクレート配下に `Cargo.lock` を作成・コミットしない。依存監査もルート `Cargo.lock` を対象にする（`cargo audit --file Cargo.lock`）。
- **MSRV**: Rust `1.100` 以上（`Cargo.toml` の `[workspace.package]`、`edition = "2021"`）。
- **`gfe-win32` の `SAFETY` コメント規約**: `win32/` のすべての `unsafe` ブロックには直前に `// SAFETY:` 注記を必須とする（CI で `-D clippy::undocumented_unsafe_blocks` を強制）。
- **ライセンスヘッダ**: 新規作成するソースファイル・スクリプト・ワークフローには先頭に `SPDX-License-Identifier: AGPL-3.0-or-later` を付与する。

## ローカル検証（CI パリティ）

通常は純 Rust 版の `scripts/check.rs`（`scripts/check.sh` 互換）を使ってローカルで CI と同等のゲートを実行する。

```bash
# 純 Rust 版をコンパイルして実行
rustc --edition 2021 -D warnings scripts/check.rs -o /tmp/gfe-check
/tmp/gfe-check        # フル検証（app debug/release, core, win32, poc, PWA, desktop, supply-chain）
/tmp/gfe-check --fast # 高速ループ（release ビルドとオンライン監査を省略）

# 互換用シェルスクリプト
bash scripts/check.sh
bash scripts/check.sh --fast
```

個別コマンドで CI（`.github/workflows/ci.yml`）と同等チェックを回す場合:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
cargo test -p gpui-file-explorer-core --all-targets --locked
cargo clippy -p gpui-file-explorer-core --all-targets --locked -- -D warnings
cargo test -p gfe-win32 --all-targets --locked
cargo clippy -p gfe-win32 --all-targets --locked -- -D warnings -D clippy::undocumented_unsafe_blocks
cargo check -p gpui-file-explorer-core --target wasm32-unknown-unknown --lib --locked
cargo check -p gfe-win32 --target x86_64-pc-windows-gnu --locked
node --check pwa/sw.js
node --input-type=module --check < pwa/main.js
node --test pwa/main.test.js
cargo audit --file Cargo.lock
cargo deny check
```
