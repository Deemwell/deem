//! Lexer: compact text → typed token stream (ТЗ §3.2 "Token Representation").
//! Whitespace and newlines are insignificant; every operator is a single token.

use crate::diag::{Diag, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    /// String literal; interpolated parts carry their own token streams.
    Str(Vec<StrPart>),
    Ident(String),
    True,
    False,
    Underscore,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    Question,
    Colon,
    QQ,
    Assign,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    Pipe,
    PipeColon,
    PipeQ,
    /// `..` — inclusive range
    DotDot,
    /// `..<` — end-exclusive range
    DotDotLt,
    Dot,
    Comma,
    Semi,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    At,
    Caret,
    Backslash,
    Hash,
    Arrow,
    /// `$` / `$name` — typed hole
    Dollar,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StrPart {
    Lit(String),
    Expr(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// preceded by whitespace/comment: `f (x)` is two expressions, `f(x)` is a call
    pub ws: bool,
}

impl Tok {
    /// Canonical spelling (used by the formatter, diagnostics and the token dump).
    pub fn text(&self) -> String {
        use Tok::*;
        match self {
            Int(v) => v.to_string(),
            Float(v) => format!("{:?}", v),
            Str(_) => "<string>".into(),
            Ident(s) => s.clone(),
            True => "true".into(),
            False => "false".into(),
            Underscore => "_".into(),
            Eof => "<end of input>".into(),
            t => t.punct().to_string(),
        }
    }
    pub fn punct(&self) -> &'static str {
        use Tok::*;
        match self {
            Plus => "+",
            Minus => "-",
            Star => "*",
            Slash => "/",
            Percent => "%",
            StarStar => "**",
            EqEq => "==",
            NotEq => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            AndAnd => "&&",
            OrOr => "||",
            Bang => "!",
            Question => "?",
            Colon => ":",
            QQ => "??",
            Assign => "=",
            PlusEq => "+=",
            MinusEq => "-=",
            StarEq => "*=",
            SlashEq => "/=",
            PercentEq => "%=",
            Pipe => "|",
            PipeColon => "|:",
            PipeQ => "|?",
            DotDot => "..",
            DotDotLt => "..<",
            Dot => ".",
            Comma => ",",
            Semi => ";",
            LParen => "(",
            RParen => ")",
            LBracket => "[",
            RBracket => "]",
            LBrace => "{",
            RBrace => "}",
            At => "@",
            Caret => "^",
            Backslash => "\\",
            Hash => "#",
            Arrow => "->",
            Dollar => "$",
            _ => "?",
        }
    }
    /// Stable numeric kind id, used by the binary token serialization.
    pub fn kind_id(&self) -> u8 {
        use Tok::*;
        match self {
            Int(_) => 1, Float(_) => 2, Str(_) => 3, Ident(_) => 4, True => 5, False => 6, Underscore => 7,
            Plus => 10, Minus => 11, Star => 12, Slash => 13, Percent => 14, StarStar => 15,
            EqEq => 16, NotEq => 17, Lt => 18, Le => 19, Gt => 20, Ge => 21, AndAnd => 22, OrOr => 23, Bang => 24,
            Question => 25, Colon => 26, QQ => 27, Assign => 28, PlusEq => 29, MinusEq => 30, StarEq => 31,
            SlashEq => 32, PercentEq => 33, Pipe => 34, PipeColon => 35, PipeQ => 36, DotDot => 37, Dot => 38,
            Comma => 39, Semi => 40, LParen => 41, RParen => 42, LBracket => 43, RBracket => 44, LBrace => 45,
            RBrace => 46, At => 47, Caret => 48, Backslash => 49, Hash => 50, Arrow => 51, Dollar => 52, DotDotLt => 53, Eof => 0,
        }
    }
}

pub fn lex(src: &str, file: u16) -> Result<Vec<Token>, Diag> {
    let mut out = Vec::new();
    // A UTF-8 byte-order mark (written by Notepad / PowerShell on Windows) is not part of the program.
    let start = if src.starts_with('\u{FEFF}') { '\u{FEFF}'.len_utf8() } else { 0 };
    lex_range(src, start, src.len(), file, &mut out)?;
    out.push(Token { tok: Tok::Eof, span: Span::new(src.len(), src.len(), file), ws: true });
    Ok(out)
}

/// Was the token starting at `pos` preceded by whitespace (or is it the first token)?
fn ws_flag(b: &[u8], pos: usize, start: usize) -> bool {
    pos <= start || matches!(b[pos - 1], b' ' | b'\t' | b'\n' | b'\r')
}

fn lex_range(src: &str, start: usize, end: usize, file: u16, out: &mut Vec<Token>) -> Result<(), Diag> {
    let b = src.as_bytes();
    let mut i = start;
    while i < end {
        let c = b[i];
        // whitespace
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' {
            i += 1;
            continue;
        }
        // comment
        // `a//b` glued to both operands is integer division (as models write it), not a comment
        let glued_div = c == b'/'
            && i + 2 < end
            && b[i + 1] == b'/'
            && i > start
            && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b')' | b']'))
            && (b[i + 2].is_ascii_alphanumeric() || matches!(b[i + 2], b'_' | b'('));
        if glued_div {
            out.push(Token { tok: Tok::Slash, span: Span::new(i, i + 2, file), ws: false });
            i += 2;
            continue;
        }
        if c == b'/' && i + 1 < end && b[i + 1] == b'/' {
            while i < end && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let s = i;
        // numbers
        if c.is_ascii_digit() {
            while i < end && b[i].is_ascii_digit() {
                i += 1;
            }
            let mut is_float = false;
            if i + 1 < end && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                is_float = true;
                i += 1;
                while i < end && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < end && (b[i] == b'e' || b[i] == b'E') {
                let mut j = i + 1;
                if j < end && (b[j] == b'+' || b[j] == b'-') {
                    j += 1;
                }
                if j < end && b[j].is_ascii_digit() {
                    is_float = true;
                    i = j;
                    while i < end && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text = &src[s..i];
            let span = Span::new(s, i, file);
            let tok = if is_float {
                Tok::Float(text.parse().map_err(|_| Diag::new("E0102", format!("invalid float literal `{}`", text), span))?)
            } else {
                match text.parse() {
                    Ok(v) => Tok::Int(v),
                    Err(_) => {
                        // a literal beyond 64 bits is the big integer `int("digits")`
                        let ws = ws_flag(b, s, start);
                        out.push(Token { tok: Tok::Ident("int".into()), span, ws });
                        out.push(Token { tok: Tok::LParen, span, ws: false });
                        out.push(Token { tok: Tok::Str(vec![StrPart::Lit(text.replace('_', ""))]), span, ws: false });
                        out.push(Token { tok: Tok::RParen, span, ws: false });
                        continue;
                    }
                }
            };
            out.push(Token { tok, span, ws: ws_flag(b, s, start) });
            continue;
        }
        // identifiers
        if c.is_ascii_alphabetic() || (c == b'_' && i + 1 < end && (b[i + 1].is_ascii_alphanumeric() || b[i + 1] == b'_')) {
            while i < end && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let text = &src[s..i];
            let tok = match text {
                "true" => Tok::True,
                "false" => Tok::False,
                _ => Tok::Ident(text.to_string()),
            };
            out.push(Token { tok, span: Span::new(s, i, file), ws: ws_flag(b, s, start) });
            continue;
        }
        if c == b'"' {
            i = lex_string(src, i, end, file, out)?;
            continue;
        }
        if c == b'\'' {
            // raw string: no interpolation, only \' and \\ are escapes (handy for JSON, regex, quotes)
            let mut j = i + 1;
            let mut lit = String::new();
            loop {
                if j >= end {
                    return Err(Diag::new("E0104", "unterminated string literal", Span::new(i, end, file)).hint("add a closing `'`"));
                }
                match b[j] {
                    b'\'' => {
                        j += 1;
                        break;
                    }
                    b'\\' if j + 1 < end && (b[j + 1] == b'\'' || b[j + 1] == b'\\') => {
                        lit.push(b[j + 1] as char);
                        j += 2;
                    }
                    _ => {
                        let ch = src[j..].chars().next().unwrap();
                        lit.push(ch);
                        j += ch.len_utf8();
                    }
                }
            }
            out.push(Token { tok: Tok::Str(vec![StrPart::Lit(lit)]), span: Span::new(i, j, file), ws: ws_flag(b, i, start) });
            i = j;
            continue;
        }
        let next = if i + 1 < end { b[i + 1] } else { 0 };
        let third = if i + 2 < end { b[i + 2] } else { 0 };
        let (tok, len) = match (c, next) {
            (b'.', b'.') if third == b'<' => (Tok::DotDotLt, 3),
            (b'*', b'*') => (Tok::StarStar, 2),
            (b'=', b'=') => (Tok::EqEq, 2),
            (b'!', b'=') => (Tok::NotEq, 2),
            (b'<', b'=') => (Tok::Le, 2),
            (b'>', b'=') => (Tok::Ge, 2),
            (b'&', b'&') => (Tok::AndAnd, 2),
            // a single `&` has no other meaning: it is `&&`
            (b'&', _) => (Tok::AndAnd, 1),
            (b'|', b'|') => (Tok::OrOr, 2),
            (b'|', b':') => (Tok::PipeColon, 2),
            (b'|', b'?') => (Tok::PipeQ, 2),
            (b'?', b'?') => (Tok::QQ, 2),
            (b'+', b'=') => (Tok::PlusEq, 2),
            (b'-', b'=') => (Tok::MinusEq, 2),
            (b'*', b'=') => (Tok::StarEq, 2),
            (b'/', b'=') => (Tok::SlashEq, 2),
            (b'%', b'=') => (Tok::PercentEq, 2),
            (b'.', b'.') => (Tok::DotDot, 2),
            (b'-', b'>') => (Tok::Arrow, 2),
            (b'+', _) => (Tok::Plus, 1),
            (b'-', _) => (Tok::Minus, 1),
            (b'*', _) => (Tok::Star, 1),
            (b'/', _) => (Tok::Slash, 1),
            (b'%', _) => (Tok::Percent, 1),
            (b'<', _) => (Tok::Lt, 1),
            (b'>', _) => (Tok::Gt, 1),
            (b'!', _) => (Tok::Bang, 1),
            (b'?', _) => (Tok::Question, 1),
            (b':', _) => (Tok::Colon, 1),
            (b'=', _) => (Tok::Assign, 1),
            (b'|', _) => (Tok::Pipe, 1),
            (b'.', _) => (Tok::Dot, 1),
            (b',', _) => (Tok::Comma, 1),
            (b';', _) => (Tok::Semi, 1),
            (b'(', _) => (Tok::LParen, 1),
            (b')', _) => (Tok::RParen, 1),
            (b'[', _) => (Tok::LBracket, 1),
            (b']', _) => (Tok::RBracket, 1),
            (b'{', _) => (Tok::LBrace, 1),
            (b'}', _) => (Tok::RBrace, 1),
            (b'@', _) => (Tok::At, 1),
            (b'^', _) => (Tok::Caret, 1),
            (b'\\', _) => (Tok::Backslash, 1),
            (b'#', _) => (Tok::Hash, 1),
            (b'$', _) => (Tok::Dollar, 1),
            (b'_', _) => (Tok::Underscore, 1),
            _ => {
                let ch = src[i..].chars().next().unwrap();
                let sp = Span::new(i, i + ch.len_utf8(), file);
                let mut d = Diag::new("E0101", format!("unexpected character `{}`", ch), sp);
                let ascii = match ch {
                    '←' | '≔' => Some("="),
                    '→' | '⇒' => Some("->"),
                    '×' | '·' => Some("*"),
                    '÷' => Some("/"),
                    '≠' => Some("!="),
                    '≤' => Some("<="),
                    '≥' => Some(">="),
                    '⟨' => Some("("),
                    '⟩' => Some(")"),
                    '“' | '”' | '„' => Some("\""),
                    '‘' | '’' => Some("'"),
                    '−' | '–' => Some("-"),
                    '∧' => Some("&&"),
                    '∨' => Some("||"),
                    '¬' => Some("!"),
                    '\u{a0}' => Some(" "),
                    _ => None,
                };
                if let Some(a) = ascii {
                    d = d.fix(sp, a, format!("replace `{}` with `{}`", ch, a));
                }
                d = match ch {
                    '←' => d.hint("Deem is ASCII-only: use `=` for assignment"),
                    '→' | '⇒' => d.hint("use `|` to pass a value into a function, or `\\x.e` for a lambda"),
                    'ƒ' | 'λ' => d.hint("functions are defined as `name(args)=body`, lambdas as `\\x.body`"),
                    '×' => d.hint("use `*` for multiplication"),
                    '⟨' | '⟩' => d.hint("use `(` and `)` for arguments"),
                    '\'' => d.hint("strings use double quotes: \"text\""),
                    '&' | '~' | '`' => d.hint("this character has no meaning in Deem v0.1"),
                    _ => d,
                };
                return Err(d);
            }
        };
        out.push(Token { tok, span: Span::new(i, i + len, file), ws: ws_flag(b, i, start) });
        i += len;
    }
    Ok(())
}

/// Lex a string literal starting at `i` (the opening quote). Returns the index after the closing quote.
fn lex_string(src: &str, i: usize, end: usize, file: u16, out: &mut Vec<Token>) -> Result<usize, Diag> {
    let b = src.as_bytes();
    let start = i;
    let mut j = i + 1;
    let mut parts = Vec::new();
    let mut cur = String::new();
    loop {
        if j >= end {
            return Err(Diag::new("E0104", "unterminated string literal", Span::new(start, end, file)).hint("add a closing `\"`").fix(Span::new(end, end, file), "\"", "close the string"));
        }
        let c = b[j];
        match c {
            b'"' => {
                j += 1;
                break;
            }
            b'\\' => {
                if j + 1 >= end {
                    return Err(Diag::new("E0104", "unterminated string literal", Span::new(start, end, file)));
                }
                let e = b[j + 1];
                match e {
                    b'n' => cur.push('\n'),
                    b't' => cur.push('\t'),
                    b'r' => cur.push('\r'),
                    b'0' => cur.push('\0'),
                    b'\\' => cur.push('\\'),
                    b'"' => cur.push('"'),
                    b'{' => cur.push('{'),
                    b'}' => cur.push('}'),
                    _ => {
                        return Err(Diag::new("E0105", format!("unknown escape `\\{}`", e as char), Span::new(j, j + 2, file))
                            .hint("valid escapes: \\n \\t \\r \\0 \\\\ \\\" \\{ \\}")
                            .repair(format!("for a literal backslash write `\\\\{}`", e as char)))
                    }
                }
                j += 2;
            }
            b'{' if j + 1 < end && (b[j + 1].is_ascii_alphanumeric() || matches!(b[j + 1], b'_' | b'(' | b'[' | b'-' | b'!')) => {
                // interpolation: find the matching brace, respecting nested strings and braces
                let es = j + 1;
                let mut depth = 1;
                let mut k = es;
                while k < end && depth > 0 {
                    match b[k] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        b'"' => {
                            k += 1;
                            while k < end && b[k] != b'"' {
                                if b[k] == b'\\' {
                                    k += 1;
                                }
                                k += 1;
                            }
                        }
                        _ => {}
                    }
                    if depth > 0 {
                        k += 1;
                    }
                }
                if depth > 0 {
                    return Err(Diag::new("E0106", "unterminated `{` in string interpolation", Span::new(j, end, file))
                        .hint("close it with `}` or escape a literal brace as `\\{`"));
                }
                if !cur.is_empty() {
                    parts.push(StrPart::Lit(std::mem::take(&mut cur)));
                }
                let mut toks = Vec::new();
                lex_range(src, es, k, file, &mut toks)?;
                if toks.is_empty() {
                    return Err(Diag::new("E0107", "empty interpolation `{}`", Span::new(j, k + 1, file)).hint("write `\\{\\}` for literal braces"));
                }
                toks.push(Token { tok: Tok::Eof, span: Span::new(k, k, file), ws: true });
                parts.push(StrPart::Expr(toks));
                j = k + 1;
            }
            _ => {
                let ch = src[j..].chars().next().unwrap();
                cur.push(ch);
                j += ch.len_utf8();
            }
        }
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(StrPart::Lit(cur));
    }
    out.push(Token { tok: Tok::Str(parts), span: Span::new(start, j, file), ws: ws_flag(b, start, 0) });
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kinds(s: &str) -> Vec<Tok> {
        lex(s, 0).unwrap().into_iter().map(|t| t.tok).collect()
    }
    #[test]
    fn basic() {
        assert_eq!(
            kinds("f(a,b)=a+b"),
            vec![Tok::Ident("f".into()), Tok::LParen, Tok::Ident("a".into()), Tok::Comma, Tok::Ident("b".into()), Tok::RParen, Tok::Assign, Tok::Ident("a".into()), Tok::Plus, Tok::Ident("b".into()), Tok::Eof]
        );
    }
    #[test]
    fn ranges_and_floats() {
        assert_eq!(kinds("0..n"), vec![Tok::Int(0), Tok::DotDot, Tok::Ident("n".into()), Tok::Eof]);
        assert_eq!(kinds("1.5e3"), vec![Tok::Float(1500.0), Tok::Eof]);
        assert_eq!(kinds("x.y"), vec![Tok::Ident("x".into()), Tok::Dot, Tok::Ident("y".into()), Tok::Eof]);
    }
    #[test]
    fn pipes() {
        assert_eq!(kinds("xs|:_*2|?_>1||a"), vec![Tok::Ident("xs".into()), Tok::PipeColon, Tok::Underscore, Tok::Star, Tok::Int(2), Tok::PipeQ, Tok::Underscore, Tok::Gt, Tok::Int(1), Tok::OrOr, Tok::Ident("a".into()), Tok::Eof]);
    }
    #[test]
    fn interpolation() {
        let t = kinds("\"a{x+1}b\"");
        match &t[0] {
            Tok::Str(parts) => assert_eq!(parts.len(), 3),
            _ => panic!(),
        }
    }
    #[test]
    fn unicode_hint() {
        let e = lex("x←1", 0).unwrap_err();
        assert_eq!(e.code, "E0101");
        assert!(e.hint.unwrap().contains("="));
    }
    #[test]
    fn byte_order_mark_is_skipped() {
        assert_eq!(kinds("\u{FEFF}x"), vec![Tok::Ident("x".into()), Tok::Eof]);
    }
}
