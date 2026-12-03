---
title: Privacy and offline
description: All document processing runs locally. The network is used only for copilot requests and the update check.
---

EasyOffice is built to work offline. Everything from opening a document to saving, converting and printing runs on your computer. The network is used in two places only.

## Where the network is used

### Copilot requests

Requests go to the AI model server you registered, and only when you use the copilot. No model is built into the app. If you do not use the copilot, this connection is never made.

- Before anything goes to a remote server, personal data is replaced with placeholders locally, and restored when the answer comes back.
- API keys are kept in memory only.

See [Copilot](/en/features/copilot/) for the details.

### Update check

After the app starts, it looks up the latest release information on GitHub in the background, at most once a day.

- The request carries no document or user information. The user agent is just `EasyOffice/<version>`.
- It connects over HTTPS only, follows no redirects, and gives up if there is no answer within 10 seconds.
- From the answer it reads only the release tag, the address and whether it is a draft or pre-release.
- The time of the last check is written to `update-check.json` in the app data folder. If the network fails, it does not try again the same day.
- You can turn the update notice off from the app menu.

## What works without a network

- Key-sentence summary, writing diagnosis, action-item extraction and document comparison do not talk to any outside server.
- The personal-data scrubber masks items such as resident registration numbers, phone numbers, email addresses, credit cards and bank accounts locally.
- The editor of an installed Windows build works without a local HTTP server, a browser or a network connection. You choose where to save with the operating system's save dialog.

## Safeguards when opening a document

These are the security rules for opening files you do not trust. Each one rejects the whole file when a limit is exceeded (Fail-Closed).

- ZIP-based and OLE2 formats are checked for entry count, entry size, total uncompressed size and compression ratio before any memory is allocated.
- Entries with `..` or a leading `/` in the path, and symbolic links that point outside the work area, are rejected at once.
- XML parsing blocks external DTDs and external entities as a defense against XXE.
- The format is confirmed from the magic bytes at the start of the file, not from the extension alone.
- Corrupted headers, unsupported encryption and broken streams come back as explicit errors. The app never opens part of a file or makes up a result.

Please report security problems privately. How to do that is described in [Reporting issues](/en/project/bug-reports/).
