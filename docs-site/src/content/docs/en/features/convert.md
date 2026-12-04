---
title: Conversion
description: Conversion between 20 formats, and batch conversion.
---

Conversion turns one file into another format across the 20 supported formats, and batch conversion handles many files at once. `.pages` is also a conversion target. The list of formats is in [Supported formats](/en/reference/formats/).

![The format converter after turning a Markdown file into DOCX](shot:convert)

## What conversion does

- It identifies the format from the magic bytes at the start of the file, not from the extension.
- Before saving it reads the result back and checks that the next engine to open it would accept it. A result that does not read back is not returned.
- Elements the target format cannot hold are not dropped silently. The kind and the number are reported as warnings.
- A file over a limit is rejected as a whole, never converted in part.

## Per-format notes

- Converting to `.hwp` has the engine write HWPX, the editor engine serialize it to HWP, and the app reopen the result to check that it has pages before handing it over.
- Saving to `.xls` stores formulas as calculated values and reports how many. Charts, pictures, comments, pivots and slicers are not saved, and their counts are reported.
- CSV and TSV keep values only. Only the first sheet is written, and the names and number of the sheets left out are reported. Files beyond 1,000,000 rows by 16,384 columns or 2,000,000 cells are rejected, not truncated.
- The [PDF](/en/features/pdf/) window opens PDFs while keeping their original objects. Documents, sheets and slides export to PDF, and a PDF can become an editable document or slides.

## Open size limits

The converter opens sources up to 10 MiB. The Hangul editor window opens files up to 64 MiB.
