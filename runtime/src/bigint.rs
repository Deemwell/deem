//! Integers beyond 64 bits. An `int` is stored as `Value::Int(i64)` while it fits and as
//! `Value::Big` (this type) only when it does not, so ordinary arithmetic keeps its fast path.
//! Sign and magnitude, magnitude in base 2^32 limbs, least significant first, no leading
//! zero limbs; zero is an empty magnitude with `neg == false`.

use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BigInt {
    pub neg: bool,
    pub mag: Vec<u32>,
}

fn trim(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Ordering::Equal
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut r = Vec::with_capacity(a.len() + 1);
    let mut c = 0u64;
    for i in 0..a.len() {
        let s = a[i] as u64 + *b.get(i).unwrap_or(&0) as u64 + c;
        r.push(s as u32);
        c = s >> 32;
    }
    if c > 0 {
        r.push(c as u32);
    }
    r
}

/// a - b for |a| >= |b|
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut r = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let mut t = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        borrow = 0;
        if t < 0 {
            t += 1 << 32;
            borrow = 1;
        }
        r.push(t as u32);
    }
    trim(&mut r);
    r
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    if a.len() >= KARATSUBA && b.len() >= KARATSUBA {
        return karatsuba(a, b);
    }
    let mut r = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let mut c = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = x as u64 * y as u64 + r[i + j] as u64 + c;
            r[i + j] = t as u32;
            c = t >> 32;
        }
        let mut k = i + b.len();
        while c > 0 {
            let t = r[k] as u64 + c;
            r[k] = t as u32;
            c = t >> 32;
            k += 1;
        }
    }
    trim(&mut r);
    r
}

const KARATSUBA: usize = 48;

/// a*b = z2·B^2m + (z1 - z2 - z0)·B^m + z0 with z1 = (a0+a1)(b0+b1)
fn karatsuba(a: &[u32], b: &[u32]) -> Vec<u32> {
    let m = a.len().min(b.len()) / 2;
    let (a0, a1) = a.split_at(m);
    let (b0, b1) = b.split_at(m);
    let norm = |x: &[u32]| {
        let mut v = x.to_vec();
        trim(&mut v);
        v
    };
    let (a0, b0) = (norm(a0), norm(b0));
    let z0 = mul_mag(&a0, &b0);
    let z2 = mul_mag(a1, b1);
    let z1 = mul_mag(&add_mag(&a0, a1), &add_mag(&b0, b1));
    let mid = sub_mag(&sub_mag(&z1, &z2), &z0);
    let mut r = vec![0u32; a.len() + b.len() + 1];
    let mut addat = |x: &[u32], at: usize| {
        let mut c = 0u64;
        let mut i = 0;
        while i < x.len() || c > 0 {
            let t = r[at + i] as u64 + *x.get(i).unwrap_or(&0) as u64 + c;
            r[at + i] = t as u32;
            c = t >> 32;
            i += 1;
        }
    };
    addat(&z0, 0);
    addat(&mid, m);
    addat(&z2, 2 * m);
    trim(&mut r);
    r
}

/// (quotient, remainder) of a magnitude by one limb
fn divrem_small(a: &[u32], d: u32) -> (Vec<u32>, u32) {
    let mut q = vec![0u32; a.len()];
    let mut r = 0u64;
    for i in (0..a.len()).rev() {
        let cur = (r << 32) | a[i] as u64;
        q[i] = (cur / d as u64) as u32;
        r = cur % d as u64;
    }
    trim(&mut q);
    (q, r as u32)
}

fn shl_bits(a: &[u32], s: u32, extra: bool) -> Vec<u32> {
    let mut r = Vec::with_capacity(a.len() + 1);
    if s == 0 {
        r.extend_from_slice(a);
        if extra {
            r.push(0);
        }
        return r;
    }
    let mut c = 0u32;
    for &x in a {
        r.push((x << s) | c);
        c = x >> (32 - s);
    }
    if extra {
        r.push(c);
    }
    r
}

