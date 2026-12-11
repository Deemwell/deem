//! One pointer of per-thread state with a cheap read.
//!
//! `thread_local!` on `x86_64-pc-windows-gnu` goes through emulated TLS
//! (`__emutls_get_address`, ~35 ns per access), which is far too slow for the
//! interpreter's frame pool and the allocator's small-block cache. On Windows this
//! uses the native TLS slots (`TlsGetValue` reads the thread block: a few ns); on other
//! systems `thread_local!` is already a plain segment-relative load.
//!
//! The slot holds a raw pointer (null until set). It is never freed: threads here live
//! for the whole run (main thread and the rayon pool).

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    #[link(name = "kernel32")]
    extern "system" {
        fn TlsAlloc() -> u32;
        fn TlsGetValue(index: u32) -> *mut u8;
        fn TlsSetValue(index: u32, value: *mut u8) -> i32;
    }

    const UNSET: u32 = u32::MAX;

    pub struct Slot(AtomicU32);

    impl Slot {
        pub const fn new() -> Slot {
            Slot(AtomicU32::new(UNSET))
        }
        #[inline]
        fn index(&self) -> u32 {
            let i = self.0.load(Relaxed);
            if i != UNSET {
                return i;
            }
            // SAFETY: plain Win32 call; a lost race only wastes one slot.
            let n = unsafe { TlsAlloc() };
            match self.0.compare_exchange(UNSET, n, Relaxed, Relaxed) {
                Ok(_) => n,
                Err(cur) => cur,
            }
        }
        #[inline]
        pub fn get(&self) -> *mut u8 {
            // SAFETY: the index came from TlsAlloc.
            unsafe { TlsGetValue(self.index()) }
        }
        #[inline]
        pub fn set(&self, p: *mut u8) {
            // SAFETY: the index came from TlsAlloc.
            unsafe {
                TlsSetValue(self.index(), p);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    const MAX: usize = 8;
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static SLOTS: Cell<[*mut u8; MAX]> = const { Cell::new([std::ptr::null_mut(); MAX]) };
    }

    pub struct Slot(AtomicUsize);

    impl Slot {
        pub const fn new() -> Slot {
            Slot(AtomicUsize::new(usize::MAX))
        }
        #[inline]
        fn index(&self) -> usize {
            let i = self.0.load(Relaxed);
            if i != usize::MAX {
                return i;
            }
            let n = NEXT.fetch_add(1, Relaxed) % MAX;
            match self.0.compare_exchange(usize::MAX, n, Relaxed, Relaxed) {
                Ok(_) => n,
                Err(cur) => cur,
            }
        }
        #[inline]
        pub fn get(&self) -> *mut u8 {
            let i = self.index();
            SLOTS.try_with(|s| s.get()[i]).unwrap_or(std::ptr::null_mut())
        }
        #[inline]
        pub fn set(&self, p: *mut u8) {
            let i = self.index();
            let _ = SLOTS.try_with(|s| {
                let mut a = s.get();
                a[i] = p;
                s.set(a);
            });
        }
    }
}

pub use imp::Slot;
