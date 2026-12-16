// SPDX-License-Identifier: AGPL-3.0-or-later
//! Preview safety source-guard tests.

use crate::strings::PREVIEW_IMAGE_FALLBACK_LABEL;

#[test]
fn thumbnail_guard_uses_the_cached_entry_is_file_flag() {
    let thumbnails_source = include_str!("../thumbnails.rs");
    assert!(
        thumbnails_source.contains(
            "preview::is_thumbnailable(&entry.name_text, entry.is_symlink, entry.is_file)"
        ),
        "thumbnail_eligible must pass the cached is_file flag, not a fresh stat"
    );
    let main_source = include_str!("../main.rs");
    assert!(
        !thumbnails_source.contains("entry.is_file())")
            && !main_source.contains("entry.is_file())"),
        "#45: thumbnail_eligible must not stat per row via a method call"
    );
    let model_source = include_str!("../../../core/src/model/mod.rs");
    assert!(
        model_source.contains("pub is_file: bool"),
        "Entry must cache the regular-file flag at construction"
    );
    assert!(
        model_source.contains("meta.is_file()"),
        "the cached is_file flag must be derived from construction-time metadata"
    );
    let preview_source = include_str!("../preview/mod.rs");
    assert!(
        preview_source.contains("!entry_is_symlink && entry_is_file"),
        "the pure thumbnail decision must require a regular file"
    );
}

#[test]
fn preview_image_has_an_async_decode_fallback() {
    let dialogs_source = include_str!("../dialogs.rs");
    let dialog = dialogs_source
        .split("fn preview_dialog(")
        .nth(1)
        .expect("dialogs.rs must define preview_dialog")
        .split("fn ")
        .next()
        .expect("preview_dialog must terminate");
    assert!(
        dialog.contains(".with_fallback("),
        "the preview image element must render a fallback on decode failure"
    );
    assert!(
        dialog.contains("preview-image-fallback"),
        "the fallback must be identifiable in the rendered tree"
    );
    assert!(
        dialog.contains("PREVIEW_IMAGE_FALLBACK_LABEL"),
        "the fallback must use the shared wording"
    );
    assert!(
        !PREVIEW_IMAGE_FALLBACK_LABEL.is_empty(),
        "fallback wording must not be empty"
    );
}

#[test]
fn preview_image_assets_are_released_on_every_replacement_path() {
    let main_source = include_str!("../main.rs");
    let modal_accessors_source = include_str!("../modal_accessors.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
    let modals_source = include_str!("../modals.rs");
    let definition_and_calls = main_source.matches("release_preview_image_asset(").count()
        + modal_accessors_source
            .matches("release_preview_image_asset(")
            .count()
        + modals_source
            .matches("release_preview_image_asset(")
            .count();
    assert!(
        definition_and_calls >= 2,
        "release helper must be defined and called by set_active_modal"
    );
    let set_modal = modal_accessors_source
        .split("fn set_active_modal(")
        .nth(1)
        .expect("modal_accessors.rs must define set_active_modal")
        .split("\n    pub(super) fn ")
        .next()
        .expect("set_active_modal must terminate");
    assert!(
        set_modal.contains("ActiveModal::Preview")
            && set_modal.contains("release_preview_image_asset("),
        "set_active_modal must release preview image assets when replacing or closing a preview"
    );
    let open_preview = dialog_controllers_source
        .split("fn open_preview(")
        .nth(1)
        .expect("dialog_controllers.rs must define open_preview")
        .split("\n    pub(super) fn ")
        .next()
        .expect("open_preview must terminate");
    assert!(
        open_preview.contains("self.set_active_modal("),
        "open_preview must route through set_active_modal to release the previous preview"
    );
    let close_preview = dialog_controllers_source
        .split("fn close_preview(")
        .nth(1)
        .expect("dialog_controllers.rs must define close_preview")
        .split("\n    pub(super) fn ")
        .next()
        .expect("close_preview must terminate");
    assert!(
        close_preview.contains("self.close_modal_if(ModalKind::Preview, cx)"),
        "close_preview must route through close_modal_if/set_active_modal to release assets"
    );
    assert!(
        dialog_controllers_source.contains("preview.image_asset = new_asset;"),
        "a new image must replace the previously held Arc<Image>"
    );
    assert!(
        main_source.matches("remove_asset(cx)").count()
            + dialog_controllers_source
                .matches("remove_asset(cx)")
                .count()
            >= 2,
        "GPUI assets must be removed on replacement and on close"
    );
    assert!(
        modals_source.contains("image_asset: Option<Arc<gpui_kit::Image>>"),
        "PreviewState must hold the decoded image asset"
    );
}
