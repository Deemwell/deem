//! Deem binary format (`.deemb`): serialised, optimised IR that can be executed
//! without re-parsing or re-type-checking the text.
//!
//! Layout (all integers LEB128 varints unless stated otherwise):
//! ```text
//! magic   "DEEM"            4 bytes
//! version u16 LE            format version (FORMAT_VERSION)
//! flags   u16 LE            bit0: optimised
//! length  u32 LE            payload length
//! hash    u64 LE            FNV-1a 64 of the payload
//! payload: strings, structs, globals, entry, functions
//! ```

use crate::builtins::Builtin;
use crate::ir::*;
use crate::types::Type;
use std::sync::Arc;

pub const MAGIC: &[u8; 4] = b"DEEM";
pub const FORMAT_VERSION: u16 = 1;

fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

struct W {
    b: Vec<u8>,
    strings: Vec<String>,
    string_ix: std::collections::HashMap<String, u32>,
}

impl W {
    fn u(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.b.push(byte);
                break;
            }
            self.b.push(byte | 0x80);
        }
    }
    fn i(&mut self, v: i64) {
        self.u(((v << 1) ^ (v >> 63)) as u64)
    }
    fn s(&mut self, s: &str) {
        let ix = match self.string_ix.get(s) {
            Some(&i) => i,
            None => {
                let i = self.strings.len() as u32;
                self.strings.push(s.to_string());
                self.string_ix.insert(s.to_string(), i);
                i
            }
        };
        self.u(ix as u64);
    }
    fn vs(&mut self, xs: &[ValueId]) {
        self.u(xs.len() as u64);
        for &x in xs {
            self.u(x as u64);
        }
    }
    fn ty(&mut self, t: &Type) {
        match t {
            Type::Int => self.u(0),
            Type::Float => self.u(1),
            Type::Bool => self.u(2),
            Type::Str => self.u(3),
            Type::Unit => self.u(4),
            Type::Any => self.u(5),
            Type::Range => self.u(6),
            Type::Never => self.u(7),
            Type::Array(e) => {
                self.u(8);
                self.ty(e)
            }
            Type::Map(k, v) => {
                self.u(9);
                self.ty(k);
                self.ty(v)
            }
            Type::Struct(i) => {
                self.u(10);
                self.u(*i as u64)
            }
            Type::Tuple(ts) => {
                self.u(12);
                self.u(ts.len() as u64);
                for t in ts {
                    self.ty(t);
                }
            }
            Type::Func(ps, r) => {
                self.u(11);
                self.u(ps.len() as u64);
                for p in ps {
                    self.ty(p)
                }
                self.ty(r)
            }
            Type::Var(_) => self.u(4),
        }
    }
    fn op(&mut self, op: &Op) {
        match op {
            Op::Const(c) => {
                self.u(0);
                match c {
                    Const::Unit => self.u(0),
                    Const::Int(v) => {
                        self.u(1);
                        self.i(*v)
                    }
                    Const::Float(f) => {
                        self.u(2);
                        self.b.extend_from_slice(&f.to_le_bytes())
                    }
                    Const::Bool(v) => {
                        self.u(3);
                        self.u(*v as u64)
                    }
                    Const::Str(s) => {
                        self.u(4);
                        self.s(s)
                    }
                }
            }
            Op::Undef => self.u(1),
            Op::Bin(k, a, b) => {
                self.u(2);
                self.u(bink_code(*k));
                self.u(*a as u64);
                self.u(*b as u64)
            }
            Op::Un(k, a) => {
                self.u(3);
                self.u(*k as u64);
                self.u(*a as u64)
            }
            Op::Call(f, xs) => {
                self.u(4);
                self.u(*f as u64);
                self.vs(xs)
            }
            Op::CallInd(f, xs) => {
                self.u(5);
                self.u(*f as u64);
                self.vs(xs)
            }
            Op::CallB(b, xs) => {
                self.u(6);
                self.u(*b as u64);
                self.vs(xs)
            }
            Op::Closure(f, xs) => {
                self.u(7);
                self.u(*f as u64);
                self.vs(xs)
            }
            Op::Array(xs) => {
                self.u(8);
                self.vs(xs)
            }
            Op::MapLit(xs) => {
                self.u(9);
                self.vs(xs)
            }
            Op::Struct(s, xs) => {
                self.u(10);
                self.u(*s as u64);
                self.vs(xs)
            }
            Op::Range(a, b) => {
                self.u(11);
                self.u(*a as u64);
                self.u(*b as u64)
            }
            Op::Index(a, b) => {
                self.u(12);
                self.u(*a as u64);
                self.u(*b as u64)
            }
            Op::Field(a, i) => {
                self.u(13);
                self.u(*a as u64);
                self.u(*i as u64)
            }
            Op::SetPath(r, p, v) => {
                self.u(14);
                self.u(*r as u64);
                self.u(p.len() as u64);
                for e in p {
                    match e {
                        PathElem::Index(i) => {
                            self.u(0);
                            self.u(*i as u64)
                        }
                        PathElem::Field(f) => {
                            self.u(1);
                            self.u(*f as u64)
                        }
                    }
                }
                self.u(*v as u64)
            }
            Op::Concat(xs) => {
                self.u(15);
                self.vs(xs)
            }
            Op::Global(g) => {
                self.u(16);
                self.u(*g as u64)
            }
            Op::SetGlobal(g, v) => {
                self.u(17);
                self.u(*g as u64);
                self.u(*v as u64)
            }
            Op::ParCall(calls, dsts) => {
                self.u(18);
                self.u(calls.len() as u64);
                for (f, xs) in calls {
                    self.u(*f as u64);
                    self.vs(xs);
                }
                self.vs(dsts)
            }
            Op::TryExit => self.u(19),
        }
    }
}

