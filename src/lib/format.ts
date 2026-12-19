// SPDX-License-Identifier: GPL-3.0-or-later

import type { Person } from "./types";

const DAY = 86_400_000;

/** Compact date for the message list: time today, "Mar 4" this year, else "4 Mar 2019". */
export function listDate(ts: number, now = new Date()): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  if (d.toDateString() === now.toDateString()) {
    return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  }
  if (now.getTime() - d.getTime() < 6 * DAY && d < now) {
    return d.toLocaleDateString(undefined, { weekday: "short" });
  }
  if (d.getFullYear() === now.getFullYear()) {
    return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }
  return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function fullDate(ts: number): string {
  if (!ts) return "No date";
  return new Date(ts * 1000).toLocaleString(undefined, {
    weekday: "short",
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function yearRange(first: number, last: number): string {
  if (!first || !last) return "";
  const a = new Date(first * 1000).getFullYear();
  const b = new Date(last * 1000).getFullYear();
  return a === b ? String(a) : `${a} – ${b}`;
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

export function count(n: number): string {
  return n.toLocaleString();
}

export function senderName(name: string, addr: string): string {
  return name.trim() || addr.trim() || "(no sender)";
}

export function personName(p: Person): string {
  return p.name || p.address || "";
}

export function personFull(p: Person): string {
  if (p.name && p.address) return `${p.name} <${p.address}>`;
  return p.name || p.address || "";
}

export function initials(label: string): string {
  const clean = label.replace(/<.*?>/g, "").replace(/["'()]/g, "").trim();
  const base = clean.includes("@") && !clean.includes(" ") ? clean.split("@")[0] : clean;
  const words = base.split(/[\s._-]+/).filter((w) => /[\p{L}\p{N}]/u.test(w));
  if (words.length === 0) return "?";
  const first = [...words[0]][0] ?? "";
  const second = words.length > 1 ? ([...words[words.length - 1]][0] ?? "") : "";
  return (first + second).toUpperCase();
}

/** A stable hue (0–359) for an avatar, from the sender's address. */
export function hue(seed: string): number {
  let h = 0;
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  return h % 360;
}

export function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

function termsRegex(terms: string[]): RegExp | null {
  const parts = terms
    .map((t) => t.trim())
    .filter((t) => t.length > 0)
    .sort((a, b) => b.length - a.length)
    .map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (parts.length === 0) return null;
  return new RegExp(`(${parts.join("|")})`, "giu");
}

/** Escape `text` and wrap matches of the search terms in <mark>. */
export function highlight(text: string, terms: string[]): string {
  const re = termsRegex(terms);
  if (!re) return escapeHtml(text);
  let out = "";
  let last = 0;
  for (const m of text.matchAll(re)) {
    const i = m.index ?? 0;
    out += escapeHtml(text.slice(last, i)) + "<mark>" + escapeHtml(m[0]) + "</mark>";
    last = i + m[0].length;
  }
  return out + escapeHtml(text.slice(last));
}

const LINK_RE = /\b(https?:\/\/[^\s<>"'`]+[^\s<>"'`.,;:!?)\]}]|mailto:[^\s<>"']+|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,})/g;

function linkifyLine(line: string, terms: string[]): string {
  let out = "";
  let last = 0;
  for (const m of line.matchAll(LINK_RE)) {
    const i = m.index ?? 0;
    out += highlight(line.slice(last, i), terms);
    const target = m[0];
    const href = /^(https?:|mailto:)/i.test(target) ? target : `mailto:${target}`;
    out += `<a href="#" data-href="${escapeHtml(href)}">${highlight(target, terms)}</a>`;
    last = i + target.length;
  }
  return out + highlight(line.slice(last), terms);
}

/**
 * Plain-text body → safe HTML: escaped, links made clickable (via data-href, opened by the
 * app), quoted reply lines dimmed, search terms highlighted.
 */
export function textToHtml(text: string, terms: string[] = []): string {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const out: string[] = [];
  let inQuote = false;
  for (const line of lines) {
    const quoted = /^\s*>/.test(line);
    if (quoted && !inQuote) out.push('<span class="quote">');
    if (!quoted && inQuote) out.push("</span>");
    inQuote = quoted;
    out.push(linkifyLine(line, terms) + "\n");
  }
  if (inQuote) out.push("</span>");
  return out.join("").replace(/\n$/, "");
}

/** A short label for the scope of the list. */
export function plural(n: number, one: string, many = one + "s"): string {
  return `${count(n)} ${n === 1 ? one : many}`;
}
