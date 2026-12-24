//! The module's global allocator: an arena for the blocks of an analysis, segregated free lists for the other small blocks, the
//! default allocator (dlmalloc) for the rest.
//!
//! An analysis makes some 10-20 thousand allocations, nearly all of them under 1 kB, and nothing of them outlives it. In the arena an
//! allocation moves a pointer and a deallocation counts down; the next analysis starts at the beginning again. The arena starts
//! over only when none of its blocks is in use, so a block that did outlive its analysis would stay valid (the arena would then
//! fill up, and the blocks that do not fit go to the other two). With the free lists alone an analysis takes 4-10% longer: after some
//! analyses their blocks are spread over the memory in random order.
//!
//! The free lists make the loading of a table faster (1.6 instead of 2.6 ms with dlmalloc). Rust passes the layout to `dealloc` and
//! `realloc`, so a small block needs no header: its size class follows from its size. A free block holds the pointer to the next
//! free block of its class; new blocks are cut from chunks obtained from dlmalloc. Memory of small blocks is reused only for blocks
//! of the same class and is never returned to dlmalloc (a WebAssembly memory cannot shrink anyway).
//!
//! `alloc` and `dealloc` are not inlined: with their code at every call the module is 6% larger, and not faster.
//!
//! Only for wasm32 without the `atomics` feature: the module is single-threaded, so the state needs no synchronization.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr;

/// Size granularity of the classes, and the alignment that small blocks guarantee.
const GRAN: usize = 8;
/// Largest small block; larger blocks, and blocks with an alignment above `GRAN`, go to dlmalloc.
const MAX_SMALL: usize = 1024;
/// Class `i` holds blocks of `(i + 1) * GRAN` bytes.
const CLASSES: usize = MAX_SMALL / GRAN;
/// Size of the chunks from which new small blocks are cut.
const CHUNK: usize = 256 * 1024;

/// Size of the arena. An analysis that needs more uses the free lists for the rest.
const ARENA: usize = 16 * 1024 * 1024;
/// Largest block in the arena. Larger ones are few, and often grow (`realloc`), which would leave their old copies in the arena.
pub const MAX_ARENA: usize = 8 * 1024;

struct State {
    /// head of the free list of each class (null: empty)
    free: [*mut u8; CLASSES],
    /// the unused part of the current chunk
    next: usize,
    end: usize,
    /// address of the arena (0: not allocated yet, or there was no memory for it) and of its unused part
    arena: usize,
    arena_next: usize,
    /// number of the arena's blocks that are in use
    live: usize,
    /// whether an analysis is running
    active: bool,
}

impl State {
    #[inline(always)]
    fn in_arena(&self, p: *mut u8) -> bool {
        self.arena != 0 && (p as usize).wrapping_sub(self.arena) < ARENA
    }
}

pub struct Alloc(UnsafeCell<State>);

// SAFETY: the target is single-threaded (no `atomics`), so the state is never accessed concurrently.
unsafe impl Sync for Alloc {}

impl Alloc {
    pub const fn new() -> Alloc {
        Alloc(UnsafeCell::new(State { free: [ptr::null_mut(); CLASSES], next: 0, end: 0, arena: 0, arena_next: 0, live: 0, active: false }))
    }
}

/// The class of a layout, or `None` if the block goes to dlmalloc. A pure function of the layout, so `alloc`, `dealloc` and
/// `realloc` agree on where a block belongs.
#[inline(always)]
fn class(size: usize, align: usize) -> Option<usize> {
    if size <= MAX_SMALL && align <= GRAN {
        Some(size.saturating_sub(1) / GRAN)
    } else {
        None
    }
}

impl Alloc {
    /// Runs `f` with its small allocations in the arena.
    pub fn with_arena<T>(&self, f: impl FnOnce() -> T) -> T {
        // SAFETY: no reference to the state is held while `f` runs. The arena is a block that is never freed.
        unsafe {
            let s = self.0.get();
            if (*s).arena == 0 {
                (*s).arena = System.alloc(Layout::from_size_align_unchecked(ARENA, 16)) as usize;
            }
            if (*s).live == 0 {
                (*s).arena_next = (*s).arena;
            }
            (*s).active = (*s).arena != 0;
            let result = f();
            (*s).active = false;
            result
        }
    }

    #[inline(always)]
    unsafe fn alloc_small(&self, c: usize) -> *mut u8 {
        let s = &mut *self.0.get();
        let head = s.free[c];
        if !head.is_null() {
            s.free[c] = *(head as *mut *mut u8);
            return head;
        }
        let size = (c + 1) * GRAN;
        if s.end - s.next < size {
            return self.refill(size);
        }
        let p = s.next;
        s.next = p + size;
        p as *mut u8
    }

    /// Starts a new chunk and cuts a block of `size` bytes from it. The rest of the old chunk goes to the free list of its size.
    #[cold]
    #[inline(never)]
    unsafe fn refill(&self, size: usize) -> *mut u8 {
        let chunk = System.alloc(Layout::from_size_align_unchecked(CHUNK, GRAN));
        if chunk.is_null() {
            return chunk;
        }
        let s = &mut *self.0.get();
        let rest = s.end - s.next;
        if rest >= GRAN {
            let c = rest / GRAN - 1;
            *(s.next as *mut *mut u8) = s.free[c];
            s.free[c] = s.next as *mut u8;
        }
        s.next = chunk as usize + size;
        s.end = chunk as usize + CHUNK;
        chunk
    }

    #[inline(always)]
    unsafe fn dealloc_small(&self, p: *mut u8, c: usize) {
        let s = &mut *self.0.get();
        *(p as *mut *mut u8) = s.free[c];
        s.free[c] = p;
    }
}

// SAFETY: a block of the arena lies in its unused part, behind all its blocks that are in use; `dealloc` and `realloc` tell the blocks
// of the arena from the others by their address, and where the others belong follows from their layout.
unsafe impl GlobalAlloc for Alloc {
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let s = &mut *self.0.get();
        if s.active && layout.size() <= MAX_ARENA {
            let p = (s.arena_next + layout.align() - 1) & !(layout.align() - 1);
            if p + layout.size() <= s.arena + ARENA {
                s.arena_next = p + layout.size();
                s.live += 1;
                return p as *mut u8;
            }
        }
        match class(layout.size(), layout.align()) {
            Some(c) => self.alloc_small(c),
            None => System.alloc(layout),
        }
    }

    // (`alloc_zeroed`: the default, which clears the block. dlmalloc has to clear a large block as well.)

    #[inline(never)]
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let s = &mut *self.0.get();
        if s.in_arena(p) {
            s.live -= 1;
            return;
        }
        match class(layout.size(), layout.align()) {
            Some(c) => self.dealloc_small(p, c),
            None => System.dealloc(p, layout),
        }
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !(*self.0.get()).in_arena(p) {
            match (class(layout.size(), layout.align()), class(new_size, layout.align())) {
                (None, None) => return System.realloc(p, layout, new_size),
                (Some(a), Some(b)) if a == b => return p,
                _ => {}
            }
        }
        let q = self.alloc(Layout::from_size_align_unchecked(new_size, layout.align()));
        if !q.is_null() {
            ptr::copy_nonoverlapping(p, q, layout.size().min(new_size));
            self.dealloc(p, layout);
        }
        q
    }
}
