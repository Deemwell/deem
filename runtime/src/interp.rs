//! IR interpreter (register VM over SSA). Each SSA value is a register slot.
//! Operands marked as "killed" by the liveness pass are *moved* out of their
//! register, which keeps reference counts at 1 and makes copy-on-write
//! mutation happen in place.

use crate::value::*;
use deem_compiler::ir::*;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct RtErrData {
    pub code: &'static str,
    pub msg: String,
    pub trace: Vec<String>,
}

/// Runtime error. Boxed so that `Result<Value, RtErr>` stays small on the hot path.
#[derive(Debug, Clone)]
pub struct RtErr(pub Box<RtErrData>);

impl std::ops::Deref for RtErr {
    type Target = RtErrData;
    fn deref(&self) -> &RtErrData {
        &self.0
    }
}

impl RtErr {
    pub fn new(code: &'static str, msg: impl Into<String>) -> RtErr {
        RtErr(Box::new(RtErrData { code, msg: msg.into(), trace: vec![] }))
    }
    pub fn render(&self) -> String {
        let mut s = format!("runtime error[{}]: {}\n", self.code, self.msg);
        for t in self.trace.iter().take(12) {
            s += &format!("   in {}\n", t);
        }
        if self.trace.len() > 12 {
            s += &format!("   ... {} more frames\n", self.trace.len() - 12);
        }
        s
    }
    /// AI rendering: `R0101 -1 3 in=f<main` (code, template slots, call trace).
    pub fn ai_line(&self) -> String {
        let mut s = deem_compiler::errcat::ai_body(self.code, &self.msg);
        if !self.trace.is_empty() {
            s += &format!(" in={}", self.trace.iter().take(8).cloned().collect::<Vec<_>>().join("<"));
        }
        s
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"code\":\"{}\",\"msg\":{},\"trace\":[{}]}}",
            self.code,
            deem_compiler::diag::json_str(&self.msg),
            self.trace.iter().map(|t| deem_compiler::diag::json_str(t)).collect::<Vec<_>>().join(",")
        )
    }
}

pub type R<T> = Result<T, RtErr>;

/// Native (JIT-compiled) entry: uniform trampoline `fn(args, out) -> status`.
/// Arguments/results are passed as 64-bit slots (ints, f64 bits, bools as 0/1).
#[derive(Clone, Copy)]
pub struct NativeEntry {
    pub ptr: unsafe extern "C" fn(*const u64, *mut u64) -> u64,
    pub arity: usize,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Enable automatic data parallelism (`|:`, map, filter) and `parallel` call groups.
    pub parallel: bool,
    /// Count calls and inclusive time per function.
    pub profile: bool,
    /// Minimal estimated work (elements × instructions) before a map runs in parallel.
    pub par_min_work: usize,
    pub args: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options { parallel: true, profile: false, par_min_work: 20_000, args: vec![] }
    }
}

#[derive(Default)]
pub struct Stats {
    pub par_maps: AtomicU64,
    pub par_calls: AtomicU64,
}

/// Output size limit in bytes (`--max-out` / `--untrusted`); u64::MAX = off.
pub static OUT_LIMIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
static OUT_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Interp<'m> {
    pub m: &'m Module,
    pub globals: Vec<OnceLock<Value>>,
    pub out: Mutex<std::io::BufWriter<std::io::Stdout>>,
    pub captured: Option<Mutex<String>>,
    pub native: Vec<Option<NativeEntry>>,
    pub opts: Options,
    pub stats: Stats,
    pub fmt_structs: Vec<(String, Vec<String>)>,
    /// per function: (calls, inclusive nanoseconds) — only with `opts.profile`
    pub prof: Vec<(AtomicU64, AtomicU64)>,
    /// cells of top-level variables that functions change (`deem__sget/sset/stake`)
    pub state: Mutex<std::collections::HashMap<i64, Value>>,
    /// a run that may be replayed (`deem run --jit` replays in the interpreter on integer overflow)
    pub replay: Option<Mutex<Replay>>,
}

/// What a replay needs: the output is held back (so a replay can drop it) and the input lines
/// read are logged (so a replay reads the same). `lost`: the run did something a replay would
/// repeat (output shown before input, a file written, too much output held).
#[derive(Default)]
pub struct Replay {
    pub hold: bool,
    pub held: String,
    pub lost: bool,
    pub log: Vec<String>,
    pub feed: std::collections::VecDeque<String>,
    /// the input is only the feed (end of input after it)
    pub closed: bool,
}

const HOLD_LIMIT: usize = 8 << 20;

fn kill(mask: u64, k: usize) -> bool {
    k < 64 && (mask >> k) & 1 == 1
}

#[inline]
fn fetch(regs: &mut [Value], v: ValueId, mask: u64, k: usize) -> Value {
    if kill(mask, k) {
        std::mem::take(&mut regs[v as usize])
    } else {
        regs[v as usize].clone()
    }
}

pub fn norm_index(i: i64, len: usize) -> R<usize> {
    let j = if i < 0 { i + len as i64 } else { i };
    if j < 0 || j >= len as i64 {
        return Err(RtErr::new("R0101", format!("index {} out of range for length {} (note: `a..b` includes b; for indices use `0..<len(xs)` or `@i,x:xs`)", i, len)));
    }
    Ok(j as usize)
}

pub fn slice_bounds(lo: i64, hi: i64, len: usize) -> (usize, usize) {
    let n = len as i64;
    let f = |x: i64| if x < 0 { (x + n).max(0) } else { x.min(n) };
    let (a, b) = (f(lo), f(hi));
    (a as usize, b.max(a) as usize)
}

/// Whether an int may grow beyond 64 bits. Off while JIT-compiled functions run (they hold
/// ints in machine registers): an overflow is then error R0112, and `deem run --jit` replays
/// the program in the interpreter with big integers on.
pub static BIG_INTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set from outside (a watchdog of `deem synth`): running programs stop at the next loop
/// back-edge or call with error R0704.
pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cold]
fn stopped() -> RtErr {
    RtErr::new("R0704", "stopped: time limit of the search")
}

