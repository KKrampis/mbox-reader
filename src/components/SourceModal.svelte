<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import { api, errorText } from "../lib/api";

  let { id, onClose }: { id: number; onClose: () => void } = $props();

  let source = $state<string | null>(null);
  let error = $state<string | null>(null);
  let copied = $state(false);

  $effect(() => {
    api.source(id).then((s) => (source = s)).catch((e) => (error = errorText(e)));
  });

  async function copy() {
    if (source === null) return;
    await navigator.clipboard.writeText(source);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={onClose}>
  <div class="modal" onclick={(e) => e.stopPropagation()} role="dialog" tabindex="-1" aria-label="Message source">
    <div class="head">
      <b>Message source</b>
      <span class="grow"></span>
      <button class="btn sm" onclick={copy} disabled={source === null}><Icon name={copied ? "check" : "copy"} size={13} /> {copied ? "Copied" : "Copy"}</button>
      <button class="icon-btn" onclick={onClose} title="Close (Esc)"><Icon name="x" size={15} /></button>
    </div>
    <pre>{#if error}{error}{:else if source === null}Loading…{:else}{source}{/if}</pre>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: grid; place-items: center; z-index: 50; }
  .modal {
    width: min(1000px, 92vw); height: min(780px, 86vh); display: flex; flex-direction: column;
    background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius); box-shadow: var(--shadow-lg);
  }
  .head { display: flex; align-items: center; gap: 8px; padding: 10px 12px 10px 16px; border-bottom: 1px solid var(--border); }
  pre { flex: 1; margin: 0; overflow: auto; padding: 14px 16px; font-family: var(--font-mono); font-size: 12px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
