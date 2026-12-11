
// ---- generated program (LLVM path) ----
// Runtime of the LLVM path (appended to the AOT stub). Values: i64 / f64 / bool, `S` strings
// (a slice of a shared buffer: split, lines, trim and indexing allocate nothing), `Rc<Vec<T>>`
// arrays and `Rc<AMap<K, V>>` insertion-ordered maps, all copy-on-write like the interpreter.
// A heap value in a variable is an `Option<..>` so that a dying operand can be moved out.
use std::rc::Rc;
use std::cmp::Ordering;

// ---- allocator: size-class free lists for small blocks (the system heap is slow for the millions of
// tiny strings/boxes a Deem program makes); big blocks go to the system allocator. One global cache:
// lock-free while the program has a single thread, a spin lock once a parallel `map` has spawned workers ----
struct AxAlloc;
const AX_CLS: usize = 33; // classes of 16 bytes: 16..=512
const AX_CHUNK: usize = 1 << 20;
struct AxCache {
    free: [*mut u8; AX_CLS],
    cur: *mut u8,
    end: *mut u8,
}
struct AxGlobal(std::cell::UnsafeCell<AxCache>);
unsafe impl Sync for AxGlobal {}
static AX_G: AxGlobal = AxGlobal(std::cell::UnsafeCell::new(AxCache { free: [std::ptr::null_mut(); AX_CLS], cur: std::ptr::null_mut(), end: std::ptr::null_mut() }));
static AX_MULTI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static AX_LOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cold]
#[inline(never)]
unsafe fn ax_refill(c: &mut AxCache, sz: usize) -> *mut u8 {
    let ch = std::alloc::System.alloc(Layout::from_size_align_unchecked(AX_CHUNK, 16));
    if ch.is_null() {
        return ch;
    }
    c.cur = ch.add(sz);
    c.end = ch.add(AX_CHUNK);
    ch
}
use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
#[inline(always)]
fn ax_lock() -> bool {
    if AX_MULTI.load(Relaxed) {
        while AX_LOCK.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() {
            std::hint::spin_loop();
        }
        true
    } else {
        false
    }
}
#[inline(always)]
fn ax_unlock(l: bool) {
    if l {
        AX_LOCK.store(false, Release);
    }
}
unsafe impl GlobalAlloc for AxAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() > 512 || l.align() > 16 {
            return std::alloc::System.alloc(l);
        }
        let k = (l.size() + 15) >> 4;
        let g = ax_lock();
        let c = &mut *AX_G.0.get();
        let h = c.free[k];
        let r = if !h.is_null() {
            c.free[k] = *(h as *mut *mut u8);
            h
        } else {
            let sz = k << 4;
            if (c.end as usize) - (c.cur as usize) >= sz && !c.cur.is_null() {
                let p = c.cur;
                c.cur = p.add(sz);
                p
            } else {
                ax_refill(c, sz)
            }
        };
        ax_unlock(g);
        r
    }
    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if l.size() > 512 || l.align() > 16 {
            return std::alloc::System.dealloc(p, l);
        }
        let k = (l.size() + 15) >> 4;
        let g = ax_lock();
        let c = &mut *AX_G.0.get();
        *(p as *mut *mut u8) = c.free[k];
        c.free[k] = p;
        ax_unlock(g);
    }
    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if l.size() > 512 && n > 512 && l.align() <= 16 {
            return std::alloc::System.realloc(p, l, n);
        }
        if l.size() > 0 && l.size() <= 512 && l.align() <= 16 && n <= ((l.size() + 15) & !15) && n > 0 {
            return p;
        }
        let nl = Layout::from_size_align_unchecked(n, l.align());
        let q = self.alloc(nl);
        if !q.is_null() {
            std::ptr::copy_nonoverlapping(p, q, l.size().min(n));
            self.dealloc(p, l);
        }
        q
    }
}
#[global_allocator]
static AX_ALLOC: AxAlloc = AxAlloc;

thread_local! {
    /// set in worker threads of a parallel `map`: a trap is reported to the main thread
    static WORKER: std::cell::RefCell<Option<std::sync::mpsc::Sender<(usize, Result<Vec<u64>, u32>)>>> = const { std::cell::RefCell::new(None) };
}

#[cold]
#[inline(never)]
fn ax_trap(code: u32) -> ! {
    let w = WORKER.with(|w| w.borrow().clone());
    if let Some(tx) = w {
        let _ = tx.send((usize::MAX, Err(code)));
        loop {
            std::thread::park();
        }
    }
    OUT.with(|o| {
        let _ = o.borrow_mut().flush();
    });
    let (c, msg) = match code {
        1 => ("R0103", "division by zero"),
        2 => ("R0104", "negative exponent in integer power"),
        3 => ("R0100", "reached unreachable code"),
        4 => ("R0203", "log of a non-positive number"),
        5 => ("R0200", "cannot convert a non-finite float to int"),
        6 => ("R0101", "index out of range"),
        8 => ("R0112", "integer overflow: the result does not fit in 64 bits (compiled programs use 64-bit ints; `deem run` has unbounded ints)"),
        9 => ("R0201", "cannot parse the text as a number"),
        10 => ("R0102", "key not found"),
        11 => ("R0202", "min/max/pop of an empty array"),
        12 => ("R0301", "cannot read the file"),
        13 => ("R0302", "cannot write the file"),
        14 => ("R0110", "constant used before it was assigned"),
        15 => ("R0200", "invalid argument"),
        _ => ("R0199", "native error"),
    };
    eprintln!("runtime error[{}]: {}", c, msg);
    std::process::exit(2)
}
#[inline(always)]
fn ax_div(x: i64, y: i64) -> i64 {
    if y == 0 {
        ax_trap(1)
    }
    if y == -1 {
        return x.checked_neg().unwrap_or_else(|| ax_trap(8));
    }
    let (q, r) = (x / y, x % y);
    if r != 0 && (r ^ y) < 0 { q - 1 } else { q }
}
#[inline(always)]
fn ax_mod(x: i64, y: i64) -> i64 {
    if y == 0 {
        ax_trap(1)
    }
    if y == -1 {
        return 0;
    }
    let r = x % y;
    if r != 0 && (r ^ y) < 0 { r + y } else { r }
}
#[inline(always)]
fn ax_fdiv(x: f64, y: f64) -> f64 {
    if y == 0.0 {
        ax_trap(1)
    }
    x / y
}
#[inline(always)]
fn ax_chk(e: u32) {
    if e != 0 {
        ax_trap(e)
    }
}
#[inline(always)]
fn ax_u<T>(a: Option<T>) -> T {
    match a {
        Some(x) => x,
        None => ax_trap(3),
    }
}
#[inline(always)]
fn ax_r<T>(a: &Option<T>) -> &T {
    match a {
        Some(x) => x,
        None => ax_trap(3),
    }
}

