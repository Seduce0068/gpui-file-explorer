// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings persistence: atomic save, file locking, heartbeat, and load/migration.

use super::{
    canonical_chord_key, clamp_active_tab, dedupe_paths, dedupe_strings,
    detect_unknown_nested_keys, detect_unknown_persisted_enum, salvage_settings, sane_keymap_entry,
    sane_path, sane_query, sane_terminal_command, schema_status, warn_over_cap, ChangedOnDisk,
    DiskFingerprint, SalvageResult, SchemaStatus, Settings, SettingsSaveError, ThemeChoice,
    ThemeMode, MAX_BOOKMARKS, MAX_BOOKMARK_LABELS, MAX_HISTORY_ENTRIES, MAX_KEYMAP_OVERRIDES,
    MAX_RECENT_DIRS, MAX_RECENT_SEARCHES, MAX_SAVED_SEARCHES, MAX_SETTINGS_BYTES, MAX_TABS,
    MAX_WINDOW_SESSIONS, SCHEMA_VERSION,
};
use crate::history::retain_last_n;
use crate::strings::STATUS_SETTINGS_RESET_PREFIX;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use tracing::{error, warn};

/// Refreshes a save lock's mtime for as long as the critical section runs.
///
/// A save can take longer than the 60 s stale threshold (large sessions, slow
/// disks). Without a heartbeat another instance would see an old mtime and
/// reclaim a lock that is still in use. The channel makes shutdown immediate:
/// a fixed-interval sleep would otherwise delay every save by up to one tick.
pub(super) struct LockHeartbeat {
    stop: std::sync::mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Set when the lock no longer carries our token, so the save can abandon
    /// its critical section before committing (BF07).
    token_lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl LockHeartbeat {
    pub(super) fn start(lock: PathBuf, token: String) -> Self {
        Self::with_interval(lock, token, std::time::Duration::from_secs(5))
    }

    /// `interval` is injectable so tests can observe a refresh without waiting
    /// for the production tick.
    pub(super) fn with_interval(
        lock: PathBuf,
        token: String,
        interval: std::time::Duration,
    ) -> Self {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let token_lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lost = std::sync::Arc::clone(&token_lost);
        let thread = std::thread::spawn(move || {
            while stopped.recv_timeout(interval).is_err() {
                // Only touch a lock that still carries our unique token; after
                // a crash-reclaim and re-acquire the path belongs to someone
                // else and must be left untouched. Report the loss to the
                // saving thread so it can fence itself before the rename.
                if std::fs::read_to_string(&lock).ok().as_deref() != Some(token.as_str()) {
                    lost.store(true, std::sync::atomic::Ordering::SeqCst);
                    continue;
                }
                if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&lock) {
                    let _ = file.set_modified(std::time::SystemTime::now());
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
            token_lost,
        }
    }

    pub(super) fn token_lost(&self) -> bool {
        self.token_lost.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(super) fn stop(mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Settings {
    /// Unique backup path for a corrupt settings file (nanoseconds + PID).
    pub(super) fn backup_path_for(path: &Path) -> PathBuf {
        path.with_extension(format!(
            "json.broken-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
            std::process::id()
        ))
    }

    /// Move an unusable settings file aside and return defaults. If the rename
    /// fails, stay read-only so a later `save()` cannot overwrite the original
    /// that had to be retained.
    ///
    /// A *successful* backup must stay writable (there is no original left at
    /// `path` to protect), but the user has to be told where the old file went:
    /// without a notice the startup `save()` silently replaces it with defaults
    /// and bookmarks/history look lost (AV01). `load_error` cannot carry this
    /// message because `ui_is_read_only()` would then disable every write.
    fn back_up_unusable(path: &Path, backup: &Path) -> Self {
        if let Err(reason) = Self::preserve_original(path, backup) {
            error!(%reason, "corrupt settings backup failed");
            return Self {
                read_only: true,
                load_error: Some(reason),
                ..Self::default()
            };
        }
        let notice = format!("{STATUS_SETTINGS_RESET_PREFIX}: {}", backup.display());
        warn!(%notice, "corrupt settings backed up; starting from defaults");
        Self {
            settings_reset_notice: Some(notice),
            ..Self::default()
        }
    }

    /// Move the original file aside before a repaired copy can be written over
    /// it. Used both for wholly unusable files and for salvage that discarded
    /// concrete session elements (BF03): those entries are gone from memory,
    /// so the untouched bytes must remain recoverable under `.broken-*`.
    /// Returns a user-facing reason when the rename failed.
    fn preserve_original(path: &Path, backup: &Path) -> Result<(), String> {
        std::fs::rename(path, backup).map_err(|error| {
            format!(
                "壊れた設定の退避に失敗しました（{}: {error}）。元ファイルは保持されます",
                backup.display()
            )
        })
    }

    /// Load settings, falling back to defaults for a missing/corrupt file.
    pub fn load() -> Self {
        let path = Self::config_path();
        Self::load_from_optional_path(path.as_deref())
    }

    /// `load()` with an injectable config path so the "no config directory"
    /// branch is testable without unsetting HOME. A missing config dir is not
    /// the same as a fresh install: nothing could be read and nothing can be
    /// written, so report why instead of silently handing out defaults.
    pub(super) fn load_from_optional_path(path: Option<&Path>) -> Self {
        match path {
            Some(path) => Self::load_from(path),
            None => {
                let reason = "設定ディレクトリを特定できないため、設定を読み込めませんでした。書き込みは行いません";
                error!(%reason, "settings config directory unavailable");
                Self {
                    load_error: Some(reason.to_string()),
                    ..Self::default()
                }
            }
        }
    }

    pub fn load_from(path: &Path) -> Self {
        Self::load_from_with_backup(path, Self::backup_path_for(path))
    }

    /// `load_from` with an injectable backup path so the failure branch can be
    /// tested deterministically.
    pub(super) fn load_from_with_backup(path: &Path, backup: PathBuf) -> Self {
        // Never size-check via `metadata` here: a file can grow or shrink
        // between that check and the read, so a legal file could be backed up
        // as corrupt (or an oversized one could slip through). `read_to_string`
        // allocates the whole file before a post-hoc check, so read through
        // `take` instead: at most MAX_SETTINGS_BYTES + 1 bytes can be
        // allocated, and the byte count below is authoritative.
        let read_failed = |error: std::io::Error| -> Self {
            let reason = format!(
                "設定ファイルを読み込めませんでした（{}: {error}）。書き込みは行いません",
                path.display()
            );
            error!(%reason, "settings read failed");
            Self {
                read_only: true,
                load_error: Some(reason),
                ..Self::default()
            }
        };
        let mut bytes = Vec::new();
        let mut loaded_meta = None;
        let read = std::fs::File::open(path).and_then(|file| {
            // Capture mtime from the very handle we read, before the bytes are
            // consumed; the save-time conflict check compares it (BF04).
            loaded_meta = file.metadata().ok();
            use std::io::Read;
            file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)
        });
        if let Err(error) = read {
            // A fresh install has no settings file yet; defaults are fine.
            if error.kind() == std::io::ErrorKind::NotFound {
                return Self::default();
            }
            // EACCES, EISDIR and other read failures must not be overwritten by
            // a later save() with defaults (third cross-review F6-04).
            return read_failed(error);
        }
        // Metadata can be stale/racy, so enforce the limit on the bytes actually
        // read as well. The extra byte above only serves as an oversize sentinel
        // and is never parsed.
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            warn!(
                size = bytes.len(),
                limit = MAX_SETTINGS_BYTES,
                "oversized settings file"
            );
            return Self::back_up_unusable(path, &backup);
        }
        let loaded_fingerprint = loaded_meta
            .as_ref()
            .map(|meta| Self::disk_fingerprint(meta, &bytes));
        // Invalid UTF-8 is corruption, not a transient read error: preserve the
        // original under a backup name and start from defaults.
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                warn!(path = %path.display(), "settings file is not valid UTF-8");
                return Self::back_up_unusable(path, &backup);
            }
        };
        // Unknown enum names / nested keys are derived from this file's own
        // JSON: a shared signal would leak between concurrent loads. Parse the
        // raw Value once and reuse it for the legacy `theme_choice`
        // reconciliation and the field-level salvage below.
        let raw = serde_json::from_str::<serde_json::Value>(&text);
        let unknown_enum = raw.as_ref().is_ok_and(detect_unknown_persisted_enum);
        let unknown_key = raw.as_ref().ok().and_then(detect_unknown_nested_keys);
        let mut settings = match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => settings,
            Err(_) => {
                // A single mistyped field used to back up the whole file and
                // lose every unrelated setting (AV03). Try field-level
                // salvage before falling back to that destructive path.
                let Ok(value) = raw.as_ref() else {
                    return Self::back_up_unusable(path, &backup);
                };
                let SalvageResult {
                    kept,
                    dropped,
                    nested_dropped,
                } = salvage_settings(value);
                let mut settings =
                    match serde_json::from_value::<Settings>(serde_json::Value::Object(kept)) {
                        Ok(settings) => settings,
                        Err(_) => return Self::back_up_unusable(path, &backup),
                    };
                let mut notices = Vec::new();
                // BF03: a discarded window/tab/history/label/search is real user
                // data. Keep every valid sibling in memory, but preserve the
                // untouched original before a later save can overwrite it.
                if !nested_dropped.is_empty() {
                    match Self::preserve_original(path, &backup) {
                        Ok(()) => notices.push(format!(
                            "設定の一部セッション情報を破棄しました（{}）。元ファイルを {} に退避しました",
                            nested_dropped.join(", "),
                            backup.display()
                        )),
                        Err(reason) => {
                            // The original is still at `path`; a later save must
                            // not replace it with the thinned-out session.
                            error!(%reason, "salvaged settings backup failed");
                            settings.read_only = true;
                            settings.load_error = Some(reason);
                        }
                    }
                }
                if !dropped.is_empty() {
                    notices.push(format!(
                        "設定の一部フィールドを既定値に戻しました（{}）",
                        dropped.join(", ")
                    ));
                }
                if !notices.is_empty() {
                    let notice = notices.join(" ");
                    warn!(%notice, "salvaged mistyped settings fields");
                    settings.settings_reset_notice = Some(notice);
                }
                settings
            }
        };
        // Backward compatibility: files written before `theme_choice` existed
        // store the preference only in `theme`. Mirror that legacy key into the
        // new field when the new key is absent, so an old file that explicitly
        // chose "light" (or a newer build's "system") keeps its preference.
        // An explicit `theme_choice` key always wins over the legacy one.
        // This is done after deserialization because a field deserializer
        // cannot see its sibling fields.
        if let Ok(raw) = &raw {
            if raw.get("theme_choice").is_none() {
                if let Some(legacy) = raw.get("theme").and_then(serde_json::Value::as_str) {
                    settings.theme_choice = match legacy {
                        "light" => ThemeChoice::Light,
                        "dark" => ThemeChoice::Dark,
                        "warm_light" => ThemeChoice::WarmLight,
                        "nord" => ThemeChoice::Nord,
                        "high_contrast_light" => ThemeChoice::HighContrastLight,
                        "high_contrast_dark" => ThemeChoice::HighContrastDark,
                        "system" => ThemeChoice::System,
                        // A genuinely unknown string was detected above; keep
                        // its safe fallback choice.
                        _ => settings.theme_choice,
                    };
                }
            }
        }
        let loaded_version = settings.version;
        settings.migrate(loaded_version);
        settings.validate();
        if (unknown_enum || unknown_key.is_some()) && !settings.read_only {
            // An unknown enum was replaced by a fallback in memory, or a
            // nested key from a newer build cannot be represented here.
            // Writing would permanently destroy the original value, so reuse
            // the existing read-only mechanism: save() becomes a no-op and
            // the status bar names the cause via `load_error` (AV07/AV21).
            let detail = unknown_key.unwrap_or_else(|| "列挙値".to_string());
            let reason = format!(
                "設定にこのバージョンでは解釈できない値が含まれています（{detail}）。元の値を保持するため書き込みは行いません"
            );
            warn!(%reason, "unknown persisted value; settings are read-only");
            settings.read_only = true;
            settings.load_error = Some(reason);
        }
        // BF04: remember what we actually read so a later save can detect a
        // concurrent rewrite. When salvage moved the original to `.broken-*`
        // there is no file at `path` to compare against, so leave no baseline.
        if path.exists() {
            settings.load_fingerprint.capture(path, loaded_fingerprint);
        }
        settings
    }

    /// Convert a deserialized settings file to the current schema.
    ///
    /// `SCHEMA_VERSION` is 1 today. The F6-38 fields (`saved_searches` and
    /// `bookmark_labels`) and the later `keymap` field are additive and carry
    /// `#[serde(default)]`, so a v1 file written before they existed loads with
    /// those lists empty; no version bump or data conversion is required.
    /// When version 2 is introduced, add a real transformation step here for
    /// versions below it before the common `version` normalization below. A
    /// missing `version`
    /// field deserializes to 0 and is treated as a legacy v1 file for backward
    /// compatibility.
    /// Anything above `SCHEMA_VERSION` is refused for writing: a newer build
    /// may have added fields serde ignores, and writing it back as v1 would
    /// silently drop those settings (second cross-review H-6).
    pub(super) fn migrate(&mut self, loaded_version: u32) {
        match schema_status(loaded_version) {
            SchemaStatus::Supported => {}
            SchemaStatus::Future(future) => {
                let reason =
                    format!("設定スキーマ v{future} は未対応のため、書き込まずに読み込みました");
                warn!(%reason, "unsupported settings schema");
                self.read_only = true;
                self.load_error = Some(reason);
            }
        }
        self.version = SCHEMA_VERSION;
    }

    /// Enforce value ranges and caps on settings that came from disk: drop
    /// unusable paths, de-duplicate and bound every list, clamp `active_tab`
    /// and drop a `last_dir` that no longer exists.
    pub fn validate(&mut self) {
        // Keep the legacy resolved field consistent with the persisted
        // preference for the two modes gpui-component can represent, so a
        // file that only carries `theme_choice` still loads with a usable
        // `theme`. `System` has no `ThemeMode` variant: the UI resolves it
        // against the observed appearance via `resolve_theme` at runtime.
        match self.theme_choice {
            ThemeChoice::Light | ThemeChoice::WarmLight | ThemeChoice::HighContrastLight => {
                self.theme = ThemeMode::Light;
            }
            ThemeChoice::Dark | ThemeChoice::Nord | ThemeChoice::HighContrastDark => {
                self.theme = ThemeMode::Dark;
            }
            ThemeChoice::System => {}
        }

        // `show_thumbnails` is a plain bool: serde rejects a wrong-typed value
        // at load time and a bool has no out-of-range state, so validation
        // deliberately preserves the user's choice as-is.

        // Column preferences get the same harden-on-load treatment as the
        // other persisted lists: unknown keys make the session read-only (so a
        // newer build's column name survives), duplicates collapse and invalid
        // widths fall back to the built-in defaults.
        self.column_prefs.validate();

        if let Some(dir) = &self.last_dir {
            if !sane_path(dir) || !dir.is_dir() {
                self.last_dir = None;
            }
        }

        // De-duplicate before truncating: with MAX copies of one path followed
        // by a unique path, truncating first would discard the unique entry.
        self.recent_dirs.retain(|path| sane_path(path));
        dedupe_paths(&mut self.recent_dirs);
        warn_over_cap("recent_dirs", self.recent_dirs.len(), MAX_RECENT_DIRS);

        self.bookmarks.retain(|path| sane_path(path));
        dedupe_paths(&mut self.bookmarks);
        warn_over_cap("bookmarks", self.bookmarks.len(), MAX_BOOKMARKS);

        // Normalize persisted personalization text *before* validating it.
        // `is_valid()` (via `sane_personal_text`) checks the raw byte length, so
        // a hand-edited value padded with whitespace could exceed the cap raw
        // while being perfectly valid once trimmed. Trimming here keeps such an
        // entry instead of silently dropping it on load. `recent_searches` gets
        // the same treatment just below.
        for search in &mut self.saved_searches {
            search.name = search.name.trim().to_owned();
            search.query = search.query.trim().to_owned();
        }
        for entry in &mut self.bookmark_labels {
            entry.label = entry.label.trim().to_owned();
        }

        // Personalization lists get the same harden-on-load treatment: drop
        // unusable entries, collapse duplicates (case-insensitive name for
        // searches, exact path for labels), then enforce the cap.
        // A label belongs to a bookmark: dropping labels whose path is no
        // longer bookmarked prevents a stale label from being revived if the
        // path is bookmarked again later (mirrors `toggle_bookmark`). This runs
        // before the cap so orphan entries cannot crowd out live labels.
        self.bookmark_labels
            .retain(|entry| self.bookmarks.contains(&entry.path));
        self.bookmark_labels
            .retain(|entry| sane_path(&entry.path) && entry.is_valid());
        let mut seen_labels = HashSet::with_capacity(self.bookmark_labels.len());
        self.bookmark_labels
            .retain(|entry| seen_labels.insert(entry.path.clone()));
        warn_over_cap(
            "bookmark_labels",
            self.bookmark_labels.len(),
            MAX_BOOKMARK_LABELS,
        );

        // Keep every path as-is. The runtime allows several tabs with the same
        // cwd, each with its own back/forward history, so de-duplicating by
        // path here would silently destroy a tab on the next restart. Nor do
        // we truncate to MAX_TABS on load: the runtime cap is applied by the
        // UI, and load-time truncation would lose tab history without telling
        // the user.
        self.tabs.retain(|path| sane_path(path));
        if self.tabs.len() > MAX_TABS {
            warn!(
                count = self.tabs.len(),
                limit = MAX_TABS,
                "settings contain more tabs than the runtime cap; keeping all of them"
            );
        }
        clamp_active_tab(&mut self.active_tab, self.tabs.len());

        // Window-scoped sessions get the same hardening as the legacy fields.
        // A bogus frame is dropped (the caller falls back to a centered window)
        // instead of reaching GPUI's window creation path.
        // A ninth window session is real user data, not junk: truncating here
        // would erase it on the very first save after launch (AV02). Keep it
        // and warn, exactly as the top-level `tabs` list does.
        warn_over_cap("windows", self.windows.len(), MAX_WINDOW_SESSIONS);
        for session in &mut self.windows {
            if session.bounds.is_none_or(|bounds| !bounds.is_valid()) {
                session.bounds = None;
            }
            // Same rule as the legacy top-level tabs: repeated cwds are legal
            // (distinct histories) and no tab is dropped just for exceeding
            // MAX_TABS. Only unusable paths are filtered.
            session.tabs.retain(|tab| sane_path(&tab.cwd));
            if session.tabs.len() > MAX_TABS {
                warn!(
                    count = session.tabs.len(),
                    limit = MAX_TABS,
                    "window session contains more tabs than the runtime cap; keeping all of them"
                );
            }
            for tab in &mut session.tabs {
                tab.back.retain(|path| sane_path(path));
                tab.forward.retain(|path| sane_path(path));
                tab.forward.truncate(MAX_HISTORY_ENTRIES);
                // `back` is oldest-first: keep the recent tail, as `restore` does.
                retain_last_n(&mut tab.back, MAX_HISTORY_ENTRIES - tab.forward.len());
            }
            clamp_active_tab(&mut session.active_tab, session.tabs.len());
        }

        self.recent_searches = std::mem::take(&mut self.recent_searches)
            .into_iter()
            .map(|query| query.trim().to_string())
            .filter(|query| sane_query(query))
            .collect();
        dedupe_strings(&mut self.recent_searches);
        warn_over_cap(
            "recent_searches",
            self.recent_searches.len(),
            MAX_RECENT_SEARCHES,
        );

        self.saved_searches.retain(|search| search.is_valid());
        let mut seen_names = HashSet::with_capacity(self.saved_searches.len());
        self.saved_searches
            .retain(|search| seen_names.insert(search.name_key()));
        warn_over_cap(
            "saved_searches",
            self.saved_searches.len(),
            MAX_SAVED_SEARCHES,
        );

        // Terminal command: normalize outer whitespace, then disable the
        // action when the value is blank or unsafe to pass through argv. An
        // unusable value becomes empty rather than backing up the whole file,
        // matching how the other field-level values are hardened on load.
        // Explicit values are never normalized to "unset": a user who chose
        // exactly the platform default still expects the launcher to work
        // after a restart. Only an absent/blank key loads as unset.
        self.terminal_command = self.terminal_command.trim().to_string();
        if !sane_terminal_command(&self.terminal_command) {
            self.terminal_command.clear();
        }

        // Keymap overrides get the same harden-on-load treatment: trim both
        // sides, drop unusable/reserved entries and keep only the first
        // override per action AND per chord (compared canonically,
        // so equivalent modifier spellings — including ctrl+key vs
        // ctrl+alt+key, which dispatch treats identically (T01) — collapse).
        // Two actions bound to the same chord would make key resolution depend
        // on iteration order, so a later entry with a duplicate chord is
        // dropped. Unknown action names are kept; the application ignores them
        // when building the map. Like every other persisted list, loading does
        // not truncate to the cap (AV02/BB18): excess valid overrides are
        // kept and only logged, so a later save cannot destroy the tail.
        let mut keymap = Vec::new();
        let mut seen_actions = HashSet::new();
        let mut seen_chords = HashSet::new();
        for (action, chord) in std::mem::take(&mut self.keymap) {
            let Some((action, chord)) = sane_keymap_entry(&action, &chord) else {
                continue;
            };
            // Dedupe by canonical spelling: `parse_chord` treats modifier order
            // and case as irrelevant, so `ctrl+shift+p` and `shift+ctrl+p` are
            // the same keystroke (M02). `canonical_chord_key` also folds the
            // Alt variant of a Ctrl chord into the plain Ctrl key, matching
            // `KeyMap::binding_matches` (T01 / S06 load-time path). Reserve the
            // chord first: a duplicate chord must not reserve the action,
            // otherwise a later (valid) rebind of that action to a different
            // chord would be dropped.
            let chord_key = canonical_chord_key(&chord);
            if !seen_chords.insert(chord_key.clone()) {
                continue;
            }
            if seen_actions.insert(action.clone()) {
                keymap.push((action, chord));
            } else {
                // The chord was reserved speculatively but the action is
                // already bound, so release it for a later entry.
                seen_chords.remove(&chord_key);
            }
        }
        self.keymap = keymap;
        warn_over_cap("keymap", self.keymap.len(), MAX_KEYMAP_OVERRIDES);

        // A validated settings value always carries the current version.
        self.version = SCHEMA_VERSION;
    }

    /// Whether a save is a no-op because this session cannot persist settings:
    /// a read-only config (corrupt / future-schema file) or an ephemeral debug
    /// session. `save()` reports success in that case, so callers that show a
    /// status message must consult this to avoid claiming settings were saved
    /// (F04). In-memory edits still apply for the current session.
    pub fn write_was_skipped(&self) -> bool {
        self.read_only || self.ephemeral
    }

    /// Whether the settings UI must present itself as read-only (disable Save,
    /// show the footer). This is broader than [`Self::write_was_skipped`]: a
    /// load that failed before any path was determined (e.g. no config dir)
    /// sets `load_error` while leaving `read_only` false, so `save()` reports a
    /// real failure instead of a skip. The user still needs the read-only UI.
    /// The status-bar skip semantics of `write_was_skipped` are unchanged.
    pub fn ui_is_read_only(&self) -> bool {
        self.read_only || self.ephemeral || self.load_error.is_some()
    }

    /// Persist settings to the platform config path. Returns `false` when no
    /// config directory can be determined or a real write failed. Read-only /
    /// ephemeral sessions still count as success: nothing was expected to be
    /// saved, and `save_to()` keeps handling those cases itself. Failure is
    /// reported on stderr (journald on Linux) but never breaks the UI.
    #[allow(dead_code)] // Kept as the simple compatibility API; production uses `save_with_reason`.
    pub fn save(&self) -> bool {
        self.save_with_reason().is_ok()
    }

    /// Save and report WHY it failed, so the UI can show an accurate notice
    /// (U03). `Ok(())` also covers read-only / ephemeral sessions where no
    /// file is written by design.
    pub fn save_with_reason(&self) -> Result<(), SettingsSaveError> {
        let path = Self::config_path();
        self.save_to_optional_path_with_reason(path.as_deref())
    }

    pub(super) fn save_to_optional_path_with_reason(
        &self,
        path: Option<&Path>,
    ) -> Result<(), SettingsSaveError> {
        let result = (|| {
            let Some(path) = path else {
                if self.write_was_skipped() {
                    return Ok(());
                }
                error!("設定ディレクトリを特定できないため、設定を保存できません");
                return Err(SettingsSaveError::Io);
            };
            self.save_to(path).map_err(|error| {
                // A lost-update refusal carries a dedicated payload so the UI
                // can distinguish it from a generic I/O failure (BF04).
                if error
                    .get_ref()
                    .is_some_and(|source| source.is::<ChangedOnDisk>())
                {
                    return SettingsSaveError::ChangedOnDisk;
                }
                match error.kind() {
                    std::io::ErrorKind::InvalidData => SettingsSaveError::TooLarge,
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::AlreadyExists => {
                        SettingsSaveError::Locked
                    }
                    _ => SettingsSaveError::Io,
                }
            })
        })();
        self.last_save_error.set(result.as_ref().err().copied());
        result
    }

    /// `save()` with an injectable path so the "no config directory" branch is
    /// testable without unsetting HOME.
    #[allow(dead_code)] // Test-only compatibility shim for the injectable-path save tests.
    pub(super) fn save_to_optional_path(&self, path: Option<&Path>) -> bool {
        self.save_to_optional_path_with_reason(path).is_ok()
    }

    /// Per-acquisition identity written into the lock file. The PID makes the
    /// owner attributable; the timestamp nonce distinguishes two acquisitions
    /// by the same process so a stale reclaim can never be mistaken for ours.
    fn lock_token() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        format!("{}:{}", std::process::id(), nanos)
    }

