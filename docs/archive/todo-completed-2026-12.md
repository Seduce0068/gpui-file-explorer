---
type: TodoArchive
title: "gpui-file-explorer 完了済みTODOアーカイブ（2026-11〜2026-12 ループ5〜29）"
description: "todo.md から分離した完了済みタスクおよび過去ループ（ループ5〜29）バックログ履歴。"
tags:
  - todo
  - archive
  - gpui-file-explorer
generated:
  by: gemini
  at: "2026-12-14T20:10:00+09:00"
status: archived
---

## 完了

- [x] `todo.md` をプロジェクト内へ配置（2026-11-17）
- [x] 第2回クロスレビューの全指摘（Critical 1 / High 8）を解消（2026-11-17）
- [x] `tracing` による構造化ログを導入（2026-11-17）
- [x] Windows テスト期待値と Packaging の安全ガードを修正（2026-11-17）
- [x] `app/` / `poc/` のビルドキャッシュを clean（約 36 GiB 回収、2026-11-17）
- [x] 第2次クロスレビュー 5 パス実施（25 レンズ・生 367 件、2026-11-18）
- [x] 第6パスで重複・妥当性を吸収し最終 54 項目へ統合（2026-11-18）
- [x] 最終項目を本 `todo.md` へ反映（2026-11-18）

## 進行中（ループ5 バックログ）

### 優先度: 高（confirmed）

- [x] **AQ01** CI/check.sh が core / win32 の単体テストを実行していない — 対応: loop5
- [x] **AQ02** 設定検索 zero-hit: クイックジャンプ / 親フォルダ / サイドバー — 対応: loop5
- [x] **AQ03** wasm searchInJson が core の検索規約と不一致（空クエリ） — 対応: loop5
- [x] **AQ04** PWA CoreViewer 生成が wasm-bindgen API と不一致 — 対応: loop5
- [x] **AQ05** ADR 件数が4件のまま（実5件・モバイルのみ approved） — 対応: loop5

### 優先度: 中（confirmed）

- [x] **AQ06** status 文言のインライン残り（名前変更成功 / 別フォルダ / 未保存） — 対応: loop5
- [x] **AQ07** 「最後の1列は非表示にできません」が設定行に案内されない — 対応: loop5
- [x] **AQ08** モバイル ADR 見出しが「未確定」のまま（approved と矛盾） — 対応: loop5
- [x] **AQ09** app/Cargo.toml 行番号参照が gfe-core 抽出後に陳腐化 — 対応: loop5
- [x] **AQ10** DESIGN §11 未確認事項が as-built で更新されていない — 対応: loop5
- [x] **AQ11** wasm DTO 変換の境界値が無テスト — 対応: loop5
- [x] **AQ12** PWA タッチ防御分岐（多指 / 左端 / 斜め）が無テスト — 対応: loop5
- [x] **AQ13** poc licenses 監査除外理由が失効（license フィールド存在） — 対応: loop5
- [x] **AQ14** workspace 導入後に「ルート Cargo.toml が無い」記述が残存 — 対応: loop5

### 優先度: 低（confirmed）

- [x] **AQ15** STATUS_RESCAN_FAILED が reload_word! を通していない — 対応: loop5
- [x] **AQ16** docs/adr/index.md が無く ADR 索引規約を満たさない — 対応: loop5
- [x] **AQ17** gfe-win32 の非 Windows Drop / 空文字 NUL が無テスト — 対応: loop5
- [x] **AQ18** workspace 化後にメンバ配下の旧 Cargo.lock が残存 — 対応: loop5

## 進行中（ループ6 バックログ）

### 優先度: 高（ループ6・confirmed）

- [x] **AR01** Search フィルタ変更が RESCAN_FAILED を上書き（実バグ） — 対応: loop6
- [x] **AR02** 公開シグナル port が thread_local（跨线程で信号喪失） — 対応: loop6
- [x] **AR03** PWA ダークテーマ error 文字が WCAG AA 未満 — 対応: loop6
- [x] **AR04** 設定UI muted 色が両テーマで 4.5:1 未満 — 対応: loop6
- [x] **AR05** app/README アーキテクチャ表が core 抽出後も旧構成 — 対応: loop6
- [x] **AR06** Windows ドライブ列挙が未実装とする as-built 記述が残存 — 対応: loop6

### 優先度: 中（ループ6・confirmed）

- [x] **AR07** AppError::from_io が raw_os_error を失う — 対応: loop6
- [x] **AR08** AppError::from_io が IsADirectory / EROFS / ENOSPC を誤分類 — 対応: loop6
- [x] **AR09** wasm 境界エラーが非構造文字列で種別判別不可 — 対応: loop6
- [x] **AR10** ScopedIcon のハンドルアクセス手段が無い — 対応: loop6
- [x] **AR11** undocumented_unsafe_blocks ゲートが宣言のみ — 対応: loop6
- [x] **AR12** Windows ADR が gfe-win32 実装後も未更新 — 対応: loop6
- [x] **AR13** DESIGN §4.1 が workspace 構成を反映していない — 対応: loop6
- [x] **AR14** Debian 同梱 NOTICE-app.md が旧スナップショット — 対応: loop6
- [x] **AR15** core::error 文言が status 色分類表に未登録 — 対応: loop6
- [x] **AR16** PWA listbox にアクセシブルネームが無い — 対応: loop6
- [x] **AR17** PWA キーボードでパス詳細を取得できない — 対応: loop6
- [x] **AR18** cargo test を「全テスト」とする記述が workspace 化後も残存 — 対応: loop6

### 優先度: 低（ループ6・confirmed）

- [x] **AR19** ProgressSink が未配線（ops と二重契約） — 対応: loop6
- [x] **AR20** PortError::source() に直接テストが無い — 対応: loop6
- [x] **AR21** NOTICE.md の app/NOTICE.md リンクが deb 内で切れる — 対応: loop6
- [x] **AR22** PWA リストボックスに Home/End が無い — 対応: loop6

### 既知リスク（ループ6で記録、ループ7で解消）

- 旧: persisted enum シグナルの AtomicBool + thread_local 併用によるレース。
  AS01 で生 JSON クロスチェックの純関数へ収束し完全解消（32 スレッド × 4 ラウンド回帰 green）。

## 進行中（ループ7 バックログ）

### 優先度: 高（ループ7・confirmed）

- [x] **AS01** persisted enum シグナルを案2（LoadReport）へ収束（根本解消） — 対応: loop7
- [x] **AS02** reconcile の古いスナップショットが watch 増分を上書き — 対応: loop7
- [x] **AS03** reconcile エラー経路に view ガードが無い — 対応: loop7
- [x] **AS04** run_search 成功が RESCAN_FAILED ホールドを解除しない — 対応: loop7
- [x] **AS05** DEB ビルドが workspace 化後の target パス変更に未追従 — 対応: loop7
- [x] **AS06** win32 の SAFETY 注記ゲートが Linux で空振り（cross-target 必要） — 対応: loop7
- [x] **AS07** 設定「一覧の列」エディタがキーボード到達不能＋「↑↓」表記が誤り — 対応: loop7

### 優先度: 中（ループ7・confirmed）