// ---- strings ----
/// owner of a text buffer: one counted block, either `[header | bytes]` (short texts: a single
/// allocation) or `[header | String]` (long texts, can grow in place)
#[repr(C)]
struct OwnHdr {
    rc: std::cell::Cell<u32>,
    cap: u32, // u32::MAX: the block holds a String after the header
}
#[repr(C)]
struct OwnBig {
    h: OwnHdr,
    s: String,
}
struct Own(std::ptr::NonNull<OwnHdr>);
const OWN_BIG: u32 = u32::MAX;
const OWN_INLINE_MAX: usize = 256;
impl Clone for Own {
    #[inline(always)]
    fn clone(&self) -> Own {
        let h = unsafe { self.0.as_ref() };
        let c = h.rc.get().wrapping_add(1);
        if c == 0 {
            std::process::abort()
        }
        h.rc.set(c);
        Own(self.0)
    }
}
impl Drop for Own {
    #[inline]
    fn drop(&mut self) {
        let h = unsafe { self.0.as_ref() };
        let c = h.rc.get() - 1;
        h.rc.set(c);
        if c == 0 {
            unsafe { Own::free(self.0) }
        }
    }
}
impl Own {
    #[inline(never)]
    unsafe fn free(p: std::ptr::NonNull<OwnHdr>) {
        let cap = p.as_ref().cap;
        if cap == OWN_BIG {
            drop(Box::from_raw(p.as_ptr() as *mut OwnBig));
        } else {
            std::alloc::dealloc(p.as_ptr() as *mut u8, Layout::from_size_align_unchecked(8 + cap as usize, 8));
        }
    }
    /// the growable String when this is the only owner of a long text
    #[inline]
    fn big_mut(&mut self) -> Option<&mut String> {
        unsafe {
            let h = self.0.as_ref();
            if h.cap == OWN_BIG && h.rc.get() == 1 {
                Some(&mut (*(self.0.as_ptr() as *mut OwnBig)).s)
            } else {
                None
            }
        }
    }
}
#[derive(Clone)]
pub struct S {
    p: *const u8,
    n: u32,
    a: u32,
    o: Option<Own>,
}
impl S {
    #[inline(always)]
    fn b(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.p, self.n as usize) }
    }
    #[inline(always)]
    fn s(&self) -> &str {
        unsafe { std::str::from_utf8_unchecked(self.b()) }
    }
    #[inline(always)]
    fn ascii(&self) -> bool {
        self.a != 0
    }
    #[inline(always)]
    fn lit(x: &'static str, a: bool) -> S {
        S { p: x.as_ptr(), n: x.len() as u32, a: a as u32, o: None }
    }
    fn own_a(x: String, a: bool) -> S {
        if x.len() > u32::MAX as usize {
            ax_trap(15)
        }
        if x.is_empty() {
            return S::lit("", true);
        }
        let n = x.len();
        if n <= OWN_INLINE_MAX {
            unsafe {
                let b = std::alloc::alloc(Layout::from_size_align_unchecked(8 + n, 8));
                if b.is_null() {
                    ax_trap(15)
                }
                *(b as *mut OwnHdr) = OwnHdr { rc: std::cell::Cell::new(1), cap: n as u32 };
                std::ptr::copy_nonoverlapping(x.as_ptr(), b.add(8), n);
                return S { p: b.add(8), n: n as u32, a: a as u32, o: Some(Own(std::ptr::NonNull::new_unchecked(b as *mut OwnHdr))) };
            }
        }
        let p = x.as_ptr();
        let r = Box::new(OwnBig { h: OwnHdr { rc: std::cell::Cell::new(1), cap: OWN_BIG }, s: x });
        let r = unsafe { std::ptr::NonNull::new_unchecked(Box::into_raw(r) as *mut OwnHdr) };
        S { p, n: n as u32, a: a as u32, o: Some(Own(r)) }
    }
    fn own(x: String) -> S {
        let a = x.is_ascii();
        S::own_a(x, a)
    }
    #[inline(always)]
    fn sub(&self, lo: usize, hi: usize, a: bool) -> S {
        S { p: unsafe { self.p.add(lo) }, n: (hi - lo) as u32, a: a as u32, o: self.o.clone() }
    }
    /// a piece of this text at byte offsets on char boundaries
    #[inline(always)]
    fn piece(&self, lo: usize, hi: usize) -> S {
        let a = self.ascii() || self.b()[lo..hi].is_ascii();
        self.sub(lo, hi, a)
    }
}
impl PartialEq for S {
    #[inline]
    fn eq(&self, o: &S) -> bool {
        self.n == o.n && self.b() == o.b()
    }
}
impl Eq for S {}
impl Default for S {
    fn default() -> S {
        S::lit("", true)
    }
}
#[inline]
fn ax_str_len(s: &S) -> i64 {
    if s.ascii() {
        s.n as i64
    } else {
        s.s().chars().count() as i64
    }
}
const fn ax_dig2() -> [u8; 200] {
    let mut t = [0u8; 200];
    let mut i = 0;
    while i < 100 {
        t[2 * i] = b'0' + (i / 10) as u8;
        t[2 * i + 1] = b'0' + (i % 10) as u8;
        i += 1;
    }
    t
}
static AX_DIG2: [u8; 200] = ax_dig2();
#[inline]
fn ax_itoa(o: &mut String, v: i64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut n = v.unsigned_abs();
    while n >= 100 {
        let r = (n % 100) as usize;
        n /= 100;
        i -= 2;
        buf[i] = AX_DIG2[2 * r];
        buf[i + 1] = AX_DIG2[2 * r + 1];
    }
    if n >= 10 {
        i -= 2;
        buf[i] = AX_DIG2[2 * n as usize];
        buf[i + 1] = AX_DIG2[2 * n as usize + 1];
    } else {
        i -= 1;
        buf[i] = b'0' + n as u8;
    }
    if v < 0 {
        o.push('-');
    }
    o.push_str(unsafe { std::str::from_utf8_unchecked(&buf[i..]) });
}
fn ax_json_str(o: &mut String, s: &str) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
}
/// `a + b` on texts: appends in place when `a` is the only owner of its whole buffer
fn ax_sadd(a: Option<S>, b: &Option<S>) -> Option<S> {
    let mut a = ax_u(a);
    let b = ax_r(b);
    if b.n == 0 {
        return Some(a);
    }
    if a.n == 0 {
        return Some(b.clone());
    }
    let asc = a.ascii() && b.ascii();
    if let Some(rc) = &mut a.o {
        let (p, n) = (a.p, a.n as usize);
        if let Some(buf) = rc.big_mut() {
            if buf.as_ptr() == p && buf.len() == n {
                buf.push_str(b.s());
                a.p = buf.as_ptr();
                a.n = buf.len() as u32;
                a.a = asc as u32;
                return Some(a);
            }
        }
    }
    let mut s = String::with_capacity(a.n as usize + b.n as usize);
    s.push_str(a.s());
    s.push_str(b.s());
    Some(S::own_a(s, asc))
}
fn ax_scmp(a: &Option<S>, b: &Option<S>) -> Ordering {
    ax_r(a).b().cmp(ax_r(b).b())
}
fn ax_tostr<T: Val>(x: &T) -> Option<S> {
    let mut s = String::new();
    x.show(&mut s, false);
    Some(S::own(s))
}
fn ax_itos(x: i64) -> Option<S> {
    let mut s = String::with_capacity(20);
    ax_itoa(&mut s, x);
    Some(S::own_a(s, true))
}
fn ax_str_at(s: &Option<S>, i: i64) -> Option<S> {
    let s = ax_r(s);
    if s.ascii() {
        let n = s.n as i64;
        let j = if i < 0 { i + n } else { i };
        if j < 0 || j >= n {
            ax_trap(6)
        }
        return Some(s.sub(j as usize, j as usize + 1, true));
    }
    let n = s.s().chars().count() as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        ax_trap(6)
    }
    let (lo, c) = s.s().char_indices().nth(j as usize).unwrap();
    Some(s.piece(lo, lo + c.len_utf8()))
}
fn ax_slice_bounds(lo: i64, hi: i64, n: usize) -> (usize, usize) {
    let n = n as i64;
    let f = |x: i64| if x < 0 { (x + n).max(0) } else { x.min(n) };
    let (a, b) = (f(lo), f(hi));
    (a as usize, b.max(a) as usize)
}
fn ax_str_slice(s: &Option<S>, lo: i64, hi: i64) -> Option<S> {
    let s = ax_r(s);
    if s.ascii() {
        let (a, b) = ax_slice_bounds(lo, hi, s.n as usize);
        return Some(s.sub(a, b, true));
    }
    let idx: Vec<usize> = s.s().char_indices().map(|(i, _)| i).chain(std::iter::once(s.n as usize)).collect();
    let (a, b) = ax_slice_bounds(lo, hi, idx.len() - 1);
    Some(s.piece(idx[a], idx[b]))
}
fn ax_arr_slice<T: Clone>(a: &Ar<T>, lo: i64, hi: i64) -> Ar<T> {
    let a = ax_r(a);
    let (x, y) = ax_slice_bounds(lo, hi, a.len());
    Some(Rc::new(a[x..y].to_vec()))
}
#[inline(always)]
fn ax_ws(b: u8) -> bool {
    b == b' ' || (9..=13).contains(&b)
}
fn ax_split(s: &Option<S>, sep: &Option<S>) -> Ar<S> {
    let s = ax_r(s);
    let sep = ax_r(sep);
    let mut v: Vec<S> = Vec::new();
    if sep.n == 0 {
        if s.ascii() {
            let b = s.b();
            let n = b.len();
            let mut i = 0;
            loop {
                while i < n && ax_ws(b[i]) {
                    i += 1;
                }
                if i >= n {
                    break;
                }
                let st = i;
                while i < n && !ax_ws(b[i]) {
                    i += 1;
                }
                v.push(s.sub(st, i, true));
            }
        } else {
            let base = s.p as usize;
            for w in s.s().split_whitespace() {
                let lo = w.as_ptr() as usize - base;
                v.push(s.piece(lo, lo + w.len()));
            }
        }
    } else if sep.n == 1 {
        let c = sep.b()[0];
        let b = s.b();
        let mut st = 0;
        for (i, &x) in b.iter().enumerate() {
            if x == c {
                v.push(s.piece(st, i));
                st = i + 1;
            }
        }
        v.push(s.piece(st, b.len()));
    } else {
        let base = s.p as usize;
        for w in s.s().split(sep.s()) {
            let lo = w.as_ptr() as usize - base;
            v.push(s.piece(lo, lo + w.len()));
        }
    }
    Some(Rc::new(v))
}
/// `split(s, sep)[k]` without building the array
fn ax_split_nth(s: &Option<S>, sep: &Option<S>, k: i64) -> Option<S> {
    let (t, p) = (ax_r(s), ax_r(sep));
    if p.n == 1 && k >= 0 {
        let c = p.b()[0];
        let b = t.b();
        let mut st = 0;
        let mut seen = 0i64;
        for (i, &x) in b.iter().enumerate() {
            if x == c {
                if seen == k {
                    return Some(t.piece(st, i));
                }
                seen += 1;
                st = i + 1;
            }
        }
        if seen == k {
            return Some(t.piece(st, b.len()));
        }
        ax_trap(6)
    }
    Some(ax_idx(&ax_split(s, sep), k))
}
fn ax_lines_of(s: &S) -> Ar<S> {
    let base = s.p as usize;
    let n = s.b().iter().filter(|&&b| b == b'\n').count() + 1;
    let mut v: Vec<S> = Vec::with_capacity(n);
    for l in s.s().lines() {
        let lo = l.as_ptr() as usize - base;
        v.push(s.piece(lo, lo + l.len()));
    }
    Some(Rc::new(v))
}
fn ax_read_file(p: &Option<S>) -> S {
    // one read into one buffer; the ASCII scan doubles as the UTF-8 validation
    match std::fs::read(ax_r(p).s()) {
        Ok(v) => {
            let a = v.is_ascii();
            if !a && std::str::from_utf8(&v).is_err() {
                ax_trap(12)
            }
            S::own_a(unsafe { String::from_utf8_unchecked(v) }, a)
        }
        Err(_) => ax_trap(12),
    }
}
fn ax_lines(p: &Option<S>) -> Ar<S> {
    let s = ax_read_file(p);
    ax_lines_of(&s)
}
fn ax_read(p: &Option<S>) -> Option<S> {
    Some(ax_read_file(p))
}
fn ax_write(p: &Option<S>, s: &Option<S>, append: bool) {
    let r = if append {
        use std::io::Write;
        std::fs::OpenOptions::new().create(true).append(true).open(ax_r(p).s()).and_then(|mut f| f.write_all(ax_r(s).b()))
    } else {
        std::fs::write(ax_r(p).s(), ax_r(s).b())
    };
    if r.is_err() {
        ax_trap(13)
    }
}
fn ax_exists(p: &Option<S>) -> bool {
    std::path::Path::new(ax_r(p).s()).exists()
}
fn ax_input() -> Option<S> {
    OUT.with(|o| {
        let _ = o.borrow_mut().flush();
    });
    let mut l = String::new();
    let _ = std::io::stdin().read_line(&mut l);
    Some(S::own(l.trim_start_matches('\u{FEFF}').trim_end_matches(['\n', '\r']).to_string()))
}
fn ax_args() -> Ar<S> {
    Some(Rc::new(std::env::args().skip(1).map(S::own).collect()))
}
fn ax_time() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
#[inline]
fn ax_parse_int(s: &Option<S>) -> i64 {
    let s = ax_r(s);
    let b = s.b();
    let (neg, d) = match b.first() {
        Some(b'-') => (true, &b[1..]),
        Some(b'+') => (false, &b[1..]),
        _ => (false, b),
    };
    if !d.is_empty() && d.len() <= 18 {
        let mut v: i64 = 0;
        let mut ok = true;
        for &c in d {
            let x = c.wrapping_sub(b'0');
            if x > 9 {
                ok = false;
                break;
            }
            v = v * 10 + x as i64;
        }
        if ok {
            return if neg { -v } else { v };
        }
    }
    ax_parse_int_slow(s.s())
}
#[cold]
fn ax_parse_int_slow(s: &str) -> i64 {
    if let Ok(v) = s.trim().parse::<i64>() {
        return v;
    }
    // a valid integer that does not fit in 64 bits is an overflow, anything else a parse error
    let t = s.trim();
    let d = t.strip_prefix(['-', '+']).unwrap_or(t);
    if !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()) {
        ax_trap(8)
    }
    ax_trap(9)
}
fn ax_parse_float(s: &Option<S>) -> f64 {
    match ax_r(s).s().trim().parse::<f64>() {
        Ok(v) => v,
        Err(_) => ax_trap(9),
    }
}
fn ax_str_bool(s: &Option<S>) -> bool {
    match ax_r(s).s() {
        "true" => true,
        "false" => false,
        x => !x.is_empty(),
    }
}
fn ax_upper(s: Option<S>) -> Option<S> {
    let s = ax_u(s);
    if s.ascii() {
        if !s.b().iter().any(|c| c.is_ascii_lowercase()) {
            return Some(s);
        }
        let mut v = s.b().to_vec();
        v.make_ascii_uppercase();
        return Some(S::own_a(unsafe { String::from_utf8_unchecked(v) }, true));
    }
    Some(S::own(s.s().to_uppercase()))
}
fn ax_lower(s: Option<S>) -> Option<S> {
    let s = ax_u(s);
    if s.ascii() {
        if !s.b().iter().any(|c| c.is_ascii_uppercase()) {
            return Some(s);
        }
        let mut v = s.b().to_vec();
        v.make_ascii_lowercase();
        return Some(S::own_a(unsafe { String::from_utf8_unchecked(v) }, true));
    }
    Some(S::own(s.s().to_lowercase()))
}
fn ax_trim(s: &Option<S>) -> Option<S> {
    let s = ax_r(s);
    let t = s.s().trim();
    let lo = t.as_ptr() as usize - s.p as usize;
    Some(s.sub(lo, lo + t.len(), s.ascii() || t.is_ascii()))
}
fn ax_replace(s: &Option<S>, a: &Option<S>, b: &Option<S>) -> Option<S> {
    Some(S::own(ax_r(s).s().replace(ax_r(a).s(), ax_r(b).s())))
}
fn ax_starts(s: &Option<S>, p: &Option<S>) -> bool {
    ax_r(s).b().starts_with(ax_r(p).b())
}
fn ax_ends(s: &Option<S>, p: &Option<S>) -> bool {
    ax_r(s).b().ends_with(ax_r(p).b())
}
fn ax_str_find(s: &Option<S>, p: &Option<S>) -> i64 {
    let s = ax_r(s);
    match s.s().find(ax_r(p).s()) {
        Some(byte) => {
            if s.ascii() {
                byte as i64
            } else {
                s.s()[..byte].chars().count() as i64
            }
        }
        None => -1,
    }
}
fn ax_chars(s: &Option<S>) -> Ar<S> {
    let s = ax_r(s);
    if s.ascii() {
        return Some(Rc::new((0..s.n as usize).map(|i| s.sub(i, i + 1, true)).collect()));
    }
    Some(Rc::new(s.s().char_indices().map(|(i, c)| s.piece(i, i + c.len_utf8())).collect()))
}
fn ax_str_rev(s: Option<S>) -> Option<S> {
    let s = ax_u(s);
    let a = s.ascii();
    Some(S::own_a(s.s().chars().rev().collect(), a))
}
fn ax_ord(s: &Option<S>) -> i64 {
    let mut it = ax_r(s).s().chars();
    match (it.next(), it.next()) {
        (Some(c), None) => c as i64,
        _ => ax_trap(15),
    }
}
fn ax_chr(x: i64) -> Option<S> {
    match char::from_u32(x as u32) {
        Some(c) => Some(S::own(c.to_string())),
        None => ax_trap(15),
    }
}
fn ax_class(s: &Option<S>, k: u32) -> bool {
    let s = ax_r(s).s();
    !s.is_empty()
        && s.chars().all(|c| match k {
            0 => c.is_alphabetic(),
            1 => c.is_ascii_digit(),
            2 => c.is_whitespace(),
            3 => c.is_uppercase(),
            _ => c.is_lowercase(),
        })
}
fn ax_join<T: Val>(a: &Ar<T>, sep: &Option<S>) -> Option<S> {
    let a = ax_r(a);
    let sep = ax_r(sep);
    let mut s = String::new();
    for (i, x) in a.iter().enumerate() {
        if i > 0 {
            s.push_str(sep.s());
        }
        x.show(&mut s, false);
    }
    Some(S::own(s))
}
fn ax_join_s(a: &Ar<S>, sep: &Option<S>) -> Option<S> {
    let a = ax_r(a);
    let sep = ax_r(sep);
    let total = a.iter().map(|x| x.n as usize).sum::<usize>() + sep.n as usize * a.len().saturating_sub(1);
    let mut s = String::with_capacity(total);
    let mut asc = sep.ascii() || a.len() < 2;
    for (i, x) in a.iter().enumerate() {
        if i > 0 {
            s.push_str(sep.s());
        }
        s.push_str(x.s());
    }
    asc = asc && a.iter().all(|x| x.ascii());
    Some(S::own_a(s, asc))
}

