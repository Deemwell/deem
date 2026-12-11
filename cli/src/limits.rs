//! Resource limits for running untrusted (model-written) programs:
//! wall time (watchdog thread), heap memory (counting allocator) and output
//! size (checked by the runtime in `Interp::write_out`). Exceeding a limit
//! stops the process with a runtime error and exit code 3.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counting wrapper around the system allocator. The limit is `usize::MAX`
/// (off) unless `--max-mem` / `--untrusted` sets it.
pub struct Counting;

static IN_USE: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

// Small blocks (strings, array headers, map nodes) come from per-thread free lists carved out
// of 64 KB chunks: the system allocator costs ~70 ns per call here and string code makes
// several calls per value. Chunks are never returned (a command-line process); a block freed
// on another thread simply joins that thread's list.
const SMALL: usize = 256;
const CLASSES: usize = SMALL / 16;
const CHUNK: usize = 64 * 1024;

#[repr(C)]
struct Cache {
    free: [*mut u8; CLASSES],
    bump: *mut u8,
    left: usize,
}

static CACHE: deem_runtime::fasttls::Slot = deem_runtime::fasttls::Slot::new();

#[inline]
unsafe fn cache() -> *mut Cache {
    let p = CACHE.get() as *mut Cache;
    if !p.is_null() {
        return p;
    }
    // SAFETY: first use on this thread: the state itself comes from the system allocator.
    unsafe {
        let c = System.alloc_zeroed(Layout::new::<Cache>()) as *mut Cache;
        CACHE.set(c as *mut u8);
        c
    }
}

#[inline]
fn small(l: Layout) -> bool {
    l.size() <= SMALL && l.align() <= 16 && l.size() > 0
}

#[inline]
unsafe fn small_alloc(size: usize) -> *mut u8 {
    let k = (size + 15) / 16 - 1;
    // SAFETY: the cache belongs to this thread; free blocks store the next block in their first word.
    unsafe {
        let c = cache();
        if c.is_null() {
            return System.alloc(Layout::from_size_align_unchecked((k + 1) * 16, 16));
        }
        let p = (*c).free[k];
        if !p.is_null() {
            (*c).free[k] = *(p as *mut *mut u8);
            return p;
        }
        let need = (k + 1) * 16;
        if (*c).left < need {
            // small blocks are counted by the chunk (no atomic operation per block)
            if IN_USE.fetch_add(CHUNK, Relaxed) + CHUNK > LIMIT.load(Relaxed) {
                over_memory();
            }
            let at = System.alloc(Layout::from_size_align_unchecked(CHUNK, 16));
            if at.is_null() {
                return at;
            }
            (*c).bump = at;
            (*c).left = CHUNK;
        }
        let at = (*c).bump;
        (*c).bump = at.add(need);
        (*c).left -= need;
        at
    }
}

#[inline]
unsafe fn small_free(p: *mut u8, size: usize) {
    let k = (size + 15) / 16 - 1;
    // SAFETY: the block is at least 16 bytes and no longer used.
    unsafe {
        let c = cache();
        if c.is_null() {
            return;
        }
        *(p as *mut *mut u8) = (*c).free[k];
        (*c).free[k] = p;
    }
}

#[inline]
fn count(n: usize) {
    if IN_USE.fetch_add(n, Relaxed) + n > LIMIT.load(Relaxed) {
        IN_USE.fetch_sub(n, Relaxed);
        over_memory();
    }
}

unsafe impl GlobalAlloc for Counting {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if small(l) {
            // SAFETY: size is in 1..=SMALL.
            return unsafe { small_alloc(l.size()) };
        }
        count(l.size());
        // SAFETY: forwarded unchanged to the system allocator.
        unsafe { System.alloc(l) }
    }
    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if small(l) {
            // SAFETY: `p` came from `small_alloc` with the same size class.
            return unsafe { small_free(p, l.size()) };
        }
        IN_USE.fetch_sub(l.size(), Relaxed);
        // SAFETY: `p` was returned by `alloc` with the same layout.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        // SAFETY: `new` is a valid size for this alignment (GlobalAlloc contract).
        let nl = unsafe { Layout::from_size_align_unchecked(new, l.align()) };
        match (small(l), small(nl)) {
            (false, false) => {
                if new > l.size() {
                    count(new - l.size());
                } else {
                    IN_USE.fetch_sub(l.size() - new, Relaxed);
                }
                // SAFETY: both layouts are large: forwarded to the system allocator.
                unsafe { System.realloc(p, l, new) }
            }
            (true, true) if (l.size() + 15) / 16 == (new + 15) / 16 => p,
            (was_small, now_small) => {
                if !now_small {
                    count(new);
                }
                // SAFETY: move between the small-block lists and the system allocator.
                unsafe {
                    let q = if now_small { small_alloc(new) } else { System.alloc(nl) };
                    if !q.is_null() {
                        std::ptr::copy_nonoverlapping(p, q, l.size().min(new));
                        if was_small {
                            small_free(p, l.size());
                        } else {
                            IN_USE.fetch_sub(l.size(), Relaxed);
                            System.dealloc(p, l);
                        }
                    }
                    q
                }
            }
        }
    }
}

fn over_memory() -> ! {
    // no allocation here: the limit has just been hit
    let mb = LIMIT.load(Relaxed) / (1 << 20);
    eprintln!("runtime error[R0702]: memory limit of {} MB exceeded", mb);
    std::process::exit(3)
}

#[derive(Default, Clone, Copy)]
pub struct Limits {
    pub timeout_s: Option<f64>,
    pub max_mem_mb: Option<usize>,
    pub max_out_kb: Option<u64>,
}

impl Limits {
    /// `--timeout=S --max-mem=MB --max-out=KB`; `--untrusted` sets 10 s / 1024 MB / 1024 KB
    /// unless given explicitly.
    pub fn from_flags(flags: &[String]) -> Limits {
        let get = |k: &str| flags.iter().find_map(|f| f.strip_prefix(k)).and_then(|v| v.parse::<f64>().ok());
        let untrusted = flags.iter().any(|f| f == "--untrusted");
        let def = |v: Option<f64>, d: f64| v.or(if untrusted { Some(d) } else { None });
        Limits {
            timeout_s: def(get("--timeout="), 10.0),
            max_mem_mb: def(get("--max-mem="), 1024.0).map(|v| v as usize),
            max_out_kb: def(get("--max-out="), 1024.0).map(|v| v as u64),
        }
    }

    pub fn install(self) {
        if let Some(mb) = self.max_mem_mb {
            // the compiler's own data is already allocated; the limit is on top of it
            LIMIT.store(IN_USE.load(Relaxed).saturating_add(mb << 20), Relaxed);
        }
        if let Some(kb) = self.max_out_kb {
            deem_runtime::interp::OUT_LIMIT.store(kb * 1024, Relaxed);
        }
        if let Some(s) = self.timeout_s {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs_f64(s));
                eprintln!("runtime error[R0701]: time limit of {} s exceeded", s);
                std::process::exit(3)
            });
        }
    }
}
