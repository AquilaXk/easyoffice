---
title: Hangul (HWP)
description: Open and edit HWP 5.0, HWPX KS X 6101, HWT and HWTX files.
---

The Hangul window opens and edits HWP, HWPX, HWT and HWTX. Parsing and rendering come from an editor based on [rhwp](https://github.com/edwardkim/rhwp), which is embedded in the app window.

![The cover page of an HWP document open in the Hangul window](shot:hwp)

| Extension | Specification |
| --- | --- |
| `.hwp` | HWP 5.0 (OLE2) |
| `.hwpx` | HWPX (KS X 6101) |

## Editing

- Page numbering, section breaks and preview are supported.
- Compatible with official-document headers, headers and footers, footnotes and endnotes, bookmarks and the double-line approval-box table layout.
- The editor's own shortcuts are listed in [Keyboard shortcuts](/en/reference/shortcuts/#hangul-editor).

## Opening and saving

- An encrypted HWP asks for the password before opening, and the password is not stored. There is no way to save with a password. A document opened with a password never overwrites the original, and the app asks before saving it without one.
- The editor opens files up to 64 MiB.
- A Hangul document can be exported as a searchable PDF that keeps the page layout.
- When another format is converted to `.hwp`, the engine writes HWPX, the editor engine serializes it to HWP, and the app reopens the result to check that it has pages before handing it over.

## Performance

The speed of HWP to PDF export is in the [performance summary](/en/#performance).