// ---- values: printing, ordering, equality ----
pub trait Val: Clone {
    fn show(&self, o: &mut String, nested: bool);
    fn cmpv(&self, b: &Self) -> Ordering;
    fn eqv(&self, b: &Self) -> bool;
}
impl Val for i64 {
    #[inline]
    fn show(&self, o: &mut String, _: bool) {
        ax_itoa(o, *self)
    }
    #[inline]
    fn cmpv(&self, b: &i64) -> Ordering {
        self.cmp(b)
    }
    #[inline]
    fn eqv(&self, b: &i64) -> bool {
        self == b
    }
}
impl Val for f64 {
    fn show(&self, o: &mut String, _: bool) {
        o.push_str(&fmt_float(*self))
    }
    #[inline]
    fn cmpv(&self, b: &f64) -> Ordering {
        self.partial_cmp(b).unwrap_or(Ordering::Equal)
    }
    #[inline]
    fn eqv(&self, b: &f64) -> bool {
        self == b
    }
}
impl Val for bool {
    fn show(&self, o: &mut String, _: bool) {
        o.push_str(if *self { "true" } else { "false" })
    }
    fn cmpv(&self, b: &bool) -> Ordering {
        self.cmp(b)
    }
    fn eqv(&self, b: &bool) -> bool {
        self == b
    }
}
/// bools inside containers
impl Val for u8 {
    fn show(&self, o: &mut String, _: bool) {
        o.push_str(if *self != 0 { "true" } else { "false" })
    }
    fn cmpv(&self, b: &u8) -> Ordering {
        self.cmp(b)
    }
    fn eqv(&self, b: &u8) -> bool {
        self == b
    }
}
impl Val for () {
    fn show(&self, o: &mut String, _: bool) {
        o.push_str("()")
    }
    fn cmpv(&self, _: &()) -> Ordering {
        Ordering::Equal
    }
    fn eqv(&self, _: &()) -> bool {
        true
    }
}
impl Val for (i64, i64) {
    fn show(&self, o: &mut String, _: bool) {
        ax_itoa(o, self.0);
        o.push_str("..");
        ax_itoa(o, self.1);
    }
    fn cmpv(&self, _: &(i64, i64)) -> Ordering {
        Ordering::Equal
    }
    fn eqv(&self, b: &(i64, i64)) -> bool {
        self == b
    }
}
impl Val for S {
    fn show(&self, o: &mut String, nested: bool) {
        if nested {
            ax_json_str(o, self.s())
        } else {
            o.push_str(self.s())
        }
    }
    #[inline]
    fn cmpv(&self, b: &S) -> Ordering {
        self.b().cmp(b.b())
    }
    #[inline]
    fn eqv(&self, b: &S) -> bool {
        self == b
    }
}
impl<T: Val> Val for Rc<Vec<T>> {
    fn show(&self, o: &mut String, _: bool) {
        o.push('[');
        for (i, x) in self.iter().enumerate() {
            if i > 0 {
                o.push_str(", ");
            }
            x.show(o, true);
        }
        o.push(']');
    }
    fn cmpv(&self, b: &Self) -> Ordering {
        for (x, y) in self.iter().zip(b.iter()) {
            let c = x.cmpv(y);
            if c != Ordering::Equal {
                return c;
            }
        }
        self.len().cmp(&b.len())
    }
    fn eqv(&self, b: &Self) -> bool {
        self.len() == b.len() && self.iter().zip(b.iter()).all(|(x, y)| x.eqv(y))
    }
}
impl<K: AKey, V: Val> Val for Rc<AMap<K, V>> {
    fn show(&self, o: &mut String, _: bool) {
        o.push('{');
        for (i, (k, v)) in self.e.iter().enumerate() {
            if i > 0 {
                o.push_str(", ");
            }
            k.show(o, true);
            o.push_str(": ");
            v.show(o, true);
        }
        o.push('}');
    }
    fn cmpv(&self, _: &Self) -> Ordering {
        Ordering::Equal
    }
    fn eqv(&self, b: &Self) -> bool {
        self.e.len() == b.e.len() && self.e.iter().all(|(k, v)| b.find(k).map(|j| b.e[j].1.eqv(v)).unwrap_or(false))
    }
}
impl<T: Val> Val for Option<T> {
    fn show(&self, o: &mut String, nested: bool) {
        ax_r(self).show(o, nested)
    }
    fn cmpv(&self, b: &Self) -> Ordering {
        ax_r(self).cmpv(ax_r(b))
    }
    fn eqv(&self, b: &Self) -> bool {
        ax_r(self).eqv(ax_r(b))
    }
}
#[inline]
fn ax_show_line(o: &mut String) {
    let n = o.len();
    if n > 0 {
        // the last separator becomes the newline
        unsafe { o.as_bytes_mut()[n - 1] = b'\n' };
    } else {
        o.push('\n');
    }
    emit(o);
}

