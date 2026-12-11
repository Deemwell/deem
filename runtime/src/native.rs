#![allow(unknown_lints, unnecessary_transmutes)]
//! Helpers called from JIT-compiled code. Same semantics (and the same RNG,
//! float formatting and output stream) as the interpreter, so that native
//! and interpreted execution produce byte-identical results.
//!
//! Error codes written to `*err`: 1 division by zero, 2 negative int exponent,
//! 3 unreachable/fail, 4 log of non-positive, 5 int() of non-finite float.

use crate::interp::Interp;
use crate::value::fmt_float;
use std::sync::Arc;

/// The interpreter running on this thread (see `fasttls`).
static CUR: crate::fasttls::Slot = crate::fasttls::Slot::new();

/// Make `it` the output target of native `print` calls on this thread.
#[inline]
pub fn enter(it: &Interp) -> *const () {
    let prev = CUR.get() as *const ();
    CUR.set(it as *const Interp as *mut u8);
    prev
}
#[inline]
pub fn leave(prev: *const ()) {
    CUR.set(prev as *mut u8);
}

#[no_mangle]
pub extern "C" fn deem_print(kind: i64, bits: i64, last: i64) {
    let mut s = match kind {
        0 => bits.to_string(),
        1 => fmt_float(f64::from_bits(bits as u64)),
        2 => (if bits != 0 { "true" } else { "false" }).to_string(),
        4 => String::new(),
        _ => "()".to_string(),
    };
    s.push(if last != 0 { '\n' } else { ' ' });
    emit(&s);
}

fn emit(s: &str) {
    let p = CUR.get() as *const ();
    if p.is_null() {
        use std::io::Write;
        let _ = std::io::stdout().write_all(s.as_bytes());
    } else {
        // SAFETY: set by `enter` for the duration of a native call made by this Interp.
        let it = unsafe { &*(p as *const Interp) };
        it.write_out(s);
    }
}

// ---------------------------------------------------------------- arrays
// Native code holds an `[int]` / `[float]` value as a raw `Arc<Vec<T>>`
// pointer that owns one reference. Consuming helpers take ownership of their
// array argument and return the (possibly reallocated) result; `clone`/`drop`
// adjust the reference count. Mutation is copy-on-write (`Arc::make_mut`),
// exactly like the interpreter.