/// Truncating division of magnitudes (Knuth, algorithm D).
fn divmod_mag(u: &[u32], v: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if cmp_mag(u, v) == Ordering::Less {
        return (vec![], u.to_vec());
    }
    if v.len() == 1 {
        let (q, r) = divrem_small(u, v[0]);
        return (q, if r == 0 { vec![] } else { vec![r] });
    }
    let s = v[v.len() - 1].leading_zeros();
    let v = shl_bits(v, s, false);
    let mut un = shl_bits(u, s, true);
    let n = v.len();
    let m = un.len() - n;
    let mut q = vec![0u32; m];
    let b = 1u64 << 32;
    for j in (0..m).rev() {
        let num = ((un[j + n] as u64) << 32) | un[j + n - 1] as u64;
        let mut qhat = num / v[n - 1] as u64;
        let mut rhat = num % v[n - 1] as u64;
        while qhat >= b || qhat * v[n - 2] as u64 > ((rhat << 32) | un[j + n - 2] as u64) {
            qhat -= 1;
            rhat += v[n - 1] as u64;
            if rhat >= b {
                break;
            }
        }
        let mut borrow = 0i64;
        let mut carry = 0u64;
        for i in 0..n {
            let p = qhat * v[i] as u64 + carry;
            carry = p >> 32;
            let t = un[i + j] as i64 - borrow - (p & 0xffff_ffff) as i64;
            un[i + j] = t as u32;
            borrow = (t < 0) as i64;
        }
        let t = un[j + n] as i64 - borrow - carry as i64;
        un[j + n] = t as u32;
        if t < 0 {
            qhat -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let s2 = un[i + j] as u64 + v[i] as u64 + c;
                un[i + j] = s2 as u32;
                c = s2 >> 32;
            }
            un[j + n] = un[j + n].wrapping_add(c as u32);
        }
        q[j] = qhat as u32;
    }
    trim(&mut q);
    // remainder: the low n limbs shifted back
    let mut r = vec![0u32; n];
    for i in 0..n {
        r[i] = if s == 0 { un[i] } else { (un[i] >> s) | (un[i + 1] << (32 - s)) };
    }
    trim(&mut r);
    (q, r)
}

