<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import { app } from "../lib/state.svelte";
  import { count, highlight, listDate, senderName } from "../lib/format";

  let { searchEl = $bindable() }: { searchEl?: HTMLInputElement } = $props();

  let listEl: HTMLDivElement | undefined = $state();
  let helpOpen = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const scopeName = $derived.by(() => {
    const s = app.scope;
    if (s.kind === "all") return "All messages";
    if (s.kind === "attachments") return "With attachments";
    return s.name;
  });

  const placeholder = $derived(app.info ? `Search ${count(app.info.total)} messages` : "Search");

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(() => app.reload(), 160);
  }

  function clear() {
    app.query = "";
    void app.reload();
    searchEl?.focus();
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      if (app.query) clear();
      else searchEl?.blur();
    } else if (e.key === "ArrowDown" || e.key === "Enter") {
      e.preventDefault();
      clearTimeout(timer);
      if (e.key === "Enter") void app.reload().then(() => app.items[0] && (app.selectedId = app.items[0].id));
      else void app.move(1);
      searchEl?.blur();
      listEl?.focus();
    }
  }

  function onScroll() {
    if (!listEl) return;
    if (listEl.scrollTop + listEl.clientHeight > listEl.scrollHeight - 600) void app.loadMore();
  }

  function toggleSort() {
    app.oldestFirst = !app.oldestFirst;
    void app.reload();
    listEl?.scrollTo({ top: 0 });
  }

  // Keep the selected row visible during keyboard navigation.
  $effect(() => {
    const id = app.selectedId;
    if (id === null || !listEl) return;
    const row = listEl.querySelector<HTMLElement>(`[data-id="${id}"]`);
    if (!row) return;
    // Manual scrolling: scrollIntoView would also scroll the window itself.
    const top = row.offsetTop;
    const bottom = top + row.offsetHeight;
    if (top < listEl.scrollTop) listEl.scrollTop = top;
    else if (bottom > listEl.scrollTop + listEl.clientHeight) listEl.scrollTop = bottom - listEl.clientHeight;
  });

  // New scope / query → back to the top.
  $effect(() => {
    void app.scope;
    listEl?.scrollTo({ top: 0 });
  });
</script>

