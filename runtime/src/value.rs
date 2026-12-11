//! Runtime values. Value semantics with reference counting + copy-on-write:
//! a container is copied only if it is shared *and* mutated. The IR marks
//! last uses ("moves"), so in the common case mutation is in place.
//! Arrays of int/float are stored unboxed (`IArr`/`FArr`) — 8 bytes per
//! element instead of a boxed object per element as in CPython.

/// Hasher of map keys: multiply-rotate over 8-byte words (the default SipHash costs ~35 ns per
/// short text key; maps here hold program data, not untrusted keys of a network service).
#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FastHasher {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(SEED);
    }
}

impl std::hash::Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut b = bytes;
        while b.len() >= 8 {
            self.add(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]));
            b = &b[8..];
        }
        if !b.is_empty() {
            let mut w = [0u8; 8];
            w[..b.len()].copy_from_slice(b);
            self.add(u64::from_le_bytes(w) ^ ((b.len() as u64) << 56));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.add(i as u64);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
    #[inline]
    fn write_isize(&mut self, i: isize) {
        self.add(i as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // the table uses the top bits: spread the low ones
        self.0 ^ (self.0 >> 29)
    }
}

pub type BuildFast = std::hash::BuildHasherDefault<FastHasher>;
/// Insertion-ordered map of the language.
pub type IndexMap<K, V> = indexmap::IndexMap<K, V, BuildFast>;
use std::cmp::Ordering;
use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
pub use crate::text::Text;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Bool(bool),
    Int(i64),
    Big(Arc<crate::bigint::BigInt>),
    Str(Text),
}

impl Key {
    fn rank(&self) -> u8 {
        match self {
            Key::Bool(_) => 0,
            Key::Int(_) | Key::Big(_) => 1,
            Key::Str(_) => 2,
        }
    }
}
impl PartialOrd for Key {
    fn partial_cmp(&self, o: &Key) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Key {
    fn cmp(&self, o: &Key) -> Ordering {
        match (self, o) {
            (Key::Bool(a), Key::Bool(b)) => a.cmp(b),
            (Key::Int(a), Key::Int(b)) => a.cmp(b),
            (Key::Str(a), Key::Str(b)) => a.cmp(b),
            (Key::Big(a), Key::Big(b)) => a.cmp(b),
            (Key::Big(a), Key::Int(_)) => if a.neg { Ordering::Less } else { Ordering::Greater },
            (Key::Int(_), Key::Big(b)) => if b.neg { Ordering::Greater } else { Ordering::Less },
            _ => self.rank().cmp(&o.rank()),
        }
    }
}

// Hashing is written out so that a borrowed key (`KeyRef`) hashes exactly like an owned one.
impl std::hash::Hash for Key {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        match self {
            Key::Bool(b) => KeyRef::Bool(*b).hash(h),
            Key::Int(i) => KeyRef::Int(*i).hash(h),
            Key::Big(b) => KeyRef::Big(b).hash(h),
            Key::Str(s) => KeyRef::Str(s.as_str()).hash(h),
        }
    }
}

/// A map key borrowed from a value: lookups need no reference-count traffic.
#[derive(Clone, Copy)]
pub enum KeyRef<'a> {
    Bool(bool),
    Int(i64),
    Big(&'a crate::bigint::BigInt),
    Str(&'a str),
}

impl std::hash::Hash for KeyRef<'_> {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        match self {
            KeyRef::Bool(b) => {
                h.write_u8(0);
                h.write_u8(*b as u8)
            }
            KeyRef::Int(i) => {
                h.write_u8(1);
                h.write_i64(*i)
            }
            KeyRef::Str(s) => {
                h.write_u8(2);
                h.write(s.as_bytes())
            }
            KeyRef::Big(b) => {
                h.write_u8(3);
                h.write_u8(b.neg as u8);
                for &x in &b.mag {
                    h.write_u64(x as u64);
                }
            }
        }
    }
}

impl indexmap::Equivalent<Key> for KeyRef<'_> {
    #[inline]
    fn equivalent(&self, k: &Key) -> bool {
        match (self, k) {
            (KeyRef::Str(a), Key::Str(b)) => *a == b.as_str(),
            (KeyRef::Int(a), Key::Int(b)) => a == b,
            (KeyRef::Bool(a), Key::Bool(b)) => a == b,
            (KeyRef::Big(a), Key::Big(b)) => *a == &**b,
            _ => false,
        }
    }
}

