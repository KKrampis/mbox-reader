// SPDX-License-Identifier: GPL-3.0-or-later

import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "./api";
import type { MailboxInfo, Progress, Scope, Summary } from "./types";

const PAGE = 200;

export type Theme = "system" | "light" | "dark" | "tokyo-night" | "slate" | "muted-gray";

export interface Prefs {
  theme: Theme;
  textScale: number;
  loadRemote: boolean;
  sidebarOpen: boolean;
  recent: string[];
  lastOpened: string | null;
}

const DEFAULT_PREFS: Prefs = {
  theme: "system",
  textScale: 1,
  loadRemote: false,
  sidebarOpen: true,
  recent: [],
  lastOpened: null,
};

function loadPrefs(): Prefs {
  try {
    const raw = localStorage.getItem("mbox-reader:prefs");
    if (raw) return { ...DEFAULT_PREFS, ...JSON.parse(raw) };
  } catch {
    /* storage unavailable */
  }
  return { ...DEFAULT_PREFS };
}

export interface Toast {
  id: number;
  text: string;
  kind: "info" | "error";
}

class AppState {
  prefs = $state<Prefs>(loadPrefs());
  info = $state<MailboxInfo | null>(null);
  opening = $state<{ path: string; progress: Progress | null; startedAt: number } | null>(null);

  scope = $state<Scope>({ kind: "all" });
  query = $state("");
  oldestFirst = $state(false);

  items = $state<Summary[]>([]);
  total = $state(0);
  terms = $state<string[]>([]);
  loading = $state(false);
  searchError = $state<string | null>(null);
  selectedId = $state<number | null>(null);

  toasts = $state<Toast[]>([]);
  #toastId = 0;
  #listToken = 0;

  savePrefs() {
    try {
      localStorage.setItem("mbox-reader:prefs", JSON.stringify(this.prefs));
    } catch {
      /* ignore */
    }
  }

  toast(text: string, kind: Toast["kind"] = "info") {
    const id = ++this.#toastId;
    this.toasts.push({ id, text, kind });
    setTimeout(() => (this.toasts = this.toasts.filter((t) => t.id !== id)), kind === "error" ? 7000 : 3500);
  }

  get selected(): Summary | undefined {
    return this.items.find((i) => i.id === this.selectedId);
  }

  get hasMore(): boolean {
    return this.items.length < this.total;
  }

  async open(path: string, rebuild = false) {
    if (this.opening) await api.cancelIndexing().catch(() => {});
    this.opening = { path, progress: null, startedAt: Date.now() };
    const unlisten = await listen<Progress>("index-progress", (e) => {
      if (this.opening?.path === path) this.opening.progress = e.payload;
    });
    try {
      const info = await api.openSource(path, rebuild);
      if (this.opening?.path !== path) return;
      this.info = info;
      this.prefs.recent = [path, ...this.prefs.recent.filter((p) => p !== path)].slice(0, 12);
      this.prefs.lastOpened = path;
      this.savePrefs();
      this.scope = { kind: "all" };
      this.query = "";
      this.selectedId = null;
      await this.reload();
      if (rebuild) this.toast("Index rebuilt");
    } catch (e) {
      const msg = errorText(e);
      if (!/cancelled/i.test(msg)) this.toast(msg, "error");
    } finally {
      unlisten();
      if (this.opening?.path === path) this.opening = null;
    }
  }

  async cancelOpen() {
    await api.cancelIndexing().catch(() => {});
    this.opening = null;
  }

  async close() {
    await api.closeSource();
    this.info = null;
    this.items = [];
    this.total = 0;
    this.selectedId = null;
    this.prefs.lastOpened = null;
    this.savePrefs();
  }

  forgetRecent(path: string) {
    this.prefs.recent = this.prefs.recent.filter((p) => p !== path);
    if (this.prefs.lastOpened === path) this.prefs.lastOpened = null;
    this.savePrefs();
  }

  setScope(scope: Scope) {
    this.scope = scope;
    this.selectedId = null;
    void this.reload();
  }

  #request(offset: number) {
    const s = this.scope;
    return {
      query: this.query,
      label: s.kind === "label" ? s.id : null,
      file: s.kind === "file" ? s.id : null,
      attachments: s.kind === "attachments",
      oldestFirst: this.oldestFirst,
      offset,
      limit: PAGE,
    };
  }

  /** Re-run the list query from the top. Keeps the selection if it is still in the results. */
  async reload() {
    if (!this.info) return;
    const token = ++this.#listToken;
    this.loading = true;
    try {
      const res = await api.list(this.#request(0));
      if (token !== this.#listToken) return;
      this.items = res.items;
      this.total = res.total;
      this.terms = res.terms;
      this.searchError = null;
      if (this.selectedId !== null && !res.items.some((i) => i.id === this.selectedId)) this.selectedId = null;
    } catch (e) {
      if (token !== this.#listToken) return;
      this.searchError = errorText(e);
      this.items = [];
      this.total = 0;
    } finally {
      if (token === this.#listToken) this.loading = false;
    }
  }

  async loadMore() {
    if (!this.info || this.loading || !this.hasMore) return;
    const token = this.#listToken;
    this.loading = true;
    try {
      const res = await api.list(this.#request(this.items.length));
      if (token !== this.#listToken) return;
      const seen = new Set(this.items.map((i) => i.id));
      this.items.push(...res.items.filter((i) => !seen.has(i.id)));
      this.total = res.total;
    } catch (e) {
      this.toast(errorText(e), "error");
    } finally {
      if (token === this.#listToken) this.loading = false;
    }
  }

  /** Move the selection by `delta` rows (keyboard navigation). */
  async move(delta: number) {
    if (this.items.length === 0) return;
    let i = this.items.findIndex((x) => x.id === this.selectedId);
    i = i < 0 ? 0 : Math.min(Math.max(i + delta, 0), this.items.length - 1);
    this.selectedId = this.items[i].id;
    if (i > this.items.length - 20) await this.loadMore();
  }

  applyTheme() {
    const root = document.documentElement;
    if (this.prefs.theme === "system") root.removeAttribute("data-theme");
    else root.setAttribute("data-theme", this.prefs.theme);
    root.style.setProperty("--text-scale", String(this.prefs.textScale));
  }
}

export const app = new AppState();