macro_rules! arr_helpers {
    ($t:ty, $new:ident, $len:ident, $get:ident, $set:ident, $push:ident, $cat:ident, $sum:ident, $sort:ident, $clone:ident, $drop:ident, $print:ident, $from:ident, $to:ident, $fmt:expr, $cf:expr, $ct:expr) => {
        #[inline]
        fn $from(x: i64) -> $t {
            let f: fn(i64) -> $t = $cf;
            f(x)
        }
        #[inline]
        fn $to(x: $t) -> i64 {
            let f: fn($t) -> i64 = $ct;
            f(x)
        }
        #[no_mangle]
        pub extern "C" fn $new(n: i64, fill: i64) -> i64 {
            Arc::into_raw(Arc::new(vec![$from(fill); n.max(0) as usize])) as i64
        }
        #[no_mangle]
        pub extern "C" fn $len(p: i64) -> i64 {
            unsafe { (*(p as *const Vec<$t>)).len() as i64 }
        }
        #[no_mangle]
        pub extern "C" fn $get(p: i64, i: i64, err: *mut u32) -> i64 {
            let v = unsafe { &*(p as *const Vec<$t>) };
            let j = if i < 0 { i + v.len() as i64 } else { i };
            if j < 0 || j >= v.len() as i64 {
                unsafe { *err = 6 };
                return 0;
            }
            $to(v[j as usize])
        }
        #[no_mangle]
        pub extern "C" fn $set(p: i64, i: i64, x: i64, err: *mut u32) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<$t>) };
            let n = a.len() as i64;
            let j = if i < 0 { i + n } else { i };
            if j < 0 || j >= n {
                unsafe { *err = 6 };
                return Arc::into_raw(a) as i64;
            }
            Arc::make_mut(&mut a)[j as usize] = $from(x);
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $push(p: i64, x: i64) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<$t>) };
            if let Some(v) = Arc::get_mut(&mut a) {
                v.push($from(x));
                return Arc::into_raw(a) as i64;
            }
            // shared: copy once into a buffer that already has room (one allocation, no regrow)
            let mut v: Vec<$t> = Vec::with_capacity(a.len() + 1 + a.len() / 2);
            v.extend_from_slice(&a);
            v.push($from(x));
            Arc::into_raw(Arc::new(v)) as i64
        }
        #[no_mangle]
        pub extern "C" fn $cat(p: i64, q: i64) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<$t>) };
            let b = unsafe { &*(q as *const Vec<$t>) };
            Arc::make_mut(&mut a).extend_from_slice(b);
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $sum(p: i64) -> i64 {
            let v = unsafe { &*(p as *const Vec<$t>) };
            let mut s: $t = $from(0);
            for &x in v.iter() {
                s = $fmt.0(s, x);
            }
            $to(s)
        }
        #[no_mangle]
        pub extern "C" fn $sort(p: i64) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<$t>) };
            Arc::make_mut(&mut a).sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $clone(p: i64) -> i64 {
            unsafe { Arc::increment_strong_count(p as *const Vec<$t>) };
            p
        }
        #[no_mangle]
        pub extern "C" fn $drop(p: i64) {
            if p != 0 {
                unsafe { drop(Arc::from_raw(p as *const Vec<$t>)) };
            }
        }
        #[no_mangle]
        pub extern "C" fn $print(p: i64, last: i64) {
            let v = unsafe { &*(p as *const Vec<$t>) };
            let mut s = String::from("[");
            for (i, &x) in v.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                s.push_str(&$fmt.1(x));
            }
            s.push(']');
            s.push(if last != 0 { '\n' } else { ' ' });
            emit(&s);
        }
    };
}

arr_helpers!(i64, deem_arri_new, deem_arri_len, deem_arri_get, deem_arri_set, deem_arri_push, deem_arri_cat, deem_arri_sum, deem_arri_sort, deem_arri_clone, deem_arri_drop, deem_arri_print, ifrom, ito, (|a: i64, b: i64| a.wrapping_add(b), |x: i64| x.to_string()), |x| x, |x| x);

/// Sum of an int array for native code; an overflow sets *err to 8.
#[no_mangle]
pub extern "C" fn deem_arri_sum_checked(p: i64, err: *mut u32) -> i64 {
    let v = unsafe { &*(p as *const Vec<i64>) };
    match v.iter().try_fold(0i64, |s, x| s.checked_add(*x)) {
        Some(s) => s,
        None => {
            unsafe { *err = 8 };
            0
        }
    }
}
arr_helpers!(f64, deem_arrf_new, deem_arrf_len, deem_arrf_get, deem_arrf_set, deem_arrf_push, deem_arrf_cat, deem_arrf_sum, deem_arrf_sort, deem_arrf_clone, deem_arrf_drop, deem_arrf_print, ffrom, fto, (|a: f64, b: f64| a + b, |x: f64| fmt_float(x)), |x| f64::from_bits(x as u64), |x| x.to_bits() as i64);
// [bool]: one byte per element
arr_helpers!(u8, deem_arrb_new, deem_arrb_len, deem_arrb_get, deem_arrb_set, deem_arrb_push, deem_arrb_cat, deem_arrb_sum, deem_arrb_sort, deem_arrb_clone, deem_arrb_drop, deem_arrb_print, bfrom, bto, (|a: u8, b: u8| a.wrapping_add(b), |x: u8| (if x != 0 { "true" } else { "false" }).to_string()), |x| (x != 0) as u8, |x| x as i64);


use crate::value::Value;
use deem_compiler::types::Type;

