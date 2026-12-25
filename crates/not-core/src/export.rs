//! Getting everything out: a readable JSON export (for keeping or moving elsewhere) and a backup
//! file (a Loro snapshot and the notes' images) that can be merged back into any replica.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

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
const SECTION_HEADER: u64 = 4 + 8;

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
                    "repo": t.repo,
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
    /// too), written to `out` one image at a time: together they may not fit in a phone's memory.
    /// [`Store::restore_backup`] merges it into any replica, e.g. a fresh device after the server was
    /// lost. Returns how many images it leaves out, like [`Store::backup_images_missing`].
    pub fn write_backup(&self, out: &mut impl Write) -> Result<u32> {
        let (doc, images) = {
            let inner = self.lock();
            (
                self.doc.export(ExportMode::Snapshot)?,
                self.backup_images(&inner.db)?,
            )
        };
        out.write_all(BACKUP_V2)?;
        section(out, DOC, &[&doc])?;
        drop(doc);
        // The store stays usable meanwhile: it's locked for one image at a time, and never drops any.
        for id in &images.here {
            let data = self.image(id)?.ok_or_else(|| Error::NotFound(id.clone()))?;
            section(out, IMAGE, &[id.as_bytes(), b"\n", &data])?;
        }
        section(out, END, &[])?;
        Ok(images.missing)
    }

    /// [`Store::write_backup`] to a file at `path`, replacing what's there. After an error, what the
    /// file holds is no backup.
    pub fn save_backup(&self, path: &Path) -> Result<u32> {
        let mut out = BufWriter::new(File::create(path)?);
        let missing = self.write_backup(&mut out)?;
        out.into_inner()
            .map_err(io::IntoInnerError::into_error)?
            .sync_all()?;
        Ok(missing)
    }

    /// [`Store::write_backup`] in memory, for small workspaces.
    pub fn backup(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.write_backup(&mut out)?;
        Ok(out)
    }

    /// How many images notes point at that a backup made now leaves out, because this device
    /// doesn't have them (not downloaded yet, or lost).
    pub fn backup_images_missing(&self) -> Result<u32> {
        Ok(self.backup_images(&self.lock().db)?.missing)
    }

    /// Merges a backup file in, of this version or an earlier one. Nothing is lost on either side:
    /// it's the same merge as a sync, so items deleted since the backup stay deleted. The merged
    /// history syncs on as usual, and so do images this device didn't have. A damaged file is
    /// refused whole.
    pub fn restore_backup(&self, bytes: &[u8]) -> Result<()> {
        self.read_backup(Cursor::new(bytes))
    }

    /// [`Store::restore_backup`] from the file at `path`, one image in memory at a time.
    pub fn restore_backup_file(&self, path: &Path) -> Result<()> {
        self.read_backup(BufReader::new(File::open(path)?))
    }

    fn read_backup(&self, file: impl Read + Seek) -> Result<()> {
        let mut backup = BackupFile::check(file)?;
        let doc = std::mem::take(&mut backup.doc);
        self.import_local(&doc, backup.images()?)
    }
}

/// Writes a section whose contents are `parts`, one after the other.
fn section(out: &mut impl Write, kind: &[u8; 4], parts: &[&[u8]]) -> io::Result<()> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    out.write_all(kind)?;
    out.write_all(&(len as u64).to_le_bytes())?;
    parts.iter().try_for_each(|part| out.write_all(part))
}

/// A backup file whose contents were checked.
struct BackupFile<R> {
    sections: Sections<R>,
    doc: Vec<u8>,
    /// Where the sections after the doc start; `None` for a format without images.
    images_at: Option<u64>,
}

impl<R: Read + Seek> BackupFile<R> {
    /// Checks all of the file before anything in the store changes, keeping only the doc in memory.
    /// It may come from anywhere: no length in it is trusted, and nothing is allocated past its size.
    fn check(mut file: R) -> Result<Self> {
        let size = file.seek(SeekFrom::End(0))?;
        file.rewind()?;
        let mut start = Vec::new();
        file.by_ref().take(32).read_to_end(&mut start)?;
        let after_magic = BACKUP_V2.len() as u64;
        let mut sections = Sections { file, at: 0, size };
        let (doc, images_at) = if start.starts_with(BACKUP_V1) {
            sections.go_to(after_magic)?;
            (sections.content(size - after_magic)?, None)
        } else if start.starts_with(BACKUP_V2) {
            sections.go_to(after_magic)?;
            let (kind, len) = sections.header()?;
            if &kind != DOC {
                return Err(if matches!(&kind, IMAGE | END) {
                    damaged()
                } else {
                    newer()
                });
            }
            let doc = sections.content(len)?;
            let images_at = sections.at;
            while sections.next_image()?.is_some() {}
            (doc, Some(images_at))
        } else if is_later_format(&start) {
            return Err(newer());
        } else {
            return Err(Error::Invalid("not a backup file from this app".into()));
        };
        // Updates that aren't a snapshot could build on history that isn't here, which Loro would
        // set aside without an error.
        match LoroDoc::decode_import_blob_meta(&doc, true) {
            Ok(meta) if meta.mode.is_snapshot() => Ok(Self {
                sections,
                doc,
                images_at,
            }),
            _ => Err(damaged()),
        }
    }

    /// Reads the images again, one by one: id and bytes. Each is checked again too, as the file may
    /// have changed since.
    fn images(mut self) -> Result<impl Iterator<Item = Result<(String, Vec<u8>)>>> {
        if let Some(at) = self.images_at {
            self.sections.go_to(at)?;
        }
        Ok(std::iter::from_fn(move || {
            self.images_at?;
            self.sections.next_image().transpose()
        }))
    }
}

/// Reads a file's sections in order.
struct Sections<R> {
    file: R,
    at: u64,
    size: u64,
}

impl<R: Read + Seek> Sections<R> {
    fn go_to(&mut self, at: u64) -> Result<()> {
        self.at = self.file.seek(SeekFrom::Start(at))?;
        Ok(())
    }

    /// The next section's kind and length, which the rest of the file has room for.
    fn header(&mut self) -> Result<([u8; 4], u64)> {
        let header = self.content(SECTION_HEADER)?;
        let (kind, len) = header.split_first_chunk::<4>().ok_or_else(damaged)?;
        let len = u64::from_le_bytes(len.try_into().map_err(|_| damaged())?);
        if len > self.size - self.at {
            return Err(damaged());
        }
        Ok((*kind, len))
    }

    fn content(&mut self, len: u64) -> Result<Vec<u8>> {
        if len > self.size - self.at {
            return Err(damaged());
        }
        let mut content = vec![0; usize::try_from(len).map_err(|_| damaged())?];
        self.file.read_exact(&mut content).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => damaged(),
            _ => e.into(),
        })?;
        self.at += len;
        Ok(content)
    }

    /// The next image's id and bytes, which match, or `None` at the file's proper end.
    fn next_image(&mut self) -> Result<Option<(String, Vec<u8>)>> {
        let (kind, len) = self.header()?;
        match &kind {
            IMAGE => read_image(self.content(len)?).map(Some).ok_or_else(damaged),
            END if len == 0 && self.at == self.size => Ok(None),
            DOC | END => Err(damaged()),
            _ => Err(newer()),
        }
    }
}

/// An image section's id and bytes, if the bytes are what the id says.
fn read_image(mut content: Vec<u8>) -> Option<(String, Vec<u8>)> {
    let end = content.iter().position(|&b| b == b'\n')?;
    let data = content.split_off(end + 1);
    content.truncate(end);
    let id = String::from_utf8(content).ok()?;
    (image_id(&data)? == id).then_some((id, data))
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
