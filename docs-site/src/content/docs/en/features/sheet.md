---
title: Sheet
description: A spreadsheet with 314 built-in functions, pivots, charts and conditional formatting.
---

The sheet window opens and saves XLSX, XLS, ODS, CSV and TSV. The grid handles 1,048,576 rows by 16,384 columns with virtual scrolling.

![The sheet window with a table, SUM formulas and a bar chart](shot:sheet)

## Editing

- Select a cell and type to overwrite its content. `F2` or a double click edits the cell.
- Move with `Enter`, `Tab` and the arrow keys. Select a range with `Shift` or by dragging.
- `Ctrl+C`, `Ctrl+X` and `Ctrl+V` exchange TSV with the system clipboard. Relative A1 references in formulas shift to the pasted position.
- The status bar shows the sum, average, count, minimum and maximum of the selection.
- Drag a column header to change its width.

## Formulas

There are 314 built-in functions: math and trigonometry with conditional aggregation, statistics, logic and information, lookup and reference, text, financial, and date and time. Circular references and formula errors come back as error values and never stop the app.

`F9` recalculates all sheets and `Shift+F9` the current sheet. When saving to XLSX, formula cells carry their calculated result and the file asks to be recalculated when opened.

## Formatting and data tools

- Font, bold, italic, underline, strikethrough, size and color, fill, four-sided borders, horizontal and vertical alignment, wrapping, text direction (−90° to 90°) and number formats
- Column width, row height, merge, freeze panes and outline grouping
- Sheet and workbook protection
- Conditional formatting, data validation, auto filter and sorting

## Pivots and charts

- Pivot tables support several rows and columns, report filters and several value aggregations (sum, average, count, minimum, maximum). `Alt+F5` refreshes, and slicers filter across tables. They round-trip through XLSX.
- There are 10 chart types: column, bar, line, pie, scatter, doughnut, radar, bubble, stock and combo. They round-trip through XLSX.
- Sparklines round-trip through XLSX and ODS.

## CSV and TSV

RFC 4180 applies. Reading accepts UTF-8, UTF-16 (BOM) and CP949. Writing adds a UTF-8 BOM and writes only the first sheet, as calculated values. Formulas, formatting and column widths do not survive in CSV.
