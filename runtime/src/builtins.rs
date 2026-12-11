//! Runtime implementation of the Deem standard prelude (core, math, data, io, json).

use crate::interp::{index, iter_arr, norm_index, slice_bounds, Interp, RtErr, R};
use crate::value::*;
use deem_compiler::builtins::Builtin;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Per-thread generator state (see `fasttls`: `thread_local!` is slow on windows-gnu).
static RNG: crate::fasttls::Slot = crate::fasttls::Slot::new();

#[inline]
fn rng() -> *mut u64 {
    let p = RNG.get() as *mut u64;
    if !p.is_null() {
        return p;
    }
    let b = Box::into_raw(Box::new(0x9E37_79B9_7F4A_7C15u64));
    RNG.set(b as *mut u8);
    b
}

fn splitmix() -> u64 {
    // SAFETY: the state belongs to this thread.
    let mut z = unsafe {
        let r = rng();
        *r = (*r).wrapping_add(0x9E37_79B9_7F4A_7C15);
        *r
    };
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Shared with the JIT so native code produces the same random sequence.
pub extern "C" fn deem_rand() -> f64 {
    (splitmix() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}
pub extern "C" fn deem_randint(a: i64, b: i64) -> i64 {
    if b < a {
        return a;
    }
    let span = (b - a) as u64 + 1;
    a + (splitmix() % span) as i64
}
/// Back to the initial state of the generator (a replayed run draws the same numbers).
pub fn reset_rng() {
    // SAFETY: the state belongs to this thread.
    unsafe { *rng() = 0x9E37_79B9_7F4A_7C15 };
}
pub extern "C" fn deem_seed(s: i64) {
    // SAFETY: the state belongs to this thread.
    unsafe { *rng() = s as u64 };
}

fn err(msg: impl Into<String>) -> RtErr {
    RtErr::new("R0200", msg)
}

/// Direct-mapped cache of short pieces for one `split` call: repeated words share one text block
/// (a reference-count bump instead of an allocation). Texts are immutable (copy on write), so sharing is safe.
struct PieceCache {
    slots: Vec<Option<crate::text::Text>>,
    miss_streak: u32,
}

impl PieceCache {
    fn new(off: bool) -> Self {
        PieceCache { slots: if off { Vec::new() } else { vec![None; 64] }, miss_streak: if off { u32::MAX } else { 0 } }
    }
    #[inline]
    fn piece(&mut self, p: &str) -> Value {
        if p.len() > 16 || p.is_empty() || self.miss_streak > 256 {
            return Value::str(p);
        }
        let b = p.as_bytes();
        let h = (b.len() * 31 + b[0] as usize * 7 + b[b.len() - 1] as usize * 13 + b[b.len() / 2] as usize * 5) & 63;
        if let Some(t) = &self.slots[h] {
            if t.as_str() == p {
                self.miss_streak = 0;
                return Value::Str(t.clone());
            }
        }
        // mostly-distinct pieces (ids, numbers): stop probing after a long run of misses
        self.miss_streak += 1;
        let t = crate::text::Text::new(p);
        self.slots[h] = Some(t.clone());
        Value::Str(t)
    }
}

/// ASCII whitespace as `char::is_whitespace` sees it (tab..CR and space).
#[inline]
fn is_ws_ascii(b: u8) -> bool {
    b == b' ' || (9..=13).contains(&b)
}

/// `split(s, sep)`: whitespace runs when `sep` is empty, else the pieces between separators.
pub fn split_text(s: &str, sep: &str) -> Value {
    let mut cache = PieceCache::new(s.len() < 512);
    let parts: Vec<Value> = if sep.is_empty() {
        if s.is_ascii() {
            // ASCII text: plain byte scan instead of the Unicode whitespace tables
            let b = s.as_bytes();
            let mut v: Vec<Value> = Vec::new();
            let mut i = 0;
            let n = b.len();
            loop {
                while i < n && is_ws_ascii(b[i]) {
                    i += 1;
                }
                if i >= n {
                    break;
                }
                let st = i;
                while i < n && !is_ws_ascii(b[i]) {
                    i += 1;
                }
                if v.len() == 64 && v.capacity() == 64 {
                    v.reserve((n - st) / (st / 64).max(1) + 1);
                }
                // SAFETY: ASCII text sliced at ASCII boundaries.
                v.push(cache.piece(unsafe { std::str::from_utf8_unchecked(&b[st..i]) }));
            }
            v
        } else {
            s.split_whitespace().map(Value::str).collect()
        }
    } else if sep.len() == 1 {
        // one-byte separator: the std searcher scans with word-at-a-time memchr; the piece count is
        // estimated from the first pieces so the vector is allocated once for regular inputs
        let c = sep.as_bytes()[0] as char;
        let mut v: Vec<Value> = Vec::new();
        let mut it = s.split(c);
        let mut seen = 0usize;
        for p in it.by_ref().take(64) {
            seen += p.len() + 1;
            v.push(cache.piece(p));
        }
        if v.len() == 64 {
            v.reserve((s.len().saturating_sub(seen) / (seen / 64).max(1) + 1).min(1 << 22));
        }
        v.extend(it.map(|p| cache.piece(p)));
        v
    } else {
        s.split(sep).map(|p| cache.piece(p)).collect()
    };
    Value::Arr(Arc::new(parts))
}

/// Fast decimal parse for the common case (optional sign, 1..=18 ASCII digits, no spaces);
/// `None` means "use the general path" (whitespace, big numbers, errors).
#[inline]
pub fn parse_int_fast(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let (neg, d) = match b.first()? {
        b'-' => (true, &b[1..]),
        b'+' => (false, &b[1..]),
        _ => (false, b),
    };
    if d.is_empty() || d.len() > 18 {
        return None;
    }
    let mut v: i64 = 0;
    for &c in d {
        let x = c.wrapping_sub(b'0');
        if x > 9 {
            return None;
        }
        v = v * 10 + x as i64;
    }
    Some(if neg { -v } else { v })
}

/// `int(text)` for i64-sized values (surrounding whitespace allowed).
#[inline]
pub fn parse_int_text(s: &str) -> Option<i64> {
    parse_int_fast(s).or_else(|| s.trim().parse::<i64>().ok())
}

fn as_str(v: &Value) -> R<&str> {
    match v {
        Value::Str(s) => Ok(s.as_str()),
        o => Err(err(format!("expected str, found {}", o.type_name()))),
    }
}
/// The items of a text or an array as comparable ids (equal items get equal ids).
fn seq_ids(v: &Value) -> R<Vec<u64>> {
    Ok(match v {
        Value::Str(s) => s.chars().map(|c| c as u64).collect(),
        Value::IArr(x) => x.iter().map(|i| *i as u64).collect(),
        Value::FArr(x) => x.iter().map(|f| f.to_bits()).collect(),
        Value::Arr(x) => {
            let mut seen: Vec<&Value> = Vec::new();
            x.iter()
                .map(|it| match seen.iter().position(|s| *s == it) {
                    Some(p) => p as u64,
                    None => {
                        seen.push(it);
                        seen.len() as u64 - 1
                    }
                })
                .collect()
        }
        o => return Err(err(format!("expected a text or an array, found {}", o.type_name()))),
    })
}
fn as_int(v: &Value) -> R<i64> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Big(_) => Err(RtErr::new("R0112", "this integer does not fit in 64 bits (here only 64-bit ints are allowed)")),
        o => Err(err(format!("expected int, found {}", o.type_name()))),
    }
}
fn as_f(v: &Value) -> R<f64> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => Ok(*i as f64),
        Value::Big(b) => Ok(b.to_f64()),
        o => Err(err(format!("expected float, found {}", o.type_name()))),
    }
}

