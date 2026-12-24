//! Getting everything out: a readable JSON export (for keeping or moving elsewhere) and a backup
//! file (a Loro snapshot and the notes' images) that can be merged back into any replica.

use loro::{ExportMode, LoroDoc};
use not_protocol::image_id;
use serde_json::{Value, json};

use crate::date::Date;
use crate::store::Store;
use crate::{Error, Period, Result, Snapshot};

/// How every backup file starts, so a random file isn't fed to Loro; the format's number and a
/// newline follow.
const BACKUP_PREFIX: &[u8] = b"not-backup-";
/// Up to 0.6.1: a Loro snapshot, up to the end of the file. No images.
const BACKUP_V1: &[u8] = b"not-backup-1\n";
/// Sections, each a 4-byte kind, its length (`u64`, little-endian) and that many bytes: first the
/// Loro snapshot, then the images, last an empty [`END`], so a file cut short shows. A kind this
/// version doesn't know is refused rather than skipped (ADR 0037).
const BACKUP_V2: &[u8] = b"not-backup-2\n";
/// The Loro snapshot, which carries its own checksum.
const DOC: &[u8; 4] = b"loro";
/// An image: its id, a newline, its bytes.
const IMAGE: &[u8; 4] = b"imag";
const END: &[u8; 4] = b"end.";
const SECTION_HEADER: usize = 4 + 8;

impl Store {
    /// Everything as indented JSON: tasks (completed and archived ones too) and saved views,
    /// habits with every day's check-ins up to `today`, folders and notes with their markdown, and
    /// workouts with their sets as typed.
    pub fn export_json(&self, today: Date) -> Result<String> {
        let tasks: Vec<Value> = self
            .all_tasks()?
            .into_iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "parent_id": t.parent_id,
                    "title": t.title,
                    "notes": t.notes,
                    "tags": t.tags,
                    "start": t.start,
                    "time": t.time.map(|m| format!("{:02}:{:02}", m / 60, m % 60)),
                    "deadline": t.deadline,
                    "someday": t.someday,
                    "repeat": t.repeat,
                    "priority": t.priority,
                    "completed_at": t.completed_at,
                    "link": t.link.map(|l| l.url),
                })
            })
            .collect();
        let views: Vec<Value> = self
            .views(today)?
            .into_iter()
            .filter(|v| !v.built_in)
            .map(|v| json!({ "id": v.id, "title": v.title, "query": v.query }))
            .collect();

        let habits = self
            .habits(&today.to_string())?
            .into_iter()
            .map(|h| {
                if let Some(rule) = h.habit.timed {
                    let switches: Vec<Value> = self
                        .habit_switches(&h.habit.id)?
                        .into_iter()
                        .map(|(at, on)| json!({ "at": at, "on": on }))
                        .collect();
                    return Ok(json!({
                        "id": h.habit.id,
                        "title": h.habit.title,
                        "kind": "timed",
                        "goal_minutes": h.habit.goal,
                        "aim": if rule.at_most_off { "at most off" } else { "at least on" },
                        "usual": if rule.usual_on { "on" } else { "off" },
                        "nudge_minutes": rule.nudge_minutes,
                        "weekdays": h.habit.days,
                        "remind_at": h.habit.remind_at,
                        "on_hold": h.on_hold,
                        "switches": switches,
                    }));
                }
                let days: Vec<Value> = self
                    .habit_days(&h.habit.id, "2000-01-01", &today.to_string())?
                    .into_iter()
                    .filter(|d| d.count > 0)
                    .map(|d| json!({ "date": d.date, "count": d.count }))
                    .collect();
                let period = match h.habit.period {
                    Period::Day => "day",
                    Period::Week => "week",
                    Period::Month => "month",
                };
                Ok(json!({
                    "id": h.habit.id,
                    "title": h.habit.title,
                    "goal": h.habit.goal,
                    "period": period,
                    "weekdays": h.habit.days,
                    "remind_at": h.habit.remind_at,
                    "on_hold": h.on_hold,
                    "check_ins": days,
                }))
            })
            .collect::<Result<Vec<_>>>()?;

        let folders: Vec<Value> = self
            .folders()?
            .into_iter()
            .map(|f| json!({ "id": f.id, "parent_id": f.parent_id, "title": f.title }))
            .collect();
        let notes = self
            .notes(None)?
            .into_iter()
            .map(|n| {
                Ok(json!({
                    "id": n.id,
                    "folder_id": n.folder_id,
                    "title": n.title,
                    "pinned": n.pinned,
                    "updated_at": n.updated_at,
                    "markdown": self.note_body(&n.id)?,
                }))
            })
            .collect::<Result<Vec<_>>>()?;

        let workouts = self
            .workouts()?
            .into_iter()
            .map(|w| {
                let w = self.workout(&w.id)?;
                let exercises: Vec<Value> = w
                    .exercises
                    .into_iter()
                    .map(|e| json!({ "name": e.name, "sets": e.sets }))
                    .collect();
                Ok(json!({ "id": w.id, "date": w.date, "title": w.title, "exercises": exercises }))
            })
            .collect::<Result<Vec<_>>>()?;

        let out = json!({
            "format": "not-export",
            "version": 1,
            "exported_on": today.to_string(),
            "tasks": tasks,
            "views": views,
            "habits": habits,
            "folders": folders,
            "notes": notes,
            "workouts": workouts,
            "workout_pins": self
                .workout_pins()
                .into_iter()
                .map(|p| json!({ "title": p.title, "icon": p.icon }))
                .collect::<Vec<_>>(),
        });
        serde_json::to_string_pretty(&out).map_err(|e| Error::Invalid(format!("export: {e}")))
    }

    /// The whole workspace with its history as a Loro snapshot: what the server compacts its log
    /// to. Importing it anywhere is a merge, like any update.
    pub fn snapshot(&self) -> Result<Snapshot> {
        let _inner = self.lock();
        Snapshot::of(&self.doc)
    }

    /// The whole workspace, history included, and the images of its notes (those in the trash
    /// too), as one file. [`Store::restore_backup`] merges it into any replica, e.g. a fresh device
    /// after the server was lost. See [`Store::backup_images_missing`] for what it can't hold.
    pub fn backup(&self) -> Result<Vec<u8>> {
        let inner = self.lock();
        let doc = self.doc.export(ExportMode::Snapshot)?;
        let images = self.backup_images(&inner.db)?.here;
        // Images add up: size the file once rather than let it double as it grows.
        let size = images
            .iter()
            .map(|(id, len)| SECTION_HEADER + id.len() + 1 + *len as usize)
            .sum::<usize>();
        let mut out = Vec::with_capacity(BACKUP_V2.len() + 2 * SECTION_HEADER + doc.len() + size);
        out.extend(BACKUP_V2);
        section(&mut out, DOC, &[&doc]);
        let mut stmt = inner.db.prepare_cached("SELECT data FROM blob WHERE id = ?1")?;
        for (id, _) in &images {
            stmt.query_row([id], |r| {
                section(&mut out, IMAGE, &[id.as_bytes(), b"\n", r.get_ref(0)?.as_blob()?]);
                Ok(())
            })?;
        }
        section(&mut out, END, &[]);
        Ok(out)
    }

    /// How many images notes point at that a [`Store::backup`] made now leaves out, because this
    /// device doesn't have them (not downloaded yet, or lost).
    pub fn backup_images_missing(&self) -> Result<u32> {
        Ok(self.backup_images(&self.lock().db)?.missing)
    }

    /// Merges a [`Store::backup`] file in, of this version or an earlier one. Nothing is lost on
    /// either side: it's the same merge as a sync, so items deleted since the backup stay deleted.
    /// The merged history syncs on as usual, and so do images this device didn't have. A damaged
    /// file is refused whole.
    pub fn restore_backup(&self, bytes: &[u8]) -> Result<()> {
        let file = BackupFile::read(bytes)?;
        self.import_local(file.doc, &file.images)
    }
}

