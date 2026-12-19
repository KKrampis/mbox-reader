<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import Icon from "./components/Icon.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import MessageList from "./components/MessageList.svelte";
  import Reader from "./components/Reader.svelte";
  import { app } from "./lib/state.svelte";
  import { api } from "./lib/api";
  import { count, fileSize } from "./lib/format";

  let searchEl: HTMLInputElement | undefined = $state();
  let dragging = $state(false);
  let now = $state(Date.now());

  const progress = $derived(app.opening?.progress ?? null);
  const pct = $derived(progress && progress.bytesTotal > 0 ? Math.min(100, (progress.bytesDone / progress.bytesTotal) * 100) : 0);
  const rate = $derived.by(() => {
    if (!progress || !app.opening) return "";
    const secs = (now - app.opening.startedAt) / 1000;
    return secs > 1 ? `${fileSize(progress.bytesDone / secs)}/s` : "";
  });

  async function openFile() {
    const path = await openDialog({
      title: "Open mailbox",
      multiple: false,
      directory: false,
      filters: [
        { name: "Mailbox", extensions: ["mbox", "mbx", "mbs", "eml", "txt"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof path === "string") await app.open(path);
  }

  async function openFolder() {
    const path = await openDialog({ title: "Open a folder of mailboxes (or an Apple Mail .mbox)", multiple: false, directory: true });
    if (typeof path === "string") await app.open(path);
  }

  async function openPending() {
    const paths = await api.takePendingOpen();
    if (paths.length) await app.open(paths[paths.length - 1]);
  }

  function baseName(p: string): string {
    return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  }

  function onKey(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    const target = e.target as HTMLElement | null;
    const typing = !!target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT");

    if (mod && e.key.toLowerCase() === "o") {
      e.preventDefault();
      void (e.shiftKey ? openFolder() : openFile());
      return;
    }
    if (mod && (e.key === "=" || e.key === "+" || e.key === "-" || e.key === "0")) {
      e.preventDefault();
      const s = e.key === "0" ? 1 : app.prefs.textScale + (e.key === "-" ? -0.1 : 0.1);
      app.prefs.textScale = Math.round(Math.min(1.6, Math.max(0.8, s)) * 100) / 100;
      app.applyTheme();
      app.savePrefs();
      return;
    }
    if (mod && e.key === "\\") {
      e.preventDefault();
      app.prefs.sidebarOpen = !app.prefs.sidebarOpen;
      app.savePrefs();
      return;
    }
    if (!app.info) return;
    if ((mod && e.key.toLowerCase() === "f") || (!typing && e.key === "/")) {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
      return;
    }
    if (typing || mod) return;
    if (e.key === "ArrowDown" || e.key === "j") {
      e.preventDefault();
      void app.move(1);
    } else if (e.key === "ArrowUp" || e.key === "k") {
      e.preventDefault();
      void app.move(-1);
    } else if (e.key === "Escape" && app.query) {
      app.query = "";
      void app.reload();
    }
  }

  onMount(() => {
    app.applyTheme();
    const tick = setInterval(() => (now = Date.now()), 500);
    const unlisteners: Promise<() => void>[] = [
      listen("open-paths", () => void openPending()),
      getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") dragging = true;
        else if (p.type === "leave") dragging = false;
        else if (p.type === "drop") {
          dragging = false;
          if (p.paths.length) void app.open(p.paths[0]);
        }
      }),
    ];
    // A file double-clicked in Finder wins over re-opening the last mailbox.
    void api.takePendingOpen().then((paths) => {
      if (paths.length) void app.open(paths[paths.length - 1]);
      else if (app.prefs.lastOpened) void app.open(app.prefs.lastOpened);
    });
    return () => {
      clearInterval(tick);
      unlisteners.forEach((u) => u.then((f) => f()));
    };
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="shell" class:no-sidebar={!app.prefs.sidebarOpen} class:empty-state={!app.info}>
  {#if app.prefs.sidebarOpen}
    <Sidebar onOpenFile={openFile} onOpenFolder={openFolder} />
  {:else}
    <div class="rail">
      <button class="icon-btn" title="Show sidebar (⌘\)" onclick={() => { app.prefs.sidebarOpen = true; app.savePrefs(); }}>
        <Icon name="sidebar" />
      </button>
      <button class="icon-btn" title="Open file (⌘O)" onclick={openFile}><Icon name="file" /></button>
      <button class="icon-btn" title="Open folder (⇧⌘O)" onclick={openFolder}><Icon name="folder-open" /></button>
    </div>
  {/if}

  {#if app.info}
    <MessageList bind:searchEl />
    <Reader />
  {:else}
    <main class="welcome">
      <div class="drop">
        <div class="big brand-tile"><Icon name="mail" size={34} stroke={1.7} /></div>
        <h1>Open a mail archive</h1>
        <p class="muted">Drop an <b>.mbox</b> file or a folder of mailboxes here, or choose one.</p>
        <div class="row center">
          <button class="btn primary" onclick={openFile}><Icon name="file" size={15} /> Open .mbox file</button>
          <button class="btn" onclick={openFolder}><Icon name="folder-open" size={15} /> Open folder</button>
        </div>
        {#if app.prefs.recent.length}
          <div class="recents">
            <div class="label">Recent</div>
            {#each app.prefs.recent.slice(0, 5) as p (p)}
              <button class="recent" onclick={() => app.open(p)} title={p}>
                <Icon name="library" size={14} /><span class="name">{baseName(p)}</span><span class="path">{p}</span>
              </button>
            {/each}
          </div>
        {/if}
        <div class="tips">
          <div><b>Gmail</b> — takeout.google.com → Mail → one big <code>.mbox</code> (labels are kept).</div>
          <div><b>Apple Mail</b> — Mailbox → Export Mailbox… → open the exported <code>.mbox</code> folder.</div>
          <div><b>Thunderbird</b> — open its profile's <code>Mail</code> folder, or export with ImportExportTools NG.</div>
        </div>
      </div>
    </main>
  {/if}
</div>

{#if app.opening}
  <div class="overlay">
    <div class="progress-card">
      <div class="row"><div class="spinner"></div><b class="grow ellipsis">Opening {baseName(app.opening.path)}</b></div>
      {#if progress}
        <div class="bar"><div class="fill" style:width="{pct}%"></div></div>
        <div class="stats muted">
          <span>{count(progress.messages)} messages indexed</span>
          <span>{fileSize(progress.bytesDone)} of {fileSize(progress.bytesTotal)}{rate ? ` · ${rate}` : ""}</span>
        </div>
        {#if progress.fileCount > 1}
          <div class="muted small ellipsis">Folder {progress.fileIndex + 1} of {progress.fileCount}: {progress.fileName}</div>
        {/if}
        <p class="muted small">The index is built once and cached — next time this mailbox opens instantly.</p>
      {:else}
        <div class="bar indeterminate"><div class="fill"></div></div>
      {/if}
      <div class="row end"><button class="btn sm" onclick={() => app.cancelOpen()}>Cancel</button></div>
    </div>
  </div>
{/if}

{#if dragging}
  <div class="dropzone"><div><Icon name="inbox" size={36} /><p>Drop to open</p></div></div>
{/if}

<div class="toasts">
  {#each app.toasts as t (t.id)}
    <div class="toast" class:error={t.kind === "error"}>{t.text}</div>
  {/each}
</div>

<style>
  .shell { height: 100%; display: grid; grid-template-rows: minmax(0, 1fr); grid-template-columns: var(--sidebar-w) minmax(300px, 400px) minmax(0, 1fr); }
  .shell > :global(*) { min-height: 0; }
  .shell.no-sidebar { grid-template-columns: 48px minmax(300px, 400px) minmax(0, 1fr); }
  .shell.empty-state { grid-template-columns: var(--sidebar-w) minmax(0, 1fr); }
  .shell.empty-state.no-sidebar { grid-template-columns: 48px minmax(0, 1fr); }
  .rail { display: flex; flex-direction: column; align-items: center; gap: 4px; padding-top: 12px; background: var(--bg-sidebar); border-right: 1px solid var(--border); }

  .welcome { height: 100%; overflow-y: auto; display: grid; place-items: center; padding: 32px; }
  .drop { max-width: 560px; text-align: center; }
  .big { width: 72px; height: 72px; margin: 0 auto; border-radius: 20px; box-shadow: 0 10px 34px var(--accent-glow); }
  .drop h1 { font-family: var(--font-display); font-size: 26px; letter-spacing: -0.02em; margin: 22px 0 6px; }
  .drop p { margin: 0 0 20px; }
  .center { justify-content: center; }
  .recents { margin: 28px auto 0; text-align: left; max-width: 460px; }
  .label { font-size: 11px; font-weight: 650; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-3); margin: 0 0 6px 8px; }
  .recent { display: flex; align-items: center; gap: 8px; width: 100%; padding: 7px 8px; border: none; background: transparent; border-radius: var(--radius-sm); text-align: left; }
  .recent:hover { background: var(--bg-hover); }
  .recent .name { font-weight: 550; white-space: nowrap; }
  .recent .path { color: var(--text-3); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
  .tips { margin-top: 32px; display: grid; gap: 6px; text-align: left; font-size: 12.5px; color: var(--text-2); background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius); padding: 12px 14px; }
  .tips code { font-family: var(--font-mono); font-size: 11.5px; }

  .overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.28); display: grid; place-items: center; z-index: 60; }
  .progress-card { width: 440px; max-width: 90vw; background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius); box-shadow: var(--shadow-lg); padding: 18px 20px 14px; display: grid; gap: 10px; }
  .bar { height: 6px; border-radius: 4px; background: var(--bg-hover); overflow: hidden; }
  .fill { height: 100%; background: var(--gradient); border-radius: 4px; transition: width 0.2s; }
  .indeterminate .fill { width: 35%; animation: slide 1.1s ease-in-out infinite; }
  @keyframes slide { 0% { transform: translateX(-100%); } 100% { transform: translateX(300%); } }
  .stats { display: flex; justify-content: space-between; font-size: 12.5px; font-variant-numeric: tabular-nums; }
  .small { font-size: 12px; margin: 0; }
  .end { justify-content: flex-end; }
  .ellipsis { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .dropzone { position: fixed; inset: 10px; border: 2px dashed var(--accent); border-radius: 16px; background: color-mix(in srgb, var(--bg) 80%, transparent); display: grid; place-items: center; z-index: 70; color: var(--accent); text-align: center; pointer-events: none; }
  .dropzone p { margin: 8px 0 0; font-weight: 650; }

  .toasts { position: fixed; bottom: 16px; left: 50%; transform: translateX(-50%); display: grid; gap: 8px; z-index: 80; }
  .toast { background: var(--text); color: var(--bg); padding: 8px 14px; border-radius: var(--radius-sm); font-size: 13px; box-shadow: var(--shadow-lg); max-width: 520px; }
  .toast.error { background: var(--danger); color: #fff; }
</style>