fn elems(v: Value) -> R<Value> {
    iter_arr(v)
}

/// Estimated cost (instructions) of a closure body: used to decide parallelism.
fn closure_cost(it: &Interp, c: &Value) -> Option<(usize, bool)> {
    if let Value::Closure(cl) = c {
        let f = &it.m.funcs[cl.fid as usize];
        return Some((f.inst_count().max(1) * if f.heavy { 50 } else { 1 }, f.pure));
    }
    None
}

fn par_ok(it: &Interp, c: &Value, n: usize) -> bool {
    if !it.opts.parallel || n < 64 {
        return false;
    }
    match closure_cost(it, c) {
        Some((cost, pure)) => pure && n.saturating_mul(cost) >= it.opts.par_min_work,
        None => false,
    }
}

fn map_impl(it: &Interp, xs: Value, f: &Value, filter: bool) -> R<Value> {
    let arr = elems(xs)?;
    let n = arr.arr_len().unwrap_or(0);
    if par_ok(it, f, n) {
        use rayon::prelude::*;
        it.stats.par_maps.fetch_add(1, Ordering::Relaxed);
        let res: Vec<R<Value>> = (0..n).into_par_iter().map(|i| it.call_closure1(f, arr.arr_get(i))).collect();
        let mut out = Vec::with_capacity(n);
        for (i, r) in res.into_iter().enumerate() {
            let r = r?;
            if filter {
                if matches!(r, Value::Bool(true)) {
                    out.push(arr.arr_get(i));
                }
            } else {
                out.push(r);
            }
        }
        return Ok(Value::from_vec(out));
    }
    let mut out = Vec::with_capacity(if filter { 0 } else { n });
    for i in 0..n {
        let x = arr.arr_get(i);
        let r = it.call_closure1(f, x.clone())?;
        if filter {
            if matches!(r, Value::Bool(true)) {
                out.push(x);
            }
        } else {
            out.push(r);
        }
    }
    if out.is_empty() && filter {
        // keep representation of the source for empty results
        return Ok(match arr {
            Value::IArr(_) => Value::IArr(Arc::new(vec![])),
            Value::FArr(_) => Value::FArr(Arc::new(vec![])),
            _ => Value::Arr(Arc::new(vec![])),
        });
    }
    Ok(Value::from_vec(out))
}