<section class="list-pane">
  <div class="search">
    <div class="box">
      <Icon name="search" size={15} class="lead" />
      <input
        bind:this={searchEl}
        bind:value={app.query}
        oninput={onInput}
        onkeydown={onSearchKey}
        {placeholder}
        spellcheck="false"
        autocomplete="off"
      />
      {#if app.loading}<div class="spinner"></div>{/if}
      {#if app.query}
        <button class="icon-btn xs" title="Clear (Esc)" onclick={clear}><Icon name="x" size={13} /></button>
      {/if}
      <button class="icon-btn xs" class:on={helpOpen} title="Search syntax" onclick={() => (helpOpen = !helpOpen)}>?</button>
    </div>
    {#if helpOpen}
      <div class="help">
        <div><code>budget report</code> all words (prefixes match too)</div>
        <div><code>"exact phrase"</code> phrase · <code>-word</code> exclude</div>
        <div><code>from:anna</code> <code>to:bob@x.com</code> <code>subject:invoice</code></div>
        <div><code>body:…</code> <code>file:pdf</code> (attachment names)</div>
        <div><code>has:attachment</code> <code>label:Work</code></div>
        <div><code>after:2019</code> <code>before:2021-06-30</code></div>
      </div>
    {/if}
  </div>

  <div class="bar">
    <span class="scope" title={scopeName}>{scopeName}</span>
    <span class="muted">·</span>
    <span class="muted total">
      {#if app.searchError}—{:else}{count(app.total)} {app.query ? (app.total === 1 ? "result" : "results") : app.total === 1 ? "message" : "messages"}{/if}
    </span>
    <span class="grow"></span>
    <button class="btn ghost sm" onclick={toggleSort} title="Change sort order">
      <Icon name={app.oldestFirst ? "sort-up" : "sort"} size={14} />
      {app.oldestFirst ? "Oldest" : "Newest"}
    </button>
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="rows" bind:this={listEl} onscroll={onScroll} tabindex="0" role="listbox" aria-label="Messages">
    {#if app.searchError}
      <div class="empty"><Icon name="alert" size={22} /><p>{app.searchError}</p></div>
    {:else if app.items.length === 0 && !app.loading}
      <div class="empty">
        <Icon name="search" size={22} />
        <p>{app.query ? "No messages match your search." : "No messages here."}</p>
      </div>
    {/if}
    {#each app.items as m (m.id)}
      <button
        class="row"
        class:on={m.id === app.selectedId}
        data-id={m.id}
        role="option"
        aria-selected={m.id === app.selectedId}
        onclick={() => (app.selectedId = m.id)}
        tabindex="-1"
      >
        <div class="line1">
          <span class="from">{@html highlight(senderName(m.fromName, m.fromAddr), app.terms)}</span>
          {#if m.threadSize > 1}<span class="thread" title="{m.threadSize} messages in this conversation">{m.threadSize}</span>{/if}
          <span class="grow"></span>
          {#if m.attachments > 0}<span title="{m.attachments} attachment(s)"><Icon name="paperclip" size={13} class="clip" /></span>{/if}
          <span class="date">{listDate(m.date)}</span>
        </div>
        <div class="subject">{@html highlight(m.subject || "(no subject)", app.terms)}</div>
        {#if m.snippet}<div class="snippet">{@html highlight(m.snippet, app.terms)}</div>{/if}
      </button>
    {/each}
    {#if app.hasMore}
      <div class="more">{#if app.loading}<div class="spinner"></div>{:else}<button class="btn sm" onclick={() => app.loadMore()}>Load more</button>{/if}</div>
    {/if}
  </div>
</section>

<style>
  .list-pane { height: 100%; display: flex; flex-direction: column; min-width: 0; border-right: 1px solid var(--border); background: var(--bg); }
  .search { position: relative; padding: 12px 12px 6px; }
  .box {
    display: flex; align-items: center; gap: 6px;
    height: 36px; padding: 0 6px 0 10px;
    background: var(--bg-input); border: 1px solid var(--border); border-radius: var(--radius);
    transition: border-color 0.12s, box-shadow 0.12s;
  }
  .box:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .box :global(.lead) { color: var(--text-3); }
  .box input { flex: 1; min-width: 0; border: none; outline: none; background: transparent; font-size: 13.5px; }
  .icon-btn.xs { width: 24px; height: 24px; font-size: 12px; font-weight: 700; }
  .help {
    position: absolute; left: 12px; right: 12px; top: calc(100% - 2px); z-index: 10;
    background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius); box-shadow: var(--shadow-lg);
    padding: 10px 12px; font-size: 12.5px; color: var(--text-2); display: grid; gap: 5px;
  }
  .help code { font-family: var(--font-mono); font-size: 11.5px; background: var(--bg-code); padding: 1px 5px; border-radius: 4px; color: var(--text); }
  .bar { display: flex; align-items: center; gap: 6px; padding: 2px 8px 6px 14px; font-size: 12.5px; border-bottom: 1px solid var(--border); }
  .scope { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 55%; }
  .total { white-space: nowrap; font-variant-numeric: tabular-nums; }
  .rows { flex: 1; overflow-y: auto; outline: none; position: relative; }
  .row {
    display: block; width: 100%; text-align: left;
    padding: 9px 14px 10px; border: none; border-bottom: 1px solid var(--border);
    background: transparent; position: relative;
  }
  .row:hover { background: var(--bg-hover); }
  .row.on { background: var(--bg-active); }
  .row.on::before { content: ""; position: absolute; left: 0; top: 0; bottom: 0; width: 3px; background: var(--accent); }
  .line1 { display: flex; align-items: center; gap: 6px; font-size: calc(13px * var(--text-scale)); }
  .from { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .thread { flex: none; font-size: 10.5px; font-weight: 650; color: var(--text-2); border: 1px solid var(--border-strong); border-radius: 9px; padding: 0 6px; line-height: 16px; }
  .line1 :global(.clip) { color: var(--text-3); }
  .date { flex: none; color: var(--text-3); font-size: 11.5px; font-variant-numeric: tabular-nums; }
  .row.on .date { color: var(--accent); }
  .subject { font-size: calc(13px * var(--text-scale)); margin-top: 1px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .snippet {
    font-size: calc(12.5px * var(--text-scale)); color: var(--text-3); margin-top: 2px; line-height: 1.4;
    display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  }
  .more { display: flex; justify-content: center; padding: 14px; }
  .empty { display: grid; justify-items: center; gap: 8px; }
  .empty p { margin: 0; }
</style>
