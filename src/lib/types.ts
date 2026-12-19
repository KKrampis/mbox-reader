// SPDX-License-Identifier: GPL-3.0-or-later

export interface Folder {
  id: number;
  name: string;
  count: number;
}

export interface MailboxInfo {
  path: string;
  name: string;
  total: number;
  withAttachments: number;
  firstDate: number;
  lastDate: number;
  files: Folder[];
  labels: Folder[];
}

export interface Summary {
  id: number;
  date: number;
  fromName: string;
  fromAddr: string;
  toText: string;
  subject: string;
  snippet: string;
  attachments: number;
  threadSize: number;
}

export interface ListRequest {
  query: string;
  label?: number | null;
  file?: number | null;
  attachments?: boolean;
  oldestFirst?: boolean;
  offset: number;
  limit: number;
}

export interface ListResult {
  total: number;
  items: Summary[];
  terms: string[];
}

export interface Person {
  name: string | null;
  address: string | null;
}

export interface AttachmentInfo {
  index: number;
  name: string;
  mime: string;
  size: number;
}

export interface MessageView {
  id: number;
  subject: string;
  from: Person[];
  to: Person[];
  cc: Person[];
  bcc: Person[];
  replyTo: Person[];
  date: number;
  messageId: string;
  html: string | null;
  text: string | null;
  hasRemote: boolean;
  attachments: AttachmentInfo[];
  labels: string[];
}

export interface Progress {
  fileName: string;
  fileIndex: number;
  fileCount: number;
  bytesDone: number;
  bytesTotal: number;
  messages: number;
}

/** Which subset of the mailbox the list shows. */
export type Scope =
  | { kind: "all" }
  | { kind: "attachments" }
  | { kind: "file"; id: number; name: string }
  | { kind: "label"; id: number; name: string };