/// Directories file builtins may touch (`--allow-path`); None = unrestricted.
pub static ALLOWED_PATHS: std::sync::Mutex<Option<Vec<std::path::PathBuf>>> = std::sync::Mutex::new(None);

fn path_allowed(p: &str) -> bool {
    let g = ALLOWED_PATHS.lock().unwrap();
    let Some(dirs) = g.as_ref() else { return true };
    // resolve the existing part of the path (the file itself may not exist yet)
    let path = std::path::Path::new(p);
    let abs = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let parent = abs.parent().map(|d| d.canonicalize().unwrap_or_else(|_| d.to_path_buf())).unwrap_or_default();
    let full = parent.join(abs.file_name().unwrap_or_default());
    dirs.iter().any(|d| full.starts_with(d))
}

pub fn call(it: &Interp, b: Builtin, a: &mut Vec<Value>) -> R<Value> {
    use Builtin as B;
    let fmt = it.fmt();
    Ok(match b {
        B::Print => {
            let mut s = String::new();
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                fmt.write(&mut s, x, false);
            }
            s.push('\n');
            it.write_out(&s);
            Value::Unit
        }
        B::Show => {
            // arrays: items separated by spaces; an array of arrays (or a map): one line per row
            let item = |s: &mut String, x: &Value| match x {
                Value::Str(t) => s.push_str(t),
                o => fmt.write(s, o, false),
            };
            let row = |s: &mut String, x: &Value| match x {
                r if r.is_array() => {
                    for j in 0..r.arr_len().unwrap_or(0) {
                        if j > 0 {
                            s.push(' ');
                        }
                        item(s, &r.arr_get(j));
                    }
                }
                o => item(s, o),
            };
            let mut s = String::new();
            match &a[0] {
                v if v.is_array() => {
                    let n = v.arr_len().unwrap_or(0);
                    // rows: nested arrays, or texts that contain spaces themselves (a space could not separate them)
                    let mut rows = (0..n).any(|i| match v.arr_get(i) {
                        Value::Str(t) => t.contains(' '),
                        x => x.is_array(),
                    });
                    // a table of "key:number" / "key=number" texts (a frequency table built as texts) is rows too
                    // (step 3: fixes 10 of 15 first-try shape failures, breaks none of 639 verified programs)
                    if !rows && n > 0 && (0..n).all(|i| matches!(v.arr_get(i), Value::Str(t) if is_key_number(&t))) {
                        rows = true;
                    }
                    for i in 0..n {
                        if i > 0 {
                            s.push(if rows { '\n' } else { ' ' });
                        }
                        row(&mut s, &v.arr_get(i));
                    }
                }
                Value::Map(m) => {
                    for (i, (k, v)) in m.iter().enumerate() {
                        if i > 0 {
                            s.push('\n');
                        }
                        item(&mut s, &Value::from(k.clone()));
                        s.push(' ');
                        row(&mut s, v);
                    }
                }
                o => item(&mut s, o),
            }
            s.push('\n');
            it.write_out(&s);
            Value::Unit
        }
        B::Sget | B::Stake => {
            let k = match &a[0] {
                Value::Int(k) => *k,
                _ => 0,
            };
            let mut st = it.state.lock().unwrap();
            let v = if b == B::Stake { st.get_mut(&k).map(std::mem::take) } else { st.get(&k).cloned() };
            match v {
                Some(v) => v,
                None => return Err(err("a top-level variable is used before it is assigned".to_string())),
            }
        }
        B::Sset => {
            let k = match &a[0] {
                Value::Int(k) => *k,
                _ => 0,
            };
            let v = a.pop().unwrap();
            it.state.lock().unwrap().insert(k, v);
            Value::Unit
        }
        B::Str => Value::str(fmt.show(&a[0])),
        B::Type => Value::str(a[0].type_name()),
        B::Int => match &a[0] {
            Value::Int(i) => Value::Int(*i),
            Value::Big(b) => Value::Big(b.clone()),
            Value::Float(f) => {
                if !f.is_finite() {
                    return Err(err(format!("cannot convert {} to int", fmt_float(*f))));
                }
                if f.abs() >= 9.2e18 {
                    crate::interp::bin(deem_compiler::ir::BinK::IAdd, &Value::Int(0), &Value::from_big(crate::bigint::BigInt::from_f64(*f)))?
                } else {
                    Value::Int(f.trunc() as i64)
                }
            }
            Value::Bool(b) => Value::Int(*b as i64),
            Value::Str(s) => match parse_int_text(s).ok_or(()) {
                Ok(i) => Value::Int(i),
                Err(_) => match crate::bigint::BigInt::parse(s) {
                    Some(b) => crate::interp::bin(deem_compiler::ir::BinK::IAdd, &Value::Int(0), &Value::from_big(b))?,
                    None => return Err(RtErr::new("R0201", format!("cannot parse {:?} as int", s.as_str()))),
                },
            },
            o => return Err(err(format!("cannot convert {} to int", o.type_name()))),
        },
        B::Float => match &a[0] {
            Value::Int(i) => Value::Float(*i as f64),
            Value::Big(b) => Value::Float(b.to_f64()),
            Value::Float(f) => Value::Float(*f),
            Value::Str(s) => Value::Float(s.trim().parse::<f64>().map_err(|_| RtErr::new("R0201", format!("cannot parse {:?} as float", s.as_str())))?),
            o => return Err(err(format!("cannot convert {} to float", o.type_name()))),
        },
        B::Bool => match &a[0] {
            Value::Str(s) => match s.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => Value::Bool(!s.is_empty()),
            },
            o => Value::Bool(o.truthy()),
        },
        B::Len => Value::Int(match &a[0] {
            Value::Str(s) => {
                if s.is_ascii() {
                    s.len()
                } else {
                    s.chars().count()
                }
            }
            Value::Map(m) => m.len(),
            Value::Range(r) => (r.1 - r.0).max(0) as usize,
            o => o.arr_len().ok_or_else(|| err(format!("len of {}", o.type_name())))?,
        } as i64),
        B::Fail => return Err(RtErr::new("R0001", as_str(&a[0])?.to_string())),
        B::Assert => {
            if !matches!(a[0], Value::Bool(true)) {
                let msg = if a.len() > 1 { as_str(&a[1])?.to_string() } else { "assertion failed".into() };
                return Err(RtErr::new("R0002", msg));
            }
            Value::Unit
        }
        B::Abs => match &a[0] {
            Value::Int(i) => match i.checked_abs() {
                Some(v) => Value::Int(v),
                None => crate::interp::bin(deem_compiler::ir::BinK::ISub, &Value::Int(0), &Value::Int(*i))?,
            },
            Value::Big(b) => Value::Big(std::sync::Arc::new(b.abs())),
            Value::Float(f) => Value::Float(f.abs()),
            o => return Err(err(format!("abs of {}", o.type_name()))),
        },
        B::Min | B::Max => {
            let want = if b == B::Min { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            if a.len() == 2 {
                let (x, y) = (&a[0], &a[1]);
                if cmp_values(y, x) == want {
                    a.swap_remove(1)
                } else {
                    a.swap_remove(0)
                }
            } else {
                let arr = elems(a.pop().unwrap())?;
                match &arr {
                    Value::IArr(v) => Value::Int(*(if b == B::Min { v.iter().min() } else { v.iter().max() }).ok_or_else(|| RtErr::new("R0202", format!("{} of an empty array", b.name())))?),
                    Value::FArr(v) => {
                        if v.is_empty() {
                            return Err(RtErr::new("R0202", format!("{} of an empty array", b.name())));
                        }
                        Value::Float(v.iter().copied().fold(v[0], |m, x| if (b == B::Min && x < m) || (b == B::Max && x > m) { x } else { m }))
                    }
                    _ => {
                        let n = arr.arr_len().unwrap_or(0);
                        if n == 0 {
                            return Err(RtErr::new("R0202", format!("{} of an empty array", b.name())));
                        }
                        let mut best = arr.arr_get(0);
                        for i in 1..n {
                            let x = arr.arr_get(i);
                            if cmp_values(&x, &best) == want {
                                best = x;
                            }
                        }
                        best
                    }
                }
            }
        }
        B::Sqrt => Value::Float(as_f(&a[0])?.sqrt()),
        B::Sin => Value::Float(as_f(&a[0])?.sin()),
        B::Cos => Value::Float(as_f(&a[0])?.cos()),
        B::Tan => Value::Float(as_f(&a[0])?.tan()),
        B::Exp => Value::Float(as_f(&a[0])?.exp()),
        B::Log => {
            let x = as_f(&a[0])?;
            if x <= 0.0 {
                return Err(RtErr::new("R0203", "log of a non-positive number"));
            }
            Value::Float(x.ln())
        }
        B::Floor => Value::Int(as_f(&a[0])?.floor() as i64),
        B::Ceil => Value::Int(as_f(&a[0])?.ceil() as i64),
        B::Round => {
            // Python 3 rounds half to even
            let x = as_f(&a[0])?;
            let r = x.round();
            let r = if (x - x.trunc()).abs() == 0.5 { 2.0 * (x / 2.0).round() } else { r };
            Value::Int(r as i64)
        }
        B::Rand => Value::Float(deem_rand()),
        B::Randint => Value::Int(deem_randint(as_int(&a[0])?, as_int(&a[1])?)),
        B::Seed => {
            deem_seed(as_int(&a[0])?);
            Value::Unit
        }
        B::Sum | B::Prod => {
            let arr = elems(a.pop().unwrap())?;
            let is_sum = b == B::Sum;
            match &arr {
                Value::IArr(v) if (if is_sum { v.iter().try_fold(0i64, |s, x| s.checked_add(*x)) } else { v.iter().try_fold(1i64, |s, x| s.checked_mul(*x)) }).is_some() => {
                    Value::Int(if is_sum { v.iter().sum() } else { v.iter().product() })
                }
                Value::FArr(v) => Value::Float(if is_sum { v.iter().sum() } else { v.iter().product() }),
                _ => {
                    let n = arr.arr_len().unwrap_or(0);
                    if n == 0 {
                        return Ok(Value::Int(if is_sum { 0 } else { 1 }));
                    }
                    let mut acc = arr.arr_get(0);
                    for i in 1..n {
                        acc = crate::interp::bin(
                            match (&acc, is_sum) {
                                (Value::Float(_), true) => deem_compiler::ir::BinK::FAdd,
                                (Value::Float(_), false) => deem_compiler::ir::BinK::FMul,
                                (_, true) => deem_compiler::ir::BinK::IAdd,
                                (_, false) => deem_compiler::ir::BinK::IMul,
                            },
                            &acc,
                            &arr.arr_get(i),
                        )?;
                    }
                    acc
                }
            }
        }
        B::Sort => {
            let mut v = a.pop().unwrap();
            match &mut v {
                Value::IArr(x) => Arc::make_mut(x).sort_unstable(),
                Value::FArr(x) => Arc::make_mut(x).sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal)),
                Value::Arr(x) => Arc::make_mut(x).sort_by(cmp_values),
                _ => {}
            }
            v
        }
        B::Sortby => {
            let f = a.pop().unwrap();
            let xs = a.pop().unwrap().into_vec();
            let mut keyed: Vec<(Value, Value)> = Vec::with_capacity(xs.len());
            for x in xs {
                let k = it.call_closure1(&f, x.clone())?;
                keyed.push((k, x));
            }
            keyed.sort_by(|p, q| cmp_values(&p.0, &q.0));
            Value::from_vec(keyed.into_iter().map(|p| p.1).collect())
        }
        B::Rev => {
            let mut v = a.pop().unwrap();
            match &mut v {
                Value::IArr(x) => Arc::make_mut(x).reverse(),
                Value::FArr(x) => Arc::make_mut(x).reverse(),
                Value::Arr(x) => Arc::make_mut(x).reverse(),
                Value::Str(s) => v = Value::str(s.chars().rev().collect::<String>()),
                _ => {}
            }
            v
        }
        B::Push => {
            let x = a.pop().unwrap();
            let mut v = a.pop().unwrap();
            v.arr_push(x);
            v
        }
        B::Pop => {
            let mut v = a.pop().unwrap();
            let ok = match &mut v {
                Value::IArr(x) => Arc::make_mut(x).pop().is_some(),
                Value::FArr(x) => Arc::make_mut(x).pop().is_some(),
                Value::Arr(x) => Arc::make_mut(x).pop().is_some(),
                _ => false,
            };
            if !ok {
                return Err(RtErr::new("R0202", "pop from an empty array"));
            }
            v
        }
        B::Fill => {
            let x = a.pop().unwrap();
            let n = as_int(&a[0])?.max(0) as usize;
            match x {
                Value::Int(i) => Value::IArr(Arc::new(vec![i; n])),
                Value::Float(f) => Value::FArr(Arc::new(vec![f; n])),
                x => Value::Arr(Arc::new(vec![x; n])),
            }
        }
        B::Map | B::Filter => {
            let f = a.pop().unwrap();
            let xs = a.pop().unwrap();
            map_impl(it, xs, &f, b == B::Filter)?
        }
        B::Fold => {
            let f = a.pop().unwrap();
            let mut acc = a.pop().unwrap();
            let arr = elems(a.pop().unwrap())?;
            for i in 0..arr.arr_len().unwrap_or(0) {
                acc = it.call_closure(&f, vec![acc, arr.arr_get(i)])?;
            }
            acc
        }
        B::Any | B::All => {
            let f = a.pop().unwrap();
            let arr = elems(a.pop().unwrap())?;
            let want = b == B::Any;
            for i in 0..arr.arr_len().unwrap_or(0) {
                if matches!(it.call_closure1(&f, arr.arr_get(i))?, Value::Bool(true)) == want {
                    return Ok(Value::Bool(want));
                }
            }
            Value::Bool(!want)
        }
        B::Find | B::Has | B::Contains => {
            let x = a.pop().unwrap();
            let c = a.pop().unwrap();
            let pos: i64 = match (&c, &x) {
                (Value::Str(s), Value::Str(p)) => match s.find(p.as_str()) {
                    Some(byte) => s[..byte].chars().count() as i64,
                    None => -1,
                },
                (Value::Map(m), k) => {
                    if k.key_ref().map(|k| m.contains_key(&k)).unwrap_or(false) {
                        0
                    } else {
                        -1
                    }
                }
                (Value::IArr(v), Value::Int(k)) => v.iter().position(|y| y == k).map(|p| p as i64).unwrap_or(-1),
                (arr, x) => {
                    let n = arr.arr_len().unwrap_or(0);
                    (0..n).find(|&i| &arr.arr_get(i) == x).map(|p| p as i64).unwrap_or(-1)
                }
            };
            if b == B::Find {
                Value::Int(pos)
            } else {
                Value::Bool(pos >= 0)
            }
        }
        B::Keys => match &a[0] {
            Value::Map(m) => Value::from_vec(m.keys().map(|k| Value::from(k.clone())).collect()),
            o => return Err(err(format!("keys of {}", o.type_name()))),
        },
        B::Vals => match a.pop().unwrap() {
            Value::Map(m) => Value::from_vec(m.values().cloned().collect()),
            o => return Err(err(format!("vals of {}", o.type_name()))),
        },
        B::Getor => {
            let d = a.pop().unwrap();
            match (&a[0], a[1].key_ref()) {
                (Value::Map(m), Some(k)) => m.get(&k).cloned().unwrap_or(d),
                _ => d,
            }
        }
        B::Del => {
            let k = a.pop().unwrap();
            let mut m = a.pop().unwrap();
            if let Value::Map(mm) = &mut m {
                if let Some(key) = k.to_key() {
                    Arc::make_mut(mm).shift_remove(&key);
                }
            }
            m
        }
        B::Join => {
            let sep = as_str(&a[1])?.to_string();
            let arr = elems(a.swap_remove(0))?;
            let n = arr.arr_len().unwrap_or(0);
            if let Value::Arr(items) = &arr {
                if items.iter().all(|x| matches!(x, Value::Str(_))) {
                    // all texts: exact length, one allocation, no per-item reference counting
                    let txt = |x: &Value| if let Value::Str(t) = x { t.as_str().len() } else { 0 };
                    let total = items.iter().map(txt).sum::<usize>() + sep.len() * n.saturating_sub(1);
                    return Ok(Value::Str(crate::text::Text::build(total, |buf| {
                        let mut at = 0;
                        for (i, x) in items.iter().enumerate() {
                            if i > 0 {
                                buf[at..at + sep.len()].copy_from_slice(sep.as_bytes());
                                at += sep.len();
                            }
                            if let Value::Str(t) = x {
                                buf[at..at + t.len()].copy_from_slice(t.as_bytes());
                                at += t.len();
                            }
                        }
                    })));
                }
            }
            let mut s = String::new();
            for i in 0..n {
                if i > 0 {
                    s.push_str(&sep);
                }
                match arr.arr_get(i) {
                    Value::Str(x) => s.push_str(&x),
                    o => fmt.write(&mut s, &o, false),
                }
            }
            Value::str(s)
        }
        B::Split => split_text(as_str(&a[0])?, as_str(&a[1])?),
        B::Chars => {
            let s = as_str(&a[0])?;
            if s.is_ascii() {
                Value::Arr(Arc::new(s.bytes().map(Value::ascii_char).collect()))
            } else {
                Value::Arr(Arc::new(s.chars().map(|c| Value::str(c.to_string())).collect()))
            }
        }
        B::Trim => Value::str(as_str(&a[0])?.trim()),
        B::Isalpha | B::Isdigit | B::Isspace | B::Isupper | B::Islower => {
            let s = as_str(&a[0])?;
            let f: fn(char) -> bool = match b {
                B::Isalpha => char::is_alphabetic,
                B::Isdigit => |c| c.is_ascii_digit(),
                B::Isspace => char::is_whitespace,
                B::Isupper => |c| c.is_uppercase(),
                _ => |c| c.is_lowercase(),
            };
            Value::Bool(!s.is_empty() && s.chars().all(f))
        }
        B::Upper => {
            let s = as_str(&a[0])?;
            if s.is_ascii() {
                Value::Str(crate::text::Text::build(s.len(), |b| {
                    b.copy_from_slice(s.as_bytes());
                    b.make_ascii_uppercase();
                }))
            } else {
                Value::str(s.to_uppercase())
            }
        }
        B::Lower => {
            let s = as_str(&a[0])?;
            if s.is_ascii() {
                Value::Str(crate::text::Text::build(s.len(), |b| {
                    b.copy_from_slice(s.as_bytes());
                    b.make_ascii_lowercase();
                }))
            } else {
                Value::str(s.to_lowercase())
            }
        }
        B::Replace => Value::str(as_str(&a[0])?.replace(as_str(&a[1])?, as_str(&a[2])?)),
        B::Starts => Value::Bool(as_str(&a[0])?.starts_with(as_str(&a[1])?)),
        B::Ends => Value::Bool(as_str(&a[0])?.ends_with(as_str(&a[1])?)),
        B::Ord => {
            let s = as_str(&a[0])?;
            let mut it2 = s.chars();
            match (it2.next(), it2.next()) {
                (Some(c), None) => Value::Int(c as i64),
                _ => return Err(err(format!("ord expects a single character, got {:?}", s))),
            }
        }
        B::Chr => Value::str(char::from_u32(as_int(&a[0])? as u32).ok_or_else(|| err("invalid code point"))?.to_string()),
        B::Slice => {
            let hi = as_int(&a[2])?;
            let lo = as_int(&a[1])?;
            let v = a.swap_remove(0);
            index(&v, &Value::Range(Arc::new((lo, hi))))?
        }
        B::Edit | B::Lcs => {
            let (x, y) = (seq_ids(&a[0])?, seq_ids(&a[1])?);
            let m = y.len();
            if b == B::Edit {
                let mut p: Vec<i64> = (0..=m as i64).collect();
                let mut q = vec![0i64; m + 1];
                for (i, c) in x.iter().enumerate() {
                    q[0] = i as i64 + 1;
                    for j in 1..=m {
                        q[j] = (p[j] + 1).min(q[j - 1] + 1).min(p[j - 1] + (*c != y[j - 1]) as i64);
                    }
                    std::mem::swap(&mut p, &mut q);
                }
                Value::Int(p[m])
            } else {
                let mut p = vec![0i64; m + 1];
                let mut q = vec![0i64; m + 1];
                for c in x.iter() {
                    for j in 1..=m {
                        q[j] = if *c == y[j - 1] { p[j - 1] + 1 } else { p[j].max(q[j - 1]) };
                    }
                    std::mem::swap(&mut p, &mut q);
                }
                Value::Int(p[m])
            }
        }
        B::Lis => {
            // patience sorting: tails[k] = smallest last element of an increasing run of length k+1
            let v = &a[0];
            let n = v.arr_len().unwrap_or(0);
            let mut tails: Vec<Value> = Vec::new();
            for i in 0..n {
                let x = v.arr_get(i);
                let (mut lo, mut hi) = (0usize, tails.len());
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    if cmp_values(&tails[mid], &x) == std::cmp::Ordering::Less {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                if lo == tails.len() {
                    tails.push(x);
                } else {
                    tails[lo] = x;
                }
            }
            Value::Int(tails.len() as i64)
        }
        B::Knap => {
            let cap = as_int(&a[0])?.max(0) as usize;
            let items = &a[1];
            let mut d = vec![0i64; cap + 1];
            for i in 0..items.arr_len().unwrap_or(0) {
                let it = items.arr_get(i);
                if it.arr_len() != Some(2) {
                    return Err(err("knap: every item is [weight, value]"));
                }
                let (w, v) = (as_int(&it.arr_get(0))?, as_int(&it.arr_get(1))?);
                if w < 0 {
                    return Err(err("knap: negative weight"));
                }
                let w = w as usize;
                for j in (w..=cap).rev() {
                    d[j] = d[j].max(d[j - w] + v);
                }
            }
            Value::Int(d[cap])
        }
        B::Ways | B::Mincoins => {
            let amount = as_int(&a[0])?;
            if amount < 0 {
                return Ok(Value::Int(if b == B::Ways { 0 } else { -1 }));
            }
            let amount = amount as usize;
            let coins = &a[1];
            let cs: Vec<usize> = (0..coins.arr_len().unwrap_or(0)).filter_map(|i| as_int(&coins.arr_get(i)).ok()).filter(|c| *c > 0).map(|c| c as usize).collect();
            if b == B::Ways {
                let mut w = vec![0i64; amount + 1];
                w[0] = 1;
                for &c in &cs {
                    for v in c..=amount {
                        w[v] = w[v].checked_add(w[v - c]).ok_or_else(|| RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"))?;
                    }
                }
                Value::Int(w[amount])
            } else {
                let mut d = vec![-1i64; amount + 1];
                d[0] = 0;
                for v in 1..=amount {
                    for &c in &cs {
                        if c <= v && d[v - c] >= 0 && (d[v] < 0 || d[v - c] + 1 < d[v]) {
                            d[v] = d[v - c] + 1;
                        }
                    }
                }
                Value::Int(d[amount])
            }
        }
        B::Dot => match (&a[0], &a[1]) {
            (Value::FArr(x), Value::FArr(y)) => {
                if x.len() != y.len() {
                    return Err(RtErr::new("R0204", "dot: length mismatch"));
                }
                Value::Float(x.iter().zip(y.iter()).map(|(p, q)| p * q).sum())
            }
            (Value::IArr(x), Value::IArr(y)) => {
                if x.len() != y.len() {
                    return Err(RtErr::new("R0204", "dot: length mismatch"));
                }
                Value::Int(x.iter().zip(y.iter()).try_fold(0i64, |s, (p, q)| p.checked_mul(*q).and_then(|m| s.checked_add(m))).ok_or_else(|| RtErr::new("R0112", "integer overflow: the result does not fit in 64 bits"))?)
            }
            (x, y) if x.arr_len() == Some(0) && y.arr_len() == Some(0) => Value::Int(0),
            _ => return Err(RtErr::new("R0204", "dot: expected two numeric arrays")),
        },
        B::Matmul => matmul(&a[0], &a[1])?,
        B::Read | B::Write | B::Append | B::Lines | B::Exists if !path_allowed(as_str(&a[0])?) => {
            return Err(RtErr::new("R0704", format!("access to {:?} is outside the allowed paths (--allow-path)", as_str(&a[0])?)));
        }
        B::Read => Value::str(std::fs::read_to_string(as_str(&a[0])?).map_err(|e| RtErr::new("R0301", format!("read {:?}: {}", as_str(&a[0]).unwrap_or(""), e)))?),
        B::Write => {
            it.lose_replay();
            std::fs::write(as_str(&a[0])?, as_str(&a[1])?).map_err(|e| RtErr::new("R0302", format!("write: {}", e)))?;
            Value::Unit
        }
        B::Append => {
            it.lose_replay();
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(as_str(&a[0])?).map_err(|e| RtErr::new("R0302", format!("append: {}", e)))?;
            f.write_all(as_str(&a[1])?.as_bytes()).map_err(|e| RtErr::new("R0302", format!("append: {}", e)))?;
            Value::Unit
        }
        B::Lines => {
            let s = std::fs::read_to_string(as_str(&a[0])?).map_err(|e| RtErr::new("R0301", format!("lines: {}", e)))?;
            // the vector is sized up front: one pass over the bytes counts the lines
            let n = s.bytes().filter(|&b| b == b'\n').count() + 1;
            let mut v: Vec<Value> = Vec::with_capacity(n);
            v.extend(s.lines().map(Value::str));
            Value::Arr(Arc::new(v))
        }
        B::Exists => Value::Bool(std::path::Path::new(as_str(&a[0])?).exists()),
        B::Args => Value::Arr(Arc::new(it.opts.args.iter().map(|s| Value::str(s.clone())).collect())),
        B::Input => {
            it.flush();
            let s = it.read_line();
            Value::str(s.trim_end_matches(['\n', '\r']))
        }
        B::Time => Value::Float(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)),
        B::Json => crate::json::parse(as_str(&a[0])?)?,
        B::Error => Value::str(crate::interp::last_err().clone()),
        B::Tojson => {
            let mut s = String::new();
            crate::json::write(&mut s, &a[0], &it.fmt_structs);
            Value::str(s)
        }
    })
}

