---
title: Copilot
description: A chat panel that connects to the AI model server you register.
---

The copilot is a chat panel on the right side of the window. No model is built into the app. It connects to the AI model server you register and helps with your document work. Open and close it with `⇧⌘K` (`Ctrl+Shift+K` on Windows and Linux).

![The copilot panel open beside a document](shot:copilot)

## Where it works

The same panel is available in the seven windows: document, Hangul, sheet, slide, BASE, BOARD and PDF. You can resize it between 280px and 520px.

## Two modes

- `Edit` mode changes the document for you. Changes are shown first, not applied at once. Choose `Replace`, `Insert below` or `Discard`, and for a new draft `Keep` or `Discard`. One step of undo is available after applying.
- `Ask` mode reads the document and only answers. The PDF window has only Ask mode, and chips such as `[page 1]` in an answer jump to that page.

## What it can do

- Document: editing with inline formatting and tables, `Visualize as table` for a selection, and optional text prediction accepted with `Tab`
- Sheet: tables, pivots, conditional formatting, sorting and filters, row and column structure, comments
- Hangul: bulk paragraph editing
- BASE: fields, records and views
- BOARD: generating graphs with right-angle connectors
- After an edit it checks the screen again and fixes formula errors that the edit introduced.

## Privacy

- Before anything goes to a remote server, personal data is replaced with placeholders locally, and restored when the answer comes back.
- API keys are kept in memory only.

The network use is summarized in [Privacy and offline](/en/project/privacy/).
