// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    // Declaring the commands generates an `allow-<command>` permission for each,
    // granted to the main window in capabilities/main.json.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "open_source",
        "cancel_indexing",
        "close_source",
        "mailbox_info",
        "list_messages",
        "get_thread",
        "get_message",
        "get_source",
        "save_attachment",
        "open_attachment",
        "save_message",
        "attachment_file_name",
        "open_url",
        "reveal_path",
        "take_pending_open",
    ])))
    .expect("failed to run tauri-build");
}
