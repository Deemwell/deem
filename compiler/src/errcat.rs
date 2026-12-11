//! Error catalog + AI diagnostic format.
//!
//! Every diagnostic has a stable code and a message template (spec/errors.json,
//! generated from the sources by tools/gen_errcat.py). In AI mode a diagnostic
//! is printed as one line with no prose:
//!
//! ```text
//! E0302 3:7-12 + [int] float
//! ^code ^span  ^slots (template variables)  ^machine-applicable fix
//! ```
//! A model that has the catalog (once, cacheable) reconstructs the full meaning.

#[path = "errcat_data.rs"]
mod data;

use crate::diag::{json_str, Diag, SourceMap};

pub fn templates(code: &str) -> impl Iterator<Item = &'static str> + '_ {
    data::TEMPLATES.iter().filter(move |(c, _)| *c == code).map(|(_, t)| *t)
}

/// Match `msg` against a template with `{}` slots; return the slot values.
pub fn match_template(tmpl: &str, msg: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = tmpl.split("{}").collect();
    if parts.len() == 1 {
        return if tmpl == msg { Some(vec![]) } else { None };
    }
    let mut rest = msg.strip_prefix(parts[0])?;
    let mut slots = Vec::new();
    for (k, lit) in parts.iter().enumerate().skip(1) {
        let last = k == parts.len() - 1;
        if last {
            let v = if lit.is_empty() { rest } else { rest.strip_suffix(lit)? };
            slots.push(v.to_string());
            rest = "";
        } else {
            if lit.is_empty() {
                return None;
            }
            let at = rest.find(lit)?;
            slots.push(rest[..at].to_string());
            rest = &rest[at + lit.len()..];
        }
    }
    if rest.is_empty() {
        Some(slots)
    } else {
        None
    }
}

/// Slots of a message for its code (None if no template matches).
/// One-line concrete repair for a runtime error (rendered as `= try: ...`, JSON field `repair`).
pub fn runtime_repair(code: &str, msg: &str) -> Option<String> {
    Some(match code {
        "R0201" if msg.contains("as int") => "to read numbers out of text with separators write `a,b=ints(s)` or `xs=ints(s)` (ints skips everything that is not a number); for words use `words(s)`".to_string(),
        "R0201" => "check the text first, or take numbers with `ints(s)`".to_string(),
        "R0102" => "read with a default: `m[k]??0` (or `??[]`, `??\"\"`), or test first: `k in m?m[k]:0`".to_string(),
        "R0101" => "indices are 0..<len(xs); use `xs[-1]` for the last item, `@i,x:xs` to walk, and test `i<len(xs)` before xs[i]".to_string(),
        "R0202" => "guard it: `len(xs)>0?max(xs):0`".to_string(),
        _ => return None,
    })
}

pub fn slots(code: &str, msg: &str) -> Option<Vec<String>> {
    templates(code).find_map(|t| match_template(t, msg))
}

fn atom(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| !c.is_whitespace() && c != '"' && c != '=' && c != '@') {
        s.to_string()
    } else {
        json_str(s)
    }
}

/// `code msg-slots…` part shared by compile and runtime errors.
pub fn ai_body(code: &str, msg: &str) -> String {
    match slots(code, msg) {
        Some(v) => {
            let mut s = code.to_string();
            for x in v {
                s.push(' ');
                s += &atom(&x);
            }
            s
        }
        None => format!("{} {}", code, json_str(msg)),
    }
}

fn span_text(sm: &SourceMap, file: u16, lo: u32, hi: u32) -> String {
    let (l1, c1) = sm.line_col(file, lo);
    let (l2, c2) = sm.line_col(file, hi);
    if hi <= lo + 1 && l1 == l2 {
        format!("{}:{}", l1, c1)
    } else if l1 == l2 {
        format!("{}:{}-{}", l1, c1, c2)
    } else {
        format!("{}:{}-{}:{}", l1, c1, l2, c2)
    }
}

/// One-line AI rendering of a compile diagnostic.
pub fn ai_line(sm: &SourceMap, d: &Diag) -> String {
    let body = ai_body(d.code, &d.msg);
    let (code, slots) = body.split_once(' ').unwrap_or((&body, ""));
    let mut s = format!("{} {}", code, span_text(sm, d.span.file, d.span.lo, d.span.hi));
    if !slots.is_empty() {
        s.push(' ');
        s += slots;
    }
    if !d.expected.is_empty() {
        s += &format!(" exp={}", d.expected.join(","));
    }
    if let Some(f) = &d.fix {
        if let Some((lo, hi, rep)) = sm.fix_edit(f) {
            s += &format!(" => {}@{}", json_str(&rep), span_text(sm, f.span.file, lo as u32, hi as u32));
        }
    }
    if sm.files.len() > 1 && d.span.file != 0 {
        s += &format!(" in={}", atom(sm.path(d.span.file)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_match() {
        assert_eq!(match_template("operator `{}` cannot combine {} and {}", "operator `+` cannot combine int and float"), Some(vec!["+".into(), "int".into(), "float".into()]));
        assert_eq!(match_template("unterminated string literal", "unterminated string literal"), Some(vec![]));
        assert_eq!(match_template("unknown {} `{}`", "unknown function `foo`"), Some(vec!["function".into(), "foo".into()]));
        assert!(match_template("a {} b", "x").is_none());
    }
}