- [x] **AS08** wasm32 バインディングがどのゲートでもコンパイルされていない — 対応: loop7
- [x] **AS09** poc licenses 監査が陳腐化した前提でスキップされている — 対応: loop7
- [x] **AS10** docs/design の Windows スタブ / アイコン provider 記述が古い — 対応: loop7
- [x] **AS11** README の CI 検証範囲が core/win32 ゲート追加を未反映 — 対応: loop7
- [x] **AS12** dual-pane ADR のキーボード代替不在記述が古い — 対応: loop7
- [x] **AS13** phase1-core-extraction の workspace「案」が実装済みを未反映 — 対応: loop7
- [x] **AS14** 設定検索プレースホルダが chord 検索を案内しない — 対応: loop7
- [x] **AS15** 零命中ヒントにキーボード代替が無い — 対応: loop7
- [x] **AS16** PWA listbox の aria-live が重複通知を誘発 — 対応: loop7

### 優先度: 低（ループ7・confirmed）

- [x] **AS17** needs_reload_after_load が発生元 generation と紐付かない — 対応: loop7
- [x] **AS18** 3つの Cargo.lock と古い workspace 記述が並存 — 対応: loop7
- [x] **AS19** PWA 空状態 li が option セマンティクスを持たない — 対応: loop7
- [x] **AS20** DeserializeSeed 代替案の却下理由を記録（案2採用時） — 対応: loop7

## 進行中（ループ8 バックログ）

### 優先度: 高（ループ8・confirmed）

- [x] **AU01** 設定ロック回収の TOCTOU と無条件解放で排他が無効化 — 対応: loop8
- [x] **AU02** ロック mtime 未更新で存命中の保存ロックが60秒で奪われる — 対応: loop8
- [x] **AU03** 読み込み前 metadata サイズ検査が競合し正常ファイルを退避 — 対応: loop8
- [x] **AU04** 一時ファイルの 0600 設定失敗が無視され world-readable — 対応: loop8
- [x] **AU05** Search で Created/Modified 監視イベントが無通知で破棄 — 対応: loop8
- [x] **AU06** --skip-build 鮮度ガードが core/ の変更を検出しない — 対応: loop8
- [x] **AU07** ビルド失敗時に前回の .deb が残り誤配布される — 対応: loop8

### 優先度: 中（ループ8・confirmed）

- [x] **AU08** reconcile_in_flight が generation / cwd に紐付かない — 対応: loop8
- [x] **AU09** suppress_until / op_cancel 中の監視バッチが失われる — 対応: loop8
- [x] **AU10** DESIGN §9.1 サプライチェーン as-built が CI と食い違う — 対応: loop8
- [x] **AU11** DESIGN 監視 pump の120ms tick 記述が実装と不一致 — 対応: loop8
- [x] **AU12** detect_unknown_persisted_enum に直接テストが無い — 対応: loop8
- [x] **AU13** windows[].bounds.mode 全走査が未テスト — 対応: loop8
- [x] **AU14** pipefail 下の head -n がビルドを非ゼロ終了させうる — 対応: loop8
- [x] **AU15** doc ゲートがコミット済み成果物の陳腐化を検出できない — 対応: loop8

### 優先度: 低（ループ8・confirmed）

- [x] **AU16** 保存不能セッションで設定ダイアログが writable 表示 — 対応: loop8
- [x] **AU17** normalize_events が3パス以上の Rename を捨てる — 対応: loop8
- [x] **AU18** unwatch 失敗後に古いパスが監視集合から消える — 対応: loop8
- [x] **AU19** phase1-platform-ports が core 抽出前のパスを引用 — 対応: loop8
- [x] **AU20** u64 ラップ境界・語彙一致・ソース-pin テスト不足 — 対応: loop8
- [x] **AU21** app/README DEB 節が --skip-build を説明していない — 対応: loop8

## 進行中（ループ9 バックログ）

### 優先度: 高（ループ9・confirmed）

- [x] **AV01** 破損設定が無通知で退避され起動直後に初期値上書き — 対応: loop9
- [x] **AV02** 読み込み時の truncate が無警告でウィンドウ/履歴を失う — 対応: loop9
- [x] **AV03** 単一フィールドの型不一致で全設定が初期化される — 対応: loop9
- [x] **AV04** errno 保持 API が Fs/Op/Port で非対称 — 対応: loop9
- [x] **AV05** human_age 境界テストが実時刻に依存（フレーク） — 対応: loop9
- [x] **AV06** watcher 統合テストが is_supported() を必須化 — 対応: loop9

### 優先度: 中（ループ9・confirmed）

- [x] **AV07** 未知 enum 1つでセッション全体が書込不能 — 対応: loop9
- [x] **AV08** core 由来の失敗フラグメント4種が色分類に未登録 — 対応: loop9
- [x] **AV09** BoxedCause::clone が errno を失う — 対応: loop9
- [x] **AV10** OS エラー理由が Fs は表示 / Op は cause に閉じ込め — 対応: loop9
- [x] **AV11** ErrorKind::Other の分類が Fs=Unknown / Op=Io — 対応: loop9
- [x] **AV12** DESIGN §9.6 の cargo vet スコープ誤記 — 対応: loop9
- [x] **AV13** README の --poc 説明が実動作と食い違う — 対応: loop9
- [x] **AV14** コミット済み DEB ステージの .desktop/README が古い — 対応: loop9
- [x] **AV15** LockHeartbeat テストが固定 sleep に依存 — 対応: loop9
- [x] **AV16** PWA クリック抑止が performance.now 直結で決定性不可 — 対応: loop9
- [x] **AV17** EXDEV テストが /dev/shm 構成で黙ってスキップ — 対応: loop9
- [x] **AV18** DEB にアンインストール手順と残存データの明示なし — 対応: loop9
- [x] **AV19** build-deb.sh に --dry-run が無い — 対応: loop9
- [x] **AV20** --verify が control/.deb メタデータを照合しない — 対応: loop9

### 優先度: 低（ループ9・confirmed）

- [x] **AV21** 未知フィールドが read_only 判定対象外 — 対応: loop9
- [x] **AV22** phase1-platform-ports の main.rs 行番号が drift — 対応: loop9
- [x] **AV23** --verify が出力ディレクトリを作成する — 対応: loop9
- [x] **AV24** .desktop に TryExec が無い — 対応: loop9
- [x] **AV25** 未知フィールド保全テストが保存時を検証していない — 対応: loop9

## 進行中（ループ10 バックログ）

### 優先度: 高（ループ10・confirmed）

- [x] **AW01** Alt+K 上限到達で既存 override が削除されたまま残る — 対応: loop10
- [x] **AW02** rollback_settings が last_save_error を上書きし理由が退化 — 対応: loop10
- [x] **AW03** ダイアログ脚文が ephemeral / load_error を無視 — 対応: loop10
- [x] **AW04** undo の Close が全ペイン状態を復元しない — 対応: loop10（dual-pane ADR の将来事項として分離）
- [x] **AW05** undo が undo スタックを更新しない（再 undo で旧状態へ） — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW06** save 完了を待たずに undo が Close を再適用し得る — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW07** PWA searchInJson に 8 MiB ガードが無い — 対応: loop10

### 優先度: 中（ループ10・confirmed）