/// One-character ASCII texts, shared: `s[i]` and `chars(s)` hand out references to these
/// instead of allocating a new text per character.
static CHARS: std::sync::LazyLock<Vec<Text>> = std::sync::LazyLock::new(|| (0u8..128).map(|b| Text::new(&(b as char).to_string())).collect());

#[derive(Clone, Debug)]
pub struct StructV {
    pub id: u32,
    pub fields: Vec<Value>,
}

#[derive(Clone, Debug)]
pub struct ClosureV {
    pub fid: u32,
    pub caps: Vec<Value>,
}

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Unit,
    Int(i64),
    /// an int that does not fit in 64 bits (never holds a value that would fit)
    Big(Arc<crate::bigint::BigInt>),
    Float(f64),
    Bool(bool),
    Str(Text),
    Arr(Arc<Vec<Value>>),
    IArr(Arc<Vec<i64>>),
    FArr(Arc<Vec<f64>>),
    Map(Arc<IndexMap<Key, Value>>),
    Struct(Arc<StructV>),
    Closure(Arc<ClosureV>),
    Range(Arc<(i64, i64)>),
}

impl Value {
    pub fn str(s: impl AsRef<str>) -> Value {
        Value::Str(Text::new(s.as_ref()))
    }
    /// An int from a big number: `Int` when it fits in 64 bits.
    pub fn from_big(b: crate::bigint::BigInt) -> Value {
        match b.to_i64() {
            Some(i) => Value::Int(i),
            None => Value::Big(Arc::new(b)),
        }
    }
    pub fn from_i128(v: i128) -> Value {
        match i64::try_from(v) {
            Ok(i) => Value::Int(i),
            Err(_) => Value::Big(Arc::new(crate::bigint::BigInt::from_i128(v))),
        }
    }
    /// The int as a big number (None if not an int).
    pub fn as_big(&self) -> Option<std::borrow::Cow<'_, crate::bigint::BigInt>> {
        match self {
            Value::Int(i) => Some(std::borrow::Cow::Owned(crate::bigint::BigInt::from_i64(*i))),
            Value::Big(b) => Some(std::borrow::Cow::Borrowed(&**b)),
            _ => None,
        }
    }
    /// Build an array choosing the unboxed representation when possible.
    pub fn from_vec(v: Vec<Value>) -> Value {
        match v.first() {
            Some(Value::Int(_)) if v.iter().all(|x| matches!(x, Value::Int(_))) => {
                Value::IArr(Arc::new(v.into_iter().map(|x| if let Value::Int(i) = x { i } else { 0 }).collect()))
            }
            Some(Value::Float(_)) if v.iter().all(|x| matches!(x, Value::Float(_))) => {
                Value::FArr(Arc::new(v.into_iter().map(|x| if let Value::Float(f) = x { f } else { 0.0 }).collect()))
            }
            _ => Value::Arr(Arc::new(v)),
        }
    }
    pub fn is_array(&self) -> bool {
        matches!(self, Value::Arr(_) | Value::IArr(_) | Value::FArr(_))
    }
    pub fn arr_len(&self) -> Option<usize> {
        Some(match self {
            Value::Arr(a) => a.len(),
            Value::IArr(a) => a.len(),
            Value::FArr(a) => a.len(),
            _ => return None,
        })
    }
    /// Element `i` (already normalised) of an array value.
    pub fn arr_get(&self, i: usize) -> Value {
        match self {
            Value::Arr(a) => a[i].clone(),
            Value::IArr(a) => Value::Int(a[i]),
            Value::FArr(a) => Value::Float(a[i]),
            _ => Value::Unit,
        }
    }
    /// Materialise the elements of any array representation.
    pub fn to_vec(&self) -> Vec<Value> {
        match self {
            Value::Arr(a) => (**a).clone(),
            Value::IArr(a) => a.iter().map(|&x| Value::Int(x)).collect(),
            Value::FArr(a) => a.iter().map(|&x| Value::Float(x)).collect(),
            _ => vec![],
        }
    }
    pub fn into_vec(self) -> Vec<Value> {
        match self {
            Value::Arr(a) => Arc::try_unwrap(a).unwrap_or_else(|a| (*a).clone()),
            o => o.to_vec(),
        }
    }
    /// Append in place (copy-on-write if shared).
    pub fn arr_push(&mut self, v: Value) {
        match (self as &mut Value, v) {
            (Value::IArr(a), Value::Int(x)) => Arc::make_mut(a).push(x),
            (Value::FArr(a), Value::Float(x)) => Arc::make_mut(a).push(x),
            (Value::Arr(a), v) if a.is_empty() => {
                *self = match v {
                    Value::Int(x) => Value::IArr(Arc::new(vec![x])),
                    Value::Float(x) => Value::FArr(Arc::new(vec![x])),
                    v => Value::Arr(Arc::new(vec![v])),
                }
            }
            (Value::Arr(a), v) => Arc::make_mut(a).push(v),
            (s, v) => {
                let mut items = s.to_vec();
                items.push(v);
                *s = Value::from_vec(items);
            }
        }
    }
    pub fn arr_extend(&mut self, other: &Value) {
        match (self as &mut Value, other) {
            (Value::IArr(a), Value::IArr(b)) => Arc::make_mut(a).extend_from_slice(b),
            (Value::FArr(a), Value::FArr(b)) => Arc::make_mut(a).extend_from_slice(b),
            (s, o) => {
                if o.arr_len() == Some(0) {
                    return;
                }
                if s.arr_len() == Some(0) {
                    *s = o.clone();
                    return;
                }
                match s {
                    Value::Arr(a) => Arc::make_mut(a).extend(o.to_vec()),
                    _ => {
                        let mut items = s.to_vec();
                        items.extend(o.to_vec());
                        *s = Value::from_vec(items);
                    }
                }
            }
        }
    }
    /// The text of one ASCII character (shared, no allocation).
    #[inline]
    pub fn ascii_char(b: u8) -> Value {
        Value::Str(CHARS[(b & 127) as usize].clone())
    }
    #[inline]
    pub fn key_ref(&self) -> Option<KeyRef<'_>> {
        Some(match self {
            Value::Int(i) => KeyRef::Int(*i),
            Value::Big(b) => KeyRef::Big(b),
            Value::Str(s) => KeyRef::Str(s.as_str()),
            Value::Bool(b) => KeyRef::Bool(*b),
            _ => return None,
        })
    }
    pub fn to_key(&self) -> Option<Key> {
        Some(match self {
            Value::Int(i) => Key::Int(*i),
            Value::Big(b) => Key::Big(b.clone()),
            Value::Str(s) => Key::Str(s.clone()),
            Value::Bool(b) => Key::Bool(*b),
            _ => return None,
        })
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Unit => "unit",
            Value::Int(_) | Value::Big(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::Str(_) => "str",
            Value::Arr(_) | Value::IArr(_) | Value::FArr(_) => "array",
            Value::Map(_) => "map",
            Value::Struct(_) => "struct",
            Value::Closure(_) => "function",
            Value::Range(_) => "range",
        }
    }
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Big(_) => true,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Unit => false,
            o => o.arr_len().map(|l| l > 0).unwrap_or(true),
        }
    }
}