// ---- maps: insertion-ordered, open addressing with a multiplicative (Fx-style) hash ----
pub trait AKey: Val + Eq {
    fn hk(&self) -> u64;
}
const FXK: u64 = 0x51_7c_c1_b7_27_22_0a_95;
impl AKey for i64 {
    #[inline(always)]
    fn hk(&self) -> u64 {
        (*self as u64).wrapping_mul(FXK)
    }
}
impl AKey for u8 {
    #[inline(always)]
    fn hk(&self) -> u64 {
        (*self as u64 + 1).wrapping_mul(FXK)
    }
}
impl AKey for S {
    #[inline]
    fn hk(&self) -> u64 {
        let b = self.b();
        let mut h: u64 = b.len() as u64;
        let mut c = b.chunks_exact(8);
        for w in &mut c {
            h = (h.rotate_left(5) ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(FXK);
        }
        let r = c.remainder();
        if !r.is_empty() {
            let mut t = [0u8; 8];
            t[..r.len()].copy_from_slice(r);
            h = (h.rotate_left(5) ^ u64::from_le_bytes(t)).wrapping_mul(FXK);
        }
        h
    }
}
#[derive(Clone)]
pub struct AMap<K, V> {
    e: Vec<(K, V)>,
    /// slot: (entry index + 1) | hash tag << 32; 0 = empty
    t: Vec<u64>,
    shift: u32,
    /// entry of the last lookup (`m[k] = (m[k] ?? 0) + 1` finds the key once)
    last: std::cell::Cell<u32>,
}
impl<K: AKey, V: Val> AMap<K, V> {
    fn new() -> Self {
        AMap { e: Vec::new(), t: Vec::new(), shift: 64, last: std::cell::Cell::new(0) }
    }
    #[inline]
    fn find(&self, k: &K) -> Option<usize> {
        let l = self.last.get() as usize;
        if l > 0 && l <= self.e.len() && self.e[l - 1].0 == *k {
            return Some(l - 1);
        }
        if self.t.is_empty() {
            return None;
        }
        let h = k.hk();
        let mask = self.t.len() - 1;
        let tag = (h as u32 | 1) as u64;
        let mut i = (h >> self.shift) as usize;
        loop {
            let x = unsafe { *self.t.get_unchecked(i) };
            if x == 0 {
                return None;
            }
            if (x >> 32) == tag {
                let j = (x as u32 - 1) as usize;
                if unsafe { &self.e.get_unchecked(j).0 } == k {
                    self.last.set(j as u32 + 1);
                    return Some(j);
                }
            }
            i = (i + 1) & mask;
        }
    }
    fn place(&mut self, h: u64, j: usize) {
        let mask = self.t.len() - 1;
        let tag = (h as u32 | 1) as u64;
        let mut i = (h >> self.shift) as usize;
        while self.t[i] != 0 {
            i = (i + 1) & mask;
        }
        self.t[i] = (j as u64 + 1) | (tag << 32);
    }
    fn rebuild(&mut self, cap: usize) {
        let cap = cap.next_power_of_two().max(8);
        self.t = vec![0; cap];
        self.shift = 64 - cap.trailing_zeros();
        for j in 0..self.e.len() {
            let h = self.e[j].0.hk();
            self.place(h, j);
        }
    }
    fn set(&mut self, k: K, v: V) {
        if let Some(j) = self.find(&k) {
            self.e[j].1 = v;
            return;
        }
        if (self.e.len() + 1) * 2 > self.t.len() {
            self.rebuild((self.e.len() + 1) * 4);
        }
        let h = k.hk();
        let j = self.e.len();
        self.e.push((k, v));
        self.place(h, j);
        self.last.set(j as u32 + 1);
    }
    fn del(&mut self, k: &K) {
        if let Some(j) = self.find(k) {
            self.e.remove(j);
            self.last.set(0);
            let n = self.t.len();
            self.rebuild(n);
        }
    }
}
type Mp<K, V> = Option<Rc<AMap<K, V>>>;
fn ax_map_new<K: AKey, V: Val>() -> Mp<K, V> {
    Some(Rc::new(AMap::new()))
}
#[inline]
fn ax_mget<K: AKey, V: Val>(m: &Mp<K, V>, k: &K) -> V {
    let m = ax_r(m);
    match m.find(k) {
        Some(j) => unsafe { m.e.get_unchecked(j).1.clone() },
        None => ax_trap(10),
    }
}
#[inline]
fn ax_getor<K: AKey, V: Val>(m: &Mp<K, V>, k: &K, d: V) -> V {
    let m = ax_r(m);
    match m.find(k) {
        Some(j) => unsafe { m.e.get_unchecked(j).1.clone() },
        None => d,
    }
}
#[inline]
fn ax_has<K: AKey, V: Val>(m: &Mp<K, V>, k: &K) -> bool {
    ax_r(m).find(k).is_some()
}
#[inline]
fn ax_mset<K: AKey, V: Val>(m: Mp<K, V>, k: K, v: V) -> Mp<K, V> {
    let mut m = ax_u(m);
    Rc::make_mut(&mut m).set(k, v);
    Some(m)
}
fn ax_mdel<K: AKey, V: Val>(m: Mp<K, V>, k: &K) -> Mp<K, V> {
    let mut m = ax_u(m);
    Rc::make_mut(&mut m).del(k);
    Some(m)
}
fn ax_keys<K: AKey, V: Val>(m: &Mp<K, V>) -> Ar<K> {
    Some(Rc::new(ax_r(m).e.iter().map(|x| x.0.clone()).collect()))
}
fn ax_vals<K: AKey, V: Val>(m: &Mp<K, V>) -> Ar<V> {
    Some(Rc::new(ax_r(m).e.iter().map(|x| x.1.clone()).collect()))
}
#[inline]
fn ax_mslot<'a, K: AKey, V: Val>(m: &'a mut Rc<AMap<K, V>>, k: &K) -> &'a mut V {
    let m = Rc::make_mut(m);
    match m.find(k) {
        Some(j) => &mut m.e[j].1,
        None => ax_trap(10),
    }
}

