//! Backups hold one image in memory at a time (issue #106). Alone in its file: the allocator counts for the
//! whole process, so another test running beside it would count too.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use not_core::Store;

/// Counts Rust's allocations. SQLite makes its own, in C, which this doesn't see.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(NOW.fetch_add(layout.size(), SeqCst) + layout.size(), SeqCst);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// How far memory went above where it was while `f` ran.
fn peak(f: impl FnOnce()) -> usize {
    let before = NOW.load(SeqCst);
    PEAK.store(before, SeqCst);
    f();
    PEAK.load(SeqCst) - before
}

#[test]
fn many_images_never_are_in_memory_together() {
    const IMAGE: usize = 400_000;
    const COUNT: usize = 40;
    let dir = common::TempDir::new("backup-memory");
    let file = dir.0.join("all.notbackup");
    let from = Store::open(dir.0.join("from.db")).unwrap();
    for n in 0..COUNT {
        let mut data = b"GIF89a".to_vec();
        data.resize(IMAGE, n as u8);
        let id = from.add_image(&data).unwrap();
        from.create_note(None, &format!("Note\n![](not-image:{id})"))
            .unwrap();
    }

    let saving = peak(|| assert_eq!(from.save_backup(&file).unwrap(), 0));
    assert!(std::fs::metadata(&file).unwrap().len() as usize > IMAGE * COUNT);
    let to = Store::open(dir.0.join("to.db")).unwrap();
    let restoring = peak(|| to.restore_backup_file(&file).unwrap());
    assert_eq!(to.backup_images_missing().unwrap(), 0);

    println!("saving: {saving} bytes, restoring: {restoring} bytes");
    // A few images' worth, for the notes themselves and buffers; all of them would be 40.
    assert!(saving < 5 * IMAGE, "saving took {saving} bytes");
    assert!(restoring < 5 * IMAGE, "restoring took {restoring} bytes");
}
