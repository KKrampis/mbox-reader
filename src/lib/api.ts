// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from "@tauri-apps/api/core";
import type { ListRequest, ListResult, MailboxInfo, MessageView, Summary } from "./types";

export const api = {
  openSource: (path: string, rebuild = false) => invoke<MailboxInfo>("open_source", { path, rebuild }),
  cancelIndexing: () => invoke<void>("cancel_indexing"),
  closeSource: () => invoke<void>("close_source"),
  mailboxInfo: () => invoke<MailboxInfo>("mailbox_info"),
  list: (req: ListRequest) => invoke<ListResult>("list_messages", { req }),
  thread: (id: number) => invoke<Summary[]>("get_thread", { id }),
  message: (id: number) => invoke<MessageView>("get_message", { id }),
  source: (id: number) => invoke<string>("get_source", { id }),
  saveAttachment: (id: number, index: number, path: string) => invoke<void>("save_attachment", { id, index, path }),
  openAttachment: (id: number, index: number) => invoke<void>("open_attachment", { id, index }),
  attachmentFileName: (id: number, index: number) => invoke<string>("attachment_file_name", { id, index }),
  saveMessage: (id: number, path: string) => invoke<void>("save_message", { id, path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  reveal: (path: string) => invoke<void>("reveal_path", { path }),
  takePendingOpen: () => invoke<string[]>("take_pending_open"),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