// ---- arrays ----
type Ar<T> = Option<Rc<Vec<T>>>;
#[inline(always)]
fn ax_ref<T>(a: &Ar<T>) -> &Rc<Vec<T>> {
    ax_r(a)
}
#[inline(always)]
fn ax_own<T>(a: Ar<T>) -> Rc<Vec<T>> {
    ax_u(a)
}
#[inline(always)]
fn ax_at<T>(a: &Rc<Vec<T>>, i: i64) -> usize {
    let n = a.len() as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        ax_trap(6)
    }
    j as usize
}
#[inline(always)]
fn ax_idx<T: Clone>(a: &Ar<T>, i: i64) -> T {
    let a = ax_ref(a);
    let j = ax_at(a, i);
    // SAFETY: `ax_at` checked the index.
    unsafe { a.get_unchecked(j).clone() }
}
#[inline(always)]
fn ax_aslot<T: Clone>(a: &mut Rc<Vec<T>>, i: i64) -> &mut T {
    let j = ax_at(a, i);
    &mut Rc::make_mut(a)[j]
}
#[inline(always)]
fn ax_set<T: Clone>(mut a: Ar<T>, i: i64, x: T) -> Ar<T> {
    // fast path: the only owner and an index in range — one store, the array stays in place
    if let Some(rc) = &mut a {
        if let Some(v) = Rc::get_mut(rc) {
            let n = v.len() as i64;
            let j = if i < 0 { i + n } else { i };
            if (j as u64) < (n as u64) {
                // SAFETY: 0 <= j < len.
                unsafe { *v.get_unchecked_mut(j as usize) = x };
                return a;
            }
        }
    }
    ax_set_slow(a, i, x)
}
#[cold]
#[inline(never)]
fn ax_set_slow<T: Clone>(a: Ar<T>, i: i64, x: T) -> Ar<T> {
    let mut a = ax_own(a);
    let j = ax_at(&a, i);
    Rc::make_mut(&mut a)[j] = x;
    Some(a)
}
#[inline(always)]
fn ax_push<T: Clone>(mut a: Ar<T>, x: T) -> Ar<T> {
    if let Some(rc) = &mut a {
        if let Some(v) = Rc::get_mut(rc) {
            v.push(x);
            return a;
        }
    }
    let mut a = ax_own(a);
    Rc::make_mut(&mut a).push(x);
    Some(a)
}
fn ax_pop<T: Clone>(a: Ar<T>) -> Ar<T> {
    let mut a = ax_own(a);
    if Rc::make_mut(&mut a).pop().is_none() {
        ax_trap(11)
    }
    Some(a)
}
#[inline(always)]
fn ax_cat<T: Clone>(a: Ar<T>, b: &Ar<T>) -> Ar<T> {
    let mut a = ax_own(a);
    Rc::make_mut(&mut a).extend_from_slice(ax_ref(b));
    Some(a)
}
#[inline(always)]
fn ax_fill<T: Clone>(n: i64, x: T) -> Ar<T> {
    Some(Rc::new(vec![x; n.max(0) as usize]))
}
fn ax_sort<T: Val>(a: Ar<T>) -> Ar<T> {
    let mut a = ax_own(a);
    Rc::make_mut(&mut a).sort_by(|x, y| x.cmpv(y));
    Some(a)
}
fn ax_sort_i(a: Ar<i64>) -> Ar<i64> {
    let mut a = ax_own(a);
    Rc::make_mut(&mut a).sort_unstable();
    Some(a)
}
fn ax_sortby<T: Val, K: Val>(a: Ar<T>, k: Ar<K>) -> Ar<T> {
    let a = ax_own(a);
    let k = ax_own(k);
    let mut ix: Vec<usize> = (0..a.len()).collect();
    ix.sort_by(|&x, &y| k[x].cmpv(&k[y]));
    Some(Rc::new(ix.into_iter().map(|i| a[i].clone()).collect()))
}
fn ax_rev<T: Clone>(a: Ar<T>) -> Ar<T> {
    let mut a = ax_own(a);
    Rc::make_mut(&mut a).reverse();
    Some(a)
}
fn ax_minmax<T: Val>(a: &Ar<T>, max: bool) -> T {
    let a = ax_ref(a);
    if a.is_empty() {
        ax_trap(11)
    }
    let want = if max { Ordering::Greater } else { Ordering::Less };
    let mut best = &a[0];
    for x in a.iter().skip(1) {
        if x.cmpv(best) == want {
            best = x;
        }
    }
    best.clone()
}
fn ax_find<T: Val>(a: &Ar<T>, x: &T) -> i64 {
    ax_ref(a).iter().position(|y| y.eqv(x)).map(|p| p as i64).unwrap_or(-1)
}
fn ax_range_arr(r: (i64, i64)) -> Ar<i64> {
    Some(Rc::new((r.0..r.1).collect()))
}
#[inline(always)]
fn ax_range_at(r: (i64, i64), i: i64) -> i64 {
    let n = (r.1 - r.0).max(0);
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        ax_trap(6)
    }
    r.0 + j
}
pub trait Empty {
    fn empty() -> Self;
}
impl<T> Empty for Rc<Vec<T>> {
    fn empty() -> Self {
        Rc::new(Vec::new())
    }
}
impl Empty for S {
    fn empty() -> Self {
        S::lit("", true)
    }
}
impl<K: AKey, V: Val> Empty for Rc<AMap<K, V>> {
    fn empty() -> Self {
        Rc::new(AMap::new())
    }
}

