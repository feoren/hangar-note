// Cases taken from Hangar's src/markdownPreview.test.ts (the notes renderer).
import { describe, expect, it } from "vitest";

import { renderMarkdown } from "./markdownPreview";

describe("renderMarkdown", () => {
  it("understands common Markdown", () => {
    const html = renderMarkdown("# Title\n\n- **bold** and `code`\n- two");
    expect(html).toContain("<h1>Title</h1>");
    expect(html).toContain("<strong>bold</strong>");
    expect(html).toContain("<code>code</code>");
    expect(html).toContain("<li>two</li>");
  });

  it("outputs HTML as text", () => {
    const html = renderMarkdown('<script>alert(1)</script><img src=x onerror="y">');
    expect(html).not.toContain("<script");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;script&gt;");
  });

  it("does not turn links and addresses into clickable references", () => {
    const html = renderMarkdown("[Docs](https://example.com/a?b=1&c=2) and https://tauri.app");
    expect(html).not.toContain("<a");
    expect(html).not.toContain("href");
    expect(html).toContain(
      '<span class="md-link" title="https://example.com/a?b=1&amp;c=2">Docs</span>',
    );
    expect(html).toContain('title="https://tauri.app"');
  });

  it("loads no images", () => {
    const html = renderMarkdown('![Logo "x"](https://example.com/logo.png)');
    expect(html).not.toContain("<img");
    expect(html).toContain("[Logo &quot;x&quot;]");
  });

  it("blocks dangerous addresses while parsing", () => {
    // markdown-it leaves the link as plain text; no reference is created.
    const html = renderMarkdown("[x](javascript:alert(1))");
    expect(html).not.toContain("md-link");
    expect(html).toBe("<p>[x](javascript:alert(1))</p>\n");
  });
});

describe("task items", () => {
  it("become checkboxes that know their source line", () => {
    const html = renderMarkdown(
      "# Plan\n\n- [ ] write\n- [x] **done**\n- plain\n\n```\n- [ ] code\n```",
    );
    expect(html).toContain('<input type="checkbox" class="md-task" data-line="2"> write');
    expect(html).toContain(
      '<input type="checkbox" class="md-task" data-line="3" checked> <strong>done</strong>',
    );
    expect(html).toContain("<li>plain</li>");
    expect(html.match(/md-task/g)).toHaveLength(2);
    expect(html).toContain('class="task-item"');
  });

  it("cannot be ticked in a read-only note", () => {
    expect(renderMarkdown("- [x] done", true)).toContain(
      '<input type="checkbox" class="md-task" data-line="0" checked disabled>',
    );
    expect(renderMarkdown("- [x] done")).not.toContain("disabled");
  });

  it("leaves brackets elsewhere alone", () => {
    expect(renderMarkdown("[ ] not a list")).not.toContain("checkbox");
  });
});

describe("links to other notes (ADR 0016)", () => {
  const links = {
    exists: (title: string) => title !== "Missing",
    hint: (title: string, exists: boolean | null) =>
      `${exists === false ? "new" : "open"} ${title}`,
  };

  it("become spans that name their title as text, never an address", () => {
    const html = renderMarkdown("See [[Plan B]] and [[Missing]].", false, links);
    expect(html).toBe(
      '<p>See <span class="md-note-link" role="link" tabindex="0" data-note-link="Plan B" title="open Plan B">Plan B</span>' +
        ' and <span class="md-note-link md-note-link-missing" role="link" tabindex="0" data-note-link="Missing" title="new Missing">Missing</span>.</p>\n',
    );
    expect(html).not.toContain("href");
  });

  it("escape what the title holds", () => {
    const html = renderMarkdown('[[<b onclick="x">&amp;</b>]]', false, links);
    expect(html).not.toContain("<b");
    // markdown-it reads the entity as "&"; the attribute holds it escaped again.
    expect(html).toContain('data-note-link="&lt;b onclick=&quot;x&quot;&gt;&amp;&lt;/b&gt;"');
  });

  it("stay text in code and when broken", () => {
    const html = renderMarkdown("`[[code]]`\n\n```\n[[fenced]]\n```\n\n[[a]b]]", false, links);
    expect(html).not.toContain("md-note-link");
    expect(html).toContain("[[code]]");
    expect(html).toContain("[[fenced]]");
  });

  it("work in list items and task items, and without a list of notes", () => {
    const html = renderMarkdown("- [ ] call [[Anna]]\n- see [[Plan]]");
    expect(html).toContain('data-line="0"');
    expect(html.match(/class="md-note-link"/g)).toHaveLength(2);
    expect(html).toContain('title="Anna"');
  });
});

describe("copy buttons on code blocks (ADR 0024)", () => {
  it("wrap each fenced block with a button named by the caller, escaped", () => {
    const html = renderMarkdown(
      "```ts\nconst a = '<b>';\n```\n\n`inline`",
      false,
      undefined,
      'Copy "code"',
    );
    expect(html.match(/class="md-code-copy"/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Copy &quot;code&quot;"');
    expect(html).toContain('<div class="md-code"><button type="button"');
    expect(html).toContain("const a = '&lt;b&gt;';");
    // Inline code gets no button.
    expect(html).toContain("<code>inline</code>");
  });

  it("marks hidden characters in fenced code and keeps them for the copy (ADR 0024)", () => {
    const html = renderMarkdown(
      "```sh\u202e\necho ok\u202e\u2066 && rm\u200b -rf\n```\n\nprose\u202e and `inline\u200b`",
      false,
      undefined,
      "Copy code",
      (code) => `Hidden <${code}>`,
    );
    const mark = (char: string, code: string) =>
      `<span class="md-hidden-char" title="Hidden &lt;${code}&gt;">${char}</span>`;
    expect(html).toContain(
      `echo ok${mark("\u202e", "U+202E")}${mark("\u2066", "U+2066")} &amp;&amp; rm${mark("\u200b", "U+200B")} -rf`,
    );
    // The language in the class attribute stays as it is: no markup inside a tag.
    expect(html).toContain('<code class="language-sh\u202e">');
    // Outside fenced code nothing is marked.
    expect(html.match(/md-hidden-char/gu)).toHaveLength(3);
    // Without the marks, the text is the same: the copy button copies exactly what the note holds.
    const code = /<code[^>]*>([^]*?)<\/code><\/pre>/u.exec(html)?.[1] ?? "";
    expect(code.replace(/<[^>]*>/gu, "")).toBe("echo ok\u202e\u2066 &amp;&amp; rm\u200b -rf\n");
  });

  it("names a hidden character by its code point without a label", () => {
    expect(renderMarkdown("```\na\u202eb\n```")).toContain(
      '<span class="md-hidden-char" title="U+202E">\u202e</span>',
    );
  });

  it("leave code blocks plain without a label", () => {
    const html = renderMarkdown("```\nx\n```");
    expect(html).not.toContain("md-code-copy");
    expect(html).toContain("<pre><code>x\n</code></pre>");
  });
});