// Nested arrays `[[int]]` / `[[float]]`: a raw `Arc<Vec<Value>>` whose elements are
// `Value::IArr` / `Value::FArr`. Element access goes through helpers only: `get` returns a new
// owned reference to the inner array, `set` / `push` take ownership of both arguments.
macro_rules! nested_helpers {
    ($t:ty, $variant:ident, $ty:expr, $conv:expr, $set2:ident, $new:ident, $len:ident, $get:ident, $set:ident, $push:ident, $cat:ident, $clone:ident, $drop:ident) => {
        #[no_mangle]
        pub extern "C" fn $new(n: i64, fill: i64) -> i64 {
            let n = n.max(0) as usize;
            if n == 0 || fill == 0 {
                return Arc::into_raw(Arc::new(Vec::<Value>::new())) as i64;
            }
            let a = std::mem::ManuallyDrop::new(unsafe { Arc::from_raw(fill as *const Vec<$t>) });
            let v = Value::$variant(Arc::clone(&a));
            Arc::into_raw(Arc::new(vec![v; n])) as i64
        }
        #[no_mangle]
        pub extern "C" fn $len(p: i64) -> i64 {
            unsafe { (*(p as *const Vec<Value>)).len() as i64 }
        }
        #[no_mangle]
        pub extern "C" fn $get(p: i64, i: i64, err: *mut u32) -> i64 {
            let v = unsafe { &*(p as *const Vec<Value>) };
            let j = if i < 0 { i + v.len() as i64 } else { i };
            if j < 0 || j >= v.len() as i64 {
                unsafe { *err = 6 };
                return 0;
            }
            match &v[j as usize] {
                Value::$variant(a) => Arc::into_raw(a.clone()) as i64,
                o => value_to_slot(o, &$ty) as i64,
            }
        }
        #[no_mangle]
        pub extern "C" fn $set(p: i64, i: i64, x: i64, err: *mut u32) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<Value>) };
            let inner = unsafe { Arc::from_raw(x as *const Vec<$t>) };
            let n = a.len() as i64;
            let j = if i < 0 { i + n } else { i };
            if j < 0 || j >= n {
                unsafe { *err = 6 };
                return Arc::into_raw(a) as i64;
            }
            Arc::make_mut(&mut a)[j as usize] = Value::$variant(inner);
            Arc::into_raw(a) as i64
        }
        /// `a[i][j] = x` in place (the row is copied only when shared)
        #[no_mangle]
        pub extern "C" fn $set2(p: i64, i: i64, j: i64, x: i64, err: *mut u32) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<Value>) };
            let n = a.len() as i64;
            let ii = if i < 0 { i + n } else { i };
            if ii < 0 || ii >= n {
                unsafe { *err = 6 };
                return Arc::into_raw(a) as i64;
            }
            let row = &mut Arc::make_mut(&mut a)[ii as usize];
            if !matches!(row, Value::$variant(_)) {
                let fixed = value_to_slot(row, &$ty);
                *row = Value::$variant(unsafe { Arc::from_raw(fixed as *const Vec<$t>) });
            }
            if let Value::$variant(r) = row {
                let m = r.len() as i64;
                let jj = if j < 0 { j + m } else { j };
                if jj < 0 || jj >= m {
                    unsafe { *err = 6 };
                } else {
                    let f: fn(i64) -> $t = $conv;
                    Arc::make_mut(r)[jj as usize] = f(x);
                }
            }
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $push(p: i64, x: i64) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<Value>) };
            let inner = Value::$variant(unsafe { Arc::from_raw(x as *const Vec<$t>) });
            Arc::make_mut(&mut a).push(inner);
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $cat(p: i64, q: i64) -> i64 {
            let mut a = unsafe { Arc::from_raw(p as *const Vec<Value>) };
            let b = unsafe { &*(q as *const Vec<Value>) };
            Arc::make_mut(&mut a).extend_from_slice(b);
            Arc::into_raw(a) as i64
        }
        #[no_mangle]
        pub extern "C" fn $clone(p: i64) -> i64 {
            unsafe { Arc::increment_strong_count(p as *const Vec<Value>) };
            p
        }
        #[no_mangle]
        pub extern "C" fn $drop(p: i64) {
            if p != 0 {
                unsafe { drop(Arc::from_raw(p as *const Vec<Value>)) };
            }
        }
    };
}

