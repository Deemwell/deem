//! Formatter: AST → canonical text. Two layouts of the *same* program:
//! * `compact` — one line, minimal tokens (what an LLM should emit);
//! * `pretty`  — multi-line, indented (what a human reviews).
//! Both re-parse to the same AST (tested by round-trip property tests).

use crate::ast::*;

const P_LAMBDA: u8 = 1;
const P_PIPE: u8 = 2;
const P_TERN: u8 = 3;
const P_FALLBACK: u8 = 4;
const P_OR: u8 = 5;
const P_AND: u8 = 6;
const P_CMP: u8 = 7;
const P_RANGE: u8 = 8;
const P_ADD: u8 = 9;
const P_MUL: u8 = 10;
const P_UNARY: u8 = 11;
const P_POW: u8 = 12;
const P_POSTFIX: u8 = 13;
const P_ATOM: u8 = 14;

pub struct Formatter {
    pretty: bool,
    indent: usize,
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Concatenate two token strings, inserting a space only where needed.
fn cat(a: &mut String, b: &str) {
    if let (Some(x), Some(y)) = (a.chars().last(), b.chars().next()) {
        let need = (word_char(x) && word_char(y)) || (x == '/' && y == '/') || (x == '-' && y == '>') || (x == '.' && y == '.') || (x == '.' && y.is_ascii_digit() && !a.ends_with(".."));
        if need {
            a.push(' ');
        }
    }
    a.push_str(b);
}

fn bin_prec(op: BinOp) -> u8 {
    match op {
        BinOp::Or => P_OR,
        BinOp::And => P_AND,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => P_CMP,
        BinOp::Add | BinOp::Sub => P_ADD,
        BinOp::Mul | BinOp::Div | BinOp::Mod => P_MUL,
        BinOp::Pow => P_POW,
    }
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            '\r' => o += "\\r",
            '\0' => o += "\\0",
            '{' => o += "\\{",
            '}' => o += "\\}",
            c => o.push(c),
        }
    }
    o
}

pub fn type_str(t: &TypeAst) -> String {
    match t {
        TypeAst::Name(n, _) => n.clone(),
        TypeAst::Array(e) => format!("[{}]", type_str(e)),
        TypeAst::Map(k, v) => format!("[{}:{}]", type_str(k), type_str(v)),
        TypeAst::Func(ps, r) => format!("({})->{}", ps.iter().map(type_str).collect::<Vec<_>>().join(","), type_str(r)),
    }
}

fn param_str(p: &Param) -> String {
    match &p.ty {
        Some(t) => format!("{}:{}", p.name, type_str(t)),
        None => p.name.clone(),
    }
}

/// Does the statement text need a `;` before it (because it would otherwise continue the previous expression)?
fn needs_semi(next: &str) -> bool {
    matches!(next.chars().next(), Some('-'))
}

impl Formatter {
    pub fn compact() -> Formatter {
        Formatter { pretty: false, indent: 0 }
    }
    pub fn pretty() -> Formatter {
        Formatter { pretty: true, indent: 0 }
    }