impl From<Key> for Value {
    fn from(k: Key) -> Value {
        match k {
            Key::Int(i) => Value::Int(i),
            Key::Big(b) => Value::Big(b),
            Key::Str(s) => Value::Str(s),
            Key::Bool(b) => Value::Bool(b),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        use Value::*;
        match (self, o) {
            (Unit, Unit) => true,
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Int(a), Float(b)) | (Float(b), Int(a)) => (*a as f64) == *b,
            (Big(a), Big(b)) => a == b,
            (Big(a), Float(b)) | (Float(b), Big(a)) => a.to_f64() == *b,
            (Bool(a), Bool(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (IArr(a), IArr(b)) => a == b,
            (FArr(a), FArr(b)) => a == b,
            (Map(a), Map(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).map(|w| w == v).unwrap_or(false)),
            (Struct(a), Struct(b)) => a.id == b.id && a.fields == b.fields,
            (Closure(a), Closure(b)) => Arc::ptr_eq(a, b),
            (Range(a), Range(b)) => a == b,
            (a, b) if a.is_array() && b.is_array() => {
                let (la, lb) = (a.arr_len().unwrap(), b.arr_len().unwrap());
                la == lb && (0..la).all(|i| a.arr_get(i) == b.arr_get(i))
            }
            _ => false,
        }
    }
}

impl Hash for Value {
    fn hash<H: Hasher>(&self, h: &mut H) {
        match self {
            Value::Int(i) => i.hash(h),
            Value::Big(b) => b.mag.hash(h),
            Value::Str(s) => s.hash(h),
            Value::Bool(b) => b.hash(h),
            _ => 0.hash(h),
        }
    }
}

pub fn cmp_values(a: &Value, b: &Value) -> Ordering {
    use Value::*;
    match (a, b) {
        (Int(x), Int(y)) => x.cmp(y),
        (Float(x), Float(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Int(x), Float(y)) => (*x as f64).partial_cmp(y).unwrap_or(Ordering::Equal),
        (Float(x), Int(y)) => x.partial_cmp(&(*y as f64)).unwrap_or(Ordering::Equal),
        (Big(_), Int(_) | Big(_)) | (Int(_), Big(_)) => a.as_big().unwrap().cmp_big(&b.as_big().unwrap()),
        (Big(x), Float(y)) => x.to_f64().partial_cmp(y).unwrap_or(Ordering::Equal),
        (Float(x), Big(y)) => x.partial_cmp(&y.to_f64()).unwrap_or(Ordering::Equal),
        (Str(x), Str(y)) => x.cmp(y),
        (Bool(x), Bool(y)) => x.cmp(y),
        (x, y) if x.is_array() && y.is_array() => {
            let (lx, ly) = (x.arr_len().unwrap(), y.arr_len().unwrap());
            for i in 0..lx.min(ly) {
                let c = cmp_values(&x.arr_get(i), &y.arr_get(i));
                if c != Ordering::Equal {
                    return c;
                }
            }
            lx.cmp(&ly)
        }
        _ => Ordering::Equal,
    }
}

/// Python-compatible float formatting (`1.0`, `0.1`, `1e+20`, `inf`).
pub fn fmt_float(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let a = f.abs();
    if a != 0.0 && (a >= 1e16 || a < 1e-4) {
        let s = format!("{:e}", f); // e.g. 1e20, 1.5e-7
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

pub struct Fmt<'a> {
    pub struct_names: &'a [(String, Vec<String>)],
}

impl<'a> Fmt<'a> {
    pub fn show(&self, v: &Value) -> String {
        let mut s = String::new();
        self.write(&mut s, v, false);
        s
    }
    pub fn write(&self, s: &mut String, v: &Value, nested: bool) {
        match v {
            Value::Unit => s.push_str("()"),
            Value::Int(i) => {
                let _ = write!(s, "{}", i);
            }
            Value::Big(b) => {
                let _ = write!(s, "{}", b);
            }
            Value::Float(f) => s.push_str(&fmt_float(*f)),
            Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
            Value::Str(x) => {
                if nested {
                    s.push_str(&deem_compiler::diag::json_str(x));
                } else {
                    s.push_str(x)
                }
            }
            Value::IArr(a) => {
                s.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{}", x);
                }
                s.push(']');
            }
            Value::FArr(a) => {
                s.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    s.push_str(&fmt_float(*x));
                }
                s.push(']');
            }
            Value::Arr(a) => {
                s.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    self.write(s, x, true);
                }
                s.push(']');
            }
            Value::Map(m) => {
                s.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    self.write(s, &Value::from(k.clone()), true);
                    s.push_str(": ");
                    self.write(s, x, true);
                }
                s.push('}');
            }
            Value::Struct(st) => {
                let (name, fields) = self.struct_names.get(st.id as usize).map(|x| (x.0.as_str(), x.1.as_slice())).unwrap_or(("struct", &[]));
                s.push_str(name);
                s.push('(');
                for (i, x) in st.fields.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    if let Some(f) = fields.get(i) {
                        s.push_str(f);
                        s.push('=');
                    }
                    self.write(s, x, true);
                }
                s.push(')');
            }
            // function ids are internal (they shift when the optimizer adds functions)
            Value::Closure(_) => s.push_str("<fn>"),
            Value::Range(r) => {
                let _ = write!(s, "{}..{}", r.0, r.1);
            }
        }
    }
}
