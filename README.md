<p align="center"><img src="web/public/logo.png" width="140" alt="SidMail logo"></p>

# SidMail

[![CI](https://github.com/zubulmuk92/SidMail/actions/workflows/ci.yml/badge.svg)](https://github.com/zubulmuk92/SidMail/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

A fast, lightweight desktop mail client for any IMAP mailbox. The engine is written in Rust (Tauri), the interface in React. The mail engine itself uses about 7 MB of RAM.

Available in English and French (follows the system language, can be changed in Settings).

## Supported mail services

SidMail speaks IMAP and SMTP, so it works with almost any mailbox. Type your address and the servers are found for you.

| Service | Status | Sign in with |
|---|---|---|
| Free | ✅ Tested daily | your password |
| Orange / Wanadoo, SFR, La Poste | 🟡 Built-in settings | your password |
| GMX, WEB.DE, Zoho, Infomaniak | 🟡 Built-in settings | your password |
| Gmail | 🟡 Built-in settings | an [app password](https://myaccount.google.com/apppasswords) |
| Yahoo, AOL, iCloud, Fastmail, Yandex | 🟡 Built-in settings | an app password |
| Proton Mail | 🟡 Built-in settings | [Proton Mail Bridge](https://proton.me/mail/bridge) running on the same computer |
| Any other IMAP mailbox (OVH, Gandi, your company, self-hosted…) | 🟡 Auto-detected or manual settings | your password |
| Outlook, Hotmail, Live, Microsoft 365 | 🔴 Not in the official builds yet | browser sign-in only, see below |

- ✅ used every day on a real mailbox. 🟡 settings are built in and the engine is tested against a standard IMAP/SMTP server, but nobody has confirmed it on a real account yet: [reports are welcome](https://github.com/zubulmuk92/SidMail/issues).
- Microsoft no longer accepts passwords for these accounts: they need browser sign-in (OAuth), which requires an application registered with Microsoft. The code is there, but the official installers do not include the identifiers yet. You can build SidMail with your own, see [docs/oauth.md](docs/oauth.md). The same goes for the optional "Sign in with Google" button.
- POP3 and Exchange (EWS, ActiveSync) are not supported.

![Inbox with new-sender and deadline badges, and an invoice opened with its deadline and amount](docs/screenshots/inbox-light.png)

| Conversation summary and private note | Inbox cleanup, sender by sender |
|---|---|
| ![Summary of a conversation by the optional assistant, with a private note above it](docs/screenshots/assistant-summary.png) | ![Inbox cleanup dialog listing senders by volume](docs/screenshots/cleanup.png) |

| Writing a message (dark theme) | Reading pane at the bottom (sepia theme) |
|---|---|
| ![Composer with rich text](docs/screenshots/compose-dark.png) | ![Conversation with the reading pane at the bottom](docs/screenshots/reading-pane-sepia.png) |

![Automatic rules in the settings](docs/screenshots/settings-rules.png)

Screenshots show a demo mailbox with fictional messages; the summary comes from a simulated model.

## Features

- **Automatic setup**: servers are found from your address (built-in list, Thunderbird ISPDB, provider autoconfig, MX lookup), with manual settings for everything else.
- **Several accounts**, with a unified inbox ("All inboxes") and a sender picker when composing.
- **All mail**: every folder of an account in one list, newest first, each message tagged with its folder (trash, junk, drafts and sent left out).
- **Sorted inbox**: People / Newsletters / Notifications tabs.
- **Instant navigation**: folders and messages you have seen open without waiting, neighbours are preloaded.
- **Quick reply** at the bottom of a conversation, dark rendering of emails, resizable panes.
- **Conversations**: threads grouped in the list and shown together, your replies included.
- **Search everywhere** with the `Ctrl+K` command palette, and search operators (`from:`, `subject:`, `has:attachment`, `is:unread`, `before:`, `after:`).
- **Everyday comfort**: right-click menu on messages, saved searches, printing, forgotten-attachment warning, optional archive-after-reply, offline banner.
- **New-sender badge**: a message from someone who only started writing to you recently, and to whom you never wrote, is marked "New" in the list.
- **Inbox cleanup**: every sender ranked by volume, with unsubscribe, block and "move everything to the trash" in one click.
- **Deadlines and smart cards**: a due date mentioned in a message shows up in the list and can become a reminder; sign-in codes, parcel tracking numbers and invoice amounts are shown as cards. All detected locally by patterns.
- **Optional assistant** (off by default): summarise a conversation, suggest a reply, translate a message, rewrite the text you selected (fix, shorter, more formal, friendlier), search in plain language. It talks to a language model through the "chat completions" interface: a model running on your computer (Ollama, LM Studio…), or an online service with your own key if you choose so. Nothing is sent anywhere until you click an assistant button.
- **Priority senders**: flagged in the list and notified even during quiet hours.
- **Settings backup**: export and import rules, signatures, templates and appearance as a file (no password or key inside).
- **Mute a conversation** (its next messages are archived silently), **private notes** on a conversation, **quiet hours** for notifications.
- **Local copy**: the mailbox shows up instantly at launch, and messages you have already opened stay readable offline (kept on disk, capped at 400 MB per account).
- **Automatic rules** on incoming mail (move, trash, mark as read, star) and one-click "Block this sender".
- **Follow-up reminders**: get notified when a sent message is still unanswered after a few days.
- **Calendar invitations** shown as a card: accept, decline or answer "maybe" (the organiser gets a standard iCalendar reply), or add the event to your calendar.
- **Attachment viewer** for images and PDFs, per-sender sorting, message download (.eml), collapsible sidebar.
- **Undo send** and **scheduled send**, **snooze** ("remind me later"), **reply templates** with the recipient's name filled in.
- **Real-time** new mail (IMAP IDLE, polling fallback), native notification per message, unread badge on the tray and taskbar icons.
- **Privacy**: tracking pixels removed and counted, real link destination shown on hover with a warning on misleading links, remote images blocked by default, mail rendered in a sandboxed frame without scripts, passwords kept in the system keychain, no telemetry.
- **Rich editor**: headings, text colours, emojis, images inside the text, one signature per account.
- Contacts autocomplete, drafts autosave, customisable keyboard shortcuts (`?`), light, sepia, dark and pure black themes, accent colours, reading pane on the right or at the bottom.
- **Automatic updates** from GitHub Releases, signed and verified before install.

## Install

Download the installer for Windows, macOS or Linux from the [Releases page](https://github.com/zubulmuk92/SidMail/releases). The app then keeps itself up to date.

On Windows the app stays in the notification area when its window is closed, so scheduled sends, snoozes and notifications keep working; use "Quit" from the tray icon to stop it. It starts with the system by default (can be turned off in Settings).

## Build from source

Requirements: Node.js 22+, Rust (stable), and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
npm ci
npm run package        # installer in src-tauri/target/release/bundle/
```

Installers built with the updater enabled must be signed: set `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the key has one) before `npm run package`. Forks should generate their own key pair (`npx tauri signer generate`) and replace `plugins.updater.pubkey` and the endpoint in `src-tauri/tauri.conf.json`.

Development, contributing and tests: see [CONTRIBUTING.md](CONTRIBUTING.md).

## Project layout

```
src-tauri/
  src/lib.rs            window, tray, notifications, autostart, unread badge, updater
  src/badge.rs          unread badge drawing
  src/server/           mail engine, local HTTP API (127.0.0.1, per-launch secret token)
    config.rs           accounts, data folder, system keychain
    providers.rs        provider presets and server auto-detection
    imap.rs             IMAP sessions, server capabilities, folders, IDLE watcher
    messages.rs         message list, snippets, threads, search, reading
    mime.rs             MIME parsing and message building
    mailer.rs           SMTP sending, Sent copy, drafts
    oauth.rs            Microsoft / Google browser sign-in (OAuth 2 + PKCE, XOAUTH2)
    outbox.rs           undo send and scheduled send queue
    snooze.rs           snoozed messages
    rules.rs            automatic rules on incoming mail
    followups.rs        reminders for sent messages left unanswered
    senders.rs          new-sender detection and inbox cleanup
    insights.rs         deadlines, sign-in codes, parcels and invoices found in messages
    assist.rs           optional assistant (local or online language model)
    contacts.rs         address book built from mail
web/src/                interface (React + TypeScript, Vite)
```

## Security

The engine only listens on `127.0.0.1`, on a random port, and only answers the app window, which receives a secret token at each launch. Passwords and OAuth tokens are stored in the operating system keychain and never sent to the interface. Plain-text (unencrypted) connections are refused; a self-signed certificate is only accepted when explicitly enabled for a local bridge.

## License

Copyright (C) 2026 zubulmuk92

SidMail is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version. See [LICENSE](LICENSE).