impl BigInt {
    pub fn zero() -> BigInt {
        BigInt { neg: false, mag: vec![] }
    }
    fn make(neg: bool, mut mag: Vec<u32>) -> BigInt {
        trim(&mut mag);
        let neg = neg && !mag.is_empty();
        BigInt { neg, mag }
    }
    pub fn from_i128(v: i128) -> BigInt {
        let mut u = v.unsigned_abs();
        let mut mag = vec![];
        while u > 0 {
            mag.push(u as u32);
            u >>= 32;
        }
        BigInt { neg: v < 0, mag }
    }
    pub fn from_i64(v: i64) -> BigInt {
        BigInt::from_i128(v as i128)
    }
    /// Exact value of a finite float, truncated toward zero (like Python `int(f)`).
    pub fn from_f64(f: f64) -> BigInt {
        let t = f.trunc();
        if t.abs() < 9.0e18 {
            return BigInt::from_i64(t as i64);
        }
        let bits = t.abs().to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i64 - 1075;
        let man = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
        let r = BigInt::from_i64(man as i64).shl(exp as u64);
        if t < 0.0 {
            r.neg()
        } else {
            r
        }
    }
    pub fn to_i64(&self) -> Option<i64> {
        if self.mag.len() > 2 {
            return None;
        }
        let u = self.mag.first().copied().unwrap_or(0) as u128 | (self.mag.get(1).copied().unwrap_or(0) as u128) << 32;
        let v = if self.neg { -(u as i128) } else { u as i128 };
        i64::try_from(v).ok()
    }
    pub fn to_f64(&self) -> f64 {
        // the top 3 limbs carry more than the 53 bits of the mantissa
        let n = self.mag.len();
        let mut r = 0.0f64;
        let lo = n.saturating_sub(3);
        for i in (lo..n).rev() {
            r = r * 4294967296.0 + self.mag[i] as f64;
        }
        r *= 2f64.powi(32 * lo as i32);
        if self.neg {
            -r
        } else {
            r
        }
    }
    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }
    pub fn neg(&self) -> BigInt {
        BigInt::make(!self.neg, self.mag.clone())
    }
    pub fn abs(&self) -> BigInt {
        BigInt { neg: false, mag: self.mag.clone() }
    }
    pub fn add(&self, o: &BigInt) -> BigInt {
        if self.neg == o.neg {
            return BigInt::make(self.neg, add_mag(&self.mag, &o.mag));
        }
        match cmp_mag(&self.mag, &o.mag) {
            Ordering::Less => BigInt::make(o.neg, sub_mag(&o.mag, &self.mag)),
            _ => BigInt::make(self.neg, sub_mag(&self.mag, &o.mag)),
        }
    }
    pub fn sub(&self, o: &BigInt) -> BigInt {
        self.add(&o.neg())
    }
    pub fn mul(&self, o: &BigInt) -> BigInt {
        BigInt::make(self.neg != o.neg, mul_mag(&self.mag, &o.mag))
    }
    /// Floor division and the matching modulo (the sign of the divisor), as in Python.
    /// None: division by zero.
    pub fn divmod(&self, o: &BigInt) -> Option<(BigInt, BigInt)> {
        if o.is_zero() {
            return None;
        }
        let (q, r) = divmod_mag(&self.mag, &o.mag);
        let mut q = BigInt::make(self.neg != o.neg, q);
        let mut r = BigInt::make(self.neg, r);
        if !r.is_zero() && self.neg != o.neg {
            q = q.sub(&BigInt::from_i64(1));
            r = r.add(o);
        }
        Some((q, r))
    }
    pub fn pow(&self, mut e: u64) -> BigInt {
        let mut r = BigInt::from_i64(1);
        let mut b = self.clone();
        while e > 0 {
            if e & 1 == 1 {
                r = r.mul(&b);
            }
            e >>= 1;
            if e > 0 {
                b = b.mul(&b);
            }
        }
        r
    }
    pub fn shl(&self, k: u64) -> BigInt {
        if self.is_zero() {
            return self.clone();
        }
        let (limbs, bits) = ((k / 32) as usize, (k % 32) as u32);
        let mut mag = vec![0u32; limbs];
        mag.extend(shl_bits(&self.mag, bits, true));
        BigInt::make(self.neg, mag)
    }
    /// Arithmetic shift right (floor, as in Python).
    pub fn shr(&self, k: u64) -> BigInt {
        if self.neg {
            // -((|x| - 1) >> k) - 1
            let one = BigInt::from_i64(1);
            return self.abs().sub(&one).shr(k).neg().sub(&one);
        }
        let limbs = (k / 32) as usize;
        if limbs >= self.mag.len() {
            return BigInt::zero();
        }
        let bits = (k % 32) as u32;
        let src = &self.mag[limbs..];
        let mut mag = Vec::with_capacity(src.len());
        for i in 0..src.len() {
            let hi = if bits == 0 { 0 } else { src.get(i + 1).map(|h| h << (32 - bits)).unwrap_or(0) };
            mag.push((src[i] >> bits) | hi);
        }
        BigInt::make(false, mag)
    }
    /// Bitwise and of two non-negative numbers (None for negative operands).
    pub fn and(&self, o: &BigInt) -> Option<BigInt> {
        if self.neg || o.neg {
            return None;
        }
        Some(BigInt::make(false, self.mag.iter().zip(&o.mag).map(|(a, b)| a & b).collect()))
    }
    pub fn cmp_big(&self, o: &BigInt) -> Ordering {
        match (self.neg, o.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => cmp_mag(&self.mag, &o.mag),
            (true, true) => cmp_mag(&o.mag, &self.mag),
        }
    }
    pub fn parse(s: &str) -> Option<BigInt> {
        let s = s.trim();
        let (neg, digits) = match s.as_bytes().first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        let digits: String = digits.chars().filter(|&c| c != '_').collect();
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let mut mag: Vec<u32> = vec![];
        let b = digits.as_bytes();
        let head = b.len() % 9;
        let mut chunks: Vec<&[u8]> = vec![];
        if head > 0 {
            chunks.push(&b[..head]);
        }
        chunks.extend(b[head..].chunks(9));
        for ch in chunks {
            let mut d = 0u64;
            for &c in ch {
                d = d * 10 + (c - b'0') as u64;
            }
            let mul = 10u64.pow(ch.len() as u32);
            let mut c = d;
            for x in mag.iter_mut() {
                let t = *x as u64 * mul + c;
                *x = t as u32;
                c = t >> 32;
            }
            if c > 0 {
                mag.push(c as u32);
            }
        }
        Some(BigInt::make(neg, mag))
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, o: &BigInt) -> Option<Ordering> {
        Some(self.cmp_big(o))
    }
}
impl Ord for BigInt {
    fn cmp(&self, o: &BigInt) -> Ordering {
        self.cmp_big(o)
    }
}

