# Own measurement: drawn width of default ignorable code points in Edge (2026-12-01)

Own measurement. Machine: Windows 11 Pro 10.0.26300, Microsoft Edge 158.0.4370.45 (Chromium,
the engine of WebView2), headless, a fresh profile under `tests/.tmp/`.

## Page
A local HTML file. Per font (`20px Consolas`, `20px Segoe UI`, `20px monospace`) and per code
point `cp`, a span with `white-space: pre` holds `"ab"`, then `"a" + String.fromCodePoint(cp) +
"b"`; the page writes the difference of `getBoundingClientRect().width` into a `pre`.

## Command
```
msedge.exe --headless=new --disable-gpu --no-first-run --user-data-dir=<tests/.tmp/...> \
  --virtual-time-budget=2000 --dump-dom file:///<tests/.tmp/.../di.html>
```

## Output (extra width in px, the same in all three fonts)
| Code point | Assigned | Extra width |
| --- | --- | --- |
| U+0041 (reference) | yes | 11.00 (Consolas, monospace), 12.91 (Segoe UI) |
| U+2065 | no | 0.00 |
| U+FFF0, U+FFF8 | no | 0.00 |
| U+E0041 (tag) | yes | 0.00 |
| U+E0080, U+E00FF | no | 0.00 |
| U+E01F0, U+E0ABC, U+E0FFF | no | 0.00 |
| U+180B, U+034F, U+FE0F | yes | 0.00 |