fn bink_code(k: BinK) -> u64 {
    let cmp = |c: Cmp| c as u64;
    match k {
        BinK::IAdd => 0,
        BinK::ISub => 1,
        BinK::IMul => 2,
        BinK::IDiv => 3,
        BinK::IMod => 4,
        BinK::IPow => 5,
        BinK::IShr => 6,
        BinK::IShl => 7,
        BinK::IAnd => 8,
        BinK::FAdd => 9,
        BinK::FSub => 10,
        BinK::FMul => 11,
        BinK::FDiv => 12,
        BinK::FMod => 13,
        BinK::FPow => 14,
        BinK::Eq => 15,
        BinK::Ne => 16,
        BinK::SAdd => 17,
        BinK::AAdd => 18,
        BinK::ICmp(c) => 32 + cmp(c),
        BinK::FCmp(c) => 48 + cmp(c),
        BinK::SCmp(c) => 64 + cmp(c),
        BinK::Ord(c) => 80 + cmp(c),
    }
}

fn bink_decode(v: u64) -> Option<BinK> {
    let cmps = [Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge];
    Some(match v {
        0 => BinK::IAdd,
        1 => BinK::ISub,
        2 => BinK::IMul,
        3 => BinK::IDiv,
        4 => BinK::IMod,
        5 => BinK::IPow,
        6 => BinK::IShr,
        7 => BinK::IShl,
        8 => BinK::IAnd,
        9 => BinK::FAdd,
        10 => BinK::FSub,
        11 => BinK::FMul,
        12 => BinK::FDiv,
        13 => BinK::FMod,
        14 => BinK::FPow,
        15 => BinK::Eq,
        16 => BinK::Ne,
        17 => BinK::SAdd,
        18 => BinK::AAdd,
        32..=37 => BinK::ICmp(cmps[(v - 32) as usize]),
        48..=53 => BinK::FCmp(cmps[(v - 48) as usize]),
        64..=69 => BinK::SCmp(cmps[(v - 64) as usize]),
        80..=85 => BinK::Ord(cmps[(v - 80) as usize]),
        _ => return None,
    })
}

const UNKS: [UnK; 8] = [UnK::INeg, UnK::FNeg, UnK::Not, UnK::IToF, UnK::ToStr, UnK::IterArr, UnK::RangeLo, UnK::RangeHi];

