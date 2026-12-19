<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import Icon from "./Icon.svelte";
  import HtmlFrame from "./HtmlFrame.svelte";
  import { api, errorText } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { fileSize, fullDate, hue, initials, listDate, personFull, personName, senderName, textToHtml } from "../lib/format";
  import type { MessageView, Person, Summary } from "../lib/types";

  let {
    summary,
    expanded,
    onToggle,
    onSource,
  }: { summary: Summary; expanded: boolean; onToggle: () => void; onSource: (id: number) => void } = $props();

  let view = $state<MessageView | null>(null);
  let error = $state<string | null>(null);
  let showDetails = $state(false);
  let remoteAllowed = $state(false);

  const sender = $derived(senderName(summary.fromName, summary.fromAddr));
  const allowRemote = $derived(app.prefs.loadRemote || remoteAllowed);

  $effect(() => {
    if (!expanded || view) return;
    const id = summary.id;
    api
      .message(id)
      .then((v) => {
        if (summary.id === id) view = v;
      })
      .catch((e) => (error = errorText(e)));
  });

  function list(people: Person[]): string {
    return people.map(personName).filter(Boolean).join(", ");
  }

  function onTextClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest("a[data-href]");
    if (!a) return;
    e.preventDefault();
    api.openUrl(a.getAttribute("data-href")!).catch((err) => app.toast(errorText(err), "error"));
  }

  async function saveAttachment(index: number) {
    try {
      const name = await api.attachmentFileName(summary.id, index);
      const path = await save({ defaultPath: name, title: "Save attachment" });
      if (!path) return;
      await api.saveAttachment(summary.id, index, path);
      app.toast(`Saved ${name}`);
    } catch (e) {
      app.toast(errorText(e), "error");
    }
  }

  async function openAttachment(index: number) {
    try {
      await api.openAttachment(summary.id, index);
    } catch (e) {
      app.toast(errorText(e), "error");
    }
  }

  async function saveEml() {
    const base = (summary.subject || "message").replace(/[\\/:*?"<>|\u0000-\u001f]/g, "_").slice(0, 120);
    try {
      const path = await save({ defaultPath: `${base}.eml`, title: "Save message", filters: [{ name: "Email message", extensions: ["eml"] }] });
      if (!path) return;
      await api.saveMessage(summary.id, path);
      app.toast("Message saved");
    } catch (e) {
      app.toast(errorText(e), "error");
    }
  }

  function attachmentIcon(mime: string): string {
    if (mime.startsWith("image/")) return "image";
    if (mime.startsWith("message/")) return "mail";
    return "file";
  }
</script>

<article class="card" class:expanded>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header onclick={onToggle} class:clickable={true}>
    <div class="avatar" style:--h={hue(summary.fromAddr || sender)}>{initials(sender)}</div>
    <div class="who">
      <div class="line">
        <span class="name">{sender}</span>
        {#if summary.fromAddr && summary.fromName}<span class="addr">&lt;{summary.fromAddr}&gt;</span>{/if}
      </div>
      {#if expanded && view}
        <div class="to">
          {#if view.to.length}to {list(view.to)}{/if}{#if view.cc.length}, cc {list(view.cc)}{/if}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <span class="details-toggle" onclick={(e) => { e.stopPropagation(); showDetails = !showDetails; }}>
            <Icon name={showDetails ? "chevron-down" : "chevron-right"} size={12} />
          </span>
        </div>
      {:else if !expanded}
        <div class="preview">{summary.snippet}</div>
      {/if}
    </div>
    <div class="when">
      {#if summary.attachments > 0}<Icon name="paperclip" size={13} />{/if}
      <span title={fullDate(summary.date)}>{expanded ? fullDate(summary.date) : listDate(summary.date)}</span>
    </div>
  </header>

  {#if expanded}
    {#if showDetails && view}
      <dl class="details">
        <dt>From</dt><dd>{view.from.map(personFull).join(", ")}</dd>
        {#if view.to.length}<dt>To</dt><dd>{view.to.map(personFull).join(", ")}</dd>{/if}
        {#if view.cc.length}<dt>Cc</dt><dd>{view.cc.map(personFull).join(", ")}</dd>{/if}
        {#if view.bcc.length}<dt>Bcc</dt><dd>{view.bcc.map(personFull).join(", ")}</dd>{/if}
        {#if view.replyTo.length}<dt>Reply-To</dt><dd>{view.replyTo.map(personFull).join(", ")}</dd>{/if}
        <dt>Date</dt><dd>{fullDate(view.date)}</dd>
        {#if view.subject}<dt>Subject</dt><dd>{view.subject}</dd>{/if}
        {#if view.labels.length}<dt>Labels</dt><dd>{view.labels.join(", ")}</dd>{/if}
        {#if view.messageId}<dt>Message-ID</dt><dd class="mono">{view.messageId}</dd>{/if}
      </dl>
    {/if}

    <div class="body">
      {#if error}
        <div class="notice error"><Icon name="alert" size={15} /> {error}</div>
      {:else if !view}
        <div class="loading"><div class="spinner"></div></div>
      {:else}
        {#if view.html !== null}
          {#if view.hasRemote && !allowRemote}
            <div class="notice">
              <Icon name="eye-off" size={15} />
              <span class="grow">Remote images are blocked to protect your privacy.</span>
              <button class="btn sm" onclick={() => (remoteAllowed = true)}>Load images</button>
            </div>
          {/if}
          <HtmlFrame html={view.html} {allowRemote} zoom={app.prefs.textScale} />
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <pre class="plain" onclick={onTextClick}>{@html textToHtml(view.text ?? "", app.terms)}</pre>
        {/if}

        {#if view.attachments.length}
          <div class="attachments">
            {#each view.attachments as a (a.index)}
              <div class="att">
                <button class="att-main" onclick={() => openAttachment(a.index)} title="Open {a.name}">
                  <Icon name={attachmentIcon(a.mime)} size={16} />
                  <span class="att-name">{a.name}</span>
                  <span class="att-size">{fileSize(a.size)}</span>
                </button>
                <button class="icon-btn sm" title="Save…" onclick={() => saveAttachment(a.index)}><Icon name="download" size={14} /></button>
              </div>
            {/each}
          </div>
        {/if}

        <div class="actions">
          <button class="btn ghost sm" onclick={() => onSource(summary.id)}><Icon name="code" size={13} /> View source</button>
          <button class="btn ghost sm" onclick={saveEml}><Icon name="save" size={13} /> Save .eml</button>
        </div>
      {/if}
    </div>
  {/if}
</article>

<style>
  .card {
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    overflow: hidden;
  }
  .card + :global(.card) { margin-top: 10px; }
  header { display: flex; align-items: flex-start; gap: 12px; padding: 12px 16px; cursor: pointer; }
  .card:not(.expanded) header:hover { background: var(--bg-hover); }
  .avatar {
    flex: none; width: 36px; height: 36px; border-radius: 50%;
    display: grid; place-items: center; font-size: 13px; font-weight: 700; letter-spacing: 0.02em;
    color: #fff; background: hsl(var(--h) 55% 46%);
  }
  .who { flex: 1; min-width: 0; }
  .line { display: flex; align-items: baseline; gap: 6px; min-width: 0; }
  .name { font-weight: 650; font-size: calc(14px * var(--text-scale)); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .addr { color: var(--text-3); font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .to, .preview { color: var(--text-3); font-size: 12.5px; margin-top: 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .details-toggle { display: inline-flex; vertical-align: middle; padding: 2px; border-radius: 4px; cursor: pointer; color: var(--text-2); }
  .details-toggle:hover { background: var(--bg-hover); }
  .when { flex: none; display: flex; align-items: center; gap: 6px; color: var(--text-3); font-size: 12px; padding-top: 2px; }
  .details {
    display: grid; grid-template-columns: max-content 1fr; gap: 4px 14px;
    margin: 0 16px 10px 64px; padding: 10px 12px; font-size: 12.5px;
    background: var(--bg-hover); border-radius: var(--radius-sm);
  }
  .details dt { color: var(--text-3); }
  .details dd { margin: 0; overflow-wrap: anywhere; }
  .body { padding: 0 16px 12px; }
  .loading { display: flex; justify-content: center; padding: 30px; }
  .notice {
    display: flex; align-items: center; gap: 8px; margin-bottom: 10px;
    padding: 7px 10px; border-radius: var(--radius-sm);
    background: var(--accent-soft); color: var(--text-2); font-size: 12.5px;
  }
  .notice.error { background: color-mix(in srgb, var(--danger) 12%, transparent); color: var(--danger); }
  .plain {
    margin: 0; padding: 4px 2px 8px;
    white-space: pre-wrap; overflow-wrap: anywhere;
    font-family: var(--font-reading); font-size: calc(14.5px * var(--text-scale)); line-height: 1.6;
  }
  .plain :global(.quote) { color: var(--text-3); }
  .plain :global(a) { cursor: pointer; }
  .attachments { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border); }
  .att { display: flex; align-items: center; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg); max-width: 100%; }
  .att-main { display: flex; align-items: center; gap: 8px; padding: 6px 4px 6px 10px; border: none; background: transparent; min-width: 0; }
  .att-main:hover .att-name { color: var(--accent); text-decoration: underline; }
  .att-name { font-size: 12.5px; font-weight: 550; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 260px; }
  .att-size { font-size: 11.5px; color: var(--text-3); white-space: nowrap; }
  .icon-btn.sm { width: 28px; height: 28px; margin-right: 2px; }
  .actions { display: flex; gap: 4px; margin-top: 10px; justify-content: flex-end; }
  .actions .btn { color: var(--text-3); }
  .actions .btn:hover { color: var(--text); }
</style>
