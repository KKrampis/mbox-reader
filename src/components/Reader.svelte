<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import MessageCard from "./MessageCard.svelte";
  import SourceModal from "./SourceModal.svelte";
  import { api, errorText } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { count, yearRange } from "../lib/format";
  import type { Summary } from "../lib/types";

  let thread = $state<Summary[]>([]);
  let expanded = $state<Set<number>>(new Set());
  let sourceId = $state<number | null>(null);
  let scroller: HTMLDivElement | undefined = $state();

  const selected = $derived(app.selected);
  const subject = $derived((thread.find((t) => t.id === app.selectedId) ?? selected)?.subject || "(no subject)");

  $effect(() => {
    const sel = app.selected;
    if (!sel) {
      thread = [];
      return;
    }
    const id = sel.id;
    thread = [sel];
    expanded = new Set([id]);
    scroller?.scrollTo({ top: 0 });
    if (sel.threadSize > 1) {
      api
        .thread(id)
        .then((t) => {
          if (app.selectedId !== id || t.length === 0) return;
          thread = t;
          // Scroll the selected message into view once the thread renders.
          requestAnimationFrame(() => {
            const el = scroller?.querySelector<HTMLElement>(`[data-mid="${id}"]`);
            if (el && scroller && thread[0]?.id !== id) scroller.scrollTop = el.offsetTop - 16;
          });
        })
        .catch((e) => app.toast(errorText(e), "error"));
    }
  });

  function toggle(id: number) {
    const next = new Set(expanded);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    expanded = next;
  }

  function expandAll() {
    expanded = new Set(expanded.size === thread.length ? [app.selectedId ?? thread[0].id] : thread.map((t) => t.id));
  }
</script>

<section class="reader">
  {#if selected}
    <div class="scroll" bind:this={scroller}>
      <div class="inner">
        <div class="title-row">
          <h1>{subject}</h1>
          {#if thread.length > 1}
            <button class="btn ghost sm" onclick={expandAll} title="Expand or collapse all">
              <Icon name="thread" size={14} /> {thread.length} messages
            </button>
          {/if}
        </div>
        {#each thread as m (m.id)}
          <div data-mid={m.id} class="card-wrap">
            <MessageCard summary={m} expanded={expanded.has(m.id)} onToggle={() => toggle(m.id)} onSource={(id) => (sourceId = id)} />
          </div>
        {/each}
      </div>
    </div>
  {:else if app.info}
    <div class="placeholder">
      <div class="big brand-tile"><Icon name="mail" size={30} stroke={1.8} /></div>
      <h2>{app.info.name}</h2>
      <p class="muted">
        {count(app.info.total)} messages{#if yearRange(app.info.firstDate, app.info.lastDate)}{" "}from {yearRange(app.info.firstDate, app.info.lastDate)}{/if}
        {#if app.info.labels.length} · {count(app.info.labels.length)} labels{/if}
        {#if app.info.files.length > 1} · {count(app.info.files.length)} folders{/if}
      </p>
      <div class="keys">
        <span><span class="kbd">↑</span> <span class="kbd">↓</span> or <span class="kbd">j</span> <span class="kbd">k</span> move</span>
        <span><span class="kbd">/</span> or <span class="kbd">⌘F</span> search</span>
        <span><span class="kbd">Esc</span> clear</span>
      </div>
    </div>
  {/if}
</section>

{#if sourceId !== null}
  <SourceModal id={sourceId} onClose={() => (sourceId = null)} />
{/if}

<style>
  .reader { height: 100%; min-width: 0; background: var(--bg); }
  .scroll { height: 100%; overflow-y: auto; position: relative; }
  .inner { max-width: 980px; margin: 0 auto; padding: 20px 24px 48px; }
  .title-row { display: flex; align-items: flex-start; gap: 12px; margin-bottom: 14px; }
  h1 {
    flex: 1; margin: 0; font-family: var(--font-display); font-weight: 700;
    font-size: calc(21px * var(--text-scale)); line-height: 1.3; letter-spacing: -0.015em; overflow-wrap: anywhere;
  }
  .card-wrap + .card-wrap { margin-top: 10px; }
  .placeholder { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; padding: 24px; }
  .big { width: 64px; height: 64px; border-radius: 18px; box-shadow: 0 8px 30px var(--accent-glow); }
  h2 { font-family: var(--font-display); margin: 18px 0 4px; font-size: 20px; }
  .placeholder p { margin: 0 0 22px; }
  .keys { display: flex; flex-wrap: wrap; justify-content: center; gap: 16px; color: var(--text-3); font-size: 12.5px; }
</style>
