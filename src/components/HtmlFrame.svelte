<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { buildSrcdoc, externalHref } from "../lib/frame";
  import { app } from "../lib/state.svelte";

  let { html, allowRemote, zoom = 1 }: { html: string; allowRemote: boolean; zoom?: number } = $props();

  let frame: HTMLIFrameElement | undefined = $state();
  let height = $state(120);
  let observer: ResizeObserver | undefined;

  const srcdoc = $derived(buildSrcdoc(html, { allowRemote, zoom }));

  function measure() {
    const doc = frame?.contentDocument;
    if (!doc?.documentElement) return;
    // scrollHeight is in CSS px of the inner document; zoom is already applied by WebKit.
    const h = Math.max(doc.documentElement.scrollHeight, doc.body?.scrollHeight ?? 0);
    if (h > 0) height = Math.min(h + 2, 200_000);
  }

  function onLoad() {
    const doc = frame?.contentDocument;
    if (!doc) return;
    observer?.disconnect();
    observer = new ResizeObserver(measure);
    observer.observe(doc.documentElement);
    if (doc.body) observer.observe(doc.body);
    measure();
    // Images arriving later change the height too.
    doc.querySelectorAll("img").forEach((img) => img.addEventListener("load", measure, { once: true }));
    doc.addEventListener("click", (e) => {
      const a = (e.target as Element | null)?.closest?.("a");
      if (!a) return;
      e.preventDefault();
      const href = externalHref(a.getAttribute("href"));
      if (href) api.openUrl(href).catch((err) => app.toast(errorText(err), "error"));
    });
  }

  $effect(() => () => observer?.disconnect());
</script>

<!-- No allow-scripts: the email cannot run code. allow-same-origin only lets the app
     measure the content and intercept link clicks. -->
<iframe
  bind:this={frame}
  title="Message body"
  sandbox="allow-same-origin"
  referrerpolicy="no-referrer"
  {srcdoc}
  style:height="{height}px"
  onload={onLoad}
></iframe>

<style>
  iframe {
    display: block;
    width: 100%;
    border: none;
    background: #fff;
    border-radius: var(--radius-sm);
  }
</style>