pub fn encode(m: &Module, optimised: bool) -> Vec<u8> {
    let mut w = W { b: Vec::new(), strings: Vec::new(), string_ix: Default::default() };
    // body first (collects strings), then prepend the string table
    w.u(m.structs.len() as u64);
    for s in &m.structs {
        w.s(&s.name);
        w.u(s.fields.len() as u64);
        for (n, t) in &s.fields {
            w.s(n);
            w.ty(t);
        }
    }
    w.u(m.globals.len() as u64);
    for (n, t) in &m.globals {
        w.s(n);
        w.ty(t);
    }
    w.u(m.entry as u64);
    w.u(m.funcs.len() as u64);
    for f in &m.funcs {
        w.s(&f.name);
        w.ty(&f.ret);
        w.u(f.ncaptures as u64);
        w.u((f.pure as u64) | (f.heavy as u64) << 1 | (f.may_trap as u64) << 2 | (f.uses_try as u64) << 3 | (f.memo as u64) << 4);
        w.u(f.value_types.len() as u64);
        for t in &f.value_types {
            w.ty(t);
        }
        w.vs(&f.params);
        w.u(f.blocks.len() as u64);
        for b in &f.blocks {
            w.vs(&b.params);
            w.u(b.insts.len() as u64);
            for i in &b.insts {
                w.u(if i.dst == NO_VALUE { 0 } else { i.dst as u64 + 1 });
                w.op(&i.op);
                w.u(i.kill);
            }
            match &b.term {
                Term::Jump(t, a) => {
                    w.u(0);
                    w.u(*t as u64);
                    w.vs(a)
                }
                Term::Br(c, t, a, e, x) => {
                    w.u(1);
                    w.u(*c as u64);
                    w.u(*t as u64);
                    w.vs(a);
                    w.u(*e as u64);
                    w.vs(x)
                }
                Term::Ret(v) => {
                    w.u(2);
                    w.u(*v as u64)
                }
                Term::TryEnter(a, h) => {
                    w.u(3);
                    w.u(*a as u64);
                    w.u(*h as u64)
                }
                Term::Unreachable => w.u(4),
            }
            w.u(b.term_kill);
        }
    }
    let body = std::mem::take(&mut w.b);
    let strings = std::mem::take(&mut w.strings);
    w.u(strings.len() as u64);
    for s in &strings {
        w.u(s.len() as u64);
        w.b.extend_from_slice(s.as_bytes());
    }
    w.b.extend_from_slice(&body);
    let payload = w.b;
    let mut out = Vec::with_capacity(payload.len() + 20);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&(optimised as u16).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&fnv(&payload).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
    strings: Vec<String>,
}

type DR<T> = Result<T, String>;