- [x] **AW08** 検索履歴チップの era 切替が undo 履歴を汚す — 対応: loop10（dual-pane ADR の将来事項として分離）
- [x] **AW09** op_cancel が Keymap / Settings ダイアログを閉じない — 対応: loop10
- [x] **AW10** Esc がダイアログを閉じた後に command palette を残す — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW11** settings.json 退避先のパス/件数が UI で確認できない — 対応: loop10
- [x] **AW12** 設定カードの shortcuts タブが横スクロール不可 — 対応: loop10
- [x] **AW13** help_dialog_footer が strings.rs に未集約 — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW14** error_log が strings.rs に未集約 — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW15** group_by_directory が strings.rs に未集約 — 対応: loop10（現行コードで充足・ガード追加のみ）
- [x] **AW16** salvage_settings の型別回帰が一部のみ — 対応: loop10
- [x] **AW17** isClickSuppressed の境界が until=0/MAX のみ — 対応: loop10
- [x] **AW18** raw_os_error が BoxedCause/PortError で未テスト — 対応: loop10
- [x] **AW19** human_age_at の 365d/LOCALE 境界テスト追加 — 対応: loop10
- [x] **AW20** double_click が一覧キーボードヘルプに無い — 対応: loop10

### 優先度: 低（ループ10・confirmed）

- [x] **AW21** 設定検索キーワード grep 0件の見出し3つ — 対応: loop10
- [x] **AW22** .deb が SOURCE_DATE_EPOCH 未設定で非再現 — 対応: loop10
- [x] **AW23** --verify が control の Package/Version 値を検証しない — 対応: loop10
- [x] **AW24** PWA FSA ボタンが wasm 非ロード時も有効 — 対応: loop10
- [x] **AW25** undo ダイアログに「元に戻す」ボタンが無い — 対応: loop10

## 進行中（ループ11 バックログ）

### 優先度: 高（ループ11・confirmed）

- [x] **AX01** redo Trash の空 undo がスタックを永久に詰まらせる（実バグ） — 対応: loop11（実バグ修正）
- [x] **AX02** PWA スワイプ戻りが moved ゲートで実質発火しない（実バグ） — 対応: loop11（実バグ修正）
- [x] **AX03** 8 MiB 上限が app/core で独立定義・一致性未検証 — 対応: loop11
- [x] **AX04** source_region() の終端欠落暗黙許容でガードが沈黙 — 対応: loop11
- [x] **AX05** redo Trash の全失敗が OS エラー理由を落とす — 対応: loop11

### 優先度: 中（ループ11・confirmed）

- [x] **AX06** redo Rename に事前チェックが無い — 対応: loop11
- [x] **AX07** 履歴オーバーレイが redo 項目を表示するが実行不能 — 対応: loop11
- [x] **AX08** テーマ System 切替だけが apply_theme_mode を通らない — 対応: loop11
- [x] **AX09** 設定 Save 書き込み失敗でフォームが閉じ再試行不可 — 対応: loop11
- [x] **AX10** era 切替ロジックが3箇所に重複 — 対応: loop11
- [x] **AX11** app/README の P1/テスト節が core 抽出前の帰属 — 対応: loop11
- [x] **AX12** source-guard が戻る値を検証していない — 対応: loop11
- [x] **AX13** PWA FSA ボタン DOM 反映経路が未テスト — 対応: loop11
- [x] **AX14** oversized kind が PWA で消費されない — 対応: loop11
- [x] **AX15** --verify がステージ/.deb のバイナリを照合しない — 対応: loop11
- [x] **AX16** キーボード選択が画面外へ移動し追従しない — 対応: loop11
- [x] **AX17** 修飾キー併用 Space/i/Enter を横取り — 対応: loop11

### 優先度: 低（ループ11・confirmed）

- [x] **AX18** 履歴オーバーレイ Esc が op をキャンセルしない — 対応: loop11
- [x] **AX19** theme 変更だけでも Search を再実行し2次 save が黙る — 対応: loop11
- [x] **AX20** phase1-core-extraction の as-built に未採用セクション — 対応: loop11
- [x] **AX21** 絵文字アイコンが option のアクセシブル名に混入 — 対応: loop11
- [x] **AX22** 長押し行に user-select 抑止が無い — 対応: loop11

## 進行中（ループ12 バックログ）

### 優先度: 中（ループ12・confirmed）

- [x] **AY01** EXDEV 移動で元削除失敗時に dest が残り再試行で重複累積 — 対応: loop12
- [x] **AY02** Trash Undo の部分復元が RestoreCollision で状態不一致 — 対応: loop12
- [x] **AY03** PWA 0件ヒントにクエリエコー/クリア導線が無い — 対応: loop12
- [x] **AY04** Redo Trash が元パス存在で復元済み判定し誤 trash する — 対応: loop12

### 却下（ループ12・事実確認）

- TrashSelected リバインドで .trashinfo を trash する指摘:
  `trash_key_action("delete", false)` は常に NoPurge のため
  Trash ビューではキー種別に依らず拒否される。誤検知。

## 進行中（ループ13 バックログ）

### 優先度: 高（ループ13・confirmed）

- [x] **AZ01** Search で削除ディレクトリの子孫結果が放置され無通知 — 対応: loop13
- [x] **AZ02** OS watch 消失後に張り直す経路が無い — 対応: loop13
- [x] **AZ03** normalize_events の From/To が複数パス 2個目以降を破棄 — 対応: loop13
- [x] **AZ04** 設定 Save が全オーバーレイを閉じエラーが消える — 対応: loop13

### 優先度: 中（ループ13・confirmed）

- [x] **AZ05** fingerprint が秒丸め＋is_symlink 省略で変更を見逃す — 対応: loop13
- [x] **AZ06** reconcile の partially_failed が全件成功としてマークされる — 対応: loop13
- [x] **AZ07** undo Trash の既存パス判定が他人のファイルを陳腐化 — 対応: loop13
- [x] **AZ08** 一括リセット footer が keymap dialog に欠落 — 対応: loop13
- [x] **AZ09** PWA 検索 input にモバイル自動補正の抑止属性を追加 — 対応: 親
- [x] **AZ10** PWA スクロール位置の設計判断（変更不要）
  — 対応: 親（r13 で判断）
  — render() の replaceChildren で結果変更時に先頭へ戻るのは検索 UI として望ましい。
  — キーボード選択時は r11 の scrollIntoView({block:'nearest'}) が viewport 追従する。
  — 両者は競合せず、現状を仕様どおりと確定。

### 優先度: 低（ループ13・confirmed）

- [x] **AZ11** 展開ディレクトリ状態が undo/redo で復元されない — 対応: loop13
- [x] **AZ12** 検索スナップショットが part なキーしか保持しない — 対応: loop13

## 進行中（ループ14 バックログ）

### 優先度: 高（ループ14・confirmed）

- [x] **BA01** コピー検証がサイズのみで内容バイトを照合しない — 対応: loop14
- [x] **BA02** DEB 同梱 app/NOTICE.md の LICENSE 相対リンクが切れる — 対応: loop14
- [x] **BA03** PWA に複数選択・範囲選択の手段が無い — 対応: loop14

### 優先度: 中（ループ14・confirmed）

- [x] **BA04** sync_all() 失敗が無視され永続化されないコピーが成功報告 — 対応: loop14
- [x] **BA05** 空予約ファイルが最終宛先に一時生成されクラッシュで残る — 対応: loop14
- [x] **BA06** check.sh --app で core/win32 テストとクロスチェックが黙スキップ — 対応: loop14
- [x] **BA07** PWA が再描画のたびに選択を破棄 — 対応: loop14
- [x] **BA08** NOTICE のライセンス要約が deny.toml 許可集合と不一致 — 対応: loop14
- [x] **BA09** 同梱 README の NOTICE.md リンクが要約版を指す — 対応: loop14
- [x] **BA10** source_region のマーカー一意性が未検証 — 対応: loop14
- [x] **BA11** 本番/テスト分割失敗時に全ソースへフォールバック — 対応: loop14
- [x] **BA12** グリッド表示にポインタの並び替え手段が無い — 対応: loop14（F1 案内に設定 UI 導線を追記）
- [x] **BA13** 内容検索の symlink 判定と File::open の間に TOCTOU — 対応: loop14

