---
title: BASE and BOARD
description: BASE, a relational database, and BOARD, an infinite canvas.
---

BASE and BOARD use EasyOffice's own formats. Saving writes an editing package that holds the whole model, and reopening it lets you carry on editing as it was.

## BASE

![The BASE window showing an imported task list as a datasheet](shot:base)

A relational database with tables, relations, formulas and several views. The editing package extension is `.eobase`.

- A database holds up to 32 tables. There are nine field types: text, number, select, multi-select, date, checkbox, URL, relation to another table (including rollup sum) and `{field}` formulas.
- Data validation checks required values, number ranges, string length, allowed choices, `http` and `https` URLs, and related records.
- Filters (AND/OR, 12 operators), multi-key sorting and grouping run in one pass.
- Three views stay in sync live: datasheet, drag-and-drop card board and monthly schedule.
- Undo and redo, window autosave and print preview are included.
- Importing CSV, TSV and XLSX offers `New table`, `Append` and `Overwrite`. Values that look like formulas are neutralized to block CSV formula injection. An import is refused when no columns match or the conversion truncated data.
- Export goes to XLSX (a workbook holding several tables), UTF-8 BOM CSV and TSV.

## BOARD

![The BOARD canvas with shapes, connectors and a chart](shot:board)

An infinite canvas for shapes, text, pictures, charts and connectors. The editing package extension is `.eoboard`.

- On a canvas that zooms from 25% to 400% with `Fit all`, place six kinds of shapes (rectangle, rounded rectangle, ellipse, diamond, right arrow, callout), text, PNG and JPEG pictures and five kinds of charts (clustered column, clustered bar, line, pie, scatter).
- The style bar of the selected element changes fill and line color, line width and a label.
- Several nodes and the connectors between them copy, paste and duplicate together (`⌘/Ctrl+C`, `V`, `D`).
- Connectors are either right-angle or curved, and moving a node reroutes them live around obstacles.
- Element analysis reports connected groups, start, end and isolated elements, cycles, the most connected element and the canvas extent.
- Landscape A4 printing, print preview and pure vector PDF export are supported.