impl<'a> Rd<'a> {
    fn u(&mut self) -> DR<u64> {
        let mut v: u64 = 0;
        let mut shift = 0;
        loop {
            let byte = *self.b.get(self.i).ok_or("unexpected end of data")?;
            self.i += 1;
            v |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err("varint too long".into());
            }
        }
    }
    fn u32(&mut self) -> DR<u32> {
        Ok(self.u()? as u32)
    }
    fn i(&mut self) -> DR<i64> {
        let u = self.u()?;
        Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
    }
    fn s(&mut self) -> DR<String> {
        let i = self.u()? as usize;
        self.strings.get(i).cloned().ok_or_else(|| format!("bad string index {}", i))
    }
    fn vs(&mut self) -> DR<Vec<ValueId>> {
        let n = self.u()? as usize;
        if n > self.b.len() {
            return Err("corrupt length".into());
        }
        (0..n).map(|_| self.u32()).collect()
    }
    fn ty(&mut self) -> DR<Type> {
        Ok(match self.u()? {
            0 => Type::Int,
            1 => Type::Float,
            2 => Type::Bool,
            3 => Type::Str,
            4 => Type::Unit,
            5 => Type::Any,
            6 => Type::Range,
            7 => Type::Never,
            8 => Type::Array(Box::new(self.ty()?)),
            9 => {
                let k = self.ty()?;
                Type::Map(Box::new(k), Box::new(self.ty()?))
            }
            10 => Type::Struct(self.u32()?),
            11 => {
                let n = self.u()? as usize;
                let ps = (0..n).map(|_| self.ty()).collect::<DR<Vec<_>>>()?;
                Type::Func(ps, Box::new(self.ty()?))
            }
            12 => {
                let n = self.u()? as usize;
                Type::Tuple((0..n).map(|_| self.ty()).collect::<DR<Vec<_>>>()?)
            }
            t => return Err(format!("bad type tag {}", t)),
        })
    }
    fn op(&mut self) -> DR<Op> {
        Ok(match self.u()? {
            0 => Op::Const(match self.u()? {
                0 => Const::Unit,
                1 => Const::Int(self.i()?),
                2 => {
                    let bytes: [u8; 8] = self.b.get(self.i..self.i + 8).ok_or("eof")?.try_into().unwrap();
                    self.i += 8;
                    Const::Float(f64::from_le_bytes(bytes))
                }
                3 => Const::Bool(self.u()? != 0),
                4 => Const::Str(Arc::from(self.s()?)),
                t => return Err(format!("bad const tag {}", t)),
            }),
            1 => Op::Undef,
            2 => {
                let k = bink_decode(self.u()?).ok_or("bad binop")?;
                Op::Bin(k, self.u32()?, self.u32()?)
            }
            3 => {
                let k = *UNKS.get(self.u()? as usize).ok_or("bad unop")?;
                Op::Un(k, self.u32()?)
            }
            4 => Op::Call(self.u32()?, self.vs()?),
            5 => Op::CallInd(self.u32()?, self.vs()?),
            6 => {
                let b = Builtin::from_u16(self.u()? as u16).ok_or("unknown builtin (newer format?)")?;
                Op::CallB(b, self.vs()?)
            }
            7 => Op::Closure(self.u32()?, self.vs()?),
            8 => Op::Array(self.vs()?),
            9 => Op::MapLit(self.vs()?),
            10 => Op::Struct(self.u32()?, self.vs()?),
            11 => Op::Range(self.u32()?, self.u32()?),
            12 => Op::Index(self.u32()?, self.u32()?),
            13 => Op::Field(self.u32()?, self.u32()?),
            14 => {
                let r = self.u32()?;
                let n = self.u()? as usize;
                let mut p = Vec::new();
                for _ in 0..n {
                    p.push(match self.u()? {
                        0 => PathElem::Index(self.u32()?),
                        _ => PathElem::Field(self.u32()?),
                    });
                }
                Op::SetPath(r, p, self.u32()?)
            }
            15 => Op::Concat(self.vs()?),
            16 => Op::Global(self.u32()?),
            17 => Op::SetGlobal(self.u32()?, self.u32()?),
            18 => {
                let n = self.u()? as usize;
                let mut calls = Vec::new();
                for _ in 0..n {
                    calls.push((self.u32()?, self.vs()?));
                }
                Op::ParCall(calls, self.vs()?)
            }
            19 => Op::TryExit,
            t => return Err(format!("bad op tag {}", t)),
        })
    }
}

