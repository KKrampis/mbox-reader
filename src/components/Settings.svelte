<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import { app, type Theme } from "../lib/state.svelte";

  let { onClose }: { onClose: () => void } = $props();

  const themes: { id: Theme; label: string }[] = [
    { id: "system", label: "Match system" },
    { id: "light", label: "Lagoon light" },
    { id: "dark", label: "Lagoon dark" },
    { id: "tokyo-night", label: "Tokyo Night" },
    { id: "slate", label: "Slate" },
    { id: "muted-gray", label: "Muted gray" },
  ];

  function save() {
    app.applyTheme();
    app.savePrefs();
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<div class="pop" role="dialog" aria-label="Settings">
  <div class="head">
    <b>Settings</b>
    <button class="icon-btn" onclick={onClose} title="Close"><Icon name="x" size={14} /></button>
  </div>

  <label class="field">
    <span>Theme</span>
    <select class="select" bind:value={app.prefs.theme} onchange={save}>
      {#each themes as t (t.id)}<option value={t.id}>{t.label}</option>{/each}
    </select>
  </label>

  <label class="field">
    <span>Text size · {Math.round(app.prefs.textScale * 100)}%</span>
    <input type="range" min="0.8" max="1.6" step="0.05" bind:value={app.prefs.textScale} oninput={save} />
    <small>Also <span class="kbd">⌘ +</span> / <span class="kbd">⌘ −</span> / <span class="kbd">⌘ 0</span></small>
  </label>

  <label class="check">
    <input type="checkbox" bind:checked={app.prefs.loadRemote} onchange={save} />
    <span>
      <b>Load remote images automatically</b>
      <small>Off by default: remote images can tell the sender when and where a message was opened.</small>
    </span>
  </label>
</div>

<style>
  .pop {
    position: absolute;
    left: 8px;
    bottom: calc(100% + 6px);
    width: 280px;
    padding: 12px 14px 4px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow-lg);
    z-index: 20;
  }
  .head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 10px; }
  input[type="range"] { accent-color: var(--accent); }
</style>