### 優先度: 低（ループ14・confirmed）

- [x] **BA14** NOTICE/SPDX に著作権者・年号が無い — 対応: loop14
- [x] **BA15** README の DEB 収録物一覧に app/NOTICE.md が無い — 対応: loop14
- [x] **BA16** ワークスペース直下とメンバー配下に Cargo.lock が3つ — 対応: loop14
- [x] **BA17** source-guard のマジックナンバー固定が誤検知しやすい — 対応: loop14
- [x] **BA18** PWA にソートキー／方向を指定する手段が無い — 対応: loop14
- [x] **BA19** PWA タッチ長押しに複数選択の導線が無い — 対応: loop14
- [x] **BA20** case-only rename の中間一時名が O_EXCL なし — 対応: loop14
- [x] **BA21** gates ジョブに timeout-minutes が無い — 対応: loop14
- [x] **BA22** ツールチェーン未ピン留めで fmt/clippy が drift に晒される
  — 対応: loop14（1.92 ピンは実検証で不採用・理由記録）
- [x] **BA23** deny.toml の unused-ignored-advisory = allow が失効 ignore を隠す
  — 対応: loop14

## 進行中（ループ15 バックログ）

### 優先度: 高（ループ15・confirmed）

- [x] **BB01** FNV-1a に known-answer テストが無い — 対応: loop15
- [x] **BB02** salvage_settings の型検査表が手守管理で新規フィールドに脆弱 — 対応: loop15
- [x] **BB03** detect_unknown_persisted_enum の enum サイト列挙が手守管理 — 対応: loop15
- [x] **BB04** PWA 選択モードに Escape の脱出経路が無い — 対応: loop15
- [x] **BB05** PWA 再描画でフォーカス行が復元されない — 対応: loop15

### 優先度: 中（ループ15・confirmed）

- [x] **BB06** 同一FS移動が進捗 0 / total のままでスロットルもバイパス — 対応: loop15
- [x] **BB07** BA01 の検証フェーズが進捗表示に現れない — 対応: loop15
- [x] **BB08** 誤型 enum が salvage 対象なのに read_only になる — 対応: loop15
- [x] **BB09** detect_unknown_nested_keys の known キー配列が手守管理 — 対応: loop15
- [x] **BB10** build-deb.sh dry-run が自動実行されない --verify を提示 — 対応: loop15
- [x] **BB11** デバッグフック有効時のタブ保存省略が一部フックで不成立 — 対応: loop15
- [x] **BB12** production_text が他形式 test ブロックを production に含める — 対応: loop15
- [x] **BB13** hard_link 公開パスに空ファイル境界テストが無い — 対応: loop15
- [x] **BB14** Shift+矢印が修飾キー譲渡方針と矛盾して横取り — 対応: loop15
- [x] **BB15** 範囲選択が1回発火後も arm 状態が残る — 対応: loop15

### 優先度: 低（ループ15・confirmed）

- [x] **BB16** total_bytes がキャンセル非対応 — 対応: loop15
- [x] **BB17** 検索の進捗・ローディング・キャンセルが転送系と未統合 — 対応: loop15
- [x] **BB18** keymap だけロード時に黙って切り詰められる — 対応: loop15
- [x] **BB19** README の --app 説明が実動作と不一致 — 対応: loop15
- [x] **BB20** check.sh --help の --poc が「poc/ only」と記載 — 対応: loop15
- [x] **BB21** DESIGN §10.9 の DEB 収録物記述が古い — 対応: loop15
- [x] **BB22** sortEntries の dir 大文字・modified 空文字境界にテストなし — 対応: loop15
- [x] **BB23** selectionRange の非配列入力・重複パス境界にテストなし — 対応: loop15
- [x] **BB24** #select-count が非 live region — 対応: loop15

## 進行中（ループ16 バックログ）

### 優先度: 高（ループ16・confirmed）

- [x] **BC01** NUL のみのバイナリ判定が不正 UTF-8 を見逃し偽一致 — 対応: loop16
- [x] **BC02** サムネイル経路に is_file ガードが無く FIFO/特殊ファイルで無限ブロック — 対応: loop16
- [x] **BC03** 破損画像のデコード失敗が無言の空白になる — 対応: loop16
- [x] **BC04** デコード済み画像が GPUI アセットキャッシュに残り続ける — 対応: loop16
- [x] **BC05** enum レジストリが文字列デフォルト推論で誤検知と検出漏れ — 対応: loop16
- [x] **BC06** nested-key レジストリが配列内ネストを走査しない — 対応: loop16
- [x] **BC07** 履歴ダイアログの Ctrl+Shift+U が到達不能 — 対応: loop16

### 優先度: 中（ループ16・confirmed）

- [x] **BC08** 検索 per-root cap の未使用枠が再配分されない — 対応: loop16
- [x] **BC09** 検索の上限到達・1MiB 超過スキップがサマリに現れない — 対応: loop16
- [x] **BC10** 非 UTF-8 テキストが無警告で不一致（UTF-8 限定の明記） — 対応: loop16
- [x] **BC11** MAX_IMAGE_PIXELS ガードが PNG のみ — 対応: loop16
- [x] **BC12** テキストプレビューの truncated が metadata.size 依存 — 対応: loop16
- [x] **BC13** DESIGN §10.2 の単体テスト一覧が存在しないパスを指す — 対応: loop16
- [x] **BC14** phase1-core-extraction 受入条件が古い行アンカー — 対応: loop16
- [x] **BC15** 複数 ADR が app/Cargo.lock を依存根拠として参照 — 対応: loop16
- [x] **BC16** README 構成表と WASM 節が pwa/android を未反映 — 対応: loop16
- [x] **BC17** FocusSearchName 専用ハンドラが Alt 排除ガードを迂回 — 対応: loop16
- [x] **BC18** salvage レジストリが正常値保持と未知 enum 温存を未検証 — 対応: loop16
- [x] **BC19** enum レジストリの2層が別情報源 — 対応: loop16

### 優先度: 低（ループ16・confirmed）

- [x] **BC20** CR のみ改行で行番号が常に1 — 対応: loop16
- [x] **BC21** README 既定ループ説明が member/クロスターゲットを省略 — 対応: loop16
- [x] **BC22** 3レジストリが persisted default JSON を個別再計算 — 対応: loop16

## 進行中（ループ17 バックログ）

### 優先度: 高（ループ17・confirmed）

- [x] **BD01** カット移動完了が実行中に置き換えられたクリップボードを破棄 — 対応: loop17
- [x] **BD02** paste() が EACCES を「存在しない」と誤分類しクリップボード喪失 — 対応: loop17
- [x] **BD03** 宣言寸法パーサの未テスト分岐（BMP 負高さ / JPEG SOF / TIFF SHORT） — 対応: loop17
- [x] **BD04** NESTED_SITES テストがレジストリ自身から期待値を導出 — 対応: loop17
- [x] **BD05** PWA 非同期検索に世代ガードが無く古い結果が上書き — 対応: loop17