nested_helpers!(i64, IArr, Type::Array(Box::new(Type::Int)), |x| x, deem_arrI_set2, deem_arrI_new, deem_arrI_len, deem_arrI_get, deem_arrI_set, deem_arrI_push, deem_arrI_cat, deem_arrI_clone, deem_arrI_drop);
nested_helpers!(f64, FArr, Type::Array(Box::new(Type::Float)), |x| f64::from_bits(x as u64), deem_arrF_set2, deem_arrF_new, deem_arrF_len, deem_arrF_get, deem_arrF_set, deem_arrF_push, deem_arrF_cat, deem_arrF_clone, deem_arrF_drop);

fn nested_print(p: i64, last: i64) {
    unsafe { Arc::increment_strong_count(p as *const Vec<Value>) };
    let v = Value::Arr(unsafe { Arc::from_raw(p as *const Vec<Value>) });
    let mut s = crate::value::Fmt { struct_names: &[] }.show(&v);
    s.push(if last != 0 { '\n' } else { ' ' });
    emit(&s);
}
#[no_mangle]
pub extern "C" fn deem_arrI_print(p: i64, last: i64) {
    nested_print(p, last)
}
#[no_mangle]
pub extern "C" fn deem_arrF_print(p: i64, last: i64) {
    nested_print(p, last)
}

/// `main` assigns a scalar top-level constant (kind 0 int, 1 float, 2 bool) while running natively.
#[no_mangle]
pub extern "C" fn deem_global_set(g: i64, kind: i64, bits: i64) {
    let p = CUR.get() as *const ();
    if p.is_null() {
        return;
    }
    // SAFETY: set by `enter` for the duration of a native call made by this Interp.
    let it = unsafe { &*(p as *const Interp) };
    let v = match kind {
        0 => Value::Int(bits),
        1 => Value::Float(f64::from_bits(bits as u64)),
        _ => Value::Bool(bits != 0),
    };
    if let Some(c) = it.globals.get(g as usize) {
        let _ = c.set(v);
    }
}

fn rows_typed(a: &[Value], inner: &Type) -> bool {
    a.iter().all(|x| matches!((inner, x), (Type::Int, Value::IArr(_)) | (Type::Float, Value::FArr(_))))
}

/// A nested array as a native slot: one owned reference to an `Arc<Vec<Value>>` of typed rows.
fn nested_slot(v: Value, inner: &Type) -> u64 {
    if let Value::Arr(a) = &v {
        if rows_typed(a, inner) {
            return match v {
                Value::Arr(a) => Arc::into_raw(a) as u64,
                _ => 0,
            };
        }
    }
    let at = Type::Array(Box::new(inner.clone()));
    let rows: Vec<Value> = v
        .to_vec()
        .iter()
        .map(|r| match inner {
            Type::Int => Value::IArr(unsafe { Arc::from_raw(value_to_slot(r, &at) as *const Vec<i64>) }),
            _ => Value::FArr(unsafe { Arc::from_raw(value_to_slot(r, &at) as *const Vec<f64>) }),
        })
        .collect();
    Arc::into_raw(Arc::new(rows)) as u64
}

fn nested_inner(t: &Type) -> Option<&Type> {
    match t {
        Type::Array(e) => match &**e {
            Type::Array(x) if matches!(**x, Type::Int | Type::Float) => Some(&**x),
            _ => None,
        },
        _ => None,
    }
}

