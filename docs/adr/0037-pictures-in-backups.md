# 0037 — Pictures in backups

Status: accepted (2026-12-23)

## Context
A backup was the Loro snapshot alone. Pictures live beside the doc (0010), so a backup restored on a
fresh, unpaired device showed notes with holes where the pictures were, and nothing said so (issue #97).

## Decision
- **A new format, `not-backup-2`.** After that line come sections: a 4-byte kind, a length (`u64`,
  little-endian), the contents. `loro` is the snapshot, each `imag` a picture (id, newline, bytes), and
  an empty `end.` closes the file, so one cut short shows. Every backup is written this way, with
  pictures or not.
- **Older backups (`not-backup-1`, the snapshot alone) still restore.**
- **A higher format number or an unknown section is refused** with "from a newer version", never
  skipped: a restore that quietly leaves something out is what this fixes. Adding a section therefore
  needs no new number.
- **In the file: pictures that notes point at, those of notes in the trash included**, since a note can
  come back from there for 30 days. Pictures no note points at stay out: nothing can show them, and
  someone who took a picture out of a note doesn't expect it in the file.
- **The file is checked whole before anything changes**: lengths against what is left of it, each picture
  against its id, the snapshot by Loro's checksum. Any failure refuses the file.
- **Restored pictures count as not uploaded**, so a paired device sends them to its server. One already
  on the device stays as it is.
- **Pictures not on the device don't stop a backup.** The apps say how many are left out once it is saved.
  The JSON export stays text only, and the apps say that too.

## Consequences
- Apps up to 0.6.1 refuse a new backup with "not a backup file from this app" and change nothing. The
  wording misleads, but can't be changed in versions already out: update the app, then restore.
- A backup grows by the size of its pictures (a few hundred KB each) and is in memory whole, more than
  once as it crosses to the apps. Saving 500 pictures (200 MB) peaks at about 400 MB in the core and its
  bindings, plus a 200 MB array in the app. Past a few hundred pictures a phone may run out; writing
  straight to a file would fix that, with the same format.
- A picture missing when the backup was saved is still missing after a restore, until sync brings it.
