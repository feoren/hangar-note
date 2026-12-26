// Cases taken from Hangar's src/markdownPreview.test.ts (the notes renderer).
import { describe, expect, it } from "vitest";

import { renderMarkdown } from "./markdownPreview";

describe("renderMarkdown", () => {
  it("understands common Markdown", () => {
    const html = renderMarkdown("# Title\n\n- **bold** and `code`\n- two");
    expect(html).toContain('<h1 data-line="0">Title</h1>');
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

  it("leaves an empty slot for an image of the note itself, its text escaped", () => {
    const path = `assets/${"a".repeat(64)}.png`;
    const html = renderMarkdown(`![A "b" <i>](${path})`);
    expect(html).not.toContain("<img");
    expect(html).toContain(`data-note-image="${path}" data-alt="A &quot;b&quot; `);
    expect(html).not.toContain("<i>");
    expect(renderMarkdown(`![x](../${path})`)).not.toContain("data-note-image");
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

  const mark = (char: string, code: string) =>
    `<span class="md-hidden-char" role="img" title="Hidden &lt;${code}&gt;" aria-label="Hidden &lt;${code}&gt;">${char}</span>`;

  it("marks hidden characters in code and keeps them for the copy (ADR 0024)", () => {
    const html = renderMarkdown(
      "```sh\u202e\necho ok\u202e\u2066 && rm\u200b -rf\n```\n\nprose\u202e and `inline\u202e\u200b`",
      false,
      undefined,
      "Copy code",
      (code) => `Hidden <${code}>`,
    );
    expect(html).toContain(
      `echo ok${mark("\u202e", "U+202E")}${mark("\u2066", "U+2066")} &amp;&amp; rm${mark("\u200b", "U+200B")} -rf`,
    );
    // The language in the class attribute stays as it is: no markup inside a tag.
    expect(html).toContain('<code class="language-sh\u202e">');
    // Inline code is marked as a block is, so an override cannot turn it around either.
    expect(html).toContain(
      `<code>inline${mark("\u202e", "U+202E")}${mark("\u200b", "U+200B")}</code>`,
    );
    // Prose stays as it is: direction marks belong in ordinary Arabic and Hebrew text.
    expect(html).toContain("<p>prose\u202e and ");
    expect(html.match(/md-hidden-char/gu)).toHaveLength(5);
    // Without the marks, the text is the same: the copy button copies exactly what the note holds.
    const code = /<code[^>]*>([^]*?)<\/code><\/pre>/u.exec(html)?.[1] ?? "";
    expect(code.replace(/<[^>]*>/gu, "")).toBe("echo ok\u202e\u2066 &amp;&amp; rm\u200b -rf\n");
  });

  it("marks hidden characters in an indented code block too, the copy unchanged", () => {
    const html = renderMarkdown(
      "text\n\n    echo ok\u202e && rm\u{e0072}\n\nprose\u202e",
      false,
      undefined,
      "Copy code",
      (code) => `Hidden <${code}>`,
    );
    expect(html).toContain(
      `<pre><code>echo ok${mark("\u202e", "U+202E")} &amp;&amp; rm${mark("\u{e0072}", "U+E0072")}\n</code></pre>`,
    );
    // No copy button on an indented block, and the prose after it stays unmarked.
    expect(html).not.toContain("md-code-copy");
    expect(html).toContain("<p>prose\u202e</p>");
    expect(html.match(/md-hidden-char/gu)).toHaveLength(2);
  });

  it("names a hidden character by its code point without a label", () => {
    expect(renderMarkdown("```\na\u202eb\n```")).toContain(
      '<span class="md-hidden-char" role="img" title="U+202E" aria-label="U+202E">\u202e</span>',
    );
  });

  it("marks tag characters, word joiners and Hangul fillers, a tag as one character", () => {
    // "rm" spelled in tag characters, which most fonts draw as nothing ("ASCII smuggling").
    const html = renderMarkdown(
      "`ls\u{e0072}\u{e006d}`\n\n```\na\u2060b\u2064c\u180ed\u115fe\u1160f\u3164g\uffa0h\u{e0001}\n```",
      false,
      undefined,
      undefined,
      (code) => `Hidden <${code}>`,
    );
    expect(html).toContain(
      `<code>ls${mark("\u{e0072}", "U+E0072")}${mark("\u{e006d}", "U+E006D")}</code>`,
    );
    const block: [string, string][] = [
      ["\u2060", "U+2060"],
      ["\u2064", "U+2064"],
      ["\u180e", "U+180E"],
      ["\u115f", "U+115F"],
      ["\u1160", "U+1160"],
      ["\u3164", "U+3164"],
      ["\uffa0", "U+FFA0"],
      ["\u{e0001}", "U+E0001"],
    ];
    for (const [char, code] of block) expect(html).toContain(mark(char, code));
    expect(html.match(/md-hidden-char/gu)).toHaveLength(10);
  });

  it("leaves emoji, their joiners and variation selectors, and right-to-left text alone", () => {
    const text =
      "\u{1f469}\u200d\u{1f4bb} \u2764\ufe0f \u845b\u{e0100} \u05e9\u05dc\u05d5\u05dd \u0645\u06cc\u200c\u062e";
    const html = renderMarkdown(`\`${text}\`\n\n\`\`\`\n${text}\n\`\`\`\n\nprose\u200f ${text}`);
    expect(html).not.toContain("md-hidden-char");
  });

  /** The code points marked in the code of `source`, in order, and the code without the marks. */
  const codeMarks = (source: string) => {
    const html = renderMarkdown(source, false, undefined, "Copy code", (code) => code);
    const code = /<code[^>]*>([^]*?)<\/code><\/pre>/u.exec(html)?.[1] ?? "";
    return {
      names: Array.from(html.matchAll(/aria-label="(U\+[0-9A-F]+)"/gu), (match) =>
        String(match[1]),
      ),
      copy: code.replace(/<[^>]*>/gu, ""),
    };
  };

  const ENGLAND = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
  const SCOTLAND = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}";
  const WALES = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}";

  it("leaves the three tag flags in code alone and marks every other tag", () => {
    const flags = `${ENGLAND} ${SCOTLAND} ${WALES}`;
    expect(codeMarks(`\`\`\`\n${flags}\n\`\`\``)).toEqual({ names: [], copy: `${flags}\n` });
    expect(
      renderMarkdown(`\`${flags}\``, false, undefined, undefined, (code) => code),
    ).not.toContain("md-hidden-char");
    // A black flag with tags that make no RGI flag: each tag a dot, the copy exact.
    const almost = "\u{1f3f4}\u{e0072}\u{e006d}\u{e007f}";
    expect(codeMarks(`\`\`\`\n${almost}\n\`\`\``)).toEqual({
      names: ["U+E0072", "U+E006D", "U+E007F"],
      copy: `${almost}\n`,
    });
    expect(codeMarks("```\na\u{e0041}b\n```").names).toEqual(["U+E0041"]);
    expect(codeMarks(`\`\`\`\n${WALES}\u{e0041}\n\`\`\``).names).toEqual(["U+E0041"]);
  });

  it("marks chains of variation selectors and joiners in code, not a single one", () => {
    const text =
      "\u2764\ufe0f\ufe0f \u845b\u{e0100}\u{e0101} a\u{e0100} x\u200d\u200dy \u{1f468}\u200d\u{1f469}\u200d\u{1f467}";
    expect(codeMarks(`\`\`\`\n${text}\n\`\`\``)).toEqual({
      names: ["U+FE0F", "U+E0101", "U+E0100", "U+200D", "U+200D"],
      copy: `${text}\n`,
    });
  });

  it("marks the further invisible format characters in code", () => {
    const chars = [0x34f, 0x17b4, 0x17b5, 0x180b, 0x180c, 0x180d, 0x180f, 0x206a, 0x206f];
    chars.push(0x1bca0, 0x1bca3, 0x1d173, 0x1d17a);
    // Unassigned but default ignorable: a browser draws them as nothing.
    chars.push(0x2065, 0xfff0, 0xfff8, 0xe0080, 0xe00ff, 0xe01f0, 0xe0fff);
    const text = chars.map((code) => `a${String.fromCodePoint(code)}`).join("");
    expect(codeMarks(`\`\`\`\n${text}\n\`\`\``)).toEqual({
      names: chars.map((code) => `U+${code.toString(16).toUpperCase().padStart(4, "0")}`),
      copy: `${text}\n`,
    });
  });

  it("leave code blocks plain without a label", () => {
    const html = renderMarkdown("```\nx\n```");
    expect(html).not.toContain("md-code-copy");
    expect(html).toContain("<pre><code>x\n</code></pre>");
  });
});

describe("due dates in the preview (ADR 0036)", () => {
  const words = (iso: string) => `am ${iso.slice(8)}.`;

  it("shows the date of a task as a badge in words, the source in its tooltip", () => {
    const html = renderMarkdown(
      "- [ ] Angebot schicken @2026-12-24\n",
      false,
      undefined,
      undefined,
      undefined,
      words,
    );
    expect(html).toContain(
      '<span class="md-due" data-due="2026-12-24" title="@2026-12-24">am 24.</span>',
    );
    expect(html).toContain("Angebot schicken ");
    expect(html).not.toContain(">@2026-12-24<");
    expect(html).toContain('class="md-task"');
  });

  it("shows the date as it is typed without a formatter", () => {
    const html = renderMarkdown("- [x] done @2026-12-24");
    expect(html).toContain(">@2026-12-24</span>");
    expect(html).toContain('class="md-due"');
  });

  it("badges only the date that counts and reads the Obsidian form", () => {
    const html = renderMarkdown(
      "- [ ] a @2026-12-24 b 📅 2026-12-25 c",
      false,
      undefined,
      undefined,
      undefined,
      words,
    );
    expect(html.match(/class="md-due"/g)).toHaveLength(1);
    expect(html).toContain('data-due="2026-12-25"');
    expect(html).toContain("@2026-12-24 b");
  });

  it("badges nothing in plain lists, plain text, code or an invalid date", () => {
    for (const text of [
      "- item @2026-12-24",
      "text @2026-12-24",
      "- [ ] `@2026-12-24`",
      "- [ ] bad @2026-02-30",
      "```\n- [ ] x @2026-12-24\n```",
    ]) {
      expect(renderMarkdown(text), text).not.toContain("md-due");
    }
  });

  it("keeps the date in its own line of a task with several lines", () => {
    const html = renderMarkdown("- [ ] first\n  second @2026-12-24");
    expect(html).not.toContain("md-due");
  });

  it("escapes what it shows", () => {
    const html = renderMarkdown(
      "- [ ] x @2026-12-24",
      false,
      undefined,
      undefined,
      undefined,
      () => "<b>",
    );
    expect(html).toContain("&lt;b&gt;");
    expect(html).not.toContain("<b>");
  });
});

describe("times and repeats in the preview (ADR 0046)", () => {
  it("badges the date with its time and the repeat word in words", () => {
    const html = renderMarkdown(
      "- [ ] call @2026-12-24 09:00 @weekly\n",
      false,
      undefined,
      undefined,
      undefined,
      (iso, time) => `${iso}/${String(time)}`,
      ({ repeat }) => `every:${repeat}`,
    );
    expect(html).toContain('title="@2026-12-24 09:00">2026-12-24/09:00</span>');
    expect(html).toContain('<span class="md-due" title="@weekly">every:weekly</span>');
  });
});

describe("tables", () => {
  it("are set in a box that scrolls, aligned by classes and never by a style attribute", () => {
    const html = renderMarkdown("| a | b | c |\n|:--|:-:|--:|\n| <b>x</b> | 2 | 3 |");
    expect(html).toContain('<div class="md-table"><table>');
    expect(html).toContain('<th class="md-align-center">b</th>');
    expect(html).toContain('<td class="md-align-right">3</td>');
    expect(html).toContain("&lt;b&gt;x&lt;/b&gt;");
    expect(html).not.toContain("style=");
  });
});

describe("a callout whose mark ends in two blanks", () => {
  it("keeps its first line", () => {
    const html = renderMarkdown("> [!TIP]  \n> first line\n> second");
    expect(html).toContain("first line");
    expect(html).toContain("md-callout-tip");
  });
});
