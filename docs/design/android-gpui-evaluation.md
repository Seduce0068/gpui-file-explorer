<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Android GPUI 化（`gpui-mobile`）検討・PoC 設計メモ

- 作成日: 2026-12-18
- 関連 ADR: [`docs/adr/adr-20261122-mobile-android-ios-support.md`](../adr/adr-20261122-mobile-android-ios-support.md)
- 既存 scaffold: [`android/README.md`](../../android/README.md)
- 本リポジトリの現依存: `gpui-kit = "0.13"`（`app/Cargo.toml`、`gpui-pre` スナップショット系）

## 1. 結論（現時点の判断）

- **主力モバイル経路は引き続き `pwa/`（`core` wasm 共有）** を維持する。現 VM および CI で継続検証できており、iOS / Android 両対応のコストが最も低い。
- **ネイティブ Android の選択肢として `itsbalamurali/gpui-mobile` は技術的に有望**だが、本リポジトリの `app/` へ直接組み込むのは時期尚早。理由は (1) Zed 公式の Android 対応が未提供、(2) `gpui-kit = "0.13"`（`gpui-pre`）との版整合リスク、(3) `GpuiPathPicker` がアプリキャッシュ取込型で本格的なディレクトリブラウズ（SAF `DocumentFile`）に自前ブリッジが必要なこと。
- **次の安全な一歩**は、`app/` や `core/` を壊さない独立 PoC ディレクトリ（将来 `poc-android-gpui/` 等）で最小スパイクを行い、下記の Go / No-Go 基準で判定すること。

## 2. 2026-12 時点の GPUI Android エコシステム調査

| 対象 | 状況（2026-12 確認） | 主な特徴・制約 |
| :--- | :--- | :--- |
| **Zed 公式 GPUI** | 2026-12-09 に専用リポジトリ（Apache-2.0、`gpui.rs`）へ分離 | デスクトップ＋Delta 向け WebAssembly 移植を推進。Android 対応 Issue（`zed-industries/zed#43207`）は *not planned* でクローズされ、`mikayla-maki/gpui-projects#12` へ移管 |
| **`itsbalamurali/gpui-mobile`** | Star 601 / 2026-12 も活発に更新中 | `gpui::Platform` のモバイル実装（AGPL-3.0 / GPL-3.0 / Apache-2.0）。Android arm64 / API 26+ を `wgpu`（Vulkan 優先、GL ES 3.0 フォールバック）＋ `cosmic-text` / `swash` で描画 |
| **`gpui-pre-mobile`** | `git.bedsi.de/desktop/gpui-mobile` | `gpui-kit` の `gpui-pre` スナップショット系（例: 0.3.4 向け）フォーク。現行 `gpui-kit = "0.13"` との差分検証が必要 |
| **`Dylanmurzello/zed-android-port`** | コミュニティ移植 | GPUI + Vulkan が Android タブレット上で動作する実例 |

### `itsbalamurali/gpui-mobile` の主な対応機能と制限

- **対応機能**
  - タッチ入力・慣性スクロール
  - マルチステージ IME 変換（`dev.gpui.mobile.GpuiInputActivity` を継承）
  - セーフエリアインセット、ダークモード、絵文字描画
  - `accesskit_android` による TalkBack / UiAutomator 対応（`.id(...)` + `.role(...)` + `.aria_label(...)` 指定時）
  - パッケージ別の軽量 Java ヘルパー（`clipboard`、`file_selector` 等）
- **ファイラー用途での制限**
  - 同梱の `GpuiPathPicker` は **ドキュメントをアプリキャッシュにコピーしてファイルシステムパスを返す方式**（広域ストレージ権限不要）。
  - フォルダツリーの継続的ブラウズや元ファイルへのリネーム・移動・削除を行うには、Android **Storage Access Framework（`ACTION_OPEN_DOCUMENT_TREE` / `DocumentFile`）** を呼ぶ自前 Java/JNI ブリッジを別途設計する必要がある。
  - `trash` crate は Android 非対応（`app/Cargo.toml` でも既に `not(target_os = "android")` で除外済み）。

## 3. 3 方式の比較（`gpui-file-explorer` 視点）

| 観点 | PWA（`pwa/`） | Android Compose（`android/`） | GPUI Mobile（`gpui-mobile`） |
| :--- | :--- | :--- | :--- |
| UI コード共通化 | Web 専用（`core` wasm 共有） | Kotlin 専用（`core` JNI 共有） | デスクトップ GPUI と共有しやすい |
| 必須ツールチェーン | Node / wasm-bindgen（導入済み） | JDK / Android SDK / NDK | JDK / Android SDK / **NDK r25+ / `cargo-ndk`** |
| Android 固有 UX | ブラウザ制限（FSA 非対応環境あり） | Material 3 / Dynamic Color / SAF が自然 | 慣性スクロール・TalkBack 対応だが部品は自作寄り |
| ファイル操作適合 | 読み取り専用中心 | SAF 連携を素直に実装可能 | `GpuiPathPicker` はキャッシュ取込型のため SAF 追加必須 |
| 保守・供給網リスク | 低 | 低 | 高（非公式バックエンド・`gpui-pre` 版ズレ） |
| iOS 展開 | PWA でそのまま対応 | Android 専用 | 理論上 iOS 可（Apple Developer 署名費用あり） |

## 4. 最小 PoC 検証手順（SDK / NDK 導入環境向け）

本リポジトリの `app/` やルート `Cargo.toml` は変更せず、独立した検証環境で実施する。

1. **前提ツールの導入**
   - `rustup target add aarch64-linux-android`
   - Android SDK（API 26+、ビルド API 31+ 推奨）＋ NDK r25+
   - `cargo install cargo-ndk`
2. **依存バージョンの切り分け**
   - `gpui-mobile` が要求する `gpui` / `wgpu` 版と、本リポジトリの `gpui-kit = "0.13"` が使う `gpui-pre` / `wgpu` 版の衝突有無を確認する。
3. **最小スパイクの実装範囲**
   - `core/` の `list_entries` / `search` をサンプル一覧で呼び出し、仮想リスト表示・日本語 IME 検索・tap 選択・long-press 詳細（下端シート相当）を確認する。
   - `GpuiInputActivity` を継承したホスト Activity と `accesskit_android`（TalkBack 読み上げ）を検証する。
4. **ビルド例（`gpui-mobile` README 準拠）**

```bash
cargo ndk -t arm64-v8a -P 31 -o android/gradle/app/src/main/jniLibs build
cd android/gradle && ./gradlew assembleDebug
```

## 5. `app/` 統合前の Go / No-Go 受け入れ基準

以下をすべて満たす場合のみ、`app/` 本体のモバイル対応（または Compose からの移行）を検討する。

- [ ] `aarch64-linux-android` 実機またはエミュレータで Vulkan（または GL ES 3.0）起動・60fps 相当のスクロールが安定している
- [ ] 日本語 IME（変換確定・バックスペース）が `GpuiInputActivity` 経由で破綻しない
- [ ] TalkBack で主要ボタン・リスト行が `.role(...)` / `.aria_label(...)` 付きで読み上げられる
- [ ] `gpui-kit` の `gpui-pre` と `gpui-mobile` の依存バージョン統一・更新運用に無理がない
- [ ] `ACTION_OPEN_DOCUMENT_TREE`（SAF）経由の一覧取得とキャッシュ取込の境界が `core/` の port 抽象化で整理できている
- [ ] リリース APK サイズ・起動時間・メモリ使用量が Compose scaffold の許容範囲内に収まる
