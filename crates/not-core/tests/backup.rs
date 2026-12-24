//! Backup files: what goes in with the notes' images, older formats, damaged files.

mod common;

use not_core::{Error, Store, TrashKind};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\na picture in a note";
const JPEG: &[u8] = b"\xFF\xD8\xFFa picture in the trash";

/// From 0.6.1, before ADR 0037: a note "Trip" pointing at a picture, whose bytes aren't in the file.
const BEFORE_IMAGES: &[u8] = include_bytes!("fixtures/picture-before-0037.backup");
/// The first format with images: a note "Trip" with [`PNG`], and in the trash "Old" with [`JPEG`].
const WITH_IMAGES: &[u8] = include_bytes!("fixtures/pictures-0037.backup");

const MAGIC: &[u8] = b"not-backup-2\n";

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

/// A note with nothing but an image line for `id` under its title.
fn note_with(s: &Store, title: &str, id: &str) -> String {
    s.create_note(None, &format!("{title}\n![](not-image:{id})"))
        .unwrap()
}

/// The file's sections: kind and contents.
fn sections(file: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut rest = file.strip_prefix(MAGIC).unwrap();
    let mut out = Vec::new();
    while !rest.is_empty() {
        let len = u64::from_le_bytes(rest[4..12].try_into().unwrap()) as usize;
        out.push((rest[..4].to_vec(), rest[12..12 + len].to_vec()));
        rest = &rest[12 + len..];
    }
    out
}

fn file(sections: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    for (kind, content) in sections {
        out.extend(kind);
        out.extend((content.len() as u64).to_le_bytes());
        out.extend(content);
    }
    out
}

/// `bytes` must be refused with a readable error and leave the store as it was. Returns the error.
fn refused(bytes: &[u8]) -> String {
    refused_by(&store_with_a_note(), bytes)
}

fn store_with_a_note() -> Store {
    let s = store();
    s.create_note(None, "Mine").unwrap();
    s
}