    pub fn program(&mut self, items: &[Item]) -> String {
        let mut out = String::new();
        let mut first = true;
        for it in items {
            let s = self.item(it);
            if !first {
                if needs_semi(&s) {
                    out.push(';');
                } else if self.pretty {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
                if self.pretty && needs_semi(&s) {
                    out.push('\n');
                }
            }
            out.push_str(&s);
            first = false;
        }
        if self.pretty {
            out.push('\n');
        }
        out
    }

    fn item(&mut self, it: &Item) -> String {
        match it {
            Item::Import(n, _) => {
                if n.chars().all(word_char) {
                    format!("#{}", n)
                } else {
                    format!("#\"{}\"", esc(n))
                }
            }
            Item::Struct(s) => format!("{}{{{}}}", s.name, s.fields.iter().map(|(f, t)| format!("{}:{}", f, type_str(t))).collect::<Vec<_>>().join(",")),
            Item::Func(f) => {
                let mut s = format!("{}({})", f.name, f.params.iter().map(param_str).collect::<Vec<_>>().join(","));
                if let Some(r) = &f.ret {
                    s += &format!(":{}", type_str(r));
                }
                s.push('=');
                let b = self.expr(&f.body, P_LAMBDA);
                cat(&mut s, &b);
                s
            }
            Item::Stmt(st) => self.stmt(st),
        }
    }

    fn stmt(&mut self, s: &Stmt) -> String {
        match s {
            Stmt::Expr(e) => self.expr(e, P_LAMBDA),
            Stmt::Assign { target, op, ty, value, .. } => {
                let mut t = self.expr(target, P_POSTFIX);
                if let Some(ty) = ty {
                    t += &format!(":{}", type_str(ty));
                }
                t += op.text();
                let v = self.expr(value, P_LAMBDA);
                cat(&mut t, &v);
                t
            }
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> String {
        if stmts.is_empty() {
            return "{}".into();
        }
        self.indent += 1;
        let parts: Vec<String> = stmts.iter().map(|s| self.stmt(s)).collect();
        self.indent -= 1;
        let mut out = String::from("{");
        let nl = |ind: usize| format!("\n{}", "  ".repeat(ind));
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                if needs_semi(p) || parts[i - 1] == "^" {
                    out.push(';');
                } else if !self.pretty {
                    out.push(' ');
                }
            }
            if self.pretty {
                out += &nl(self.indent + 1);
            }
            out += p;
        }
        if self.pretty {
            out += &nl(self.indent);
        }
        out.push('}');
        out
    }

    pub fn expr(&mut self, e: &Expr, min: u8) -> String {
        let (s, p) = self.expr_p(e);
        if p < min {
            format!("({})", s)
        } else {
            s
        }
    }

    fn expr_p(&mut self, e: &Expr) -> (String, u8) {
        use ExprKind::*;
        match &e.kind {
            Int(v) => (v.to_string(), if *v < 0 { P_UNARY } else { P_ATOM }),
            Float(v) => {
                let s = format!("{:?}", v);
                let s = if s.contains('e') && !s.contains('.') {
                    let (m, x) = s.split_once('e').unwrap();
                    format!("{}.0e{}", m, x)
                } else {
                    s
                };
                (s, P_ATOM)
            }
            Bool(b) => ((if *b { "true" } else { "false" }).into(), P_ATOM),
            Str(segs) => {
                // a plain literal containing `"` or `{` is cheaper as a raw '...' string
                if let [StrSeg::Lit(l)] = segs.as_slice() {
                    if (l.contains('"') || l.contains('{') || l.contains('\\')) && !l.contains('\'') && !l.contains('\n') && !l.contains('\t') && !l.contains('\r') {
                        return (format!("'{}'", l.replace('\\', "\\\\")), P_ATOM);
                    }
                }
                let mut s = String::from("\"");
                for seg in segs {
                    match seg {
                        StrSeg::Lit(l) => s += &esc(l),
                        StrSeg::Expr(x) => {
                            s.push('{');
                            s += &self.expr(x, P_LAMBDA);
                            s.push('}');
                        }
                    }
                }
                s.push('"');
                (s, P_ATOM)
            }
            Name(n) => (n.clone(), P_ATOM),
            Hole => ("_".into(), P_ATOM),
            TypedHole(n) => (format!("${}", n.clone().unwrap_or_default()), P_ATOM),
            Array(xs) => (format!("[{}]", xs.iter().map(|x| self.expr(x, P_LAMBDA)).collect::<Vec<_>>().join(",")), P_ATOM),
            Map(kv) => {
                if kv.is_empty() {
                    return ("[:]".into(), P_ATOM);
                }
                (format!("[{}]", kv.iter().map(|(k, v)| format!("{}:{}", self.expr(k, P_PIPE), self.expr(v, P_LAMBDA))).collect::<Vec<_>>().join(",")), P_ATOM)
            }
            Unary(op, x) => {
                let mut s = String::from(if *op == UnOp::Neg { "-" } else { "!" });
                let inner = self.expr(x, P_UNARY);
                if *op == UnOp::Neg && inner.starts_with('-') {
                    s.push(' ');
                }
                s += &inner;
                (s, P_UNARY)
            }
            Binary(op, a, b) => {
                let p = bin_prec(*op);
                let (lmin, rmin) = match op {
                    BinOp::Pow => (P_POSTFIX, P_UNARY),
                    _ if op.is_cmp() => (p + 1, p + 1),
                    _ => (p, p + 1),
                };
                let mut s = self.expr(a, lmin);
                s += op.text();
                let r = self.expr(b, rmin);
                cat(&mut s, &r);
                (s, p)
            }
            Range(a, b) => {
                let mut s = self.expr(a, P_ADD);
                // Range(a, x+1) is the parsed form of inclusive `a..x`
                let (op, end) = match &b.kind {
                    Binary(BinOp::Add, x, one) if matches!(one.kind, Int(1)) => ("..", &**x),
                    _ => ("..<", &**b),
                };
                s += op;
                let r = self.expr(end, P_ADD);
                cat(&mut s, &r);
                (s, P_RANGE)
            }
            Cond(c, a, b) => {
                let mut s = self.expr(c, P_FALLBACK);
                s.push('?');
                let at = self.expr(a, P_TERN);
                cat(&mut s, &at);
                if let Some(b) = b {
                    s.push(':');
                    let bt = self.expr(b, P_TERN);
                    cat(&mut s, &bt);
                }
                (s, P_TERN)
            }
            Fallback(a, b) => {
                let mut s = self.expr(a, P_FALLBACK);
                s += "??";
                let r = self.expr(b, P_OR);
                cat(&mut s, &r);
                (s, P_FALLBACK)
            }
            Call { callee, args, piped } => {
                if *piped && !args.is_empty() {
                    let mut s = self.expr(&args[0], P_PIPE);
                    s.push('|');
                    let c = match &callee.kind {
                        Lambda(..) => self.expr(callee, P_LAMBDA),
                        _ => self.expr(callee, P_POSTFIX),
                    };
                    s += &c;
                    if args.len() > 1 {
                        s += &format!("({})", args[1..].iter().map(|x| self.expr(x, P_LAMBDA)).collect::<Vec<_>>().join(","));
                    } else if !matches!(callee.kind, Name(_) | Lambda(..)) {
                        // non-name stage: keep as call of the stage value
                        let st = self.expr(callee, P_ATOM);
                        return (format!("{}|{}", self.expr(&args[0], P_PIPE), st), P_PIPE);
                    }
                    let p = if matches!(callee.kind, Lambda(..)) { P_LAMBDA } else { P_PIPE };
                    return (s, p);
                }
                let c = self.expr(callee, P_POSTFIX);
                (format!("{}({})", c, args.iter().map(|x| self.expr(x, P_LAMBDA)).collect::<Vec<_>>().join(",")), P_POSTFIX)
            }
            Index(a, i) => (format!("{}[{}]", self.expr(a, P_POSTFIX), self.expr(i, P_LAMBDA)), P_POSTFIX),
            Field(a, f) => (format!("{}.{}", self.expr(a, P_POSTFIX), f), P_POSTFIX),
            Lambda(ps, body) => {
                let mut s = format!("\\{}.", ps.iter().map(param_str).collect::<Vec<_>>().join(","));
                let b = self.expr(body, P_LAMBDA);
                cat(&mut s, &b);
                (s, P_LAMBDA)
            }
            MapPipe(a, b) | FilterPipe(a, b) => {
                let mut s = self.expr(a, P_PIPE);
                s += if matches!(e.kind, MapPipe(..)) { "|:" } else { "|?" };
                let r = self.expr(b, P_TERN);
                cat(&mut s, &r);
                (s, P_PIPE)
            }
            Block(stmts) => (self.block(stmts), P_ATOM),
            While(c, body) => {
                let b = match &body.kind {
                    Block(st) => self.block(st),
                    _ => self.expr(body, P_ATOM),
                };
                match c {
                    Some(c) => {
                        let mut s = String::from("@");
                        s += &self.expr(c, P_LAMBDA);
                        s += &b;
                        (s, P_ATOM)
                    }
                    None => (format!("@{}", b), P_ATOM),
                }
            }
            For { idx, var, iter, body } => {
                let b = match &body.kind {
                    Block(st) => self.block(st),
                    _ => self.expr(body, P_ATOM),
                };
                let head = match idx {
                    Some(i) => format!("@{},{}:", i, var),
                    None => format!("@{}:", var),
                };
                let mut s = head;
                s += &self.expr(iter, P_LAMBDA);
                s += &b;
                (s, P_ATOM)
            }
            Break => ("@^".into(), P_ATOM),
            Continue => ("@>".into(), P_ATOM),
            Return(v) => match v {
                Some(v) => {
                    let mut s = String::from("^");
                    s += &self.expr(v, P_LAMBDA);
                    (s, P_ATOM)
                }
                None => ("^".into(), P_ATOM),
            },
        }
    }
}

pub fn compact(items: &[Item]) -> String {
    Formatter::compact().program(items)
}

pub fn pretty(items: &[Item]) -> String {
    Formatter::pretty().program(items)
}
