---
title: Keyboard shortcuts
description: Keyboard shortcuts for the shell, document, sheet, slide, board and the Hangul editor.
---

macOS uses ⌘ (Command) and Windows and Linux use Ctrl. The "Windows / Linux" column gives the Ctrl form of the same action. The source is the repository's [keyboard shortcuts](https://github.com/AquilaXk/easyoffice/blob/main/docs/keyboard-shortcuts.md) document (in Korean).

## Shell

These work in every window (document, Hangul, sheet, slide, database, board, PDF). "Desktop app only" marks keys that are bound only in the installed app.

| Action | macOS | Windows / Linux | Note |
| --- | --- | --- | --- |
| Open | ⌘O | Ctrl+O | |
| New | ⌘N | Ctrl+N | Desktop app only |
| Close window | ⌘W | Ctrl+W | Desktop app only |
| Quit | ⌘Q | Ctrl+Q | Desktop app only |
| Save | ⌘S | Ctrl+S | |
| Save As | ⇧⌘S | Ctrl+Shift+S | |
| Recent documents | ⌥⌘O | Ctrl+Alt+O | |
| Undo | ⌘Z | Ctrl+Z | |
| Redo | ⇧⌘Z | Ctrl+Y, Ctrl+Shift+Z | |
| Cut / Copy / Paste | ⌘X / ⌘C / ⌘V | Ctrl+X / Ctrl+C / Ctrl+V | |
| Command palette | ⌘/ | Ctrl+/ | Outside input fields, `/` alone also opens it |
| Hyperlink | ⌘K | Ctrl+K | Document, sheet and slide windows |
| Find | ⌘F | Ctrl+F | |
| Go to | ⌃G | Ctrl+G | Sheet window. The Control key on macOS |
| Replace | ⌃H | Ctrl+H | Document, sheet, slide, BASE. The Control key on macOS |
| Bold | ⌘B | Ctrl+B | |
| Italic | ⌘I | Ctrl+I | |
| Underline | ⌘U | Ctrl+U | |
| Subscript | ⌘= | Ctrl+= | Only inside the document editing area |
| Superscript | ⇧⌘= | Ctrl+Shift+= | Only inside the document editing area |
| Zoom in | ⌘= | Ctrl+=, Ctrl+Shift++ | |
| Zoom out | ⌘- | Ctrl+- | |
| 100% zoom | ⌘0 | Ctrl+0 | |
| Toggle light and dark | ⌥⌘D | Ctrl+Alt+D | |
| Open or close the copilot panel | ⇧⌘K | Ctrl+Shift+K | Adds a comment in a `.pages` window |
| Print | ⌘P | Ctrl+P | Desktop app |
| Toggle insert and overwrite | Insert | Insert | Outside input fields |

## Document

| Action | macOS | Windows / Linux | Note |
| --- | --- | --- | --- |
| Page break | ⌘Enter | Ctrl+Enter | |
| Copy format | ⇧⌘C | Ctrl+Shift+C | Desktop app only |
| Paste format | ⇧⌘V | Ctrl+Shift+V | |
| Cycle letter case | Shift+F3 | Shift+F3 | Not in `.pages` windows |

## `.pages` window

These work only in a `.pages` document window.

| Action | macOS | Windows / Linux | Note |
| --- | --- | --- | --- |
| Fonts window | ⌘T | Ctrl+T | Desktop app only |
| Highlight | ⇧⌘H | Ctrl+Shift+H | |
| Bookmark | ⌥⌘B | Ctrl+Alt+B | |
| Show word count | ⇧⌘W | Ctrl+Shift+W | Desktop app only |
| Show invisible characters | ⇧⌘I | Ctrl+Shift+I | Desktop app only |
| Add comment | ⇧⌘K | Ctrl+Shift+K | Works instead of the copilot panel |

## Find and replace dialog

While the dialog is open, document shortcuts such as undo and bold do not act on the document.

| Action | Key |
| --- | --- |
| Next / previous match | Enter / Shift+Enter |
| Replace | Enter (in the replacement field) |
| Close | Esc |

The Hangul window keeps the editor's own keys (replace is Ctrl+F2).

## Tool dialogs

These apply while a tool dialog is open: PDF split and merge, highlighter, security check, document outline, About. Clicking outside the dialog does not close it.

| Action | Key |
| --- | --- |
| Close | Esc |
| Press the default button | Enter (outside input fields) |

## Sheet