/// "a:2", "10=3", "x:-1.5": one key without spaces, then `:` or `=`, then a number
fn is_key_number(t: &str) -> bool {
    match t.find([':', '=']) {
        Some(p) if p > 0 => {
            let (k, n) = (&t[..p], &t[p + 1..]);
            let digits = n.strip_prefix('-').unwrap_or(n);
            !k.contains([' ', ':', '=']) && digits.starts_with(|c: char| c.is_ascii_digit()) && digits.chars().all(|c| c.is_ascii_digit() || c == '.') && n.parse::<f64>().is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod show_tests {
    use super::is_key_number;
    #[test]
    fn key_number_texts() {
        for t in ["a:2", "10:3", "0:2", "x=5", "k:-1.5"] {
            assert!(is_key_number(t), "{t}");
        }
        for t in ["Identifier:count", "Op:=", "Op:;", ":3", "a:", "a b:2", "1/2", "Fizz", "a:2:3", "a:inf2"] {
            assert!(!is_key_number(t), "{t}");
        }
    }
}

fn matmul(a: &Value, b: &Value) -> R<Value> {
    let rows = |m: &Value| -> R<Vec<Arc<Vec<f64>>>> {
        let n = m.arr_len().unwrap_or(0);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            match m.arr_get(i) {
                Value::FArr(r) => out.push(r),
                v if v.arr_len() == Some(0) => out.push(Arc::new(vec![])),
                _ => return Err(RtErr::new("R0204", "matmul expects [[float]]")),
            }
        }
        Ok(out)
    };
    let (ra, rb) = (rows(a)?, rows(b)?);
    let n = ra.len();
    let k = rb.len();
    let m = rb.first().map(|r| r.len()).unwrap_or(0);
    if ra.iter().any(|r| r.len() != k) {
        return Err(RtErr::new("R0204", format!("matmul: shape mismatch ({}x? · {}x{})", n, k, m)));
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut row = vec![0.0f64; m];
        for (p, &aip) in ra[i].iter().enumerate() {
            let rbp = &rb[p];
            for j in 0..m {
                row[j] += aip * rbp[j];
            }
        }
        out.push(Value::FArr(Arc::new(row)));
    }
    let _ = norm_index;
    let _ = slice_bounds;
    Ok(Value::Arr(Arc::new(out)))
}
