// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * Wraps a sanitized email body in a standalone document for a sandboxed iframe.
 *
 * The document carries its own Content-Security-Policy: no scripts at all, and remote
 * images / fonts only when the user has chosen to load them, so tracking pixels and
 * CSS `url()` beacons stay blocked by default even if the sanitizer let a URL through.
 */
export function buildSrcdoc(bodyHtml: string, opts: { allowRemote: boolean; zoom?: number }): string {
  const remote = opts.allowRemote ? " https: http:" : "";
  const csp = [
    "default-src 'none'",
    `img-src data:${remote}`,
    `style-src 'unsafe-inline'${remote}`,
    `font-src data:${remote}`,
    "media-src 'none'",
    "form-action 'none'",
  ].join("; ");
  const zoom = opts.zoom && opts.zoom !== 1 ? `zoom:${opts.zoom};` : "";
  return `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<meta name="color-scheme" content="light">
<style>
html{${zoom}background:#fff;overflow-y:hidden;overflow-x:auto}
body{margin:0;padding:8px 2px 12px;color:#1f2328;background:#fff;font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI","Helvetica Neue",Arial,sans-serif;overflow-wrap:break-word;word-wrap:break-word}
img{max-width:100%;height:auto}
pre{white-space:pre-wrap;font:13px/1.5 ui-monospace,"SF Mono",Menlo,monospace}
blockquote{margin:0 0 0 .8ex;padding-left:1ex;border-left:2px solid #d0d7de;color:#57606a}
a{color:#0969da}
table{max-width:100%}
</style></head><body>${bodyHtml}</body></html>`;
}

/** Resolve a link clicked inside the email to something the app may open externally. */
export function externalHref(href: string | null): string | null {
  if (!href) return null;
  const h = href.trim();
  return /^(https?:|mailto:)/i.test(h) ? h : null;
}