### 優先度: 中（ループ17・confirmed）

- [x] **BD06** BC08 再走査が BC09/10 の不完全検索カウンタを破棄 — 対応: loop17
- [x] **BD07** UTF-8 厳密判定の cut_at_limit がサイズちょうどで真 — 対応: loop17
- [x] **BD08** 外部ドロップが重複パスを除去しない — 対応: loop17
- [x] **BD09** Clipboard ポートが未検証 URI を返す契約 — 対応: loop17
- [x] **BD10** 不正 UTF-8 テストが先行マッチ破棄・カウンタを固定していない — 対応: loop17
- [x] **BD11** キーガードの source_region が約2200行の広域を使う — 対応: loop17
- [x] **BD12** PWA 長押しタイマーが行 index を捕捉し再描画で別行をトグル — 対応: loop17
- [x] **BD13** check.sh が poc/ に cargo audit（CI は app/ のみ） — 対応: loop17
- [x] **BD14** Phase1 受入条件の ADR 行アンカーが実際の節を指さない — 対応: loop17

### 優先度: 低（ループ17・confirmed）

- [x] **BD15** limit_reached が完了した検索にも上限通知
  — 対応: loop17
  — 件数==上限の完了/未完了判定は walker 側フラグが必要で既知残存
- [x] **BD16** dev-setup.sh は app/poc 両方に symlink を作るが README は app のみ — 対応: loop17
- [x] **BD17** README の残骸 Cargo.lock 記述が build-deb.sh の実動作と食い違う — 対応: loop17
- [x] **BD18** search generation 不一致 early-return が running/task/cancel を不走清扫
  — 対応: loop17（generation を進めるのは clear_search/run_search のみで実害なし）

## 進行中（ループ18 バックログ）

### 優先度: 高（ループ18・confirmed）

- [x] **BE01** MAX_TABS 上限が restore_closed_tab / preview でバイパス — 対応: loop18
- [x] **BE02** PWA にダブルクリックの Activate 経路が無い — 対応: loop18
- [x] **BE03** parse_file_uri_list テストが不正行スキップを検出できない — 対応: loop18
- [x] **BE04** PWA 世代ガードのテストが本番配線を検証していない — 対応: loop18
- [x] **BE05** clipboard generation テストが呼び出しサイトを固定していない — 対応: loop18
- [x] **BE06** drop paths テストが OS ドロップ側の配線を固定していない — 対応: loop18

### 優先度: 中（ループ18・confirmed）

- [x] **BE07** 閉じたタブ復元が back/forward 履歴を失う — 対応: loop18
- [x] **BE08** タブ循環・移動・復元キーが view ガードを持たない — 対応: loop18
- [x] **BE09** 保存時パス除外で active_tab が再クランプされない — 対応: loop18
- [x] **BE10** main.rs ダブルクリック判定が >=2 で3 click/修飾キーを誤処理 — 対応: loop18
- [x] **BE11** アイコングリッド省略名セルにホバー Tooltip が無い — 対応: loop18
- [x] **BE12** 検索ビュー行が OS へドラッグできない（README と不一致） — 対応: loop18
- [x] **BE13** DESIGN §8.1 の設定保存ルールが実装と不一致 — 対応: loop18
- [x] **BE14** モバイル ADR が未使用の app/Cargo.lock を根拠にする — 対応: loop18

### 優先度: 低（ループ18・confirmed）

- [x] **BE15** ゴミ箱ビューで「進む」が有効表示なのに履歴を進めない — 対応: loop18
- [x] **BE16** app/README の --verify 説明がバイナリ/リンク検証を漏らす — 対応: loop18
- [x] **BE17** README のローカル/CI 差分が cargo vet の対象を漏らす — 対応: loop18
- [x] **BE18** PWA 一覧行にホバー視覚フィードバックが無い — 対応: loop18
- [x] **BE19** source_region 一意性チェックが1箇所にのみ適用 — 対応: loop18

### 却下（ループ18）

- R1-KNOWN の最初の finding（title="テスト"、evidence=["a"] 等）は
  内容がなく検証不能なため却下。既知残存2件の解消案は別途検討。

## 進行中（ループ19 バックログ）

### 優先度: 高（ループ19・confirmed）

- [x] **BF01** BD15 解消: walker に cap 到達フラグを追加 — 対応: loop19
- [x] **BF02** BD15 派生: merge の cap 切り詰めもフラグで通知 — 対応: loop19
- [x] **BF03** salvage が入れ子1要素の誤型で兄弟データ全部を失う — 対応: loop19
- [x] **BF04** 保存ロックが load→save 全体を覆わず last-write-wins — 対応: loop19
- [x] **BF05** Search で undo/redo がスナップショットを無警告で古くする — 対応: loop19

### 優先度: 中（ループ19・confirmed）

- [x] **BF06** BD18 派生: open_search が generation 進行のみで旧 task を清扫しない — 対応: loop19
- [x] **BF07** stale ロック回収後に旧オーナーを fencing しない — 対応: loop19
- [x] **BF08** 検索フィルタが複数選択のカーソル行を尊重しない — 対応: loop19
- [x] **BF09** 検索履歴チップがリストへフォーカスを戻さない — 対応: loop19
- [x] **BF10** Search キー許可リストが Undo/Redo/履歴を除外 — 対応: loop19
- [x] **BF11** japanese-collation ADR が未使用 lock の行番号を正本と偽る — 対応: loop19
- [x] **BF12** windows-native ADR が app/Cargo.lock を根拠にする — 対応: loop19
- [x] **BF13** pwa/README の API 列挙が in-memory 主経路を欠く — 対応: loop19
- [x] **BF14** PWA フォルダ選択がデータに反映されない旨の記述が不正確 — 対応: loop19
- [x] **BF15** PWA 受け入れ経路に自動回帰が無く URL も不一致 — 対応: loop19

### 優先度: 低（ループ19・confirmed）

- [x] **BF16** 親ディレクトリ fsync が無く保存直後の電源断で設定消失 — 対応: loop19
- [x] **BF17** README の cargo vet 記述が config 不在によるスキップを漏らす — 対応: loop19
- [x] **BF18** DESIGN 原子保存のメソッド名が save_to でなく save — 対応: loop19
- [x] **BF19** 検索結果の表示名が空文字になる（マルチルート） — 対応: loop19
- [x] **BF20** Android README のビルド手順が未同梱の gradlew を前提 — 対応: loop19
- [x] **BF21** pwa/pkg/.gitignore が親と重複する不要ファイル — 対応: loop19
- [x] **BF22** BD18 意图コメントと source-guard（誤修正防止） — 対応: loop19

## 進行中（ループ20 バックログ）

### 優先度: 高（ループ20・confirmed）

- [x] **BG01** ChangedOnDisk が rollback 経路で失われ汎用文に退化 — 対応: loop20
- [x] **BG02** 再走査で回収した件に上限通知が出る — 対応: loop20
- [x] **BG03** merge_search_results_capped が重複だけで截断フラグを立てる — 対応: loop20
- [x] **BG04** rescan カウンタ fold テストが代入先を検証していない — 対応: loop20
- [x] **BG05** ChangedOnDisk の通常保存 UI 経路が未テスト — 対応: loop20
- [x] **BG06** app/README の fsync 記述が実装と逆（配布物も誤記） — 対応: loop20

