//! std/json: a small, strict JSON parser and serializer (RFC 8259).
//! Objects become insertion-ordered maps, arrays become (unboxed when possible) arrays.

use crate::interp::{RtErr, R};
use crate::value::*;
use crate::value::IndexMap;
use std::sync::Arc;

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

fn jerr(p: &P, msg: &str) -> RtErr {
    RtErr::new("R0401", format!("invalid JSON at offset {}: {}", p.i, msg))
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn value(&mut self, depth: usize) -> R<Value> {
        if depth > 512 {
            return Err(jerr(self, "nesting too deep"));
        }
        self.ws();
        let Some(&c) = self.s.get(self.i) else { return Err(jerr(self, "unexpected end")) };
        match c {
            b'{' => {
                self.i += 1;
                let mut m = IndexMap::default();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Value::Map(Arc::new(m)));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return Err(jerr(self, "expected string key"));
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return Err(jerr(self, "expected ':'"));
                    }
                    self.i += 1;
                    let v = self.value(depth + 1)?;
                    m.insert(Key::Str(crate::text::Text::from(k)), v);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Value::Map(Arc::new(m)));
                        }
                        _ => return Err(jerr(self, "expected ',' or '}'")),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Value::Arr(Arc::new(v)));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::from_vec(v));
                        }
                        _ => return Err(jerr(self, "expected ',' or ']'")),
                    }
                }
            }
            b'"' => Ok(Value::str(self.string()?)),
            b't' => self.lit("true", Value::Bool(true)),
            b'f' => self.lit("false", Value::Bool(false)),
            b'n' => self.lit("null", Value::Unit),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(jerr(self, "unexpected character")),
        }
    }
    fn lit(&mut self, w: &str, v: Value) -> R<Value> {
        if self.s[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(jerr(self, "invalid literal"))
        }
    }
    fn number(&mut self) -> R<Value> {
        let st = self.i;
        if self.s[self.i] == b'-' {
            self.i += 1;
        }
        let mut float = false;
        while self.i < self.s.len() {
            match self.s[self.i] {
                b'0'..=b'9' => {}
                b'.' | b'e' | b'E' | b'+' | b'-' => float = true,
                _ => break,
            }
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[st..self.i]).unwrap();
        if !float {
            if let Ok(i) = t.parse::<i64>() {
                return Ok(Value::Int(i));
            }
        }
        t.parse::<f64>().map(Value::Float).map_err(|_| jerr(self, "invalid number"))
    }
    fn string(&mut self) -> R<String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.s.get(self.i) else { return Err(jerr(self, "unterminated string")) };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    let e = *self.s.get(self.i + 1).ok_or_else(|| jerr(self, "bad escape"))?;
                    self.i += 2;
                    match e {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'/' => out.push('/'),
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4).ok_or_else(|| jerr(self, "bad \\u"))?).map_err(|_| jerr(self, "bad \\u"))?;
                            let mut cp = u32::from_str_radix(hex, 16).map_err(|_| jerr(self, "bad \\u"))?;
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&cp) && self.s.get(self.i) == Some(&b'\\') && self.s.get(self.i + 1) == Some(&b'u') {
                                let hex2 = std::str::from_utf8(&self.s[self.i + 2..self.i + 6]).map_err(|_| jerr(self, "bad \\u"))?;
                                let lo = u32::from_str_radix(hex2, 16).map_err(|_| jerr(self, "bad \\u"))?;
                                self.i += 6;
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        _ => return Err(jerr(self, "bad escape")),
                    }
                }
                _ => {
                    // copy a run of plain bytes
                    let st = self.i;
                    while self.i < self.s.len() && self.s[self.i] != b'"' && self.s[self.i] != b'\\' {
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.s[st..self.i]).map_err(|_| jerr(self, "invalid utf-8"))?);
                }
            }
        }
    }
}

pub fn parse(s: &str) -> R<Value> {
    let mut p = P { s: s.as_bytes(), i: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err(jerr(&p, "trailing characters"));
    }
    Ok(v)
}

pub fn write(s: &mut String, v: &Value, structs: &[(String, Vec<String>)]) {
    match v {
        Value::Unit => s.push_str("null"),
        Value::Int(i) => s.push_str(&i.to_string()),
        Value::Big(b) => s.push_str(&b.to_string()),
        Value::Float(f) => {
            if f.is_finite() {
                s.push_str(&fmt_float(*f))
            } else {
                s.push_str("null")
            }
        }
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::Str(x) => s.push_str(&deem_compiler::diag::json_str(x)),
        Value::Map(m) => {
            s.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                match k {
                    Key::Str(k) => s.push_str(&deem_compiler::diag::json_str(k)),
                    Key::Int(k) => s.push_str(&format!("\"{}\"", k)),
                    Key::Big(k) => s.push_str(&format!("\"{}\"", k)),
                    Key::Bool(k) => s.push_str(&format!("\"{}\"", k)),
                }
                s.push(':');
                write(s, x, structs);
            }
            s.push('}');
        }
        Value::Struct(st) => {
            s.push('{');
            let names = structs.get(st.id as usize).map(|x| x.1.clone()).unwrap_or_default();
            for (i, x) in st.fields.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str(&deem_compiler::diag::json_str(names.get(i).map(|n| n.as_str()).unwrap_or("?")));
                s.push(':');
                write(s, x, structs);
            }
            s.push('}');
        }
        Value::Range(r) => {
            s.push('[');
            s.push_str(&(r.0..r.1).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
            s.push(']');
        }
        Value::Closure(_) => s.push_str("null"),
        arr => {
            s.push('[');
            for i in 0..arr.arr_len().unwrap_or(0) {
                if i > 0 {
                    s.push(',');
                }
                write(s, &arr.arr_get(i), structs);
            }
            s.push(']');
        }
    }
}
