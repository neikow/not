# Privacy

Last updated: 24 December 2026.

not is a tasks, notes, habits and workouts app for Android and macOS. It's built so that your data
stays yours: it lives on your devices, and only goes where you send it.

## What not collects

Nothing. not has no analytics, no ads, no tracking, and no account. The developer receives no
data from the app.

## Crash reports

If not crashes, the next launch asks whether to report it. Reporting opens a GitHub bug report in
your browser with where the app stopped (code locations, no tasks or notes), which you read
before sending. Nothing is sent otherwise, and there is no crash-reporting service.

## Where your data lives

- **On your devices.** Tasks, notes, habits, workouts and settings are stored in the app's private
  storage on each device.
- **On your sync server, if you pair one.** Sync is optional. When you pair a device with a
  server, your data is sent to that server and kept there (encrypted at rest when the server is set
  up with a key), so your other devices can fetch it. It travels encrypted when the server's address
  starts with `https://`. The apps also accept `http://` addresses, for a server on your own machine or
  network: then nothing is encrypted on the way, and anyone on that network could read your data and
  the device's token. The server is one you (or someone you trust) run; the developer has
  no access to it.
- **With an AI agent, if you add one.** See below.
- **With GitHub, if you connect it.** See below.
- **In files you export.** Exports and backups go wherever you save them.

## AI agents

not has no AI of its own and sends nothing to one by itself. You can let an AI agent, such as Claude
Code, use your sync server: you make it a token in Settings → Sync or on the server.

- An agent can read and change all your tasks, notes and workouts, so only add agents you trust. It
  can't read your habits, see your devices, add new ones or share your lists.
- An agent added with version 0.6.1 has the same access as a paired device, to everything on the server,
  habits included, until you remove it and add it again.
- What it reads goes to whoever runs the agent and its AI model, under their privacy policy, not this
  one. The developer of not receives none of it.
- To stop its access, remove it from the devices in Settings → Sync. That doesn't delete what it has
  already read: for that, ask the company that runs it.

## GitHub

You can connect your sync server to GitHub, through a GitHub App that you register yourself. Without that, the
server never contacts GitHub.

- The server then asks GitHub who you are and which repositories the app is installed on, and GitHub tells it when
  something changes there. The app can read and write issues and read pull requests in the repositories you choose; it
  can't read code.
- It reads the titles and addresses of open issues that are assigned to you or in the repositories you choose. They
  become tasks, so they are kept and synced to your devices like your other tasks.
- An issue you create from a task, or by adding a task with `@owner/repo`, is sent to GitHub with the text you
  confirmed. In a public repository anyone can read it; not says so first.
- Your GitHub name, the names of those repositories and the keys to your GitHub sign-in are kept on your server
  (encrypted when it is set up with a key). The names of the repositories are also synced to your devices, for smart
  lists that show one, and are in your backups. The keys aren't.
- You can also give your server a personal access token, for private repositories without the app. The server only
  reads issues and pull requests with it, but the token itself may allow more: a classic one can change your code. It is
  kept like the sign-in, and never sent to your devices.
- GitHub sees your server's address and what it asks for, under GitHub's own privacy policy. The developer of not
  receives none of it.
- Disconnect GitHub in the server's web pages to delete the sign-in and the list from the server and take the access back. The tasks stay, as normal ones, with the names of the repositories they are in. That deletes a personal access token from the server too, but only you can delete it at GitHub.

## Permissions

Each is asked for only when you use the feature, and each is optional:

| Permission | Used for |
| --- | --- |
| Notifications, alarms | Reminders for tasks and habits, at the time you set |
| Calendar (read only) | Showing your events beside tasks in Today and Upcoming. Events are read on the device and never stored or sent |
| Location, including in the background | Reminders when you arrive at or leave a place you chose. Your location is checked on the device and never stored or sent |
| Camera | Scanning a pairing QR code. No picture is kept |
| Internet | Syncing with your server, and opening links |

## Links out

About and Support open web pages (GitHub, Ko-fi) in your browser. Those sites have their own
privacy policies.

## Deleting your data

Uninstalling the app deletes its data from the device. Delete data from your sync server with the
server's own tools (`not-server revoke`, or by removing its database).

## Contact

Questions: open an issue at <https://github.com/neikow/not/issues>.
