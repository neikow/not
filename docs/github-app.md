# Connecting GitHub

> **Not built yet.** The server code comes with [#111](https://github.com/neikow/not/issues/111). You can
> register the app now, but don't install it on a repository until your server supports it.

The server acts as a GitHub App that you register yourself, so no keys are shared between servers. It
will bring in issues and review requests as tasks ([#110](https://github.com/neikow/not/issues/110)).

You need a server that GitHub can reach over HTTPS. Below, `https://not.example.com` stands for its
address (`NOT_PUBLIC_URL`).

## 1. Register the app

Open [github.com/settings/apps/new](https://github.com/settings/apps/new), signed in as the account whose
repositories you want, and fill in:

| Field | Value |
| --- | --- |
| GitHub App name | Any name not taken on GitHub, up to 34 characters |
| Homepage URL | `https://github.com/neikow/not` |
| Callback URL | `https://not.example.com/github/callback`, with wildcard matching off |
| Expire user authorization tokens | On |
| Request user authorization (OAuth) during installation | On |
| Enable Device Flow | Off |
| Setup URL | Leave empty (not available with the authorization option on) |
| Webhook: Active | On |
| Webhook URL | `https://not.example.com/github/webhook` |
| Webhook secret | What `openssl rand -hex 32` prints |
| SSL verification | Enabled |
| Repository permissions | Issues: read and write. Pull requests: read-only. Metadata: read-only, if GitHub adds it. Nothing else |
| Organization and account permissions | None |
| Subscribe to events | Issues, Pull request, Pull request review |
| Where can this app be installed | Only on this account |

GitHub sends the events about installations and their repositories without subscribing.

Why these permissions: issues are written to create one from a task, under your name. Pull requests are
only read, for reviews waiting for you. The app never gets access to code.

## 2. Get its keys

On the app's page, copy the **Client ID**, then generate a **client secret** (copy it right away) and a
**private key** (a `.pem` file that downloads).

## 3. Give them to the server

Set these in the server's environment, beside `NOT_DB_KEY`:

| Variable | Value |
| --- | --- |
| `NOT_GITHUB_CLIENT_ID` | The client ID |
| `NOT_GITHUB_CLIENT_SECRET` | The client secret |
| `NOT_GITHUB_WEBHOOK_SECRET` | The webhook secret from step 1 |
| `NOT_GITHUB_PRIVATE_KEY` | The `.pem` file on one line: `base64 -i key.pem \| tr -d '\n'` |

All but the client ID are secrets: keep a copy in a password manager, and never commit them. Anyone with
the private key can act as the app wherever it is installed.

## 4. Install it

Once your server supports it, choose **Install App** on the app's page, and the repositories it may see.
GitHub then asks you to authorize it, so the server knows whose issues to bring in.

## More

GitHub's own pages: [registering an app](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/registering-a-github-app),
[the callback URL](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/about-the-user-authorization-callback-url),
[events and their permissions](https://docs.github.com/en/webhooks/webhook-events-and-payloads),
[expiring tokens](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/refreshing-user-access-tokens).