pub fn decode(data: &[u8]) -> Result<Module, String> {
    if data.len() < 20 || &data[0..4] != MAGIC {
        return Err("not a Deem binary (bad magic)".into());
    }
    let ver = u16::from_le_bytes([data[4], data[5]]);
    if ver != FORMAT_VERSION {
        return Err(format!("unsupported .deemb format version {} (this build reads version {})", ver, FORMAT_VERSION));
    }
    let len = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let hash = u64::from_le_bytes(data[12..20].try_into().unwrap());
    let payload = data.get(20..20 + len).ok_or("truncated file")?;
    if fnv(payload) != hash {
        return Err("checksum mismatch (corrupted file)".into());
    }
    let mut r = Rd { b: payload, i: 0, strings: vec![] };
    let ns = r.u()? as usize;
    for _ in 0..ns {
        let l = r.u()? as usize;
        let s = std::str::from_utf8(r.b.get(r.i..r.i + l).ok_or("eof")?).map_err(|_| "bad utf-8")?.to_string();
        r.i += l;
        r.strings.push(s);
    }
    let nst = r.u()? as usize;
    let mut structs = Vec::new();
    for _ in 0..nst {
        let name = r.s()?;
        let nf = r.u()? as usize;
        let mut fields = Vec::new();
        for _ in 0..nf {
            let n = r.s()?;
            fields.push((n, r.ty()?));
        }
        structs.push(StructDesc { name, fields });
    }
    let ng = r.u()? as usize;
    let mut globals = Vec::new();
    for _ in 0..ng {
        let n = r.s()?;
        globals.push((n, r.ty()?));
    }
    let entry = r.u32()?;
    let nf = r.u()? as usize;
    let mut funcs = Vec::new();
    for _ in 0..nf {
        let name = r.s()?;
        let ret = r.ty()?;
        let ncaptures = r.u()? as usize;
        let flags = r.u()?;
        let nv = r.u()? as usize;
        let value_types = (0..nv).map(|_| r.ty()).collect::<DR<Vec<_>>>()?;
        let params = r.vs()?;
        let nb = r.u()? as usize;
        let mut blocks = Vec::new();
        for _ in 0..nb {
            let bp = r.vs()?;
            let ni = r.u()? as usize;
            let mut insts = Vec::with_capacity(ni);
            for _ in 0..ni {
                let d = r.u()?;
                let op = r.op()?;
                let kill = r.u()?;
                insts.push(Inst { dst: if d == 0 { NO_VALUE } else { (d - 1) as u32 }, op, kill });
            }
            let term = match r.u()? {
                0 => Term::Jump(r.u32()?, r.vs()?),
                1 => {
                    let c = r.u32()?;
                    let t = r.u32()?;
                    let a = r.vs()?;
                    let e = r.u32()?;
                    Term::Br(c, t, a, e, r.vs()?)
                }
                2 => Term::Ret(r.u32()?),
                3 => Term::TryEnter(r.u32()?, r.u32()?),
                4 => Term::Unreachable,
                t => return Err(format!("bad terminator tag {}", t)),
            };
            let term_kill = r.u()?;
            blocks.push(Block { params: bp, insts, term, term_kill });
        }
        funcs.push(Function { name, params, ret, blocks, value_types, ncaptures, pure: flags & 1 != 0, heavy: flags & 2 != 0, may_trap: flags & 4 != 0, uses_try: flags & 8 != 0, memo: flags & 16 != 0 });
    }
    let m = Module { funcs, structs, globals, entry };
    crate::opt::verify::verify(&m).map_err(|e| format!("invalid IR in binary: {}", e))?;
    Ok(m)
}

/// Serialise a token stream (ТЗ §3.2): kind byte + payload. Used to compare
/// a custom token representation with text size.
pub fn encode_tokens(toks: &[crate::lexer::Token]) -> Vec<u8> {
    let mut w = W { b: Vec::new(), strings: Vec::new(), string_ix: Default::default() };
    fn rec(w: &mut W, toks: &[crate::lexer::Token]) {
        use crate::lexer::{StrPart, Tok};
        for t in toks {
            w.b.push(t.tok.kind_id());
            match &t.tok {
                Tok::Int(v) => w.i(*v),
                Tok::Float(f) => w.b.extend_from_slice(&f.to_le_bytes()),
                Tok::Ident(s) => w.s(s),
                Tok::Str(parts) => {
                    w.u(parts.len() as u64);
                    for p in parts {
                        match p {
                            StrPart::Lit(s) => {
                                w.u(0);
                                w.s(s)
                            }
                            StrPart::Expr(ts) => {
                                w.u(1);
                                w.u(ts.len() as u64);
                                rec(w, ts);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    rec(&mut w, toks);
    let body = std::mem::take(&mut w.b);
    let strings = std::mem::take(&mut w.strings);
    w.u(strings.len() as u64);
    for s in &strings {
        w.u(s.len() as u64);
        w.b.extend_from_slice(s.as_bytes());
    }
    w.b.extend_from_slice(&body);
    w.b
}
