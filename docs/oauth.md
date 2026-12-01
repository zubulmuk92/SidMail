# Browser sign-in (OAuth) for Microsoft and Google

Outlook / Hotmail / Microsoft 365 no longer accept passwords over IMAP: SidMail must sign in through the browser. Gmail can use either an app password or browser sign-in. Both require an application registered with the provider. Without it, the app still works with passwords and app passwords; the "Sign in with…" button simply does not appear.

SidMail reads the identifiers at launch from environment variables, or at build time (the release workflow passes them from GitHub secrets):

| Variable | Provider |
|---|---|
| `SIDMAIL_MS_CLIENT_ID` | Microsoft |
| `SIDMAIL_GOOGLE_CLIENT_ID` | Google |
| `SIDMAIL_GOOGLE_CLIENT_SECRET` | Google (required by Google even for desktop apps; not actually secret) |

## Microsoft (free)

1. Sign in to the [Microsoft Entra admin center](https://entra.microsoft.com) > App registrations > New registration.
2. Name: SidMail. Supported account types: "Accounts in any organizational directory and personal Microsoft accounts".
3. Redirect URI: platform "Public client/native (mobile & desktop)", value `http://localhost`. Any port is accepted for localhost.
4. In Authentication, set "Allow public client flows" to Yes.
5. In API permissions > Add a permission > APIs my organization uses > "Office 365 Exchange Online", delegated permissions `IMAP.AccessAsUser.All` and `SMTP.Send`. Also add Microsoft Graph `offline_access`, `openid`, `email`, `profile`.
6. Copy the "Application (client) ID" into `SIDMAIL_MS_CLIENT_ID`.

No client secret is needed: SidMail uses PKCE.

## Google

1. In the [Google Cloud console](https://console.cloud.google.com), create a project, enable the Gmail API.
2. OAuth consent screen: External, add the scope `https://mail.google.com/`.
3. Credentials > Create credentials > OAuth client ID > Desktop app.
4. Copy the client ID and client secret into the variables above.

Important: `https://mail.google.com/` is a restricted scope. Until the app passes Google's verification (which includes a paid security assessment), only test users you list (up to 100) can sign in, and they see a warning screen. For a personal or small-scale build this is fine; for a public release, app passwords remain the simplest option for Gmail users.