/// Convert an interpreter value into a native argument slot (arrays: one owned reference).
pub fn value_to_slot(v: &Value, t: &Type) -> u64 {
    match (t, v) {
        (_, Value::Int(x)) => *x as u64,
        (_, Value::Float(x)) => x.to_bits(),
        (_, Value::Bool(b)) => *b as u64,
        (t, v) if nested_inner(t).is_some() => nested_slot(v.clone(), nested_inner(t).unwrap()),
        (Type::Array(e), v) if **e == Type::Int => match v {
            Value::IArr(a) => Arc::into_raw(a.clone()) as u64,
            o => Arc::into_raw(Arc::new(o.to_vec().iter().map(|x| if let Value::Int(i) = x { *i } else { 0 }).collect::<Vec<i64>>())) as u64,
        },
        (Type::Array(e), v) if **e == Type::Bool => Arc::into_raw(Arc::new(v.to_vec().iter().map(|x| matches!(x, Value::Bool(true)) as u8).collect::<Vec<u8>>())) as u64,
        (Type::Array(e), v) if **e == Type::Float => match v {
            Value::FArr(a) => Arc::into_raw(a.clone()) as u64,
            o => Arc::into_raw(Arc::new(o.to_vec().iter().map(|x| if let Value::Float(f) = x { *f } else { 0.0 }).collect::<Vec<f64>>())) as u64,
        },
        _ => 0,
    }
}

/// Like `value_to_slot`, but the value is given up: an unshared array stays unshared, so the
/// native code may update it in place.
pub fn value_into_slot(v: Value, t: &Type) -> u64 {
    match (t, v) {
        (Type::Array(e), Value::IArr(a)) if **e == Type::Int => Arc::into_raw(a) as u64,
        (Type::Array(e), Value::FArr(a)) if **e == Type::Float => Arc::into_raw(a) as u64,
        (t, v @ Value::Arr(_)) if nested_inner(t).is_some() => nested_slot(v, nested_inner(t).unwrap()),
        (t, v) => value_to_slot(&v, t),
    }
}

/// Convert a native result slot back (arrays: takes ownership of the reference).
pub fn slot_to_value(bits: u64, t: &Type) -> Value {
    match t {
        Type::Int => Value::Int(bits as i64),
        Type::Float => Value::Float(f64::from_bits(bits)),
        Type::Bool => Value::Bool(bits != 0),
        Type::Array(e) if **e == Type::Int => Value::IArr(unsafe { Arc::from_raw(bits as *const Vec<i64>) }),
        Type::Array(e) if **e == Type::Float => Value::FArr(unsafe { Arc::from_raw(bits as *const Vec<f64>) }),
        t if nested_inner(t).is_some() => Value::Arr(unsafe { Arc::from_raw(bits as *const Vec<Value>) }),
        Type::Array(e) if **e == Type::Bool => {
            let a = unsafe { Arc::from_raw(bits as *const Vec<u8>) };
            Value::Arr(Arc::new(a.iter().map(|&x| Value::Bool(x != 0)).collect()))
        }
        _ => Value::Unit,
    }
}

#[no_mangle]
pub extern "C" fn deem_ipow(b: i64, e: i64, err: *mut u32) -> i64 {
    match crate::interp::ipow(b, e) {
        Ok(v) => v,
        Err(x) => {
            // 2: negative exponent, 8: overflow
            unsafe { *err = if x.code == "R0112" { 8 } else { 2 } };
            0
        }
    }
}

#[no_mangle]
pub extern "C" fn deem_fmod(x: f64, y: f64, err: *mut u32) -> f64 {
    match crate::interp::fmod(x, y) {
        Ok(v) => v,
        Err(_) => {
            unsafe { *err = 1 };
            0.0
        }
    }
}

