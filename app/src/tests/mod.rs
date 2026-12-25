// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-guard and integration tests previously inline in `main.rs`.

mod search_watch;
mod settings_theme;
mod tests_snapshots;
mod ui_keymap;
mod ui_snapshot;
mod undo_trash;

// Z14: the successful read must actually clear the held RESCAN_FAILED
// notice (F6-36 "until the next successful read"), not merely let a later
// status overwrite it by accident.
/// Slice of `include_str!("../main.rs")` spanning an item marker up to the
/// next item marker; keeps source assertions away from the test text.
///
/// Both markers must be present and distinct. The end marker is searched
/// *after* the whole start marker, so a marker that is a substring of
/// `start` cannot produce an empty region. A missing end marker is a bug in
/// the guard itself (the old `unwrap_or(source.len())` silently returned
/// the rest of the file and could let an assertion pass for the wrong
/// code), so it panics instead of being tolerated.
///
/// Global uniqueness of the marker strings is intentionally not asserted:
/// this test module embeds every marker as a string literal inside
/// `include_str!("../main.rs")`, and several items also exist in more than one
/// impl block. The first in-code occurrence is the intended one.
pub(super) fn source_region<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    assert!(!start.is_empty(), "empty start source marker");
    assert!(!end.is_empty(), "empty end source marker");
    assert_ne!(start, end, "start and end source markers must differ");
    let from = source
        .find(start)
        .unwrap_or_else(|| panic!("missing source marker: {start}"));
    let after_start = from + start.len();
    let to = source[after_start..]
        .find(end)
        .map(|offset| after_start + offset)
        .unwrap_or_else(|| panic!("missing end source marker: {end} after {start}"));
    &source[from..to]
}

/// Verify a source marker is unique before it is passed to `source_region`.
/// A generic marker such as `if self.view == ViewSource::Search {` occurs in
/// several handlers; `source_region` takes the first hit, so a guard meant
/// for one route can silently inspect thousands of unrelated lines.
pub(super) fn unique_source_marker(source: &str, marker: &str) {
    assert_eq!(
        source.matches(marker).count(),
        1,
        "source marker must be unique: {marker:?}"
    );
}

/// BA11: one authoritative production/test split. Everything from the
/// last `#[cfg(test)]` onward is test code, including the small helper
/// modules that precede `mod tests`. A silent fallback to the whole
/// source would let those literals inflate `.matches()` counts.
pub(super) fn production_text(source: &str) -> &str {
    const SEPARATOR: &str = "#[cfg(test)]\nmod tests;";
    let mut parts = source.split(SEPARATOR);
    let production = parts
        .next()
        .unwrap_or_else(|| panic!("missing production portion"));
    assert!(parts.next().is_some(), "missing production/test separator");
    assert!(
        parts.next().is_none(),
        "expected exactly one production/test separator"
    );
    production
}

/// BE19: ガード oracle のマーカーが production_text 上で一意でなければ、
/// `source_region` は最初の一致を掴んで無関係な領域を検証してしまう。
/// `unique_source_marker` を従来の 1 箇所だけではなくガード経路へ段階導入
/// するための wrapper。全ガードはこれを通ること。
pub(super) fn guard_region<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    let production = production_text(source);
    unique_source_marker(production, start);
    unique_source_marker(production, end);
    source_region(source, start, end)
}

/// BL03: `guard_region` delegates to `source_region`, whose slice still
/// contains comments. A commented-out statement can therefore satisfy a
/// naive `contains` oracle while the real production code does not do the
/// thing the comment claims. Strip `//` line comments and `/* … */` block
/// comments before asserting, while leaving string / char literals intact.
#[derive(Clone, Copy, PartialEq)]
enum SliceState {
    Code,
    LineComment,
    BlockComment,
    StringLiteral,
    CharLiteral,
}

pub(super) fn without_comments(region: &str) -> String {
    let mut out = String::with_capacity(region.len());
    let mut chars = region.chars().peekable();
    let mut state = SliceState::Code;
    while let Some(c) = chars.next() {
        match state {
            SliceState::Code => match c {
                '/' if chars.peek() == Some(&'/') => {
                    chars.next();
                    state = SliceState::LineComment;
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    state = SliceState::BlockComment;
                }
                '"' => {
                    out.push(c);
                    state = SliceState::StringLiteral;
                }
                '\'' => {
                    out.push(c);
                    state = SliceState::CharLiteral;
                }
                _ => out.push(c),
            },
            SliceState::LineComment => {
                if c == '\n' {
                    out.push(c);
                    state = SliceState::Code;
                }
            }
            SliceState::BlockComment => {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    state = SliceState::Code;
                } else if c == '\n' {
                    out.push(c);
                }
            }
            SliceState::StringLiteral | SliceState::CharLiteral => {
                out.push(c);
                match c {
                    '\\' => {
                        if let Some(escaped) = chars.next() {
                            out.push(escaped);
                        }
                    }
                    '"' if state == SliceState::StringLiteral => state = SliceState::Code,
                    '\'' if state == SliceState::CharLiteral => state = SliceState::Code,
                    _ => {}
                }
            }
        }
    }
    out
}

