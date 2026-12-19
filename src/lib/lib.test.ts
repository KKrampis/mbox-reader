// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { escapeHtml, fileSize, highlight, initials, listDate, textToHtml, hue } from "./format";
import { buildSrcdoc, externalHref } from "./frame";

describe("format", () => {
  it("escapes html", () => {
    expect(escapeHtml(`<a href="x">&'`)).toBe("&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
  });

  it("highlights terms safely", () => {
    expect(highlight("Invoice <b> invoices", ["invoice"])).toBe("<mark>Invoice</mark> &lt;b&gt; <mark>invoice</mark>s");
    expect(highlight("a.b", ["."])).toBe("a<mark>.</mark>b");
    expect(highlight("plain", [])).toBe("plain");
  });

  it("turns text into linked, quoted html", () => {
    const html = textToHtml("See https://example.com/a?b=1.\n> old <msg>\n> more\nmail bob@example.org", ["see"]);
    expect(html).toContain('<mark>See</mark> <a href="#" data-href="https://example.com/a?b=1">https://example.com/a?b=1</a>.');
    expect(html).toContain('<span class="quote">&gt; old &lt;msg&gt;\n&gt; more\n</span>');
    expect(html).toContain('data-href="mailto:bob@example.org"');
  });

  it("formats sizes, initials and hues", () => {
    expect(fileSize(500)).toBe("500 B");
    expect(fileSize(2048)).toBe("2.0 KB");
    expect(fileSize(15 * 1024 * 1024)).toBe("15 MB");
    expect(initials("Alice Example")).toBe("AE");
    expect(initials("bob.smith@example.com")).toBe("BS");
    expect(initials("")).toBe("?");
    expect(hue("a")).toBe(hue("a"));
  });

  it("formats list dates relative to now", () => {
    const now = new Date(2024, 5, 15, 12, 0);
    expect(listDate(0, now)).toBe("");
    const lastYear = new Date(2019, 2, 4).getTime() / 1000;
    expect(listDate(lastYear, now)).toContain("2019");
  });
});

describe("frame", () => {
  it("blocks remote content unless allowed", () => {
    const blocked = buildSrcdoc("<p>hi</p>", { allowRemote: false });
    expect(blocked).toContain("img-src data:;");
    expect(blocked).toContain("default-src 'none'");
    expect(blocked).toContain("<p>hi</p>");
    const allowed = buildSrcdoc("", { allowRemote: true, zoom: 1.2 });
    expect(allowed).toContain("img-src data: https: http:");
    expect(allowed).toContain("zoom:1.2");
  });

  it("only opens web and mail links externally", () => {
    expect(externalHref("https://x.org")).toBe("https://x.org");
    expect(externalHref("mailto:a@b.c")).toBe("mailto:a@b.c");
    expect(externalHref("javascript:alert(1)")).toBeNull();
    expect(externalHref("data:text/html,x")).toBeNull();
    expect(externalHref(null)).toBeNull();
  });
});