#[no_mangle]
pub extern "C" fn deem_fpow(x: f64, y: f64) -> f64 {
    x.powf(y)
}
#[no_mangle]
pub extern "C" fn deem_sin(x: f64) -> f64 {
    x.sin()
}
#[no_mangle]
pub extern "C" fn deem_cos(x: f64) -> f64 {
    x.cos()
}
#[no_mangle]
pub extern "C" fn deem_tan(x: f64) -> f64 {
    x.tan()
}
#[no_mangle]
pub extern "C" fn deem_exp(x: f64) -> f64 {
    x.exp()
}
#[no_mangle]
pub extern "C" fn deem_log(x: f64, err: *mut u32) -> f64 {
    if x <= 0.0 {
        unsafe { *err = 4 };
        return 0.0;
    }
    x.ln()
}
#[no_mangle]
pub extern "C" fn deem_f2i(x: f64, err: *mut u32) -> i64 {
    if !x.is_finite() {
        unsafe { *err = 5 };
        return 0;
    }
    x.trunc() as i64
}
#[no_mangle]
pub extern "C" fn deem_round(x: f64) -> i64 {
    let r = x.round();
    let r = if (x - x.trunc()).abs() == 0.5 { 2.0 * (x / 2.0).round() } else { r };
    r as i64
}
#[no_mangle]
pub extern "C" fn deem_rand_f() -> f64 {
    crate::builtins::deem_rand()
}
#[no_mangle]
pub extern "C" fn deem_randint_i(a: i64, b: i64) -> i64 {
    crate::builtins::deem_randint(a, b)
}
#[no_mangle]
pub extern "C" fn deem_seed_i(s: i64) {
    crate::builtins::deem_seed(s)
}

thread_local! {
    static NMEMO: std::cell::RefCell<std::collections::HashMap<(i64, i64, i64, i64, i64), i64>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Value of a scalar top-level constant for native code (bits of int/float/bool). Native code
/// runs inside an `Interp` call (CUR set), so the constant was assigned by interpreted `main`.
#[no_mangle]
pub extern "C" fn deem_global_get(g: i64, err: *mut u32) -> i64 {
    let p = CUR.get() as *const ();
    let v = if p.is_null() {
        None
    } else {
        // SAFETY: set by `enter` for the duration of a native call made by this Interp.
        let it = unsafe { &*(p as *const Interp) };
        it.globals.get(g as usize).and_then(|c| c.get()).cloned()
    };
    match v {
        Some(Value::Int(i)) => i,
        Some(Value::Float(f)) => f.to_bits() as i64,
        Some(Value::Bool(b)) => b as i64,
        _ => {
            unsafe { *err = 7 };
            0
        }
    }
}

/// Memo lookup for native code: returns 1 and writes the cached result bits to *out if present.
#[no_mangle]
pub extern "C" fn deem_memo_get(fid: i64, a: i64, b: i64, c: i64, d: i64, out: *mut i64) -> i64 {
    NMEMO.with(|m| match m.borrow().get(&(fid, a, b, c, d)) {
        Some(v) => {
            unsafe { *out = *v };
            1
        }
        None => 0,
    })
}

#[no_mangle]
pub extern "C" fn deem_memo_put(fid: i64, a: i64, b: i64, c: i64, d: i64, v: i64) {
    NMEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() < 4_000_000 {
            m.insert((fid, a, b, c, d), v);
        }
    });
}

pub fn error_message(code: u64) -> (&'static str, &'static str) {
    match code {
        1 => ("R0103", "division by zero"),
        2 => ("R0104", "negative exponent in integer power"),
        3 => ("R0100", "reached unreachable code"),
        4 => ("R0203", "log of a non-positive number"),
        5 => ("R0200", "cannot convert a non-finite float to int"),
        6 => ("R0101", "index out of range"),
        7 => ("R0110", "constant used before it was assigned"),
        8 => ("R0112", "integer overflow: the result does not fit in 64 bits"),
        _ => ("R0199", "native error"),
    }
}