### 優先度: 中（ループ20・confirmed）

- [x] **BG07** 入れ子 salvage が正当な bounds:null を破棄扱い — 対応: loop20
- [x] **BG08** Search 中 undo/redo が pending_select を残す — 対応: loop20
- [x] **BG09** undo/redo の Search 復元が hidden 判定を欠く — 対応: loop20
- [x] **BG10** cap flag の skip テストが cap ちょうどに退化 — 対応: loop20
- [x] **BG11** merge dedupe オラクルが重複ケースを欠く — 対応: loop20
- [x] **BG12** ChangedOnDisk fingerprint テストが同バイト長を欠く — 対応: loop20
- [x] **BG13** PWA がオフライン起動できない（SW 無し） — 対応: loop20
- [x] **BG14** check.sh が PWA テストと DEB 検証を含まない — 対応: loop20
- [x] **BG15** app/README のキー実装記述が Action 化済みと矛盾 — 対応: loop20
- [x] **BG16** MSRV 1.92「未検証」記述がルート README の実検証記録と矛盾 — 対応: loop20

### 優先度: 低（ループ20・confirmed）

- [x] **BG17** 新規ステータス文が旧表記「再読み込み」を固定 — 対応: loop20
- [x] **BG18** all_entries source-guard が新規 undo/redo サイトを対象外 — 対応: loop20
- [x] **BG19** PWA マニフェスト名に開発者向け語が入る — 対応: loop20
- [x] **BG20** PWA に favicon が無く 404 — 対応: loop20

## 進行中（ループ21 バックログ）

### 優先度: 高（ループ21・confirmed）

- [x] **BH01** SW precache 失敗が握りつぶされ空キャッシュで旧キャッシュを削除 — 対応: loop21
- [x] **BH02** SW 更新ライフサイクル未実装でシェル変更が永続反映されない — 対応: loop21
- [x] **BH03** 再走査が skip 前ファイルを再カウントし不完全検索カウンタ倍増 — 対応: loop21
- [x] **BH04** 検索完了時の設定保存失敗がログのみで通知へ出ない — 対応: loop21
- [x] **BH05** ChangedOnDisk の「再読込」回復導線が UI に存在しない — 対応: loop21
- [x] **BH06** DEB ゲートが clean checkout で必ず失敗（順序・再現性） — 対応: loop21
- [x] **BH07** PWA ゲートが gitignore 済み生成物 pwa/pkg を要求 — 対応: loop21
- [x] **BH08** check.sh の「CI runs it」が実態と食い違う — 対応: loop21

### 優先度: 中（ループ21・confirmed）

- [x] **BH09** SW fetch が同一オリジン GET を無条件永久キャッシュ — 対応: loop21
- [x] **BH10** SW activate が同一オリジンの他 SW キャッシュを削除 — 対応: loop21
- [x] **BH11** 重複ルート（親子）がグローバル予算を食う — 対応: loop21
- [x] **BH12** README の検証ループ記述が PWA/DEB ゲートに未追従 — 対応: loop21
- [x] **BH13** ChangedOnDisk 時にロールバック対象外経路でメモリ値が残る — 対応: loop21
- [x] **BH14** DEB ゲートのツール事前チェックが dpkg-deb のみ — 対応: loop21
- [x] **BH15** PWA ゲートが旧 Node の存在だけを確認 — 対応: loop21

### 優先度: 低（ループ21・confirmed）

- [x] **BH16** skipWaiting/claim が動的 import と競合し得る — 対応: loop21
- [x] **BH17** 上限打ち切りでも active_roots は全ルート数を表示 — 対応: loop21
- [x] **BH18** DESIGN 変更履歴に 2026-11-24 の更新が未記録 — 対応: loop21
- [x] **BH19** PWA 設計文書が React+Worker 前提のまま — 対応: loop21
- [x] **BH20** 終了時ログが ChangedOnDisk を汎用 Io としてしか記録 — 対応: loop21

## 進行中（ループ22 バックログ）

### 優先度: 高（ループ22・confirmed）

- [x] **BI01** SW navigation の cache.put 失敗が最新 HTML を古いシェルで上書き — 対応: loop22
- [x] **BI02** save_settings のスナップショットが実質 no-op（BH13 未解消） — 対応: loop22
- [x] **BI03** 更新通知が aria-live を占有し以降のステータスが永久抑制 — 対応: loop22
- [x] **BI04** SW precache 失敗オラクルが無関係な throw でも満たされる — 対応: loop22
- [x] **BI05** CountedPaths の app 側配線にオラクルが無い — 対応: loop22

### 優先度: 中（ループ22・confirmed）

- [x] **BI06** network-first が現行 CACHE_NAME を新 HTML で汚染 — 対応: loop22
- [x] **BI07** caches.match/delete が全キャッシュ横断し precache を隠蔽/削除 — 対応: loop22
- [x] **BI08** README の DEB preflight 記述が実装より強い — 対応: loop22
- [x] **BI09** cargo-audit スキップ文言 (CI runs it) が poc/ で誤り — 対応: loop22
- [x] **BI10** walked_roots に値を検証するオラクルが無い — 対応: loop22
- [x] **BI11** SW ライフサイクルテストが文字列存在のみ — 対応: loop22
- [x] **BI12** snippet ハッシュ整合性が clean checkout で丸ごとスキップ — 対応: loop22
- [x] **BI13** DEB 鮮度ゲートがホスト生成 native-libs を含む — 対応: loop22
- [x] **BI14** DEB に desktop database 更新 maintainer script が無い — 対応: loop22
- [x] **BI15** android/ に .gitignore が無い — 対応: loop22
- [x] **BI16** check.sh が Android scaffold を検証していない — 対応: loop22
- [x] **BI17** ChangedOnDisk 旧「再読込」導線のコメントが残存 — 対応: loop22

### 優先度: 低（ループ22・confirmed）

- [x] **BI18** SW snippet ハッシュ直書きと clean checkout の不整合 — 対応: loop22

## 進行中（ループ23 バックログ）

### 優先度: 高（ループ23・confirmed）

- [x] **BJ01** SW updateNotified が2回目以降の更新を永久ブロック — 対応: loop23
- [x] **BJ02** freshness_paths が workspace ルート Cargo.toml を漏らす — 対応: loop23
- [x] **BJ03** Android gate が Compose compiler plugin バージョンを検証しない — 対応: loop23
- [x] **BJ04** SW オラクル /g フラグが2 call sites を1一致で満たす — 対応: loop23
- [x] **BJ05** BI02 の再読込が派生テーマ状態を再適用しない — 対応: loop23

### 優先度: 中（ループ23・confirmed）

- [x] **BJ06** BI02 の再読込が fingerprint を新ベースライン化し lost-update ガードを外す — 対応: loop23
- [x] **BJ07** 7 経路の rollback が BI02 のディスク同期を古い snapshot で上書き — 対応: loop23
- [x] **BJ08** SKIP_WAITING 送信後の再試行導線が無い — 対応: loop23
- [x] **BJ09** navigation の best-effort 書き込みがレスポンスを待たせる — 対応: loop23
- [x] **BJ10** 期限切れ runtime シェルが削除されずオフライン復帰を阻害 — 対応: loop23
- [x] **BJ11** putRuntime が上限削除を put より先に行う — 対応: loop23
- [x] **BJ12** pwa/README の更新通知先が #status のまま（実は #sw-update） — 対応: loop23
- [x] **BJ13** Android gate 対象に settings.gradle.kts が無い — 対応: loop23
- [x] **BJ14** maintainer script 検証が実行ビットのみ（0755 未検証） — 対応: loop23
- [x] **BJ15** desktop-file-utils が DEB 依存に無い — 対応: loop23
- [x] **BJ16** walked_roots オラクルがループ内配置を固定していない — 対応: loop23
- [x] **BJ17** BI03 DOM モックが controllerchange→reload を検証していない — 対応: loop23
- [x] **BJ18** Android gate がコメント行の固定バージョンを正当と許容 — 対応: loop23
- [x] **BJ19** Android マニフェスト検証が well-formed のみで構造を検証しない — 対応: loop23

