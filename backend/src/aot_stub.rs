// Native runtime stub linked into AOT-compiled Deem executables.
// Standalone on purpose (no dependency on the Deem crates); its helpers mirror
// deem_runtime::native exactly so AOT output matches the interpreter.
#![allow(clippy::all)]
use std::cell::{Cell, RefCell};
use std::io::Write;

extern "C" {
    fn deem_entry_raw(err: *mut u32) -> i64;
}

thread_local! {
    static OUT: RefCell<std::io::BufWriter<std::io::Stdout>> = RefCell::new(std::io::BufWriter::with_capacity(1 << 16, std::io::stdout()));
    static RNG: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
}

fn fmt_float(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let a = f.abs();
    if a != 0.0 && (a >= 1e16 || a < 1e-4) {
        let s = format!("{:e}", f);
        let (m, e) = s.split_once('e').unwrap();
        let ev: i32 = e.parse().unwrap();
        return format!("{}e{}{:02}", m, if ev < 0 { '-' } else { '+' }, ev.abs());
    }
    let s = format!("{}", f);
    if s.contains('.') {
        s
    } else {
        s + ".0"
    }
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
    OUT.with(|o| {
        let _ = o.borrow_mut().write_all(s.as_bytes());
    });
}

#[no_mangle]
pub extern "C" fn deem_ipow(mut b: i64, e: i64, err: *mut u32) -> i64 {
    if e < 0 {
        unsafe { *err = 2 };
        return 0;
    }
    let mut e = e as u64;
    let mut r: i64 = 1;
    while e > 0 {
        if e & 1 == 1 {
            match r.checked_mul(b) {
                Some(v) => r = v,
                None => {
                    unsafe { *err = 8 };
                    return 0;
                }
            }
        }
        e >>= 1;
        if e > 0 {
            match b.checked_mul(b) {
                Some(v) => b = v,
                None => {
                    unsafe { *err = 8 };
                    return 0;
                }
            }
        }
    }
    r
}

#[no_mangle]
pub extern "C" fn deem_fmod(x: f64, y: f64, err: *mut u32) -> f64 {
    if y == 0.0 {
        unsafe { *err = 1 };
        return 0.0;
    }
    let r = x % y;
    if r != 0.0 && ((r < 0.0) != (y < 0.0)) {
        r + y
    } else {
        r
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
fn splitmix() -> u64 {
    RNG.with(|r| {
        let mut z = r.get().wrapping_add(0x9E37_79B9_7F4A_7C15);
        r.set(z);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    })
}
#[no_mangle]
pub extern "C" fn deem_rand_f() -> f64 {
    (splitmix() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}
#[no_mangle]
pub extern "C" fn deem_randint_i(a: i64, b: i64) -> i64 {
    if b < a {
        return a;
    }
    let span = (b - a) as u64 + 1;
    a + (splitmix() % span) as i64
}
#[no_mangle]
pub extern "C" fn deem_seed_i(s: i64) {
    RNG.with(|r| r.set(s as u64));
}

thread_local! {
    static NMEMO: RefCell<std::collections::HashMap<(i64, i64, i64, i64, i64), i64>> = RefCell::new(std::collections::HashMap::new());
}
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


use std::sync::Arc;
fn emit(s: &str) {
    OUT.with(|o| {
        let _ = o.borrow_mut().write_all(s.as_bytes());
    });
}
#[allow(unknown_lints, unnecessary_transmutes)]
mod arrays {
    use super::*;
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
            Arc::make_mut(&mut a).push($from(x));
            Arc::into_raw(a) as i64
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


}
pub use arrays::*;

fn main() {
    let mut err: u32 = 0;
    unsafe {
        deem_entry_raw(&mut err);
    }
    OUT.with(|o| {
        let _ = o.borrow_mut().flush();
    });
    if err != 0 {
        let (code, msg) = match err {
            1 => ("R0103", "division by zero"),
            2 => ("R0104", "negative exponent in integer power"),
            3 => ("R0100", "reached unreachable code"),
            4 => ("R0203", "log of a non-positive number"),
            5 => ("R0200", "cannot convert a non-finite float to int"),
            6 => ("R0101", "index out of range"),
            8 => ("R0112", "integer overflow: the result does not fit in 64 bits (compiled programs use 64-bit ints; `deem run` has unbounded ints)"),
            _ => ("R0199", "native error"),
        };
        eprintln!("runtime error[{}]: {}", code, msg);
        std::process::exit(2);
    }
}