/// (symbol name, address) of every helper, for the JIT symbol table.
pub fn symbols() -> Vec<(&'static str, *const u8)> {
    vec![
        ("deem_print", deem_print as *const u8),
        ("deem_ipow", deem_ipow as *const u8),
        ("deem_fmod", deem_fmod as *const u8),
        ("deem_fpow", deem_fpow as *const u8),
        ("deem_sin", deem_sin as *const u8),
        ("deem_cos", deem_cos as *const u8),
        ("deem_tan", deem_tan as *const u8),
        ("deem_exp", deem_exp as *const u8),
        ("deem_log", deem_log as *const u8),
        ("deem_f2i", deem_f2i as *const u8),
        ("deem_round", deem_round as *const u8),
        ("deem_rand_f", deem_rand_f as *const u8),
        ("deem_randint_i", deem_randint_i as *const u8),
        ("deem_seed_i", deem_seed_i as *const u8),
        ("deem_memo_get", deem_memo_get as *const u8),
        ("deem_global_get", deem_global_get as *const u8),
        ("deem_memo_put", deem_memo_put as *const u8),
        ("deem_arri_new", deem_arri_new as *const u8),
        ("deem_arri_len", deem_arri_len as *const u8),
        ("deem_arri_get", deem_arri_get as *const u8),
        ("deem_arri_set", deem_arri_set as *const u8),
        ("deem_arri_push", deem_arri_push as *const u8),
        ("deem_arri_cat", deem_arri_cat as *const u8),
        ("deem_arri_sum", deem_arri_sum as *const u8),
        ("deem_arri_sort", deem_arri_sort as *const u8),
        ("deem_arri_clone", deem_arri_clone as *const u8),
        ("deem_arri_drop", deem_arri_drop as *const u8),
        ("deem_arri_print", deem_arri_print as *const u8),
        ("deem_arrf_new", deem_arrf_new as *const u8),
        ("deem_arrf_len", deem_arrf_len as *const u8),
        ("deem_arrf_get", deem_arrf_get as *const u8),
        ("deem_arrf_set", deem_arrf_set as *const u8),
        ("deem_arrf_push", deem_arrf_push as *const u8),
        ("deem_arrf_cat", deem_arrf_cat as *const u8),
        ("deem_arrf_sum", deem_arrf_sum as *const u8),
        ("deem_arrf_sort", deem_arrf_sort as *const u8),
        ("deem_arrf_clone", deem_arrf_clone as *const u8),
        ("deem_arrf_drop", deem_arrf_drop as *const u8),
        ("deem_arrf_print", deem_arrf_print as *const u8),
        ("deem_arrb_new", deem_arrb_new as *const u8),
        ("deem_arrb_len", deem_arrb_len as *const u8),
        ("deem_arrb_get", deem_arrb_get as *const u8),
        ("deem_arrb_set", deem_arrb_set as *const u8),
        ("deem_arrb_push", deem_arrb_push as *const u8),
        ("deem_arrb_cat", deem_arrb_cat as *const u8),
        ("deem_arrb_sum", deem_arrb_sum as *const u8),
        ("deem_arrb_sort", deem_arrb_sort as *const u8),
        ("deem_arrb_clone", deem_arrb_clone as *const u8),
        ("deem_arrb_drop", deem_arrb_drop as *const u8),
        ("deem_arrb_print", deem_arrb_print as *const u8),
        ("deem_arri_sum_checked", deem_arri_sum_checked as *const u8),
        ("deem_global_set", deem_global_set as *const u8),
        ("deem_arrI_set2", deem_arrI_set2 as *const u8),
        ("deem_arrF_set2", deem_arrF_set2 as *const u8),
        ("deem_arrI_print", deem_arrI_print as *const u8),
        ("deem_arrF_print", deem_arrF_print as *const u8),
        ("deem_arrI_new", deem_arrI_new as *const u8),
        ("deem_arrI_len", deem_arrI_len as *const u8),
        ("deem_arrI_get", deem_arrI_get as *const u8),
        ("deem_arrI_set", deem_arrI_set as *const u8),
        ("deem_arrI_push", deem_arrI_push as *const u8),
        ("deem_arrI_cat", deem_arrI_cat as *const u8),
        ("deem_arrI_clone", deem_arrI_clone as *const u8),
        ("deem_arrI_drop", deem_arrI_drop as *const u8),
        ("deem_arrF_new", deem_arrF_new as *const u8),
        ("deem_arrF_len", deem_arrF_len as *const u8),
        ("deem_arrF_get", deem_arrF_get as *const u8),
        ("deem_arrF_set", deem_arrF_set as *const u8),
        ("deem_arrF_push", deem_arrF_push as *const u8),
        ("deem_arrF_cat", deem_arrF_cat as *const u8),
        ("deem_arrF_clone", deem_arrF_clone as *const u8),
        ("deem_arrF_drop", deem_arrF_drop as *const u8),
    ]
}
