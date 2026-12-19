<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import Settings from "./Settings.svelte";
  import { app } from "../lib/state.svelte";
  import { api } from "../lib/api";
  import { count, yearRange } from "../lib/format";
  import type { Scope } from "../lib/types";

  let { onOpenFile, onOpenFolder }: { onOpenFile: () => void; onOpenFolder: () => void } = $props();

  let labelFilter = $state("");
  let settingsOpen = $state(false);

  const info = $derived(app.info);
  const labels = $derived(
    (info?.labels ?? []).filter((l) => !labelFilter || l.name.toLowerCase().includes(labelFilter.toLowerCase())),
  );
  const others = $derived(app.prefs.recent.filter((p) => p !== info?.path).slice(0, 6));

  function active(s: Scope): boolean {
    const c = app.scope;
    if (c.kind !== s.kind) return false;
    if ((c.kind === "file" || c.kind === "label") && (s.kind === "file" || s.kind === "label")) return c.id === s.id;
    return true;
  }

  function baseName(p: string): string {
    return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  }
</script>

<aside class="sidebar">
  <div class="top">
    <div class="brand">
      <div class="logo brand-tile"><Icon name="mail" size={15} stroke={2.2} /></div>
      <span>Mbox Reader</span>
    </div>
    <button class="icon-btn" title="Hide sidebar" onclick={() => { app.prefs.sidebarOpen = false; app.savePrefs(); }}>
      <Icon name="sidebar" />
    </button>
  </div>

  <div class="open-row">
    <button class="btn grow" onclick={onOpenFile}><Icon name="file" size={14} /> Open file</button>
    <button class="btn grow" onclick={onOpenFolder}><Icon name="folder-open" size={14} /> Folder</button>
  </div>

  <div class="scroll">
    {#if info}
      <div class="mailbox">
        <div class="mb-name" title={info.path}>{info.name}</div>
        <div class="mb-meta">
          {count(info.total)} messages{#if yearRange(info.firstDate, info.lastDate)}{" · "}{yearRange(info.firstDate, info.lastDate)}{/if}
        </div>
        <div class="mb-actions">
          <button class="icon-btn sm" title="Show in Finder" onclick={() => api.reveal(info.path)}><Icon name="external" size={14} /></button>
          <button class="icon-btn sm" title="Rebuild the search index" onclick={() => app.open(info.path, true)}><Icon name="refresh" size={14} /></button>
          <button class="icon-btn sm" title="Close mailbox" onclick={() => app.close()}><Icon name="x" size={14} /></button>
        </div>
      </div>

      <nav class="group">
        <button class="item" class:on={active({ kind: "all" })} onclick={() => app.setScope({ kind: "all" })}>
          <Icon name="inbox" size={15} /><span class="grow">All messages</span><span class="n">{count(info.total)}</span>
        </button>
        <button class="item" class:on={active({ kind: "attachments" })} onclick={() => app.setScope({ kind: "attachments" })}>
          <Icon name="paperclip" size={15} /><span class="grow">With attachments</span><span class="n">{count(info.withAttachments)}</span>
        </button>
      </nav>

      {#if info.files.length > 1}
        <div class="heading">Folders</div>
        <nav class="group">
          {#each info.files as f (f.id)}
            <button class="item" class:on={active({ kind: "file", id: f.id, name: f.name })} onclick={() => app.setScope({ kind: "file", id: f.id, name: f.name })} title={f.name}>
              <Icon name="folder" size={15} /><span class="grow ellipsis">{f.name}</span><span class="n">{count(f.count)}</span>
            </button>
          {/each}
        </nav>
      {/if}

      {#if info.labels.length > 0}
        <div class="heading">Labels</div>
        {#if info.labels.length > 12}
          <input class="input filter" placeholder="Filter labels" bind:value={labelFilter} />
        {/if}
        <nav class="group">
          {#each labels as l (l.id)}
            <button class="item" class:on={active({ kind: "label", id: l.id, name: l.name })} onclick={() => app.setScope({ kind: "label", id: l.id, name: l.name })} title={l.name}>
              <Icon name="tag" size={15} /><span class="grow ellipsis">{l.name}</span><span class="n">{count(l.count)}</span>
            </button>
          {/each}
        </nav>
      {/if}
    {/if}

    {#if others.length > 0}
      <div class="heading">Recent</div>
      <nav class="group">
        {#each others as p (p)}
          <div class="recent">
            <button class="item" onclick={() => app.open(p)} title={p}>
              <Icon name="library" size={15} /><span class="grow ellipsis">{baseName(p)}</span>
            </button>
            <button class="icon-btn sm forget" title="Remove from list" onclick={() => app.forgetRecent(p)}><Icon name="x" size={12} /></button>
          </div>
        {/each}
      </nav>
    {/if}
  </div>

  <div class="bottom">
    <button class="item" onclick={() => (settingsOpen = !settingsOpen)} class:on={settingsOpen}>
      <Icon name="settings" size={15} /><span class="grow">Settings</span>
    </button>
    {#if settingsOpen}
      <Settings onClose={() => (settingsOpen = false)} />
    {/if}
  </div>
</aside>

<style>
  .sidebar {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    min-width: 0;
  }
  .top { display: flex; align-items: center; justify-content: space-between; padding: 12px 10px 8px 14px; }
  .brand { display: flex; align-items: center; gap: 9px; font-family: var(--font-display); font-weight: 700; font-size: 15px; letter-spacing: -0.01em; }
  .logo { width: 26px; height: 26px; border-radius: 8px; }
  .open-row { display: flex; gap: 6px; padding: 4px 10px 10px; }
  .open-row .btn { justify-content: center; padding: 0 8px; }
  .scroll { flex: 1; overflow-y: auto; padding: 0 8px 12px; }
  .mailbox {
    position: relative;
    margin: 2px 2px 10px;
    padding: 10px 12px;
    border-radius: var(--radius);
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
  }
  .mb-name { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-right: 74px; }
  .mb-meta { color: var(--text-3); font-size: 12px; margin-top: 2px; }
  .mb-actions { position: absolute; top: 6px; right: 6px; display: flex; }
  .icon-btn.sm { width: 24px; height: 24px; }
  .heading { font-size: 11px; font-weight: 650; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-3); padding: 14px 10px 6px; }
  .group { display: flex; flex-direction: column; gap: 1px; }
  .item {
    display: flex; align-items: center; gap: 9px; width: 100%;
    height: 30px; padding: 0 10px; border: none; border-radius: var(--radius-sm);
    background: transparent; color: var(--text-2); text-align: left; font-size: 13px;
  }
  .item:hover { background: var(--bg-hover); color: var(--text); }
  .item.on { background: var(--bg-active); color: var(--text); font-weight: 550; }
  .item.on :global(.icon) { color: var(--accent); }
  .n { color: var(--text-3); font-size: 11.5px; font-variant-numeric: tabular-nums; }
  .ellipsis { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .filter { height: 28px; margin: 0 2px 6px; font-size: 12.5px; width: calc(100% - 4px); }
  .recent { position: relative; }
  .recent .forget { position: absolute; right: 4px; top: 3px; opacity: 0; }
  .recent:hover .forget { opacity: 1; }
  .bottom { position: relative; padding: 8px; border-top: 1px solid var(--border); }
</style>
