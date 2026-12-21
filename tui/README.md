# mbox-tui

A terminal reader for `.mbox` mail archives: Gmail Takeout, Apple Mail exports, Thunderbird folders and
mailing-list archives. It does what the [Mbox Reader](../README.md) desktop app does, inside your terminal:
instant full-text search, conversations, Gmail labels and folders, attachments, and **HTML mail laid out as rich
text** (bold, italics, lists, tables, numbered links). Press one key to open the safe HTML version in your browser.

It's a single static binary of about 5 MB. Your archive is only ever read, never modified.

![Search](../docs/screenshots/tui-search.png)

| HTML newsletter in the terminal | Keys (`?`) |
| --- | --- |
| ![HTML](../docs/screenshots/tui-html.png) | ![Help](../docs/screenshots/tui-help.png) |

## Install

Download the archive for your platform from the
[latest `tui-v*` release](https://github.com/KKrampis/mbox-reader/releases):

```sh
tar xzf mbox-tui-macos-universal.tar.gz          # or mbox-tui-linux-x86_64 / -aarch64
xattr -d com.apple.quarantine mbox-tui 2>/dev/null   # macOS only: clear the download quarantine
sudo mv mbox-tui /usr/local/bin/
```

You can also build it from source (Rust 1.80+): `cargo install --path tui`.

## Use

```sh
mbox-tui ~/Downloads/Takeout/Mail/"All mail Including Spam and Trash.mbox"
mbox-tui ~/Desktop/Work.mbox            # Apple Mail export (a folder)
mbox-tui ~/Library/Thunderbird/Profiles/xyz.default/Mail/Local\ Folders
```

The first open indexes the archive and shows its progress. The index is cached, and shared with the desktop app, so
the next open is instant. If the file changes, it is re-indexed. Use `--rebuild` to force a rebuild, and
`--no-mouse` to let your terminal select text.

On a wide terminal (110 columns or more) you get the sidebar, the list and the message side by side. On a narrow one,
`Enter` opens the message full screen and `Esc` goes back.

### Search

Type `/` and the results update with every keystroke. The syntax is the same as in the desktop app:

| Query | Meaning |
| --- | --- |
| `budget report` | all words, prefix match, accents ignored |
| `"exact phrase"` | phrase |
| `-draft` | exclude |
| `from:anna` `to:bob@x.com` `subject:invoice` `body:…` | search one field |
| `file:pdf` | attachment names |
| `has:attachment` `label:Work` | filters |
| `after:2019` `before:2021-06-30` | dates |

### Keys

| Key | Action |
| --- | --- |
| `j` `k` / arrows | move in the list, or scroll the message |
| `Enter` `l` / `Esc` `h` | open the message / back |
| `J` `K` | next / previous message while reading |
| `[` `]` | previous / next message in the conversation |
| `Space` `PgDn` | page down |
| `Tab` | sidebar → list → message |
| `b` | show or hide the folders and labels sidebar |
| `s` | newest or oldest first |
| `1` `2` `3` … | open link `[n]` in your browser right away (for numbers that could go on, like `1` when there are 12 links, type the next digit or `Enter`) |
| `L` | list the links in the message and pick one |
| `w` | read the HTML in **w3m** inside the terminal (`q` returns) |
| `a` | attachments; `Enter` opens, `s` saves to Downloads |
| `o` / `O` | open the HTML in your browser, with remote images blocked / allowed |
| `v` | raw source |
| `e` | save as `.eml` to Downloads |
| `?` | help |
| `q` | quit |

The mouse works too: scroll the list or the message, and click a message or a label.

### HTML mail and privacy

The HTML is sanitized with the same code as the desktop app and laid out for your terminal width. Colours from
the email are ignored, so text stays readable on both dark and light themes. Links are numbered (`article[3]`),
and typing a link's number opens it (`L` lists them all). Remote images are never fetched in the terminal. `o` opens a standalone copy in your browser
whose Content-Security-Policy still blocks remote images and tracking pixels. `O` allows them.

To read a message in a full terminal browser instead, press `w`. mbox-tui hands the terminal to
[w3m](https://w3m.sourceforge.net) (`brew install w3m` / `apt install w3m`) and takes it back when you press
`q` there. You can use another viewer by setting `MBOX_TUI_HTML_VIEWER`, for example
`export MBOX_TUI_HTML_VIEWER="lynx"` or `"elinks"`. The file's path is added as the last argument.

## How it's built

`mbox-tui` uses the desktop app's Rust modules directly (`#[path]` includes from `src-tauri/src`): the streaming
mbox splitter, the SQLite + FTS5 index, the search parser and the HTML sanitizer. Only the UI is new
([ratatui](https://ratatui.rs) plus [html2text](https://crates.io/crates/html2text) for the HTML layout).

```
tui/src/main.rs   CLI, indexing progress, terminal setup
tui/src/app.rs    state and keys
tui/src/ui.rs     drawing
tui/src/body.rs   HTML / plain text → styled terminal lines, links, highlights
```

GPL-3.0-or-later, provided as-is for educational and hobbyist use. See [LICENSE](../LICENSE).