## 進行中（ループ24 バックログ）

### 優先度: 高（ループ24・confirmed）

- [x] **BK01** search 完了時の保存拒否が disk 再同期を丸ごと巻き戻す — 対応: loop24
- [x] **BK02** SW fire-and-forget 書き込みが waitUntil に未登録 — 対応: loop24
- [x] **BK03** check.sh --strict ツール一覧に stat が欠落 — 対応: loop24
- [x] **BK04** Android 固定バージョンがブロックコメントでバイパス — 対応: loop24
- [x] **BK05** fingerprint 非上書きオラクルが文字列一致のみ — 対応: loop24

### 優先度: 中（ループ24・confirmed）

- [x] **BK06** theme_resync 判定が theme_choice の変化を見逃す — 対応: loop24
- [x] **BK07** 再通知経路で controllerchange→reload リスナが張り直されない — 対応: loop24
- [x] **BK08** skipWaitingSent が未読み取りで activate 済み worker を完了扱い — 対応: loop24
- [x] **BK09** app/README の --skip-build 鮮度条件が実装と食い違う — 対応: loop24
- [x] **BK10** maintainer script 同梱/0755 検証が配布ドキュメントに未反映 — 対応: loop24
- [x] **BK11** Android 構造ゲートが android:exported を検証しない — 対応: loop24
- [x] **BK12** desktop-file-validate ゲートが存在しない — 対応: loop24
- [x] **BK13** theme resync オラクルがトリガ条件を検証しない — 対応: loop24
- [x] **BK14** Android ゲートが android:name 欠落を許容 — 対応: loop24

### 優先度: 低（ループ24・confirmed）

- [x] **BK15** apply_search_filter だけが filtered entries から fingerprint を計算
  — 対応: loop24
- [x] **BK16** desktop-file-utils の Recommends 追加がドキュメント未反映 — 対応: loop24
- [x] **BK17** --verify が .deb ペイロードの doc/.desktop/アイコンを照合しない — 対応: loop24
- [x] **BK18** SW 再通知オラクルが registration.waiting 経路を実行しない — 対応: loop24
- [x] **BK19** BI11 の呼び出し回数オラクルがコメントを数える — 対応: loop24
- [x] **BK20** SW オラクルが実動作（waitUntil / worker.state）を固定できていない — 対応: loop24

## 進行中（ループ25 バックログ）

### 優先度: 高（ループ25・confirmed）

- [x] **BL01** theme_resync 消費側が保存済み古い theme を再適用し System で乖離 — 対応: loop25
- [x] **BL02** .deb が postinst/postrm（control tarfile）を照合していない — 対応: loop25
- [x] **BL03** fingerprint 引継ぎオラクルがコメントアウト行にも満たされる（自作誤修正） — 対応: loop25
- [x] **BL04** 書き込み成功後の fingerprint 取得失敗が Lost-update ガードを無効化 — 対応: loop25

### 優先度: 中（ループ25・confirmed）

- [x] **BL05** 再通知が skipWaitingSent を上書きし前回の controllerchange 再読込を失う — 対応: loop25
- [x] **BL06** activate しない場合に常設 controllerchange が誤リロード — 対応: loop25
- [x] **BL07** fingerprint オラクルが this.entries 変体を検査しない — 対応: loop25
- [x] **BL08** phase1-core-extraction の as-built が削除済み関数を現状と記載 — 対応: loop25
- [x] **BL09** README の Android ゲート説明が実際より過小 — 対応: loop25
- [x] **BL10** cargo vet 使用例が無条件実行と記載（BF17 取り残し） — 対応: loop25
- [x] **BL11** desktop-file-validate が .deb 成果物に入れ子で clean checkout で動かない
  — 対応: loop25
- [x] **BL12** deferred waitUntil オラクルが promise 結線を検証しない — 対応: loop25
- [x] **BL13** deferred settle オラクルが2経路の片方しか確認しない — 対応: loop25
- [x] **BL14** theme resync 純粋テストが Dark/System 反転のみ（light 側欠落） — 対応: loop25

### 優先度: 低（ループ25・confirmed）

- [x] **BL15** PWA スキップ通知がアサーション範囲と不一致 — 対応: loop25
- [x] **BL16** strip_comments が Kotlin raw string を active と誤判定 — 対応: loop25
- [x] **BL17** strip_comments がインラインコメントで needle を壊す — 対応: loop25

## 進行中（ループ26 バックログ・本来の UX 要件）

### 優先度: 高（ループ26・confirmed）

- [x] **BM01** 空き領域の右クリックメニュー（新規フォルダ／更新）が未実装 — 対応: loop26
- [x] **BM02** #select-actions の hidden が CSS で無効化され常時表示 — 対応: loop26
- [x] **BM03** タッチ専用デバイスに行詳細を表示する導線が無い — 対応: loop26
- [x] **BM04** sw.js が構文チェックされず構文エラーがゲートを通過 — 対応: loop26
- [x] **BM05** 却下: r25 で BL02 として実装済み（build-deb.sh:411 で ctrl-tarfile 照合）

### 優先度: 中（ループ26・confirmed）

- [x] **BM06** エラー状態の「親フォルダへ」ボタンが未実装 — 対応: loop26
- [x] **BM07** 複数選択を Enter/「開く」で一括オープンできない — 対応: loop26
- [x] **BM08** サイドバー場所へファイルをドロップできない — 対応: loop26
- [x] **BM09** 一覧ヘッダーの列境界ドラッグで幅変更できない — 対応: loop26
- [x] **BM10** ディレクトリ一覧をその場で名前フィルタできない — 対応: loop26
- [x] **BM11** 検索欄フォーカス中に右スワイプ戻りが発火しない — 対応: loop26
- [x] **BM12** SW 更新後の再読込が他タブへ伝播しない — 対応: loop26
- [x] **BM13** phase1-core-extraction に陳腐化した行アンカーが残存 — 対応: loop26
- [x] **BM14** pwa/README の SW 更新フローが BL05/06 ガード未反映 — 対応: loop26
- [x] **BM15** PRECACHE 列挙アセットの存在が未検証 — 対応: loop26
- [x] **BM16** Android @style 参照と themes.xml 定義の整合が未検証 — 対応: loop26
- [x] **BM17** Android ランチャー Activity のクラス解決が未検証 — 対応: loop26

### 優先度: 低（ループ26・confirmed）

- [x] **BM18** サイドバーのホーム以外へキーボードで移動できない — 対応: loop26
- [x] **BM19** check.sh --strict usage が PWA 生成物を漏らす — 対応: loop26
- [x] **BM20** phase1-core-extraction 受入条件に実在しない関数名 — 対応: loop26
- [x] **BM21** DEB .desktop Exec/TryExec とパッケージ名の整合が未検証 — 対応: loop26
- [x] **BM22** デュアルペイン UI が要件化のみ（ADR draft・承認待ち） — 対応: loop26