fn refused_by(s: &Store, bytes: &[u8]) -> String {
    let before = s.backup().unwrap();
    let error = s.restore_backup(bytes).unwrap_err();
    assert!(s.backup().unwrap() == before, "the store changed");
    assert_eq!(s.notes(None).unwrap().len(), 1);
    for data in [PNG, JPEG] {
        let id = not_protocol::image_id(data).unwrap();
        assert_eq!(s.image(&id).unwrap(), None);
    }
    match error {
        Error::Invalid(message) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_fresh_device_gets_the_notes_with_their_images() {
    let s = store();
    let id = s.add_image(PNG).unwrap();
    let note = note_with(&s, "Trip", &id);
    // The same picture twice goes in once.
    note_with(&s, "Again", &id);
    let backup = s.backup().unwrap();
    assert_eq!(sections(&backup).len(), 3);

    let fresh = store();
    fresh.restore_backup(&backup).unwrap();
    assert_eq!(fresh.note_body(&note).unwrap(), s.note_body(&note).unwrap());
    assert_eq!(fresh.image(&id).unwrap().as_deref(), Some(PNG));
    assert_eq!(fresh.backup_images_missing().unwrap(), 0);
    // And from there to the next one.
    let next = store();
    next.restore_backup(&fresh.backup().unwrap()).unwrap();
    assert_eq!(next.image(&id).unwrap().as_deref(), Some(PNG));
}

#[test]
fn images_of_notes_in_the_trash_go_in_and_unused_ones_stay_out() {
    let s = store();
    let trashed = s.add_image(JPEG).unwrap();
    let in_folder = s.add_image(b"GIF89a in a deleted folder").unwrap();
    let forgotten = s.add_image(PNG).unwrap();
    let unused = s.add_image(b"GIF89a taken out of its note").unwrap();
    let old = note_with(&s, "Old", &trashed);
    s.delete_note_or_folder(&old).unwrap();
    let folder = s.create_folder(None, "Archive").unwrap();
    s.create_note(Some(&folder), &format!("Deep\n![](not-image:{in_folder})"))
        .unwrap();
    s.delete_note_or_folder(&folder).unwrap();
    let gone = note_with(&s, "Gone", &forgotten);
    s.delete_note_or_folder(&gone).unwrap();
    s.delete_forever(&gone).unwrap();

    let fresh = store();
    fresh.restore_backup(&s.backup().unwrap()).unwrap();
    assert!(fresh.trash().unwrap().iter().any(|i| i.kind == TrashKind::Note));
    fresh.restore_from_trash(&old).unwrap();
    assert_eq!(fresh.image(&trashed).unwrap().as_deref(), Some(JPEG));
    assert!(fresh.image(&in_folder).unwrap().is_some());
    assert_eq!(fresh.image(&forgotten).unwrap(), None);
    assert_eq!(fresh.image(&unused).unwrap(), None);
}

#[test]
fn a_backup_says_how_many_images_it_leaves_out() {
    let s = store();
    let here = s.add_image(PNG).unwrap();
    note_with(&s, "Trip", &here);
    assert_eq!(s.backup_images_missing().unwrap(), 0);
    let elsewhere = not_protocol::image_id(JPEG).unwrap();
    let note = note_with(&s, "From the phone", &elsewhere);
    assert_eq!(s.backup_images_missing().unwrap(), 1);
    // In the trash it still counts: it would be missed when the note comes back.
    s.delete_note_or_folder(&note).unwrap();
    assert_eq!(s.backup_images_missing().unwrap(), 1);

    // The rest is saved all the same.
    let fresh = store();
    fresh.restore_backup(&s.backup().unwrap()).unwrap();
    assert!(fresh.image(&here).unwrap().is_some());
    assert_eq!(fresh.backup_images_missing().unwrap(), 1);
}

#[test]
fn a_backup_from_before_images_restores() {
    let s = store();
    s.restore_backup(BEFORE_IMAGES).unwrap();
    assert_eq!(s.notes(None).unwrap()[0].title, "Trip");
    assert_eq!(s.backup_images_missing().unwrap(), 1, "the file never had it");
}

#[test]
fn the_format_with_images_stays_readable() {
    let s = store();
    s.restore_backup(WITH_IMAGES).unwrap();
    assert_eq!(s.notes(None).unwrap()[0].title, "Trip");
    assert_eq!(s.trash().unwrap()[0].title, "Old");
    for data in [PNG, JPEG] {
        let id = not_protocol::image_id(data).unwrap();
        assert_eq!(s.image(&id).unwrap().as_deref(), Some(data));
    }
}

#[test]
fn restoring_into_a_store_that_has_the_notes_still_brings_the_images() {
    let s = store();
    s.restore_backup(WITH_IMAGES).unwrap();
    let mut only_doc = b"not-backup-1\n".to_vec();
    only_doc.extend(&sections(WITH_IMAGES)[0].1);

    let other = store();
    other.restore_backup(&only_doc).unwrap();
    assert_eq!(other.backup_images_missing().unwrap(), 2);
    // Nothing changes in the doc, but editors showing a placeholder must hear of it.
    let told = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = told.clone();
    other.add_listener(move |_| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    other.restore_backup(WITH_IMAGES).unwrap();
    assert_eq!(other.backup_images_missing().unwrap(), 0);
    assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_file_cut_short_is_refused_wherever_it_ends() {
    let s = store_with_a_note();
    for file in [WITH_IMAGES, BEFORE_IMAGES] {
        for len in 0..file.len() {
            refused_by(&s, &file[..len]);
        }
    }
    let mut longer = WITH_IMAGES.to_vec();
    longer.push(0);
    refused(&longer);
}

#[test]
fn a_changed_byte_never_changes_what_comes_back() {
    // Bytes 4..16 of a Loro snapshot are unused by its checksum, and ignored: the same data comes back.
    let doc = MAGIC.len() + 12;
    let unused = doc + 4..doc + 16;
    let mine = store_with_a_note();
    for at in 0..WITH_IMAGES.len() {
        let mut bytes = WITH_IMAGES.to_vec();
        bytes[at] ^= 0x01;
        if unused.contains(&at) {
            let s = store();
            s.restore_backup(&bytes).unwrap();
            assert_eq!(s.notes(None).unwrap()[0].title, "Trip");
        } else {
            refused_by(&mine, &bytes);
        }
    }
}

#[test]
fn lengths_in_the_file_are_not_trusted() {
    for len in [u64::MAX, u64::MAX / 2, 1 << 40, WITH_IMAGES.len() as u64] {
        let mut bytes = WITH_IMAGES.to_vec();
        bytes[MAGIC.len() + 4..MAGIC.len() + 12].copy_from_slice(&len.to_le_bytes());
        assert!(refused(&bytes).contains("damaged"));
    }
}

#[test]
fn image_bytes_that_are_not_what_the_id_says_are_refused() {
    let good = sections(WITH_IMAGES);
    let with_image = |content: Vec<u8>| {
        let mut parts = good.clone();
        parts[1].1 = content;
        refused(&file(&parts))
    };
    let id = not_protocol::image_id(PNG).unwrap();
    let other = [id.as_bytes(), b"\n", b"\x89PNG\r\n\x1a\nanother picture"].concat();
    assert!(with_image(other).contains("damaged"));
    with_image([b"../../etc/passwd\n", PNG].concat());
    with_image([id.as_bytes(), b"\n", b"not a picture"].concat());
    with_image(id.into_bytes());
    with_image(Vec::new());
}

#[test]
fn sections_out_of_place_are_refused() {
    let good = sections(WITH_IMAGES);
    let (doc, image, end) = (good[0].clone(), good[1].clone(), good.last().unwrap().clone());
    refused(&file(&[]));
    refused(&file(std::slice::from_ref(&end)));
    refused(&file(&[image.clone(), doc.clone(), end.clone()]));
    refused(&file(&[doc.clone(), doc.clone(), end.clone()]));
    refused(&file(&[doc.clone(), image.clone()]));
    refused(&file(&[doc.clone(), end.clone(), image]));
    refused(&file(&[doc, (end.0, b"more".to_vec())]));
}

#[test]
fn what_a_newer_version_adds_is_refused_by_name() {
    assert!(refused(b"not-backup-3\nanything").contains("newer version"));
    assert!(refused(b"not-backup-12\n").contains("newer version"));
    assert!(refused(b"not-backup-\n").contains("not a backup"));
    let mut parts = sections(WITH_IMAGES);
    parts.insert(1, (b"xtra".to_vec(), b"what this version can't keep".to_vec()));
    assert!(refused(&file(&parts)).contains("newer version"));
}

#[test]
fn changes_without_the_history_they_build_on_are_not_a_backup() {
    let s = store();
    s.create_note(None, "First").unwrap();
    let mut log = common::Log::default();
    log.push(&s);
    s.create_note(None, "Second").unwrap();
    let update = s.outgoing().unwrap().unwrap().request.updates.remove(0);
    let bytes = [b"not-backup-1\n".as_slice(), &update.data].concat();
    assert!(refused(&bytes).contains("damaged"));
}

#[test]
fn a_file_on_disk_holds_and_restores_the_same() {
    let dir = common::TempDir::new("backup-file");
    let path = dir.0.join("all.notbackup");
    // What was there is replaced, not written over.
    std::fs::write(&path, vec![7; 100_000]).unwrap();
    let s = store();
    s.restore_backup(WITH_IMAGES).unwrap();
    note_with(
        &s,
        "Elsewhere",
        &not_protocol::image_id(b"GIF89a not here").unwrap(),
    );
    assert_eq!(s.save_backup(&path).unwrap(), 1);
    assert!(std::fs::read(&path).unwrap() == s.backup().unwrap());

    let fresh = store();
    fresh.restore_backup_file(&path).unwrap();
    assert_eq!(fresh.notes(None).unwrap().len(), 2);
    for data in [PNG, JPEG] {
        let id = not_protocol::image_id(data).unwrap();
        assert_eq!(fresh.image(&id).unwrap().as_deref(), Some(data));
    }

    // The last image is damaged: the ones before it don't stay either.
    let mut bytes = WITH_IMAGES.to_vec();
    let last = bytes.len() - 13;
    bytes[last] ^= 0x01;
    std::fs::write(&path, bytes).unwrap();
    let mine = store_with_a_note();
    let error = mine.restore_backup_file(&path).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert_eq!(mine.notes(None).unwrap().len(), 1);
    for data in [PNG, JPEG] {
        let id = not_protocol::image_id(data).unwrap();
        assert_eq!(mine.image(&id).unwrap(), None);
    }
}
