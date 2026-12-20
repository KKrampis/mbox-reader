# Mbox Reader

A fast, lightweight desktop reader for `.mbox` mail archives: Gmail Takeout, Apple Mail exports, Thunderbird
folders, mailing-list archives. It renders HTML mail safely, keeps conversations together, and searches every
message instantly.

Built with [Tauri 2](https://tauri.app) (Rust core and the system's own web view, so no bundled Chromium) and
Svelte 5. The app is a few MB to download, and the mbox file is **only ever read, never modified**.

Released under the GPLv3, for educational and hobbyist use, as-is. See [License and disclaimer](#license-and-disclaimer).

| Conversation view with search | HTML mail, with remote images blocked |
| --- | --- |
| ![Thread](docs/screenshots/thread.png) | ![HTML](docs/screenshots/html.png) |

## Terminal version

Prefer the terminal? **[mbox-tui](tui/README.md)** has the same search, threads, labels and attachments, and lays out
HTML mail as rich text, all in a single static binary for macOS and Linux. It shares the desktop app's search index.
Download it from the [releases](https://github.com/KKrampis/mbox-reader/releases).

![mbox-tui](docs/screenshots/tui-search.png)

## Features

- **Opens big archives quickly.** The mbox file is streamed and parsed on every CPU core into a SQLite index
  with a full-text (FTS5) index. That happens once: the index is cached, so the next open is instant. If the file
  changes, it is re-indexed automatically. Message bodies are not copied into the index. A message is read
  straight from the mbox with one seek when you open it.
- **Instant full-text search** over subjects, senders, recipients, bodies (HTML mail included) and attachment
  names. It matches prefixes and folds accents (`cafe` finds *café*). Supported syntax:

  | Query | Meaning |
  | --- | --- |
  | `budget report` | all words, prefix match |
  | `"exact phrase"` | phrase |
  | `-draft` | exclude |
  | `from:anna` `to:bob@x.com` `subject:invoice` `body:…` | search a single field |
  | `file:pdf` | attachment file names |
  | `has:attachment` | only messages with attachments |
  | `label:Work` | Gmail label or folder |
  | `after:2019` `before:2021-06-30` | date range (`YYYY`, `YYYY-MM` or `YYYY-MM-DD`) |

- **Safe, rich HTML rendering.** HTML is sanitized in Rust (scripts, forms, frames and event handlers are removed)
  and shown in a sandboxed frame that cannot run code. Inline `cid:` images are embedded. **Remote images and
  tracking pixels are blocked by default** by a Content-Security-Policy. Load them per message, or turn them on
  for everything in Settings. Links open in your browser.
- **Conversations.** Messages are grouped using Gmail's thread id when it's present, and the
  `References`/`In-Reply-To` headers otherwise. Open one message to see the whole thread.
- **Gmail labels and folders.** Gmail labels (`X-Gmail-Labels`) appear in the sidebar with counts. Opening a
  folder indexes every mailbox in it (Thunderbird `Mail` folders with `.sbd` subfolders, several `.mbox` files),
  and each one becomes a folder in the sidebar.
- **Attachments.** Open them with the default app, or save them anywhere. You can save any message as `.eml`
  and view its raw source.
- **Comfortable to use.** Keyboard navigation, six themes (light, Lagoon dark, Tokyo Night, Slate, Muted gray,
  or match the system), adjustable text size, a collapsible sidebar, drag & drop, a recent-mailboxes list, and
  `.mbox` file association (double-click in Finder).

## Getting your mail as mbox

| Source | How |
| --- | --- |
| **Gmail** | [takeout.google.com](https://takeout.google.com) → *Mail* → you get one large `All mail Including Spam and Trash.mbox`. Labels are kept. |
| **Apple Mail** | Select a mailbox → *Mailbox → Export Mailbox…* → open the exported `Name.mbox` folder with **Folder**. |
| **Thunderbird** | Open the profile's `Mail/Local Folders` (or an account folder) with **Folder**, or export with *ImportExportTools NG*. |
| **Mailing lists** | Pipermail/Mailman archives (`.txt` monthly files) are mbox too. |

## Keyboard

| Key | Action |
| --- | --- |
| `↑` `↓` or `j` `k` | previous / next message |
| `/` or `⌘F` | search |
| `Esc` | clear the search |
| `⌘O` / `⇧⌘O` | open a file / a folder |
| `⌘+` `⌘−` `⌘0` | text size |
| `⌘\` | show or hide the sidebar |

## Install

Download the latest build from the repository's
[Actions](https://github.com/KKrampis/mbox-reader/actions) (artifact `mbox-reader-macos-latest` for macOS, a
universal build for Apple Silicon and Intel, or `mbox-reader-ubuntu-22.04` for Linux .deb/.rpm/AppImage). Tagged
versions (`v*`) are also attached to a draft release.

**macOS:** the app is not signed with an Apple Developer certificate, so after copying it to Applications, clear
the quarantine flag once:

```sh
xattr -cr "/Applications/Mbox Reader.app"
```

The cached indexes live in `~/Library/Caches/io.github.kkrampis.mboxreader/indexes` (Linux:
`~/.cache/io.github.kkrampis.mboxreader/indexes`). You can delete them at any time; they are rebuilt on demand.

## Develop

Requirements: Node 20+, Rust (stable), and on Linux the [Tauri system packages](https://v2.tauri.app/start/prerequisites/).

```sh
npm install
npm run app:dev        # run with hot reload
npm run check && npm test && cargo test --manifest-path src-tauri/Cargo.toml
npm run app:build      # build installers for this OS
```

Layout:

```
src-tauri/src/
  mbox.rs     streaming mbox splitter (mboxo/mboxrd, CRLF, Gmail Takeout From_ lines)
  index.rs    discovery of mailboxes, parallel parsing, SQLite + FTS5 index, list/thread queries
  query.rs    search syntax → FTS5 expression + filters
  render.rs   message view: HTML sanitizing (ammonia), cid: images, attachments
  lib.rs      Tauri commands
src/
  App.svelte, components/   three-pane UI
  lib/frame.ts              sandboxed srcdoc with its own CSP
  lib/format.ts             dates, highlighting, plain-text → linked HTML
```

## License and disclaimer

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later
version. The full text is in [LICENSE](LICENSE).

Mbox Reader is an independent hobby project, provided **for educational and hobbyist purposes only**.

- **No warranty.** The software is provided "as is", without warranty of any kind, express or implied, including
  but not limited to the warranties of merchantability, fitness for a particular purpose and non-infringement. In
  no event shall the authors be liable for any claim, damages or other liability arising from, out of or in
  connection with the software or its use, including lost or corrupted data. See sections 15 and 16 of the
  [GNU GPL](LICENSE).
- **Your mail stays local.** The app makes no network requests of its own. The only exception is remote images in
  HTML mail, and only when you choose to load them. Keep your own backups of your archives.
