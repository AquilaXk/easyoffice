---
title: Supported formats
description: A summary of what each of the 20 formats reads, writes and keeps, and the input limits.
---

This page summarizes the repository's [format support](https://github.com/AquilaXk/easyoffice/blob/main/docs/format-support.md) document (in Korean). The full tables with their sources are there.

The terms mean the following.

- **Round-trip preservation**: what survives when you open a file and save it in the same format.
- **Warn-only items**: opening or saving is not refused. The kind and number of what was left out are shown in the status bar and in the response warnings.
- **Rejection limit**: a limit that, once exceeded, makes the whole file rejected.

## The 20 formats

| Category | Extensions | Specification |
| --- | --- | --- |
| Document | `.docx`, `.doc`, `.odt`, `.rtf`, `.md`, `.txt` | OOXML WordprocessingML, OLE2 compound file (`.doc`), ODF Text, RTF, CommonMark, UTF-8 text |
| Hangul | `.hwp`, `.hwpx`, `.hwt`, `.hwtx` | HWP 5.0 (OLE2), HWPX (KS X 6101) |
| Sheet | `.xlsx`, `.xls`, `.ods`, `.csv`, `.tsv` | OOXML SpreadsheetML, OLE2 BIFF8, ODF Spreadsheet, RFC 4180 |
| Slide | `.pptx`, `.ppt`, `.ppsx`, `.odp` | OOXML PresentationML, OLE2 compound file (`.ppt`), ODF Presentation |
| PDF | `.pdf` | PDF ISO 32000 |

There is also `.pages` (read, experimental write) and EasyOffice's own editing packages `.eobase` (BASE) and `.eoboard` (BOARD).

## Limits shared by every format

| Item | Value |
| --- | --- |
| Source size on open | 10 MiB (64 MiB for the Hangul editor window) |
| IPC body | 16 MiB |
| Bytes one document may expand to | 256 MiB |
| ZIP container | 4,096 entries, 128 MiB per entry, 512 MiB in total, compression ratio 100:1. Path traversal, NUL and drive letters are rejected |
| XML | `<!ENTITY`, `<!DOCTYPE` and external DTDs are rejected. 6 million events, nesting depth 1 million |
| OLE2 | FAT, DIFAT, MiniFAT and directory cycles, and sectors shared between streams, are rejected. 4,096 directory entries, 524,288 HWP records. HWP encrypted and distribution bits are rejected |
| Saving | Before saving, the app checks that the next engine to open the file would accept it |

## Documents

| Format | Reads | Writes and keeps |
| --- | --- | --- |
| DOCX | Body text, character and paragraph formatting, lists, columns and section breaks, tables, pictures, text boxes, equations, fields, bookmarks, styles, headers and footers, footnotes and endnotes, comments, tracked changes | Writes. Round-trips the items on the left |
| ODT | Body text, character and paragraph formatting, lists, tables, pictures, footnotes and endnotes, comments, tracked changes | Writes. Core formatting round-trips. Fields, bookmarks and table header rows are not written |
| RTF | Character formatting, line spacing, alignment, lists, tables. Several code pages | Writes. Keeps character formatting, line spacing, alignment, headings and lists. A code page without a table is warned about once |
| `.pages` | Body text, character and paragraph formatting, headings 1 to 6, lists, tables, pictures, footnotes and endnotes, headers and footers, hyperlinks, tracked changes, equations, chart import | Experimental write. Overwriting the original in place is refused. The old `index.xml` layout and encrypted documents are rejected |

## Hangul

| Format | Reads | Writes and keeps |
| --- | --- | --- |
| HWP 5.0 | The editor opens it. An encrypted document asks for the password first, and the password is not stored | The editor saves it. There is no save with a password |
| HWPX KS X 6101 | The editor and the engine reader. Shape text boxes, grouped objects, WordArt, captions, equations, pictures in table cells, footnotes and endnotes | Writes. Keeps multilevel lists and numbering, merged table cells, extended character formatting, and stores the same picture once |

The limits are 64 MiB for the editor, 10 MiB for a converter source and 50 MiB for a converted HWPX target. The engine rejects encrypted and distribution-only HWP files.

## Sheets

| Format | Reads | Writes and keeps |
| --- | --- | --- |
| XLSX | Values, formulas, cell formatting, tables, filters, names, protection, hyperlinks, conditional formatting, validation, 10 chart types, sparklines, pivots, slicers, floating pictures, comments, the 1904 date system | Writes. Stores cached formula values and asks for recalculation on open. Round-trips the items on the left. Pivot calculated fields and date-grouping fields are not saved, and their count is reported |
| XLS | BIFF8. Several sheets, formatting, links | Writes. Formulas are stored as calculated values. Charts, pictures, comments, pivots and slicers are not saved, and their counts are reported |
| ODS | Values, formulas, formatting, sparklines, tables (database ranges), filters, conditional formatting, protection, names, the 1904 date system | Writes. Charts, pictures, comments, pivots and slicers are not saved, and their counts are reported. Limits of 200,000 cells, 1,048,575 rows and 16,383 columns |
| CSV, TSV | RFC 4180. UTF-8, UTF-16 (BOM), CP949 | UTF-8 BOM, first sheet only. Only values remain. Beyond 1,000,000 rows by 16,384 columns or 2,000,000 cells the file is rejected |

## Slides

| Format | Reads | Writes and keeps |
| --- | --- | --- |
| PPTX, PPSX | Text boxes, shapes, pictures, audio and video, tables, 10 chart types, WordArt, equations, speaker notes, master layouts, 9 transitions, custom size, guides, groups, backgrounds, handout headers and footers, animation | Writes. Round-trips the items on the left. `.ppsx` keeps the slide show content type |
| ODP | The same core model as PPTX | Writes. Motion paths, triggers, WordArt and equations are not written to ODP, and a save warning reports them |

The limits are 2,000 slides, 256 objects per slide, 8,192 objects per deck, tables of 64 by 32, charts of 16 series by 512 points and 128 MiB of pictures in total. Media is limited to 8 MiB per file and 10 MiB per deck.

## PDF

| Format | Reads | Writes and keeps |
| --- | --- | --- |
| PDF ISO 32000 | The PDF studio opens it while preserving the original objects. Encrypted PDFs are refused for editing | Keeps pictures, fonts, layout, links, bookmarks, interactive forms, annotations, hidden layers, page labels, attachments and XMP. The same input produces the same bytes on every operating system |

## BASE and BOARD

| Format | Content | Limits |
| --- | --- | --- |
| `.eobase` | Tables, fields, relations, formulas and view settings. CSV, TSV and XLSX table import | Package 10 MiB. Import: file 10 MiB, 10,000 records, 64 fields, 64 sheets, 8,192 characters per cell |
| `.eoboard` | Shapes, text, pictures, charts, connectors and styles. PDF is an export | Package 10 MiB. 512 nodes, 1,024 connectors, 512 picture parts |

A package that does not match is rejected as a whole. It is never opened in part.
