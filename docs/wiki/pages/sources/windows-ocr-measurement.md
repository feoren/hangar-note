---
title: "Measurement: Windows.Media.Ocr without a package identity"
type: source
tags: [windows, ocr]
sources: []
created: 2026-12-24
updated: 2026-12-24
raw: raw/2026-12-24-windows-ocr-measurement.md
url: https://learn.microsoft.com/en-us/uwp/api/windows.media.ocr.ocrengine
retrieved: 2026-12-24
---

# Measurement: Windows.Media.Ocr without a package identity

- An unpackaged program creates the engine and reads text (Windows 11 26300, de-DE).
- `MaxImageDimension` is 10000 there; a larger image scaled down on decoding is read.
- The languages are those the device has for OCR (documentation).

Significance: [[0051-text-in-images]] needs no package, no new crate and no download.

> [!question] Unverified
> Other Windows versions, a device without any OCR language, and the quality on real screenshots.