#[test]
fn without_comments_removes_line_and_block_comments_only() {
    let input = concat!(
        "let live = 1; // carry_over = dead();\n",
        "/* carry_over = dead(); */\n",
        "let carry_over = alive();\n",
        "let literal = \"// not a comment\";\n"
    );
    let stripped = without_comments(input);
    assert!(
        !stripped.contains("dead();"),
        "both comment styles must be removed: {stripped}"
    );
    assert_eq!(
        stripped.matches("carry_over = alive();").count(),
        1,
        "real production code must survive: {stripped}"
    );
    assert!(
        stripped.contains("\"// not a comment\""),
        "comment markers inside literals must not be stripped: {stripped}"
    );
}

#[test]
fn weak_oracle_guard_markers_are_unique_in_production_text() {
    // BE19: ガード oracle が使うマーカーの一意性を一覧で固定する。
    // production_text はテスト内の同名リテラルを除外するため、ここでの
    // count()==1 は「本番コードにだけ存在する」ことを意味する。
    let actions_source = include_str!("../actions_controller.rs");
    const MARKERS: &[&str] = &[
        "    pub(super) fn run_transfer(\n",
        "    /// Copy files/directories dropped from the OS into the current directory.",
        "    pub(super) fn drop_internal_into(\n",
        "    /// Copy OS-dropped paths into `destination`",
        "    pub(super) fn drop_external_into(\n",
    ];
    for marker in MARKERS {
        unique_source_marker(actions_source, marker);
    }
}

#[test]
fn source_region_rejects_a_missing_end_marker() {
    let source = "    fn first() {\n    }\n    fn second() {\n    }\n";
    assert_eq!(
        source_region(source, "    fn first() {", "    fn second() {"),
        "    fn first() {\n    }\n"
    );
    // 終端マーカーが無ければ、ファイル末尾まで黙って返すのではなく panic する。
    let result = std::panic::catch_unwind(|| {
        source_region(source, "    fn first() {", "    fn missing() {")
    });
    assert!(
        result.is_err(),
        "a missing end marker must not be tolerated"
    );
}

#[test]
fn source_region_rejects_identical_markers() {
    let result = std::panic::catch_unwind(|| source_region("abc", "a", "a"));
    assert!(result.is_err(), "start and end must be distinct markers");
}

#[test]
fn production_text_excludes_small_test_blocks_from_counts() {
    // BB12: small #[cfg(test)] helper modules precede `mod tests`. They
    // remain in the production slice today, so pin the fact that they do
    // not contain the literals the source-guard counts depend on.
    let separator = concat!("#[cfg(test)]", "\n", "mod tests;");
    let source = include_str!("../main.rs");
    let production = production_text(source);
    assert!(!production.contains(separator));
    let before_main_tests = production;
    assert_eq!(
        before_main_tests
            .matches(concat!("self", ".rollback_settings("))
            .count()
            + include_str!("../dialog_controllers.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("../actions_controller.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("../tabs_nav.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("../settings_controller.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count(),
        // BM09 adds one legitimate rollback call in `flush_column_widths`;
        // 2 calls moved to `dialog_controllers.rs`, 3 to `actions_controller.rs`,
        // 2 to `tabs_nav.rs`, and 1 to `settings_controller.rs` (#46).
        8,
        "small test blocks must not add rollback literals"
    );
    let missing = std::panic::catch_unwind(|| production_text("fn production() {}"));
    assert!(
        missing.is_err(),
        "a missing separator must not be tolerated"
    );
}

/// Byte index just past the brace closing the block opened at `open`.
pub(super) fn braced_block_end(source: &str, open: usize) -> usize {
    assert_eq!(source.as_bytes()[open], b'{');
    let mut depth = 0usize;
    for (offset, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1).expect("unbalanced braces");
                if depth == 0 {
                    return open + offset + 1;
                }
            }
            _ => {}
        }
    }
    panic!("unterminated braced block");
}

use std::path::PathBuf;

pub(crate) fn f618_temp_dir(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-f6-18-{tag}-{}-{stamp}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
