//! Diagnostics: spans, source map, structured (human + JSON) error reports.
//! Errors are designed to be consumed by an LLM repair loop: every error has a
//! stable code, an exact location, the list of expected tokens (for syntax
//! errors) and, where possible, a concrete fix hint.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
    pub file: u16,
}

impl Span {
    pub fn new(lo: usize, hi: usize, file: u16) -> Span {
        Span { lo: lo as u32, hi: hi as u32, file }
    }
    pub fn to(self, other: Span) -> Span {
        Span { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi), file: self.file }
    }
}

/// A machine-applicable fix. `Replace` text may contain `$0` = the original text of the span.
#[derive(Clone, Debug)]
pub enum FixKind {
    Replace(String),
    /// delete the whitespace that follows the span (e.g. `f (x)` -> `f(x)`)
    JoinNext,
}

#[derive(Clone, Debug)]
pub struct Fix {
    pub span: Span,
    pub kind: FixKind,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub code: &'static str,
    pub msg: String,
    pub span: Span,
    pub hint: Option<String>,
    pub expected: Vec<String>,
    pub fix: Option<Fix>,
    /// one-line concrete repair in Deem syntax (shown last as `= try: ...`; JSON field `repair`)
    pub repair: Option<String>,
}

impl Diag {
    pub fn new(code: &'static str, msg: impl Into<String>, span: Span) -> Diag {
        Diag { code, msg: msg.into(), span, hint: None, expected: vec![], fix: None, repair: None }
    }
    pub fn repair(mut self, r: impl Into<String>) -> Diag {
        self.repair = Some(r.into());
        self
    }
    pub fn fix(mut self, span: Span, replacement: impl Into<String>, label: impl Into<String>) -> Diag {
        self.fix = Some(Fix { span, kind: FixKind::Replace(replacement.into()), label: label.into() });
        self
    }
    pub fn fix_join_next(mut self, span: Span, label: impl Into<String>) -> Diag {
        self.fix = Some(Fix { span, kind: FixKind::JoinNext, label: label.into() });
        self
    }
    pub fn hint(mut self, h: impl Into<String>) -> Diag {
        self.hint = Some(h.into());
        self
    }
    pub fn expected(mut self, e: Vec<String>) -> Diag {
        self.expected = e;
        self
    }
}

#[derive(Debug)]
pub struct SourceFile {
    pub path: String,
    pub text: String,
    line_starts: Vec<usize>,
}

#[derive(Default, Debug)]
pub struct SourceMap {
    pub files: Vec<SourceFile>,
}

impl SourceMap {
    pub fn add(&mut self, path: &str, text: String) -> u16 {
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        self.files.push(SourceFile { path: path.to_string(), text, line_starts });
        (self.files.len() - 1) as u16
    }

    /// 1-based (line, column) of a byte offset.
    pub fn line_col(&self, file: u16, off: u32) -> (usize, usize) {
        let Some(f) = self.files.get(file as usize) else { return (0, 0) };
        let off = off as usize;
        let line = match f.line_starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let col = f.text[f.line_starts[line]..off.min(f.text.len())].chars().count() + 1;
        (line + 1, col)
    }

    pub fn path(&self, file: u16) -> &str {
        self.files.get(file as usize).map(|f| f.path.as_str()).unwrap_or("<unknown>")
    }

    /// Resolve a fix to (byte range, replacement) in its file.
    pub fn fix_edit(&self, f: &Fix) -> Option<(usize, usize, String)> {
        let file = self.files.get(f.span.file as usize)?;
        let (lo, hi) = (f.span.lo as usize, (f.span.hi as usize).min(file.text.len()));
        match &f.kind {
            FixKind::Replace(t) => Some((lo, hi, t.replace("$0", file.text.get(lo..hi)?))),
            FixKind::JoinNext => {
                let rest = &file.text[hi..];
                let n = rest.len() - rest.trim_start().len();
                Some((hi, hi + n, String::new()))
            }
        }
    }

    /// Apply the diagnostic's fix; returns (file index, new file text).
    pub fn apply_fix(&self, d: &Diag) -> Option<(u16, String)> {
        let f = d.fix.as_ref()?;
        let (lo, hi, rep) = self.fix_edit(f)?;
        let text = &self.files[f.span.file as usize].text;
        Some((f.span.file, format!("{}{}{}", &text[..lo], rep, &text[hi..])))
    }

    pub fn render(&self, d: &Diag) -> String {
        let (line, col) = self.line_col(d.span.file, d.span.lo);
        let mut s = format!("error[{}]: {}\n  --> {}:{}:{}\n", d.code, d.msg, self.path(d.span.file), line, col);
        if let Some(f) = self.files.get(d.span.file as usize) {
            if line >= 1 && line <= f.line_starts.len() {
                let start = f.line_starts[line - 1];
                let end = f.text[start..].find('\n').map(|e| start + e).unwrap_or(f.text.len());
                let src_line = &f.text[start..end];
                // Long one-line programs: show a window around the error.
                let chars: Vec<char> = src_line.chars().collect();
                let c0 = col.saturating_sub(1);
                let from = c0.saturating_sub(40);
                let to = (c0 + 40).min(chars.len());
                let window: String = chars[from..to].iter().collect();
                let width = {
                    let (l2, c2) = self.line_col(d.span.file, d.span.hi.max(d.span.lo + 1));
                    if l2 == line { (c2 - col).max(1) } else { 1 }
                };
                s += &format!("   | {}{}\n", if from > 0 { "…" } else { "" }, window);
                s += &format!("   | {}{}{}\n", if from > 0 { " " } else { "" }, " ".repeat(c0 - from), "^".repeat(width.min(to.saturating_sub(c0).max(1))));
            }
        }
        if !d.expected.is_empty() {
            s += &format!("   = expected one of: {}\n", d.expected.join(" "));
        }
        if let Some(h) = &d.hint {
            s += &format!("   = hint: {}\n", h);
        }
        if let Some(f) = &d.fix {
            s += &format!("   = fix (apply with `deem fix`): {}\n", f.label);
        }
        if let Some(r) = &d.repair {
            s += &format!("   = try: {}\n", r);
        }
        s
    }

    pub fn to_json(&self, d: &Diag) -> String {
        let (line, col) = self.line_col(d.span.file, d.span.lo);
        let mut s = format!(
            "{{\"code\":\"{}\",\"msg\":{},\"file\":{},\"line\":{},\"col\":{},\"offset\":{}",
            d.code,
            json_str(&d.msg),
            json_str(self.path(d.span.file)),
            line,
            col,
            d.span.lo
        );
        if !d.expected.is_empty() {
            s += ",\"expected\":[";
            s += &d.expected.iter().map(|e| json_str(e)).collect::<Vec<_>>().join(",");
            s += "]";
        }
        if let Some(h) = &d.hint {
            s += &format!(",\"hint\":{}", json_str(h));
        }
        if let Some(f) = &d.fix {
            if let Some((lo, hi, rep)) = self.fix_edit(f) {
                let (l1, c1) = self.line_col(f.span.file, lo as u32);
                let (l2, c2) = self.line_col(f.span.file, hi as u32);
                s += &format!(",\"fix\":{{\"label\":{},\"line\":{},\"col\":{},\"end_line\":{},\"end_col\":{},\"replacement\":{}}}", json_str(&f.label), l1, c1, l2, c2, json_str(&rep));
            }
        }
        if let Some(r) = &d.repair {
            s += &format!(",\"repair\":{}", json_str(r));
        }
        s + "}"
    }
}

pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            '\t' => o += "\\t",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
