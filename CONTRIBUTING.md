# Contributing to SidMail

Bug reports, provider presets, translations and pull requests are welcome. For anything larger than a fix, please open an issue first so we can agree on the approach.

## Running in development

Requirements: Node.js 22+, Rust (stable), and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

1. Build the interface, then start the app (test build):

   ```sh
   npm ci
   npm run dev
   ```

   The test build keeps its data in a separate folder (`SidMail-dev`) and does not share the installed app's keychain entries, so both can run side by side. It never registers itself at system startup and never checks for updates.

2. To skip the sign-in screen, an account can be read from a `.env` file (see `.env.example`; the file is ignored by git):

   ```powershell
   $env:SIDMAIL_ENV = "$PWD\.env"; npm run dev
   ```

   The local server address is printed in the console: open it in a browser to debug the interface.

The interface is embedded in the executable. After changing `web/src`, run `npm run build` again (the test build reloads the files of `dist/` at launch).

## Checks

```sh
npm run typecheck
npm run check:i18n      # every visible sentence has an English translation
npm test                # engine unit tests
```

Full integration test (send, receive, threads, search, drafts, snooze, follow-ups, invitation replies) against a disposable [GreenMail](https://greenmail-mail-test.github.io/greenmail/) server:

```sh
docker run -d --name greenmail -p 3025:3025 -p 3143:3143 -p 3465:3465 -p 3993:3993 \
  -e GREENMAIL_OPTS="-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.users=test:secret@example.com" \
  greenmail/standalone:2.1.2
SIDMAIL_IT=1 cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture
```

GitHub CI runs all of the above on every push and pull request.

## Code conventions

- Comments and the reference strings of the interface are written in French (the project started as a French app); English is fine in pull requests, issues and commit messages.
- Keep changes small and focused, and add a test when you touch parsing, message building or search.
- Never commit a real mailbox address, password or message content, including in test fixtures.

## Adding a provider

Known settings live in `src-tauri/src/server/providers.rs` (`PRESETS`): domains, servers, sign-in type, and whether the server files sent mail into "Sent" by itself (`sent_copy`; leave `None` when unsure, it is detected on the first send). A provider missing from the list is often found automatically through Thunderbird's public database.

## Translations

French is the reference language in the code: every visible text goes through `t('…')` (interface, `web/src/i18n.ts`) or `tr("…", "…")` (engine, `src-tauri/src/server/i18n.rs`). English translations of the interface are in `web/src/i18n/en.ts`, keyed by the French sentence. A sentence missing from a dictionary is shown in French. To add a language, create a dictionary on the same model.

## Releasing

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. Push a `vX.Y.Z` tag: the release workflow builds the Windows, macOS and Linux installers, signs the update packages and prepares a draft release.
3. Publish the draft. Installed copies find the new version through `latest.json` attached to the latest published release.

The workflow needs the `TAURI_SIGNING_PRIVATE_KEY` repository secret (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the key has a password). The matching public key is `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. Losing the private key means installed copies can no longer update themselves.
