# Words and icons

One word and one picture for each thing, on every platform. Each draws them in its own style: SF
Symbols on the Mac, `res/drawable` on Android, `icon()` in `crates/not-server/src/web/ui.rs`.
Look here before naming or drawing something, and add what's new.

## Icons

| What | Picture | Mac | Android | Web |
| --- | --- | --- | --- | --- |
| Inbox | Tray | `tray` | `ic_inbox` | `inbox` |
| Today | Sun | `sun.max` | `ic_today` | `today` |
| Upcoming | Calendar | `calendar` | `ic_calendar` | `upcoming` |
| Someday | Cloud | `cloud` | `ic_someday` | `someday` |
| All tasks | Check in a circle, as for a task | `checkmark.circle` | `ic_task_alt` | `all` |
| Show or hide subtasks | Chevron, turning | `chevron.right` | `ic_expand_more` | – |
| Edit lists | Pencil | `pencil` | `ic_edit` | `edit` |
| GitHub issue or review | GitHub's mark, in place of the check | `github` (Assets) | `ic_github` | `github` |

- **Settings on Android opens from a profile figure**, not a gear, at the top right of each tab, with a red dot
  when sync is signed out. There is no account behind it; it's how the owner likes it.
- **Checks are round**: tasks, subtasks, sets, exercises (`CheckStyle` on the Mac, `RoundCheck` on
  Android). Only a checklist's box in a note's text is square: it's text (`- [ ]`), not a task.

## Words

| Say | For | Not |
| --- | --- | --- |
| Same again | Planning last time's sets for an exercise | Copy, Same as last time |
| Repeat | A new workout from an earlier one | Copy, Do again |
| Check in | Counting a habit once | Log, Tick |
| On hold | A habit resting without breaking its streak | Paused (a timed habit's state) |
| AI agent | A program such as Claude Code, let in over MCP | Bot, Assistant, MCP client |
| Edit lists | Putting lists in order and hiding them | Manage, Organize |
| Hidden | A list left out where lists are browsed | Archived, Disabled |
| Trash | Where deleted things wait 30 days | Bin, Deleted |
| Create GitHub issue | Publishing a task as an issue, which it then follows | Export, Convert, Send |
| issue, PR | The pill on a task that follows a GitHub issue or pull request, for its tag `#issue` or `#pr` | Pull request, Review |
| Repository | The GitHub repository a task is in, written `@owner/repo` in filters | Repo, Project |
| Publish | The second press of Add in quick add, when anyone will be able to read the issue | Post, Send |
| Issue waiting, No issue opened | A task whose issue the server is still to open, or couldn't | Pending, Failed |
| Unlink | Making a task that follows GitHub a normal one | Disconnect (that's the whole of GitHub), Detach |

The Mac writes buttons and menus in title case ("Same Again"), as Mac apps do; the others in sentence
case.