The keys follow the physical keyboard, so they work with a Korean input method active, and they are skipped while a character is being composed.

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Format cells | ⌘1 | Ctrl+1 |
| Strikethrough | ⌘5 | Ctrl+5 |
| Fill down | ⌘D | Ctrl+D |
| Fill right | ⌘R | Ctrl+R |
| Insert current date | ⌘; | Ctrl+; |
| Insert current time | ⇧⌘; | Ctrl+Shift+; |
| AutoSum (Σ) | ⌥= | Alt+= |
| Paste special | ⌥⌘V | Ctrl+Alt+V |
| Copy format (desktop app only) | ⇧⌘C | Ctrl+Shift+C |
| Paste format | ⇧⌘V | Ctrl+Shift+V |
| Toggle formula display | ⌃\` | Ctrl+\` |
| Insert comment | Shift+F2 | Shift+F2 |
| Paste name | F3 | F3 |
| Refresh pivot table | ⌥F5 | Alt+F5 |
| Recalculate all sheets | F9 | F9 |
| Recalculate current sheet | Shift+F9 | Shift+F9 |
| Create table (desktop app only) | ⌘T | Ctrl+T |
| Next / previous sheet | ⌥→ / ⌥←, ⌃PageDown / ⌃PageUp | Ctrl+PageDown / Ctrl+PageUp |
| Extend / shrink sheet group selection | ⌥⇧→ / ⌥⇧←, ⌃⇧PageDown / ⌃⇧PageUp | Ctrl+Shift+PageDown / Ctrl+Shift+PageUp |
| Select entire column | Ctrl+Space | Ctrl+Space |
| Select entire row | Shift+Space | Shift+Space |
| Toggle auto filter | ⇧⌘L | Ctrl+Shift+L |
| Fill the selected range with the entry | ⌘Enter | Ctrl+Enter |

## Slide

Object keys are not captured while you are in an input field, the speaker notes or inline editing.

| Action | Key |
| --- | --- |
| Slide show from the beginning | F5 |
| Slide show from the current slide | Shift+F5 |
| Move slide up / down (in the thumbnail list) | Alt+↑ / Alt+↓ (⌥↑ / ⌥↓ on macOS) |
| Delete slide (in the thumbnail list) | Delete |
| Cut / copy / paste / duplicate object | ⌘X / ⌘C / ⌘V / ⌘D (Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D) |
| Group / ungroup objects | ⌥⌘G / ⇧⌥⌘G (Ctrl+G / Ctrl+Shift+G on Windows and Linux) |
| Copy / paste object format | ⇧⌘C / ⇧⌘V (Ctrl+Shift+C / Ctrl+Shift+V) |

The keys used during a slide show are in [Slide](/en/features/slide/#show-and-presenter-view).

## Board

| Action | Key |
| --- | --- |
| Cut / copy / paste / duplicate the selection and its inner connectors | ⌘X / ⌘C / ⌘V / ⌘D (Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D) |
| Delete the selection | Delete / Backspace |

## macOS menu bar

The accelerators bound in the macOS menu bar are the same as in the tables above. Windows and Linux use the menu row inside the app window, so edit keys such as copy are handled by the editor.

## Hangul editor

These keys are handled by the HWP and HWPX editor itself and work only while the editor has input focus. In the table Ctrl means ⌘ and Alt means ⌥ on macOS. They work with a Korean input method active, on the same physical keys. Only the main entries are listed.

| Category | Action | Key |
| --- | --- | --- |
| Edit | Select all | Ctrl+A |
| Edit | Delete | Ctrl+E |
| Edit | Copy shape | Alt+C |
| File | New document | Alt+N |
| Format | Character shape | Alt+L |
| Format | Paragraph shape | Alt+T |
| Format | Style | F6 |
| Format | Increase / decrease font size | Alt+Shift+E / Alt+Shift+R, Ctrl+] / Ctrl+[ |
| Format | Decrease / increase line spacing | Alt+Shift+A / Alt+Shift+Z |
| Format | Decrease / increase character width | Alt+Shift+J / Alt+Shift+K |
| Format | Decrease / increase letter spacing | Alt+Shift+N / Alt+Shift+W |
| Align | Left | Ctrl+Shift+L |
| Align | Justify | Ctrl+Shift+M |
| Align | Right | Alt+Shift+H |
| Align | Center | Alt+Shift+C |
| Align | Distribute | Alt+Shift+D |
| Page | Page setup | F7 |
| Page | Page break | Ctrl+Enter |
| Page | Column break | Ctrl+Shift+Enter |
| Page | Column setup | Ctrl+Alt+Enter |
| Search | Find | Ctrl+F |
| Search | Find and replace | Ctrl+F2 |
| Search | Find again | Ctrl+L |
| Search | Go to page | Alt+G |
| Insert | Symbols | Alt+F10 |
| Table | Add row / column | Alt+Enter |
| Table | Delete row / column | Alt+Delete |
| Table | Add column to the left | Alt+Insert |
| Table | Block average | Ctrl+Shift+A |
| Table | Block product | Ctrl+Shift+P |
| View | Toolbox | Ctrl+F1 |

The keys that pass from the Hangul editor to the app are open, new, close, quit, save, Save As, recent documents and print. The command palette (Ctrl+/) and hyperlink (Ctrl+K) are not passed on, and the editor handles them with its own keys.
