---
title: Document
description: Edit DOCX, DOC, ODT, RTF, MD and TXT. Read .pages files and write them experimentally.
---

The document window is the word processor. It opens and saves DOCX, DOC, ODT, RTF, MD and TXT, and supports reading `.pages` files and writing them experimentally. What each format keeps on a round trip is in [Supported formats](/en/reference/formats/).

![The document window with a title, a paragraph and a bulleted list](shot:doc)

## Layout

- Paper sizes are A4, Letter and B5, in portrait or landscape. Columns run from 1 to 4, and the four margins are set separately.
- Paragraph style roles are title, heading 1 to 3, body, quote and official-document header. Alignment is left, center, right or justified.
- The outline and the table of contents are built from the heading paragraphs. Find and replace works on the body text.

## Tables

- Cell merge and split, and border styles (solid, double, dashed, diagonal, none).
- Formulas such as `=SUM(ABOVE)` and `=AVERAGE(ABOVE)` are calculated inside a table.
- Compatible with the double-line approval-box table layout used in Korean official documents.

## Review and references

- Footnotes and endnotes are numbered automatically and link both ways with the body text. They round-trip through DOCX and ODT and are written to HWPX.
- Comments and tracked changes round-trip through DOCX and ODT.
- Mail merge binds records to `{{field}}` placeholders to produce notices, contracts and official documents in bulk.
- Live document statistics show words, characters with and without spaces, paragraphs, tables and the number of 200-character manuscript pages.

## Formatting kept on save

Character formatting (bold, italic, underline, strikethrough, superscript, subscript), paragraph spacing before and after, alignment, heading level, lists (numbered, bulleted, checklist), PNG and JPEG pictures, tables (column widths, cell shading, per-side borders, pictures in cells) and headers and footers are saved.

## `.pages` documents

Reading covers body text, character and paragraph formatting, headings 1 to 6, lists, tables, pictures, footnotes and endnotes, headers and footers, hyperlinks, tracked changes, equations and chart import. Writing is experimental, and the original file is never overwritten in place. The old `index.xml` layout (before 2009) and encrypted documents are rejected.

## Offline smart tools

These work without talking to any outside server.

- Summary of key sentences
- Writing diagnosis
- Action-item extraction
- Comparison of two documents

The personal-data scrubber masks resident registration numbers, alien registration numbers, phone numbers, email addresses, credit cards (Luhn check), bank accounts, passports, driver's licenses and business registration numbers, and reports how many metadata items it removed.