#[inline(never)]
fn big_or_overflow(v: i128) -> R<Value> {
    if !BIG_INTS.load(Ordering::Relaxed) {
        return Err(RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"));
    }
    Ok(Value::from_i128(v))
}

/// Int operations where an operand is big, or whose result does not fit in 64 bits.
#[inline(never)]
fn big_bin(k: BinK, a: &Value, b: &Value) -> R<Value> {
    use crate::bigint::BigInt;
    if !BIG_INTS.load(Ordering::Relaxed) {
        return Err(RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"));
    }
    let (x, y) = (a.as_big().unwrap(), b.as_big().unwrap());
    let small = |v: &BigInt| v.to_i64().filter(|s| (0..=1 << 24).contains(s));
    Ok(match k {
        BinK::IAdd => Value::from_big(x.add(&y)),
        BinK::ISub => Value::from_big(x.sub(&y)),
        BinK::IMul => Value::from_big(x.mul(&y)),
        BinK::IDiv | BinK::IMod => {
            let (q, r) = x.divmod(&y).ok_or_else(|| RtErr::new("R0103", if k == BinK::IDiv { "integer division by zero" } else { "integer modulo by zero" }))?;
            Value::from_big(if k == BinK::IDiv { q } else { r })
        }
        BinK::IPow => {
            if y.neg {
                return Err(RtErr::new("R0104", "negative exponent in integer power"));
            }
            let e = y.to_i64().filter(|e| *e <= 1 << 32).ok_or_else(|| RtErr::new("R0112", "integer power: the exponent is too large"))?;
            Value::from_big(x.pow(e as u64))
        }
        BinK::IShl | BinK::IShr => {
            if y.neg {
                return Err(RtErr::new("R0199", "negative shift count"));
            }
            match small(&y) {
                Some(n) => Value::from_big(if k == BinK::IShl { x.shl(n as u64) } else { x.shr(n as u64) }),
                None if k == BinK::IShr => Value::Int(if x.neg { -1 } else { 0 }),
                None => return Err(RtErr::new("R0112", "shift count too large")),
            }
        }
        BinK::IAnd => Value::from_big(x.and(&y).ok_or_else(|| RtErr::new("R0199", "`&` of a negative integer beyond 64 bits is not supported"))?),
        BinK::ICmp(c) => Value::Bool(cmp_ord(c, x.cmp_big(&y))),
        _ => return Err(RtErr::new("R0199", format!("invalid operands int and int for {:?}", k))),
    })
}

/// `x ** e` for ints: 64-bit while it fits, big otherwise.
pub fn int_pow(x: i64, e: i64) -> R<Value> {
    match ipow(x, e) {
        Ok(v) => Ok(Value::Int(v)),
        Err(er) if er.code == "R0112" => big_bin(BinK::IPow, &Value::Int(x), &Value::Int(e)),
        Err(er) => Err(er),
    }
}

pub fn floor_div(x: i64, y: i64) -> R<i64> {
    if y == 0 {
        return Err(RtErr::new("R0103", "integer division by zero"));
    }
    let q = x.wrapping_div(y);
    Ok(if (x.wrapping_rem(y) != 0) && ((x < 0) != (y < 0)) { q - 1 } else { q })
}

pub fn floor_mod(x: i64, y: i64) -> R<i64> {
    if y == 0 {
        return Err(RtErr::new("R0103", "integer modulo by zero"));
    }
    let r = x.wrapping_rem(y);
    Ok(if r != 0 && ((r < 0) != (y < 0)) { r + y } else { r })
}

pub fn ipow(mut b: i64, e: i64) -> R<i64> {
    if e < 0 {
        return Err(RtErr::new("R0104", "negative exponent in integer power").clone());
    }
    let mut e = e as u64;
    let mut r: i64 = 1;
    while e > 0 {
        if e & 1 == 1 {
            r = r.checked_mul(b).ok_or_else(|| RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"))?;
        }
        e >>= 1;
        if e > 0 {
            b = b.checked_mul(b).ok_or_else(|| RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"))?;
        }
    }
    Ok(r)
}

pub fn fmod(x: f64, y: f64) -> R<f64> {
    if y == 0.0 {
        return Err(RtErr::new("R0103", "float modulo by zero"));
    }
    let r = x % y;
    Ok(if r != 0.0 && ((r < 0.0) != (y < 0.0)) { r + y } else { r })
}

fn cmp_ord(c: Cmp, o: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match c {
        Cmp::Eq => o == Equal,
        Cmp::Ne => o != Equal,
        Cmp::Lt => o == Less,
        Cmp::Le => o != Greater,
        Cmp::Gt => o == Greater,
        Cmp::Ge => o != Less,
    }
}

/// Per-thread pool of register frames (see `fasttls`: `thread_local!` is slow on windows-gnu).
static FRAMES: crate::fasttls::Slot = crate::fasttls::Slot::new();

#[inline]
fn frames() -> *mut Vec<Vec<Value>> {
    let p = FRAMES.get() as *mut Vec<Vec<Value>>;
    if !p.is_null() {
        return p;
    }
    let b = Box::into_raw(Box::new(Vec::new()));
    FRAMES.set(b as *mut u8);
    b
}

#[inline]
fn take_frame(n: usize) -> Vec<Value> {
    // SAFETY: the pool belongs to this thread and no reference to it is held across calls.
    let mut v = unsafe { (*frames()).pop() }.unwrap_or_default();
    v.resize(n, Value::Unit);
    v
}

#[inline]
fn give_frame(mut v: Vec<Value>) {
    v.clear();
    // SAFETY: as in `take_frame`; `v` is already empty, so nothing runs while the pool is borrowed.
    unsafe {
        let p = &mut *frames();
        if p.len() < 256 {
            p.push(v)
        }
    }
}

thread_local! {
    static MEMO: std::cell::RefCell<std::collections::HashMap<(u32, [i64; 4]), Value>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

const MEMO_LIMIT: usize = 4_000_000;

fn memo_key(fid: FuncId, vals: &mut dyn Iterator<Item = &Value>) -> (u32, [i64; 4]) {
    let mut k = [0i64; 4];
    for (i, v) in vals.enumerate().take(4) {
        k[i] = match v {
            Value::Int(x) => *x,
            Value::Bool(b) => *b as i64,
            _ => 0,
        };
    }
    (fid, k)
}

/// Message of the error caught by the most recent `??` ("" if it succeeded) — read by `error()`.
static LAST_ERR: crate::fasttls::Slot = crate::fasttls::Slot::new();

#[inline]
pub fn last_err() -> &'static mut String {
    let p = LAST_ERR.get() as *mut String;
    // SAFETY: the string belongs to this thread and callers do not keep the reference.
    unsafe {
        if !p.is_null() {
            return &mut *p;
        }
        let b = Box::into_raw(Box::new(String::new()));
        LAST_ERR.set(b as *mut u8);
        &mut *b
    }
}

thread_local! {
    static PAR_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl<'m> Interp<'m> {
    /// Nesting depth up to which `parallel{..}` groups fork: enough tasks to
    /// keep every core busy (≈ 4 × threads), no more.
    fn par_cutoff(&self) -> u32 {
        let t = rayon::current_num_threads().max(1) as u32;
        (32 - (t * 4).leading_zeros()).max(1)
    }

    pub fn new(m: &'m Module, opts: Options) -> Interp<'m> {
        Interp {
            m,
            globals: (0..m.globals.len()).map(|_| OnceLock::new()).collect(),
            out: Mutex::new(std::io::BufWriter::with_capacity(1 << 16, std::io::stdout())),
            captured: None,
            native: vec![None; m.funcs.len()],
            opts,
            stats: Stats::default(),
            fmt_structs: m.structs.iter().map(|s| (s.name.clone(), s.fields.iter().map(|f| f.0.clone()).collect())).collect(),
            prof: (0..m.funcs.len()).map(|_| (AtomicU64::new(0), AtomicU64::new(0))).collect(),
            state: Mutex::new(std::collections::HashMap::new()),
            replay: None,
        }
    }
    /// Capture program output in memory (tests, benchmarks).
    pub fn capture(mut self) -> Self {
        self.captured = Some(Mutex::new(String::new()));
        self
    }
    pub fn fmt(&self) -> Fmt<'_> {
        Fmt { struct_names: &self.fmt_structs }
    }
    pub fn write_out(&self, s: &str) {
        let limit = OUT_LIMIT.load(std::sync::atomic::Ordering::Relaxed);
        if limit != u64::MAX && OUT_BYTES.fetch_add(s.len() as u64, std::sync::atomic::Ordering::Relaxed) + s.len() as u64 > limit {
            self.flush();
            eprintln!("runtime error[R0703]: output limit of {} KB exceeded", limit / 1024);
            std::process::exit(3);
        }
        if let Some(r) = &self.replay {
            let mut r = r.lock().unwrap();
            if r.hold && !r.lost {
                r.held.push_str(s);
                if r.held.len() > HOLD_LIMIT {
                    let h = std::mem::take(&mut r.held);
                    r.lost = true;
                    drop(r);
                    self.emit(&h);
                }
                return;
            }
        }
        if let Some(c) = &self.captured {
            c.lock().unwrap().push_str(s);
        } else {
            let _ = self.out.lock().unwrap().write_all(s.as_bytes());
        }
    }
    pub fn flush(&self) {
        if let Some(r) = &self.replay {
            let mut r = r.lock().unwrap();
            if !r.held.is_empty() {
                let h = std::mem::take(&mut r.held);
                r.lost = true;
                drop(r);
                self.emit(&h);
            }
        }
        let _ = self.out.lock().unwrap().flush();
    }
    fn emit(&self, s: &str) {
        if let Some(c) = &self.captured {
            c.lock().unwrap().push_str(s);
        } else {
            let _ = self.out.lock().unwrap().write_all(s.as_bytes());
        }
    }
    /// Start a run whose JIT-compiled functions may overflow: output is held back and input
    /// logged, and ints stay within 64 bits (an overflow is error R0112, see `run_main_jit`).
    pub fn begin_jit_run(&mut self) {
        BIG_INTS.store(false, Ordering::Relaxed);
        self.replay = Some(Mutex::new(Replay { hold: true, ..Default::default() }));
    }
    /// Run the program with JIT-compiled functions; if an int outgrows 64 bits and nothing the
    /// run did has been seen, run it again in the interpreter (ints without bound, the same
    /// input, the first run's output dropped). The flag says whether it was replayed.
    pub fn run_main_jit(&mut self) -> (R<Value>, bool) {
        self.begin_jit_run();
        let r = self.run_main();
        BIG_INTS.store(true, Ordering::Relaxed);
        if !(matches!(&r, Err(e) if e.code == "R0112") && self.replayable()) {
            self.flush();
            return (r, false);
        }
        let log = std::mem::take(&mut self.replay.as_ref().unwrap().lock().unwrap().log);
        self.replay = Some(Mutex::new(Replay { feed: log.into(), ..Default::default() }));
        self.native.iter_mut().for_each(|n| *n = None);
        self.globals = (0..self.m.globals.len()).map(|_| OnceLock::new()).collect();
        self.state.lock().unwrap().clear();
        crate::builtins::reset_rng();
        (self.run_main(), true)
    }
    /// The run can be replayed from the start with the same result (nothing it did was seen).
    pub fn replayable(&self) -> bool {
        self.replay.as_ref().map(|r| !r.lock().unwrap().lost).unwrap_or(false)
    }
    /// Mark that the run did something a replay would repeat.
    pub fn lose_replay(&self) {
        if let Some(r) = &self.replay {
            let mut r = r.lock().unwrap();
            if r.hold {
                r.lost = true;
            }
        }
    }
    /// One line of standard input (logged for a replay, or taken from the log when replaying).
    pub fn read_line(&self) -> String {
        if let Some(r) = &self.replay {
            let mut r = r.lock().unwrap();
            if let Some(l) = r.feed.pop_front() {
                return l;
            }
            if r.closed {
                return String::new();
            }
        }
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
        // PowerShell pipes and Notepad files start with a UTF-8 byte-order mark; it is not input.
        if s.starts_with('\u{FEFF}') {
            s.drain(..'\u{FEFF}'.len_utf8());
        }
        if let Some(r) = &self.replay {
            let mut r = r.lock().unwrap();
            if r.hold {
                r.log.push(s.clone());
            }
        }
        s
    }
    pub fn output(&self) -> String {
        self.captured.as_ref().map(|c| c.lock().unwrap().clone()).unwrap_or_default()
    }

    pub fn run_main(&self) -> R<Value> {
        let r = self.call(self.m.entry, vec![]);
        // a failed run that may be replayed keeps its output held (the caller decides)
        if r.is_ok() || !self.replayable() {
            self.flush();
        }
        r
    }

    pub fn call_closure(&self, c: &Value, args: Vec<Value>) -> R<Value> {
        match c {
            Value::Closure(cl) => {
                if cl.caps.is_empty() {
                    self.call(cl.fid, args)
                } else {
                    let mut a = cl.caps.clone();
                    a.extend(args);
                    self.call(cl.fid, a)
                }
            }
            o => Err(RtErr::new("R0105", format!("cannot call a value of type {}", o.type_name()))),
        }
    }

    /// `call_closure` with one argument: no argument vector for interpreted, non-memoised functions.
    pub fn call_closure1(&self, c: &Value, x: Value) -> R<Value> {
        if let Value::Closure(cl) = c {
            let fid = cl.fid;
            let f = &self.m.funcs[fid as usize];
            if self.native[fid as usize].is_none() && !f.memo {
                if STOP.load(Ordering::Relaxed) {
                    return Err(stopped());
                }
                let mut regs = take_frame(f.value_types.len());
                let mut args = cl.caps.iter().cloned().chain(std::iter::once(x));
                for p in f.params.iter() {
                    if let Some(a) = args.next() {
                        regs[*p as usize] = a;
                    }
                }
                let r = self.timed(fid, || self.run_frame(f, &mut regs));
                give_frame(regs);
                return r;
            }
        }
        self.call_closure(c, vec![x])
    }

    fn call_native(&self, ne: &NativeEntry, fid: FuncId, args: &[Value]) -> R<Value> {
        let f = &self.m.funcs[fid as usize];
        let mut slots = [0u64; 16];
        for (i, a) in args.iter().enumerate().take(16) {
            slots[i] = crate::native::value_to_slot(a, &f.value_types[f.params[i] as usize]);
        }
        self.call_native_slots(ne, fid, &slots)
    }

    fn call_native_slots(&self, ne: &NativeEntry, fid: FuncId, slots: &[u64; 16]) -> R<Value> {
        let f = &self.m.funcs[fid as usize];
        let mut out = 0u64;
        let prev = crate::native::enter(self);
        let t0 = if self.opts.profile { Some(std::time::Instant::now()) } else { None };
        let st = unsafe { (ne.ptr)(slots.as_ptr(), &mut out) };
        if let Some(t) = t0 {
            self.prof[fid as usize].0.fetch_add(1, Ordering::Relaxed);
            self.prof[fid as usize].1.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
        crate::native::leave(prev);
        if st != 0 {
            let (code, msg) = crate::native::error_message(st);
            return Err(RtErr::new(code, msg).with_frame(&f.name));
        }
        Ok(crate::native::slot_to_value(out, &f.ret))
    }

    pub fn call(&self, fid: FuncId, args: Vec<Value>) -> R<Value> {
        if STOP.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        if let Some(ne) = &self.native[fid as usize] {
            return self.call_native(ne, fid, &args);
        }
        let f = &self.m.funcs[fid as usize];
        let key = if f.memo && !args.iter().any(|a| matches!(a, Value::Big(_))) { Some(memo_key(fid, &mut args.iter())) } else { None };
        if let Some(k) = &key {
            if let Some(v) = MEMO.with(|m| m.borrow().get(k).cloned()) {
                return Ok(v);
            }
        }
        let mut regs = take_frame(f.value_types.len());
        for (p, a) in f.params.iter().zip(args) {
            regs[*p as usize] = a;
        }
        let r = self.timed(fid, || self.run_frame(f, &mut regs));
        give_frame(regs);
        if let (Some(k), Ok(v)) = (key, &r) {
            MEMO.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() < MEMO_LIMIT {
                    m.insert(k, v.clone());
                }
            });
        }
        r
    }

    #[inline]
    fn timed(&self, fid: FuncId, body: impl FnOnce() -> R<Value>) -> R<Value> {
        if !self.opts.profile {
            return body();
        }
        let t = std::time::Instant::now();
        let r = body();
        self.prof[fid as usize].0.fetch_add(1, Ordering::Relaxed);
        self.prof[fid as usize].1.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        r
    }

    /// Direct call from an `Op::Call`: arguments go straight from the caller's
    /// registers into the callee frame (moved when they die at the call).
    #[inline]
    fn call_from(&self, fid: FuncId, caller: &mut [Value], xs: &[ValueId], km: u64) -> R<Value> {
        if STOP.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        if let Some(ne) = &self.native[fid as usize] {
            let f = &self.m.funcs[fid as usize];
            let mut slots = [0u64; 16];
            for (i, &x) in xs.iter().enumerate().take(16) {
                let t = &f.value_types[f.params[i] as usize];
                // an argument that dies here is moved: the callee may update it in place
                slots[i] = if kill(km, i) && !t.is_scalar() { crate::native::value_into_slot(std::mem::take(&mut caller[x as usize]), t) } else { crate::native::value_to_slot(&caller[x as usize], t) };
            }
            return self.call_native_slots(ne, fid, &slots);
        }
        let f = &self.m.funcs[fid as usize];
        let key = if f.memo && !xs.iter().any(|&x| matches!(caller[x as usize], Value::Big(_))) { Some(memo_key(fid, &mut xs.iter().map(|&x| &caller[x as usize]))) } else { None };
        if let Some(k) = &key {
            if let Some(v) = MEMO.with(|m| m.borrow().get(k).cloned()) {
                return Ok(v);
            }
        }
        let mut regs = take_frame(f.value_types.len());
        for (k, (&p, &x)) in f.params.iter().zip(xs).enumerate() {
            regs[p as usize] = fetch(caller, x, km, k);
        }
        let r = self.timed(fid, || self.run_frame(f, &mut regs));
        give_frame(regs);
        if let (Some(k), Ok(v)) = (key, &r) {
            MEMO.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() < MEMO_LIMIT {
                    m.insert(k, v.clone());
                }
            });
        }
        r
    }

    fn run_frame(&self, f: &Function, regs: &mut Vec<Value>) -> R<Value> {
        let regs = &mut regs[..];
        let mut handlers: Vec<BlockId> = Vec::new();
        let mut bi: usize = 0;
        let mut tmp: Vec<Value> = Vec::new();
        'blocks: loop {
            let b = &f.blocks[bi];
            for inst in &b.insts {
                // number arithmetic and comparisons: no call, no error plumbing
                if fast_scalar(inst, regs) {
                    continue;
                }
                if let Op::TryExit = inst.op {
                    handlers.pop();
                    continue;
                }
                if let Err(e) = self.exec(inst, regs) {
                    // with big ints off (a JIT run) an overflow is not caught: the run is replayed
                    let replay_it = e.code == "R0112" && !BIG_INTS.load(Ordering::Relaxed);
                    if let Some(h) = if replay_it { None } else { handlers.pop() } {
                        *last_err() = e.msg.clone();
                        bi = h as usize;
                        continue 'blocks;
                    }
                    return Err(e.with_frame(&f.name));
                }
            }
            match &b.term {
                Term::Jump(t, args) => {
                    if (*t as usize) <= bi && STOP.load(Ordering::Relaxed) {
                        return Err(stopped());
                    }
                    self.pass(regs, &mut tmp, args, &f.blocks[*t as usize].params, b.term_kill, 0);
                    bi = *t as usize;
                }
                Term::Br(c, t, ta, e, ea) => {
                    if ((*t as usize) <= bi || (*e as usize) <= bi) && STOP.load(Ordering::Relaxed) {
                        return Err(stopped());
                    }
                    let cond = matches!(regs[*c as usize], Value::Bool(true));
                    if cond {
                        self.pass(regs, &mut tmp, ta, &f.blocks[*t as usize].params, b.term_kill, 1);
                        bi = *t as usize;
                    } else {
                        self.pass(regs, &mut tmp, ea, &f.blocks[*e as usize].params, b.term_kill, 1 + ta.len());
                        bi = *e as usize;
                    }
                }
                Term::Ret(v) => return Ok(std::mem::take(&mut regs[*v as usize])),
                Term::TryEnter(body, h) => {
                    last_err().clear();
                    handlers.push(*h);
                    bi = *body as usize;
                }
                Term::Unreachable => {
                    let e = RtErr::new("R0100", "reached unreachable code");
                    if let Some(h) = handlers.pop() {
                        *last_err() = e.msg.clone();
                        bi = h as usize;
                        continue;
                    }
                    return Err(e.with_frame(&f.name));
                }
            }
        }
    }

    #[inline]
    fn pass(&self, regs: &mut [Value], tmp: &mut Vec<Value>, args: &[ValueId], params: &[ValueId], mask: u64, off: usize) {
        if args.is_empty() {
            return;
        }
        if args.len() == 1 {
            if let Value::Int(_) | Value::Float(_) | Value::Bool(_) = regs[args[0] as usize] {
                let v = regs[args[0] as usize].clone();
                put_scalar_any(regs, params[0], v);
                return;
            }
            let v = fetch(regs, args[0], mask, off);
            regs[params[0] as usize] = v;
            return;
        }
        if args.len() == 2 {
            let a = fetch(regs, args[0], mask, off);
            let b = fetch(regs, args[1], mask, off + 1);
            regs[params[0] as usize] = a;
            regs[params[1] as usize] = b;
            return;
        }
        if args.len() == 3 {
            let a = fetch(regs, args[0], mask, off);
            let b = fetch(regs, args[1], mask, off + 1);
            let c = fetch(regs, args[2], mask, off + 2);
            regs[params[0] as usize] = a;
            regs[params[1] as usize] = b;
            regs[params[2] as usize] = c;
            return;
        }
        if args.len() <= 8 {
            let mut buf: [Value; 8] = Default::default();
            for (k, &a) in args.iter().enumerate() {
                buf[k] = fetch(regs, a, mask, off + k);
            }
            for (k, &p) in params.iter().enumerate() {
                regs[p as usize] = std::mem::take(&mut buf[k]);
            }
            return;
        }
        tmp.clear();
        for (k, &a) in args.iter().enumerate() {
            tmp.push(fetch(regs, a, mask, off + k));
        }
        for (k, &p) in params.iter().enumerate() {
            regs[p as usize] = std::mem::take(&mut tmp[k]);
        }
    }

    fn exec(&self, inst: &Inst, regs: &mut [Value]) -> R<()> {
        let km = inst.kill;
        let v = match &inst.op {
            Op::Const(c) => match c {
                Const::Unit => Value::Unit,
                Const::Int(i) => Value::Int(*i),
                Const::Float(f) => Value::Float(*f),
                Const::Bool(b) => Value::Bool(*b),
                Const::Str(s) => Value::Str(crate::text::Text::new(s)),
            },
            Op::Undef => Value::Unit,
            Op::Bin(k, a, b) => {
                // fast path: int ∘ int without error plumbing
                if let (Value::Int(x), Value::Int(y)) = (&regs[*a as usize], &regs[*b as usize]) {
                    let (x, y) = (*x, *y);
                    let r = match k {
                        BinK::IAdd => x.checked_add(y).map(Value::Int),
                        BinK::ISub => x.checked_sub(y).map(Value::Int),
                        BinK::IMul => x.checked_mul(y).map(Value::Int),
                        BinK::IAnd => Some(Value::Int(x & y)),
                        BinK::IShl if (0..64).contains(&y) && (x << y) >> y == x => Some(Value::Int(x << y)),
                        BinK::IShr if (0..64).contains(&y) => Some(Value::Int(x >> y)),
                        BinK::ICmp(c) => Some(Value::Bool(match c {
                            Cmp::Eq => x == y,
                            Cmp::Ne => x != y,
                            Cmp::Lt => x < y,
                            Cmp::Le => x <= y,
                            Cmp::Gt => x > y,
                            Cmp::Ge => x >= y,
                        })),
                        BinK::IMod if y > 0 => Some(Value::Int(x.rem_euclid(y))),
                        _ => None,
                    };
                    if let Some(r) = r {
                        regs[inst.dst as usize] = r;
                        return Ok(());
                    }
                }
                match k {
                    BinK::SAdd if kill(km, 0) => {
                        let mut l = std::mem::take(&mut regs[*a as usize]);
                        if let (Value::Str(s), Value::Str(r)) = (&mut l, &regs[*b as usize]) {
                            s.push_str(r);
                        }
                        l
                    }
                    BinK::AAdd => {
                        let mut l = fetch(regs, *a, km, 0);
                        let r = &regs[*b as usize];
                        l.arr_extend(r);
                        l
                    }
                    _ => bin(*k, &regs[*a as usize], &regs[*b as usize])?,
                }
            }
            Op::Un(k, a) => self.un(*k, fetch(regs, *a, km, 0))?,
            Op::Call(f, xs) => self.call_from(*f, regs, xs, km)?,
            Op::CallInd(c, xs) => {
                let cl = regs[*c as usize].clone();
                let args: Vec<Value> = xs.iter().enumerate().map(|(k, &x)| fetch(regs, x, km, k + 1)).collect();
                self.call_closure(&cl, args)?
            }
            // frequent built-ins on values read in place: no argument frame, no reference counting
            Op::CallB(b, xs) => {
                if let Some(v) = fast_builtin(*b, regs, xs) {
                    if inst.dst != NO_VALUE {
                        regs[inst.dst as usize] = v;
                    }
                    return Ok(());
                }
                let mut args = take_frame(0);
                args.extend(xs.iter().enumerate().map(|(k, &x)| fetch(regs, x, km, k)));
                let r = crate::builtins::call(self, *b, &mut args);
                give_frame(args);
                r?
            }
            Op::Closure(f, xs) => {
                let caps: Vec<Value> = xs.iter().enumerate().map(|(k, &x)| fetch(regs, x, km, k)).collect();
                Value::Closure(Arc::new(ClosureV { fid: *f, caps }))
            }
            Op::Array(xs) => {
                let vals: Vec<Value> = xs.iter().enumerate().map(|(k, &x)| fetch(regs, x, km, k)).collect();
                Value::from_vec(vals)
            }
            Op::MapLit(xs) => {
                let mut m = crate::value::IndexMap::with_capacity_and_hasher(xs.len() / 2, Default::default());
                for k in (0..xs.len()).step_by(2) {
                    let key = regs[xs[k] as usize].to_key().ok_or_else(|| RtErr::new("R0106", "invalid map key"))?;
                    m.insert(key, fetch(regs, xs[k + 1], km, k + 1));
                }
                Value::Map(Arc::new(m))
            }
            Op::Struct(s, xs) => {
                let fields: Vec<Value> = xs.iter().enumerate().map(|(k, &x)| fetch(regs, x, km, k)).collect();
                Value::Struct(Arc::new(StructV { id: *s, fields }))
            }
            Op::Range(a, b) => match (&regs[*a as usize], &regs[*b as usize]) {
                (Value::Int(x), Value::Int(y)) => Value::Range(Arc::new((*x, *y))),
                _ => Value::Unit,
            },
            Op::Index(a, i) => index(&regs[*a as usize], &regs[*i as usize])?,
            Op::Field(a, i) => match &regs[*a as usize] {
                Value::Struct(s) => s.fields[*i as usize].clone(),
                o => return Err(RtErr::new("R0107", format!("field access on {}", o.type_name()))),
            },
            Op::SetPath(r, path, val) if path.len() == 1 && matches!(&path[0], PathElem::Index(i) if i != val) => {
                // `m[k] = v` / `a[i] = v`: the key is read in place (no reference-count traffic)
                let PathElem::Index(i) = &path[0] else { unreachable!() };
                let mut root = fetch(regs, *r, km, 0);
                let nv = fetch(regs, *val, km, 2);
                set_index1(&mut root, &regs[*i as usize], nv)?;
                root
            }
            Op::SetPath(r, path, val) if path.len() == 1 => {
                // single-level update without building a path vector
                let mut root = fetch(regs, *r, km, 0);
                let (elem, k) = match &path[0] {
                    PathElem::Index(i) => (PathV::Idx(regs[*i as usize].clone()), 2),
                    PathElem::Field(f) => (PathV::Field(*f), 1),
                };
                let nv = fetch(regs, *val, km, k);
                set_path(&mut root, std::slice::from_ref(&elem), nv)?;
                root
            }
            Op::SetPath(r, path, val) => {
                let mut root = fetch(regs, *r, km, 0);
                let mut k = 1;
                let mut pv: Vec<PathV> = Vec::with_capacity(path.len());
                for p in path {
                    match p {
                        PathElem::Index(i) => {
                            pv.push(PathV::Idx(regs[*i as usize].clone()));
                            k += 1;
                        }
                        PathElem::Field(f) => pv.push(PathV::Field(*f)),
                    }
                }
                let nv = fetch(regs, *val, km, k);
                set_path(&mut root, &pv, nv)?;
                root
            }
            Op::Concat(xs) => {
                let mut n = 0;
                for &x in xs {
                    if let Value::Str(p) = &regs[x as usize] {
                        n += p.len();
                    }
                }
                Value::Str(crate::text::Text::build(n, |buf| {
                    let mut at = 0;
                    for &x in xs {
                        if let Value::Str(p) = &regs[x as usize] {
                            buf[at..at + p.len()].copy_from_slice(p.as_bytes());
                            at += p.len();
                        }
                    }
                }))
            }
            Op::Global(g) => match self.globals[*g as usize].get() {
                Some(v) => v.clone(),
                None => return Err(RtErr::new("R0110", format!("constant `{}` used before it was assigned", self.m.globals[*g as usize].0))),
            },
            Op::SetGlobal(g, v) => {
                let val = regs[*v as usize].clone();
                let _ = self.globals[*g as usize].set(val);
                Value::Unit
            }
            Op::ParCall(calls, dsts) => {
                use rayon::prelude::*;
                // Granularity control: only the outermost levels of nested parallel
                // calls fork; deeper levels run sequentially (classic cut-off).
                let depth = PAR_DEPTH.with(|d| d.get());
                if !(self.opts.parallel && depth < self.par_cutoff()) {
                    // sequential fallback: no allocation, identical semantics
                    let mut first_err = None;
                    for ((f, xs), d) in calls.iter().zip(dsts) {
                        match self.call_from(*f, regs, xs, 0) {
                            Ok(v) => regs[*d as usize] = v,
                            Err(e) => {
                                first_err = Some(e);
                                break;
                            }
                        }
                    }
                    return match first_err {
                        Some(e) => Err(e),
                        None => Ok(()),
                    };
                }
                self.stats.par_calls.fetch_add(1, Ordering::Relaxed);
                let jobs: Vec<(FuncId, Vec<Value>)> = calls.iter().map(|(f, xs)| (*f, xs.iter().map(|&x| regs[x as usize].clone()).collect())).collect();
                let results: Vec<R<Value>> = jobs
                    .into_par_iter()
                    .map(|(f, a)| {
                        let saved = PAR_DEPTH.with(|d| d.replace(depth + 1));
                        let r = self.call(f, a);
                        PAR_DEPTH.with(|d| d.set(saved));
                        r
                    })
                    .collect();
                for (d, r) in dsts.iter().zip(results) {
                    regs[*d as usize] = r?;
                }
                return Ok(());
            }
            Op::TryExit => Value::Unit,
        };
        if inst.dst != NO_VALUE {
            regs[inst.dst as usize] = v;
        }
        Ok(())
    }

    fn un(&self, k: UnK, a: Value) -> R<Value> {
        Ok(match (k, a) {
            (UnK::INeg, Value::Int(x)) => match x.checked_neg() {
                Some(v) => Value::Int(v),
                None => big_or_overflow(-(x as i128))?,
            },
            (UnK::INeg, Value::Big(b)) => Value::from_big(b.neg()),
            (UnK::IToF, Value::Big(b)) => Value::Float(b.to_f64()),
            (UnK::FNeg, Value::Float(x)) => Value::Float(-x),
            (UnK::Not, Value::Bool(b)) => Value::Bool(!b),
            (UnK::IToF, Value::Int(x)) => Value::Float(x as f64),
            (UnK::ToStr, v) => match v {
                Value::Str(s) => Value::Str(s),
                Value::Int(i) => Value::Str(crate::text::Text::from_i64(i)),
                v => Value::str(self.fmt().show(&v)),
            },
            (UnK::IterArr, v) => iter_arr(v)?,
            (UnK::RangeLo, Value::Range(r)) => Value::Int(r.0),
            (UnK::RangeHi, Value::Range(r)) => Value::Int(r.1),
            (k, v) => return Err(RtErr::new("R0199", format!("invalid operand {} for {:?}", v.type_name(), k))),
        })
    }
}

pub fn iter_arr(v: Value) -> R<Value> {
    Ok(match v {
        v @ (Value::Arr(_) | Value::IArr(_) | Value::FArr(_)) => v,
        Value::Str(s) if s.is_ascii() => Value::Arr(Arc::new(s.bytes().map(Value::ascii_char).collect())),
        Value::Str(s) => Value::Arr(Arc::new(s.chars().map(|c| Value::str(c.to_string())).collect())),
        Value::Map(m) => Value::from_vec(m.keys().map(|k| Value::from(k.clone())).collect()),
        Value::Range(r) => Value::IArr(Arc::new((r.0..r.1).collect())),
        o => return Err(RtErr::new("R0111", format!("cannot iterate over {}", o.type_name()))),
    })
}

impl RtErr {
    pub fn with_frame(mut self, f: &str) -> RtErr {
        if self.0.trace.len() < 64 {
            self.0.trace.push(f.to_string());
        }
        self
    }
}

/// Store a scalar into a slot that may hold anything (block parameters are reused).
#[inline(always)]
fn put_scalar_any(regs: &mut [Value], dst: ValueId, v: Value) {
    let slot = &mut regs[dst as usize];
    if let Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::Unit = slot {
        std::mem::forget(std::mem::replace(slot, v));
    } else {
        *slot = v;
    }
}

/// Store a scalar result. The slot of an SSA value of scalar type only ever holds a scalar
/// (or the initial unit), so the old content needs no destructor.
#[inline(always)]
fn put_scalar(regs: &mut [Value], dst: ValueId, v: Value) {
    std::mem::forget(std::mem::replace(&mut regs[dst as usize], v));
}

/// The hot scalar instructions, executed inline by the block loop. False: not handled here
/// (other operand types, traps, anything else) — `exec` does it.
#[inline(always)]
fn fast_scalar(inst: &Inst, regs: &mut [Value]) -> bool {
    match &inst.op {
        Op::Bin(k, a, b) => {
            if (*a as usize) >= regs.len() || (*b as usize) >= regs.len() || (inst.dst as usize) >= regs.len() {
                return false;
            }
            // SAFETY: the three indices were just checked against the frame length.
            let (va, vb) = unsafe { (regs.get_unchecked(*a as usize), regs.get_unchecked(*b as usize)) };
            let r = match (va, vb) {
                (Value::Int(x), Value::Int(y)) => {
                    let (x, y) = (*x, *y);
                    match k {
                        // overflow: the general path reports the error
                        BinK::IAdd => match x.checked_add(y) {
                            Some(v) => Value::Int(v),
                            None => return false,
                        },
                        BinK::ISub => match x.checked_sub(y) {
                            Some(v) => Value::Int(v),
                            None => return false,
                        },
                        BinK::IMul => match x.checked_mul(y) {
                            Some(v) => Value::Int(v),
                            None => return false,
                        },
                        BinK::IAnd => Value::Int(x & y),
                        BinK::IShl if (0..64).contains(&y) && (x << y) >> y == x => Value::Int(x << y),
                        BinK::IShr if (0..64).contains(&y) => Value::Int(x >> y),
                        BinK::IMod if y > 0 => Value::Int(x.rem_euclid(y)),
                        BinK::IDiv if y > 0 => Value::Int(x.div_euclid(y)),
                        BinK::ICmp(c) => Value::Bool(match c {
                            Cmp::Eq => x == y,
                            Cmp::Ne => x != y,
                            Cmp::Lt => x < y,
                            Cmp::Le => x <= y,
                            Cmp::Gt => x > y,
                            Cmp::Ge => x >= y,
                        }),
                        _ => return false,
                    }
                }
                (Value::Float(x), Value::Float(y)) => {
                    let (x, y) = (*x, *y);
                    match k {
                        BinK::FAdd => Value::Float(x + y),
                        BinK::FSub => Value::Float(x - y),
                        BinK::FMul => Value::Float(x * y),
                        BinK::FCmp(c) => Value::Bool(match c {
                            Cmp::Eq => x == y,
                            Cmp::Ne => x != y,
                            Cmp::Lt => x < y,
                            Cmp::Le => x <= y,
                            Cmp::Gt => x > y,
                            Cmp::Ge => x >= y,
                        }),
                        _ => return false,
                    }
                }
                _ => return false,
            };
            put_scalar(regs, inst.dst, r);
            true
        }
        Op::Const(Const::Int(i)) => {
            put_scalar(regs, inst.dst, Value::Int(*i));
            true
        }
        _ => false,
    }
}

/// Built-ins whose common cases only look at their arguments. None: take the general path
/// (which also reports the errors).
#[inline]
fn fast_builtin(b: deem_compiler::builtins::Builtin, regs: &[Value], xs: &[ValueId]) -> Option<Value> {
    use deem_compiler::builtins::Builtin as B;
    match (b, xs) {
        (B::Len, [x]) => Some(Value::Int(match &regs[*x as usize] {
            Value::Str(s) => {
                if s.is_ascii() {
                    s.len() as i64
                } else {
                    s.chars().count() as i64
                }
            }
            Value::Arr(v) => v.len() as i64,
            Value::IArr(v) => v.len() as i64,
            Value::FArr(v) => v.len() as i64,
            Value::Map(m) => m.len() as i64,
            _ => return None,
        })),
        (B::Getor, [m, k, d]) => Some(match (&regs[*m as usize], regs[*k as usize].key_ref()) {
            (Value::Map(m), Some(k)) => m.get(&k).cloned().unwrap_or_else(|| regs[*d as usize].clone()),
            _ => regs[*d as usize].clone(),
        }),
        (B::Has | B::Contains, [c, k]) => match (&regs[*c as usize], &regs[*k as usize]) {
            (Value::Map(m), k) => Some(Value::Bool(m.contains_key(&k.key_ref()?))),
            (Value::Str(s), Value::Str(p)) => Some(Value::Bool(s.contains(p.as_str()))),
            (Value::IArr(v), Value::Int(k)) => Some(Value::Bool(v.contains(k))),
            _ => None,
        },
        (B::Upper | B::Lower, [x]) => match &regs[*x as usize] {
            Value::Str(s) if s.is_ascii() => Some(Value::Str(crate::text::Text::build(s.len(), |buf| {
                buf.copy_from_slice(s.as_bytes());
                if b == B::Upper {
                    buf.make_ascii_uppercase()
                } else {
                    buf.make_ascii_lowercase()
                }
            }))),
            _ => None,
        },
        (B::Str, [x]) => match &regs[*x as usize] {
            Value::Int(i) => Some(Value::Str(crate::text::Text::from_i64(*i))),
            Value::Str(s) => Some(Value::Str(s.clone())),
            _ => None,
        },
        (B::Int, [x]) => match &regs[*x as usize] {
            Value::Str(s) => crate::builtins::parse_int_text(s).map(Value::Int),
            _ => None,
        },
        (B::Split, [x, y]) => match (&regs[*x as usize], &regs[*y as usize]) {
            (Value::Str(s), Value::Str(p)) => Some(crate::builtins::split_text(s, p)),
            _ => None,
        },
        (B::Ord, [x]) => match &regs[*x as usize] {
            Value::Str(s) if s.len() == 1 => Some(Value::Int(s.as_bytes()[0] as i64)),
            _ => None,
        },
        (B::Isdigit | B::Isalpha | B::Isspace | B::Isupper | B::Islower, [x]) => match &regs[*x as usize] {
            Value::Str(s) if s.len() == 1 => {
                let c = s.as_bytes()[0];
                if c >= 128 {
                    return None;
                }
                Some(Value::Bool(match b {
                    B::Isdigit => c.is_ascii_digit(),
                    B::Isalpha => c.is_ascii_alphabetic(),
                    B::Isspace => c.is_ascii_whitespace(),
                    B::Isupper => c.is_ascii_uppercase(),
                    _ => c.is_ascii_lowercase(),
                }))
            }
            _ => None,
        },
        _ => None,
    }
}

#[inline]
pub fn bin(k: BinK, a: &Value, b: &Value) -> R<Value> {
    use Value::*;
    Ok(match (k, a, b) {
        (BinK::IAdd, Int(x), Int(y)) => match x.checked_add(*y) {
            Some(v) => Int(v),
            None => big_or_overflow(*x as i128 + *y as i128)?,
        },
        (BinK::ISub, Int(x), Int(y)) => match x.checked_sub(*y) {
            Some(v) => Int(v),
            None => big_or_overflow(*x as i128 - *y as i128)?,
        },
        (BinK::IMul, Int(x), Int(y)) => match x.checked_mul(*y) {
            Some(v) => Int(v),
            None => big_or_overflow(*x as i128 * *y as i128)?,
        },
        (BinK::IDiv, Int(x), Int(y)) if !(*x == i64::MIN && *y == -1) => Int(floor_div(*x, *y)?),
        (BinK::IMod, Int(x), Int(y)) => Int(floor_mod(*x, *y)?),
        (BinK::IPow, Int(x), Int(y)) => int_pow(*x, *y)?,
        (BinK::IShr, Int(x), Int(y)) if (0..64).contains(y) => Int(x >> y),
        (BinK::IShr, Int(x), Int(y)) if *y >= 64 => Int(if *x < 0 { -1 } else { 0 }),
        (BinK::IShl, Int(x), Int(y)) if (0..64).contains(y) && (x << y) >> y == *x => Int(x << y),
        (BinK::IAnd, Int(x), Int(y)) => Int(x & y),
        (BinK::IAdd | BinK::ISub | BinK::IMul | BinK::IDiv | BinK::IMod | BinK::IPow | BinK::IShl | BinK::IShr | BinK::IAnd, Int(_) | Big(_), Int(_) | Big(_)) => big_bin(k, a, b)?,
        (BinK::ICmp(_), Big(_), Int(_) | Big(_)) | (BinK::ICmp(_), Int(_), Big(_)) => big_bin(k, a, b)?,
        (BinK::FAdd, Float(x), Float(y)) => Float(x + y),
        (BinK::FSub, Float(x), Float(y)) => Float(x - y),
        (BinK::FMul, Float(x), Float(y)) => Float(x * y),
        (BinK::FDiv, Float(x), Float(y)) => {
            if *y == 0.0 {
                return Err(RtErr::new("R0103", "float division by zero"));
            }
            Float(x / y)
        }
        (BinK::FMod, Float(x), Float(y)) => Float(fmod(*x, *y)?),
        (BinK::FPow, Float(x), Float(y)) => Float(x.powf(*y)),
        (BinK::ICmp(c), Int(x), Int(y)) => Bool(cmp_ord(c, x.cmp(y))),
        (BinK::ICmp(c), Bool(x), Bool(y)) => Bool(cmp_ord(c, x.cmp(y))),
        (BinK::FCmp(c), Float(x), Float(y)) => Bool(match c {
            Cmp::Eq => x == y,
            Cmp::Ne => x != y,
            Cmp::Lt => x < y,
            Cmp::Le => x <= y,
            Cmp::Gt => x > y,
            Cmp::Ge => x >= y,
        }),
        (BinK::SCmp(c), Str(x), Str(y)) => Bool(cmp_ord(c, x.as_str().cmp(y.as_str()))),
        (BinK::Ord(c), x, y) => Bool(cmp_ord(c, cmp_values(x, y))),
        (BinK::Eq, x, y) => Bool(x == y),
        (BinK::Ne, x, y) => Bool(x != y),
        (BinK::SAdd, Str(x), Str(y)) => {
            Value::Str(crate::text::Text::concat(x, y))
        }
        (BinK::AAdd, x, y) => {
            let mut l = x.clone();
            l.arr_extend(y);
            l
        }
        (k, x, y) => return Err(RtErr::new("R0199", format!("invalid operands {} and {} for {:?}", x.type_name(), y.type_name(), k))),
    })
}

#[inline]
pub fn index(a: &Value, i: &Value) -> R<Value> {
    use Value::*;
    Ok(match (a, i) {
        (Arr(v), Int(k)) => v[norm_index(*k, v.len())?].clone(),
        (IArr(v), Int(k)) => Int(v[norm_index(*k, v.len())?]),
        (FArr(v), Int(k)) => Float(v[norm_index(*k, v.len())?]),
        (Arr(v), Range(r)) => {
            let (x, y) = slice_bounds(r.0, r.1, v.len());
            Arr(Arc::new(v[x..y].to_vec()))
        }
        (IArr(v), Range(r)) => {
            let (x, y) = slice_bounds(r.0, r.1, v.len());
            IArr(Arc::new(v[x..y].to_vec()))
        }
        (FArr(v), Range(r)) => {
            let (x, y) = slice_bounds(r.0, r.1, v.len());
            FArr(Arc::new(v[x..y].to_vec()))
        }
        (Str(s), Int(k)) => {
            if s.is_ascii() {
                let j = norm_index(*k, s.len())?;
                Value::ascii_char(s.as_bytes()[j])
            } else {
                let cs: Vec<char> = s.chars().collect();
                let j = norm_index(*k, cs.len())?;
                Value::str(cs[j].to_string())
            }
        }
        (Str(s), Range(r)) => {
            if s.is_ascii() {
                let (x, y) = slice_bounds(r.0, r.1, s.len());
                Value::str(&s[x..y])
            } else {
                let cs: Vec<char> = s.chars().collect();
                let (x, y) = slice_bounds(r.0, r.1, cs.len());
                Value::str(cs[x..y].iter().collect::<String>())
            }
        }
        (Map(m), k) => {
            let key = k.key_ref().ok_or_else(|| RtErr::new("R0106", "invalid map key"))?;
            match m.get(&key) {
                Some(v) => v.clone(),
                None => return Err(RtErr::new("R0102", format!("key {} not found", Fmt { struct_names: &[] }.show(&Value::Arr(Arc::new(vec![k.clone()]))).trim_matches(|c| c == '[' || c == ']')))),
            }
        }
        (Range(r), Int(k)) => {
            let len = (r.1 - r.0).max(0) as usize;
            Int(r.0 + norm_index(*k, len)? as i64)
        }
        (a, i) => return Err(RtErr::new("R0107", format!("cannot index {} with {}", a.type_name(), i.type_name()))),
    })
}

pub enum PathV {
    Idx(Value),
    Field(u32),
}

/// `cur[key] = val` for one level; maps are updated without cloning the key.
pub fn set_index1(cur: &mut Value, key: &Value, val: Value) -> R<()> {
    if let Value::Map(m) = cur {
        let kr = key.key_ref().ok_or_else(|| RtErr::new("R0106", "invalid map key"))?;
        let m = Arc::make_mut(m);
        match m.get_mut(&kr) {
            Some(slot) => *slot = val,
            None => {
                m.insert(key.to_key().unwrap(), val);
            }
        }
        return Ok(());
    }
    set_path(cur, std::slice::from_ref(&PathV::Idx(key.clone())), val)
}

pub fn set_path(cur: &mut Value, path: &[PathV], val: Value) -> R<()> {
    if path.is_empty() {
        *cur = val;
        return Ok(());
    }
    let last = path.len() == 1;
    match (&mut *cur, &path[0]) {
        (Value::IArr(a), PathV::Idx(Value::Int(i))) if last => {
            let k = norm_index(*i, a.len())?;
            match val {
                Value::Int(x) => Arc::make_mut(a)[k] = x,
                other => {
                    let mut items = cur.to_vec();
                    items[k] = other;
                    *cur = Value::Arr(Arc::new(items));
                }
            }
        }
        (Value::FArr(a), PathV::Idx(Value::Int(i))) if last => {
            let k = norm_index(*i, a.len())?;
            match val {
                Value::Float(x) => Arc::make_mut(a)[k] = x,
                other => {
                    let mut items = cur.to_vec();
                    items[k] = other;
                    *cur = Value::Arr(Arc::new(items));
                }
            }
        }
        (Value::Arr(a), PathV::Idx(Value::Int(i))) => {
            let k = norm_index(*i, a.len())?;
            set_path(&mut Arc::make_mut(a)[k], &path[1..], val)?;
        }
        (Value::Map(m), PathV::Idx(key)) => {
            let kr = key.key_ref().ok_or_else(|| RtErr::new("R0106", "invalid map key"))?;
            let m = Arc::make_mut(m);
            if last {
                // an existing key is updated in place (no owned key is built)
                match m.get_mut(&kr) {
                    Some(slot) => *slot = val,
                    None => {
                        m.insert(key.to_key().unwrap(), val);
                    }
                }
            } else {
                match m.get_mut(&kr) {
                    Some(slot) => set_path(slot, &path[1..], val)?,
                    None => return Err(RtErr::new("R0102", "key not found while assigning a nested element")),
                }
            }
        }
        (Value::Struct(s), PathV::Field(f)) => {
            let s = Arc::make_mut(s);
            set_path(&mut s.fields[*f as usize], &path[1..], val)?;
        }
        (Value::Str(_), _) => return Err(RtErr::new("R0108", "strings are immutable; build a new string (e.g. with replace or slicing)")),
        (c, _) => return Err(RtErr::new("R0107", format!("cannot assign into {}", c.type_name()))),
    }
    Ok(())
}