impl std::fmt::Display for BigInt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_zero() {
            return f.write_str("0");
        }
        let mut parts = vec![];
        let mut cur = self.mag.clone();
        while !cur.is_empty() {
            let (q, r) = divrem_small(&cur, 1_000_000_000);
            parts.push(r);
            cur = q;
        }
        let mut s = String::with_capacity(parts.len() * 9 + 1);
        if self.neg {
            s.push('-');
        }
        s.push_str(&parts.last().unwrap().to_string());
        for p in parts.iter().rev().skip(1) {
            s.push_str(&format!("{:09}", p));
        }
        f.write_str(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::BigInt;
    fn b(s: &str) -> BigInt {
        BigInt::parse(s).unwrap()
    }
    #[test]
    fn arithmetic_matches_python() {
        let x = b("123456789012345678901234567890");
        let y = b("-987654321098765432109876543210987");
        assert_eq!(x.add(&y).to_string(), "-987530864309753086430975308643097");
        assert_eq!(x.mul(&y).to_string(), "-121932631137021795226185032733744775182992648986186782045407430");
        let (q, r) = y.divmod(&x).unwrap();
        assert_eq!((q.to_string(), r.to_string()), ("-8001".to_string(), "123447789012344778901234476903".to_string()));
        let (q, r) = x.divmod(&b("-7")).unwrap();
        assert_eq!((q.to_string(), r.to_string()), ("-17636684144620811271604938270".to_string(), "0".to_string()));
        assert_eq!(b("2").pow(200).to_string(), "1606938044258990275541962092341162602522202993782792835301376");
        assert_eq!(b("-5").shr(1).to_string(), "-3");
        assert_eq!(b("1").shl(100).shr(99).to_string(), "2");
        assert_eq!(BigInt::from_f64(1e30).to_string(), "1000000000000000019884624838656");
        assert_eq!(b("9223372036854775807").to_i64(), Some(i64::MAX));
        assert_eq!(b("-9223372036854775808").to_i64(), Some(i64::MIN));
        assert_eq!(b("9223372036854775808").to_i64(), None);
        // karatsuba against schoolbook: (10^600+1)^2
        let big = b("10").pow(600).add(&b("1"));
        let sq = big.mul(&big).to_string();
        assert_eq!(sq.len(), 1201);
        assert_eq!(sq, format!("1{}2{}1", "0".repeat(599), "0".repeat(599)));
        let (q, r) = big.mul(&big).divmod(&big).unwrap();
        assert_eq!(q, big);
        assert!(r.is_zero());
    }
}