// ---- parallel map (pure numeric closures; same results as the sequential order) ----
trait Bits: Copy + Send + 'static {
    fn to_b(self) -> u64;
    fn from_b(x: u64) -> Self;
}
impl Bits for i64 {
    fn to_b(self) -> u64 {
        self as u64
    }
    fn from_b(x: u64) -> i64 {
        x as i64
    }
}
impl Bits for f64 {
    fn to_b(self) -> u64 {
        self.to_bits()
    }
    fn from_b(x: u64) -> f64 {
        f64::from_bits(x)
    }
}
impl Bits for u8 {
    fn to_b(self) -> u64 {
        self as u64
    }
    fn from_b(x: u64) -> u8 {
        x as u8
    }
}
fn ax_par_map<X: Bits + Sync, R: Bits, F: Fn(X) -> R + Send + Sync + Copy + 'static>(xs: Vec<X>, f: F) -> Ar<R> {
    let n = xs.len();
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).min(n.max(1));
    if threads <= 1 || n < 2 {
        return Some(Rc::new(xs.into_iter().map(f).collect()));
    }
    AX_MULTI.store(true, Relaxed);
    let xs = std::sync::Arc::new(xs);
    let next = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let chunk = (n / (threads * 8)).max(1);
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Result<Vec<u64>, u32>)>();
    for _ in 0..threads {
        let (xs, next, tx) = (xs.clone(), next.clone(), tx.clone());
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                WORKER.with(|w| *w.borrow_mut() = Some(tx.clone()));
                loop {
                    let lo = next.fetch_add(chunk, std::sync::atomic::Ordering::Relaxed);
                    if lo >= xs.len() {
                        break;
                    }
                    let hi = (lo + chunk).min(xs.len());
                    let r: Vec<u64> = xs[lo..hi].iter().map(|&x| f(x).to_b()).collect();
                    let _ = tx.send((lo, Ok(r)));
                }
            })
            .expect("thread");
    }
    drop(tx);
    let mut out: Vec<R> = vec![R::from_b(0); n];
    let mut got = 0;
    while got < n {
        match rx.recv() {
            Ok((lo, Ok(r))) => {
                got += r.len();
                for (k, b) in r.into_iter().enumerate() {
                    out[lo + k] = R::from_b(b);
                }
            }
            Ok((_, Err(code))) => ax_trap(code),
            Err(_) => ax_trap(3),
        }
    }
    Some(Rc::new(out))
}