## 進行中（ループ27 バックログ）

### 優先度: 高（ループ27・confirmed）

- [x] **BN01** 名前列の幅ドラッグ基準が240px固定で実幅と不一致 — 対応: loop27
- [x] **BN02** 空き領域メニューの新規フォルダが Trash/Search でも旧 cwd に作成 — 対応: loop27
- [x] **BN03** BM12 の全タブ再読込が旧シェル実行中のタブに届かない — 対応: loop27
- [x] **BN04** PRECACHE 存在ゲートが sw.js 配列と結合せず snippet real 存在も未検証 — 対応: loop27
- [x] **BN05** BM03 詳細ボタンが複数選択時に先頭行を表示し最後の行を無視 — 対応: loop27

### 優先度: 中（ループ27・confirmed）

- [x] **BN06** 空き領域メニューの再読込が Search で no-op — 対応: loop27
- [x] **BN07** 列幅 GUI 変更後も設定UI/F1が「settings.json 編集」と案内 — 対応: loop27
- [x] **BN08** ボリューム空き容量が未実装（DESIGN P2 ◎） — 対応: loop27
- [x] **BN09** 検索結果のソース表示（由来ラベル）が未実装 — 対応: loop27
- [x] **BN10** BM11 右スワイプが一覧でも選択を破棄し誤通知 — 対応: loop27
- [x] **BN11** snippet precache 検証が先頭ディレクトリしか見ない — 対応: loop27
- [x] **BN12** node --check が main.js をカバーしない — 対応: loop27
- [x] **BN13** desktop Exec ゲートが .deb 未ビルド時に走らない — 対応: loop27
- [x] **BN14** Android 相対 Activity 解決が applicationId 優先で誤検知 — 対応: loop27
- [x] **BN15** Android @style 解決が修飾子リソースを無視 — 対応: loop27
- [x] **BN16** README Android/PWA ゲート説明が BM16/17 等を未反映 — 対応: loop27
- [x] **BN17** DESIGN cargo vet 条件と配布 --verify 説明の不一致 — 対応: loop27

### 優先度: 低（ループ27・confirmed）

- [x] **BN18** 列幅ドラッグ毎に settings.json 同期書き込み — 対応: loop27
- [x] **BN19** ネイティブフォルダ選択（prompt_for_paths）未配線（P1） — 対応: loop27
- [x] **BN20** pwa/README の SW 更新フローがマルチタブ経路と不一致 — 対応: loop27
- [x] **BN21** phase1-platform-ports の React/Worker 記載が as-built と矛盾 — 対応: loop27

## 進行中（ループ28 バックログ）

### 優先度: 高（ループ28・confirmed）

- [x] **BO01** 検索結果ソース表示（由来ラベル）を新規依存なしで実装 — 対応: loop28
- [x] **BO02** main.js 構文ゲートが CJS/sloppy（ブラウザは ESM/strict） — 対応: loop28
- [x] **BO03** PRECACHE 配列パースがコメント/二重引用符/`..` を扱えない — 対応: loop28
- [x] **BO04** PWA BN05 詳細ターゲットが Space/i とダブルクリックに未接続 — 対応: loop28
- [x] **BO05** 空き領域右クリック等が「未対応」と文書に残存（実装済み） — 対応: loop28

### 優先度: 中（ループ28・confirmed）

- [x] **BO06** ソート変更で focusIndex が別行を指し BN05 が壊れる — 対応: loop28
- [x] **BO07** 未入力検索ビューで F5 がプロンプトを空クエリ拒否で上書き — 対応: loop28
- [x] **BO08** 列幅保存デバウンスがウィンドウクローズで失われる — 対応: loop28
- [x] **BO09** snippet 一意性が二重引用符を数えない — 対応: loop28
- [x] **BO10** Android values* が修飾子混在で誤解决、要素テキストの参照不看 — 対応: loop28
- [x] **BO11** Ctrl+Shift+L / D&D / 名前フィルタが as-built に欠落 — 対応: loop28
- [x] **BO12** Exec 常時チェックが複数 Exec 行の先頭のみ検証 — 対応: loop28
- [x] **BO13** sortEntries 大小文字テストが自己言及的オラクル — 対応: loop28
- [x] **BO14** toEntry kind 欠落が「期待動作」として固定され改善を妨害 — 対応: loop28
- [x] **BO15** 非 UTF-8 lossy 表示が contains("x") のみ — 対応: loop28
- [x] **BO16** include_hidden 結果が件数のみで内容未検証 — 対応: loop28

### 優先度: 低（ループ28・confirmed）

- [x] **BO17** BN02 Directory ガードがキーボード NewFolder を黙って無視 — 対応: loop28
- [x] **BO18** load_error 文言が contains("設定") のみ — 対応: loop28
- [x] **BO19** 空き容量（DESIGN P2 ◎）は新規依存/unsafe 必要で見送り理由を記録 — 対応: loop28
- [x] **BO20** prompt_for_paths（P1）は XDG ポータル必須で見送り理由を記録 — 対応: loop28

## 進行中（ループ29 バックログ）

### 優先度: 高（ループ29・confirmed）

- [x] **BP01** SECONDARY_SLOT_PRIORITY の中間順序が自己言及的で未検証 — 対応: loop29
- [x] **BP02** format_selected / summarize_op の文言テストが部分一致のみ — 対応: loop29
- [x] **BP03** 自己言及的 contains（定数から期待値を生成） — 対応: loop29
- [x] **BP04** 保存 JSON 形状テストが contains 列挙のみ — 対応: loop29
- [x] **BP05** build-deb.sh の Exec 検証が先頭行のみ（check.sh と非対称） — 対応: loop29

### 優先度: 中（ループ29・confirmed）

- [x] **BP06** 新規フォルダ作成失敗後「作成中…」がステータスに残存 — 対応: loop29
- [x] **BP07** F5 再検索中に旧結果が新ルート集合の出典ラベルで描画 — 対応: loop29
- [x] **BP08** toEntry が core の modifiedMs を読まない — 対応: loop29
- [x] **BP09** clearSearch のクリア通知が本番 core 経路で即上書き — 対応: loop29
- [x] **BP10** 空状態クリアボタンで Space/i が details に横取り — 対応: loop29
- [x] **BP11** Android values* が @style 以外のリソース参照を回収しない — 対応: loop29
- [x] **BP12** ESM 構文ゲートが `script type=module` 配線を未固定 — 対応: loop29
- [x] **BP13** SW 登録 boot 呼び出し配線が未固定（includes のみ） — 対応: loop29
- [x] **BP14** README の PWA 構文チェック記述が ESM モードと不一致 — 対応: loop29

### 優先度: 低（ループ29・confirmed）

- [x] **BP15** 出典バッジ描画サイトに source-guard が無い — 対応: loop29
- [x] **BP16** boot() 配線（SW/詳細/一覧リスナ）がテスト未固定 — 対応: loop29
- [x] **BP17** decodeCorePayload エラー/JSON 切り分けに回帰テスト無し — 対応: loop29
- [x] **BP18** README の core/win32 fmt ゲート記述が過大 — 対応: loop29
- [x] **BP19** pwa/README の「core 実装前提」節が未実装前提のまま — 対応: loop29

