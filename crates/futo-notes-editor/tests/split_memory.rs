//! A split inside a long bold run holds memory in proportion to the marks it
//! reopens, not a table per byte of the line: Enter and a two-line paste in
//! 2 MiB of bold. One test, so no other test's allocations are counted.
use futo_notes_editor::{DisplayOffset, DisplayRange, EditorSession, ParagraphKey};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The system allocator, counting the bytes live and the most live at once.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes straight to `System`; the counters only observe.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        // SAFETY: the caller's layout, passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from `alloc` above with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn caret(at: usize) -> DisplayRange {
    DisplayRange {
        start: DisplayOffset(at),
        end: DisplayOffset(at),
    }
}

/// The most memory `split` held at once beyond what was live before it.
fn peak_during(split: impl FnOnce()) -> usize {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    split();
    PEAK.load(Ordering::Relaxed) - before
}

#[test]
fn a_split_in_a_long_bold_run_holds_little_memory() {
    let bold = 2 << 20;
    let line = format!("**ab {}**", "a".repeat(bold));
    let mut enter = EditorSession::open(&line);
    let entered = peak_during(|| {
        enter
            .paragraph_key(enter.revision(), caret(2), ParagraphKey::Enter, &mut |_| {
                Ok(())
            })
            .unwrap();
    });
    let mut paste = EditorSession::open(&line);
    let pasted = peak_during(|| {
        paste
            .paste_markdown(paste.revision(), caret(2), "x\ny", &mut |_| Ok(()))
            .unwrap();
    });
    // Main holds about four copies of the line here; a table per byte held
    // over fifty.
    let bound = 8 * bold;
    assert!(
        entered < bound && pasted < bound,
        "enter {entered}, paste {pasted}, bound {bound}"
    );
}
