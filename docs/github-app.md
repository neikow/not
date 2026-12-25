# Connecting GitHub

The server acts as a GitHub App that you register yourself, so no keys are shared between servers. It
brings in issues and review requests as tasks.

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

On the app's page, copy the **Client ID**, then generate a **client secret** (copy it right away). The
server needs no private key: it only acts as you, never as the app itself. If you made
one, the downloaded `.pem` file can be deleted, though GitHub
[doesn't let you remove an app's only key](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/managing-private-keys-for-github-apps).

## 3. Give them to the server

Set these in the server's environment, beside `NOT_DB_KEY`:

| Variable | Value |
| --- | --- |
| `NOT_GITHUB_CLIENT_ID` | The client ID |
| `NOT_GITHUB_CLIENT_SECRET` | The client secret |
| `NOT_GITHUB_WEBHOOK_SECRET` | The webhook secret from step 1 |

`NOT_PUBLIC_URL` must be set too, to the address used in step 1. If only some of the three are set,
or it isn't, the server doesn't start, and says what is missing.

The client secret and the webhook secret are secrets: keep a copy in a password manager, and never commit
them. Set `NOT_DB_KEY` as well: your GitHub sign-in is kept in the server's database, encrypted only with it.

## 4. Install and connect it

1. Choose **Install App** on the app's page, and the repositories it may see. GitHub then sends you to your
   server.
2. There, or later under **GitHub** beside Sign out in the web pages, choose **Connect GitHub**. That's needed
   even after installing: the server only accepts a sign-in that was started from its own page, or from the
   Android app (**Settings → GitHub**), which can do this step and the next too.
3. Your repositories are listed. Choose those where every open issue should come in, not only yours.

Open issues assigned to you come in as tasks tagged `#github`, and so does every open issue of the repositories you
chose. They are completed by closing the issue on GitHub; tap GitHub's mark on a task to go there, or to unlink
it and make it a normal task ([ADR 0039](adr/0039-tasks-linked-to-github-issues.md)).

Pull requests waiting for your review come in too, from every repository the app is installed on: those that ask you
by name, not a team you're in, and not drafts. They are completed when you review, or when nobody waits for it
anymore ([ADR 0042](adr/0042-reviews-as-tasks.md)).

Issues assigned to you and reviews asked of you in public repositories without the app come in too. GitHub doesn't tell
the server about changes there, so they take up to 15 minutes
([ADR 0044](adr/0044-public-repositories-without-the-app.md)).

You can also make an issue from a task: **Create GitHub issue** under More on Android, in a task's info or menu on the
Mac, or on its web page. It shows what will be published, and whether the repository is public, before anything is
sent. The issue is opened under your name and assigned to you, and the task follows it
([ADR 0045](adr/0045-issues-from-tasks.md)).

**Disconnect GitHub** forgets your sign-in on the server and takes the app's access back; the app stays
installed until you uninstall it at GitHub. Tasks from GitHub stay, as normal ones.

## 5. Private repositories without the app

Where you can't install the app, such as in an organization, there are two ways:

- **Make the app [public](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/making-a-github-app-public-or-private)**,
  so that the organization's owners can install it. Everything above then works there too.
- **Give the server a personal access token**, on its GitHub page or in **Settings → GitHub** on Android. It brings in the
  issues assigned to you and the reviews asked of you, within 15 minutes. Those repositories don't get "All open
  issues", and no issues can be opened there ([ADR 0049](adr/0049-a-token-for-other-private-repositories.md)).

Prefer a [fine-grained token](https://github.com/settings/personal-access-tokens/new?name=not&issues=read&pull_requests=read):
choose the organization as the resource owner, pick the repositories, and leave the permissions at Issues and Pull requests,
read-only. It covers one owner, and the organization may have to approve it: until then it finds nothing.

A [classic token](https://github.com/settings/tokens) with the `repo` scope covers every repository you can access, but can
also change their code. Use it only if a fine-grained one isn't allowed, or you need several organizations.

When the token expires, the GitHub page says so and asks for a new one. Removing it there doesn't delete it at GitHub.

## More

GitHub's own pages: [registering an app](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/registering-a-github-app),
[the callback URL](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/about-the-user-authorization-callback-url),
[events and their permissions](https://docs.github.com/en/webhooks/webhook-events-and-payloads),
[expiring tokens](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/refreshing-user-access-tokens).