/// Appends a section whose contents are `parts`, one after the other.
fn section(out: &mut Vec<u8>, kind: &[u8; 4], parts: &[&[u8]]) {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    out.extend(kind);
    out.extend((len as u64).to_le_bytes());
    for part in parts {
        out.extend(*part);
    }
}

/// A backup file's checked contents, borrowed from its bytes.
struct BackupFile<'a> {
    doc: &'a [u8],
    /// Id and bytes, which match.
    images: Vec<(&'a str, &'a [u8])>,
}

impl<'a> BackupFile<'a> {
    /// Checks all of the file before anything in the store changes. It may come from anywhere: no
    /// length in it is trusted, and nothing is allocated by one.
    fn read(bytes: &'a [u8]) -> Result<Self> {
        let file = if let Some(doc) = bytes.strip_prefix(BACKUP_V1) {
            Self {
                doc,
                images: Vec::new(),
            }
        } else if let Some(sections) = bytes.strip_prefix(BACKUP_V2) {
            Self::read_sections(sections)?
        } else if is_later_format(bytes) {
            return Err(newer());
        } else {
            return Err(Error::Invalid("not a backup file from this app".into()));
        };
        // Updates that aren't a snapshot could build on history that isn't here, which Loro would
        // set aside without an error.
        match LoroDoc::decode_import_blob_meta(file.doc, true) {
            Ok(meta) if meta.mode.is_snapshot() => Ok(file),
            _ => Err(damaged()),
        }
    }

    fn read_sections(mut rest: &'a [u8]) -> Result<Self> {
        let mut doc = None;
        let mut images = Vec::new();
        loop {
            let (kind, after) = rest.split_first_chunk::<4>().ok_or_else(damaged)?;
            let (len, after) = after.split_first_chunk::<8>().ok_or_else(damaged)?;
            let len = usize::try_from(u64::from_le_bytes(*len)).map_err(|_| damaged())?;
            let (content, after) = after.split_at_checked(len).ok_or_else(damaged)?;
            rest = after;
            match (kind, doc) {
                (DOC, None) => doc = Some(content),
                (IMAGE, Some(_)) => images.push(read_image(content).ok_or_else(damaged)?),
                (END, Some(doc)) if content.is_empty() && rest.is_empty() => return Ok(Self { doc, images }),
                (DOC | IMAGE | END, _) => return Err(damaged()),
                _ => return Err(newer()),
            }
        }
    }
}

/// An image section's id and bytes, if the bytes are what the id says.
fn read_image(content: &[u8]) -> Option<(&str, &[u8])> {
    let (id, rest) = content.split_at_checked(content.iter().position(|&b| b == b'\n')?)?;
    let (id, data) = (std::str::from_utf8(id).ok()?, &rest[1..]);
    (image_id(data)? == id).then_some((id, data))
}

/// `not-backup-<number>` and a newline, with a number this version doesn't know.
fn is_later_format(bytes: &[u8]) -> bool {
    bytes.strip_prefix(BACKUP_PREFIX).is_some_and(|rest| {
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        digits > 0 && rest.get(digits) == Some(&b'\n')
    })
}

fn damaged() -> Error {
    Error::Invalid("this backup file is damaged or incomplete, so nothing was restored".into())
}

fn newer() -> Error {
    Error::Invalid("this backup is from a newer version of the app: update this one, then restore it".into())
}