    /// A lock is stale only when its mtime is provably older than the
    /// threshold. A live save keeps its mtime fresh through [`LockHeartbeat`],
    /// so a long critical section is no longer mistaken for a crashed owner.
    /// Unreadable metadata (e.g. a broken symlink) is never treated as stale.
    pub(super) fn lock_is_stale(lock: &Path) -> bool {
        std::fs::metadata(lock)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.elapsed().ok())
            .map(|age| age > std::time::Duration::from_secs(60))
            .unwrap_or(false)
    }

    /// Serialize concurrent saves from multiple app instances. A lock file
    /// created with O_EXCL is atomic on every supported platform; a stale lock
    /// older than 60 s is reclaimed so a crashed process cannot block saves
    /// forever. Reclamation renames the lock to a unique name instead of
    /// removing it, so only one contender can consume it; release verifies the
    /// token before deleting, so it can never remove another instance's lock.
    fn acquire_save_lock(path: &Path) -> std::io::Result<(PathBuf, String)> {
        use std::io::ErrorKind;
        let lock = path.with_extension("json.lock");
        let token = Self::lock_token();
        let reclaim_tag = format!("{}-{}", std::process::id(), token);
        for attempt in 0..50 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock)
            {
                Ok(mut file) => {
                    // Record ownership before entering the critical section.
                    // If writing fails, drop our own reservation immediately
                    // rather than leaving an empty lock that blocks all saves.
                    let written = file.write_all(token.as_bytes());
                    if let Err(error) = written.and_then(|()| file.sync_all()) {
                        drop(file);
                        let _ = std::fs::remove_file(&lock);
                        return Err(error);
                    }
                    return Ok((lock, token));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    if Self::lock_is_stale(&lock) {
                        // rename() is atomic: exactly one contender can move a
                        // given stale lock aside. This closes the
                        // metadata -> remove_file -> create_new TOCTOU where a
                        // fresh lock could be deleted between check and remove.
                        let reclaimed = lock
                            .with_extension(format!("json.lock.reclaimed-{reclaim_tag}-{attempt}"));
                        if std::fs::rename(&lock, &reclaimed).is_ok() {
                            // The stale lock is already consumed; dropping the
                            // renamed copy is only cleanup, never ownership.
                            let _ = std::fs::remove_file(&reclaimed);
                            continue;
                        }
                        // Another contender renamed it first; re-check.
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::WouldBlock,
            "settings save lock timeout",
        ))
    }

    /// Release a lock only if it still carries our token. After a stale
    /// reclaim another instance may own the path; removing it unconditionally
    /// would silently break that instance's mutual exclusion.
    pub(super) fn release_save_lock(lock: &Path, token: &str) -> std::io::Result<()> {
        use std::io::ErrorKind;
        if std::fs::read_to_string(lock).ok().as_deref() != Some(token) {
            return Err(std::io::Error::new(
                ErrorKind::PermissionDenied,
                "settings save lock no longer belongs to this save",
            ));
        }
        std::fs::remove_file(lock)
    }

    /// Hash the bytes the loader already read and pair them with the file's
    /// mtime/length. Any one of the three changing means a rewrite happened.
    fn disk_fingerprint(meta: &std::fs::Metadata, bytes: &[u8]) -> DiskFingerprint {
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        DiskFingerprint {
            len: bytes.len() as u64,
            modified_ns,
            hash,
        }
    }

    /// Re-read the settings file while holding the save lock. Returns `None`
    /// when it is missing or unreadable; a missing file differs from any
    /// non-empty baseline and is therefore treated as a conflict (BF04).
    fn current_fingerprint(path: &Path) -> Option<DiskFingerprint> {
        use std::io::Read;
        let file = std::fs::File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(Self::disk_fingerprint(&meta, &bytes))
    }

    /// Whether the lock still belongs to this save at commit time (BF07).
    /// Both the raw token and the heartbeat's loss signal are checked: a stale
    /// lock may have been reclaimed and re-acquired after our write started.
    pub(super) fn lock_ownership_intact(
        lock: &Path,
        token: &str,
        heartbeat: &LockHeartbeat,
    ) -> bool {
        std::fs::read_to_string(lock).ok().as_deref() == Some(token) && !heartbeat.token_lost()
    }

    /// Whether the last `save_with_reason()` was refused because the file had
    /// changed since this snapshot was loaded. The UI status mapper shows
    /// [`STATUS_SETTINGS_SAVE_CHANGED_ON_DISK`] from the same Cell, and the
    /// quit-time failure log reads this accessor, so the flag is live state
    /// consumed outside this module. Recovery is a restart, not an F5 reload
    /// (BH05): a refused save leaves the other instance's values on disk.
    pub fn changed_on_disk(&self) -> bool {
        self.changed_on_disk.get()
    }

    /// Drop paths serde cannot serialize from a *copy* of the settings before
    /// writing. `sane_path()` already guards the setters and `validate()` on
    /// load, but live paths can enter unchecked: `TabSession::from_tab()`
    /// copies `tab.cwd` verbatim and `main.rs` stores the current directory
    /// directly. A single non-UTF-8 path would make every later `save_to()`
    /// fail, so filter it at the last point before serialization.
    ///
    /// This mirrors only the path filtering of `validate()`: no existence
    /// checks, de-duplication, truncation, migration or `read_only` changes,
    /// and it is applied to the snapshot so in-memory state is untouched.
    /// The active-tab indices are re-clamped through the same helper as
    /// `validate()` so dropping a tab cannot persist an index that activates
    /// a different tab on restart (BE09).
    pub(super) fn sanitize_paths_for_save(settings: &mut Settings) {
        if settings
            .last_dir
            .as_deref()
            .is_some_and(|dir| !sane_path(dir))
        {
            settings.last_dir = None;
        }
        settings.recent_dirs.retain(|path| sane_path(path));
        settings.bookmarks.retain(|path| sane_path(path));
        settings
            .bookmark_labels
            .retain(|entry| sane_path(&entry.path));
        settings.tabs.retain(|path| sane_path(path));
        clamp_active_tab(&mut settings.active_tab, settings.tabs.len());
        for window in &mut settings.windows {
            window.tabs.retain(|tab| sane_path(&tab.cwd));
            for tab in &mut window.tabs {
                tab.back.retain(|path| sane_path(path));
                tab.forward.retain(|path| sane_path(path));
            }
            clamp_active_tab(&mut window.active_tab, window.tabs.len());
        }
    }

    /// Atomic write (tmp file + rename) so a crash never leaves a truncated
    /// settings file behind. The tmp file is flushed with `sync_all()` before
    /// the rename, and the parent directory is fsynced afterwards so the rename
    /// itself is durable on crash (BF16). A directory fsync failure is logged
    /// as a warning rather than failing an otherwise complete write.
    ///
    /// While holding the save lock the file is re-read: if it changed since
    /// this snapshot was loaded, the write is refused with a [`ChangedOnDisk`]
    /// signal instead of clobbering another instance's newer settings (BF04).
    /// Before the rename the lock token is checked again so a reclaimed lock
    /// cannot be overwritten by its fenced former owner (BF07).
    ///
    /// Read-only / ephemeral sessions are a successful no-op. If serialization
    /// would exceed [`MAX_SETTINGS_BYTES`], this returns an error without
    /// creating any file: a file over the cap would be backed up as corrupt on
    /// the next load, turning an oversized-but-valid session into total loss.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if self.ephemeral {
            return Ok(());
        }
        if self.read_only {
            if let Some(reason) = &self.load_error {
                warn!(%reason, "settings are read-only; not saved");
            }
            return Ok(());
        }
        self.changed_on_disk.set(false);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let (lock, token) = Self::acquire_save_lock(path)?;
        // Keep the lock fresh for the whole critical section so another
        // instance never mistakes a slow save for an abandoned lock.
        let heartbeat = LockHeartbeat::start(lock.clone(), token.clone());
        let result = (|| -> std::io::Result<()> {
            // BF04: re-read under the lock. A→B saves from the same loaded
            // snapshot would otherwise let B silently erase A's changes.
            if self
                .load_fingerprint
                .conflicts_with(path, Self::current_fingerprint(path))
            {
                self.changed_on_disk.set(true);
                warn!(path = %path.display(), "settings changed on disk since load; refusing to overwrite");
                return Err(std::io::Error::other(ChangedOnDisk));
            }
            // Stamp the current schema version on the persisted copy even if
            // the in-memory struct was built with a stale/absent version.
            let mut snapshot = self.clone();
            snapshot.version = SCHEMA_VERSION;
            // Persist the command exactly as the user chose it. Previously an
            // explicit `konsole` on Linux was rewritten to "" here, silently
            // disabling terminal launch after the next restart. An unset field
            // is already empty in memory (the missing-key serde default), so
            // nothing platform-specific is invented or carried to another OS.
            Self::sanitize_paths_for_save(&mut snapshot);
            let text = serde_json::to_string_pretty(&snapshot).map_err(std::io::Error::other)?;
            // `load_from` refuses files above this limit (and backs them up),
            // so writing one here would destroy the user's whole session on
            // the next start. Fail the save instead; never create the file and
            // let the caller surface STATUS_SETTINGS_SAVE_FAILED.
            if text.len() as u64 > MAX_SETTINGS_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "serialized settings are {} bytes, over the {MAX_SETTINGS_BYTES}-byte limit",
                        text.len()
                    ),
                ));
            }
            // O_EXCL reservation: a predictable tmp name with `create(true)`
            // follows a pre-planted symlink (CWE-59). `create_new(true)`
            // refuses an existing path, including symlinks. Nanos + PID keep
            // stale temp files from earlier runs from blocking normal saves.
            let tmp = path.with_extension(format!(
                "json.tmp-{}-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0),
                std::process::id()
            ));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            // Settings contain bookmarks / recent paths; keep them private.
            // A failed chmod is no longer silently swallowed: on filesystems
            // that refuse it the file may be world-readable, which the user
            // must be able to see in the log. A warning (rather than a hard
            // error) keeps saves working on mounts without permission support.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Err(error) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
                    warn!(path = %tmp.display(), %error, "failed to restrict settings file permissions to 0600");
                }
            }
            let written = (|| -> std::io::Result<()> {
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })();
            drop(file);
            // BF07: a stale lock may have been reclaimed while we wrote the
            // tmp file. Fence the former owner immediately before the rename:
            // the lock must still carry our unique token and the heartbeat
            // must not have noticed a foreign owner.
            let commit = written.and_then(|()| {
                if !Self::lock_ownership_intact(&lock, &token, &heartbeat) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "settings save lock was lost before commit",
                    ));
                }
                std::fs::rename(&tmp, path)
            });
            // A failed write, a lost lock AND a failed rename share the same
            // cleanup branch: a leftover tmp file would block later saves
            // because the reservation uses `create_new(true)`.
            if let Err(error) = commit {
                let _ = std::fs::remove_file(&tmp);
                return Err(error);
            }
            // BF16: fsync the parent directory so the rename itself survives a
            // crash. Failure is reported but does not invalidate the write.
            if let Some(parent) = path.parent() {
                match std::fs::File::open(parent) {
                    Ok(dir) => {
                        if let Err(error) = dir.sync_all() {
                            warn!(path = %parent.display(), %error, "failed to fsync settings directory after save");
                        }
                    }
                    Err(error) => {
                        warn!(path = %parent.display(), %error, "failed to open settings directory for fsync");
                    }
                }
            }
            // BF04: our own write becomes the baseline for later saves.
            // BL04: a failed re-read must NOT replace that baseline with `None`;
            // that would turn every later `conflicts_with` into `false` and
            // silently disable the lost-update guard. Keeping the previous
            // baseline makes writes conflict until the view is restarted.
            let new_fingerprint = std::fs::File::open(path).ok().and_then(|saved| {
                let meta = saved.metadata().ok()?;
                Some(Self::disk_fingerprint(&meta, text.as_bytes()))
            });
            self.load_fingerprint
                .capture_after_save(path, new_fingerprint);
            Ok(())
        })();
        heartbeat.stop();
        if let Err(error) = Self::release_save_lock(&lock, &token) {
            // Without this log a failed release looks like a 60-second stale
            // lock on every later save, with no clue why it was not removed.
            warn!(path = %lock.display(), %error, "failed to release settings save lock");
        }
        result
    }
}
