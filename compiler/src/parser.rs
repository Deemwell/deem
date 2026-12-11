//! Recursive-descent parser. Deterministic, lookahead ≤ 4 tokens except for
//! function definitions (scan to the matching `)` and check for `=`/`:`).
//! Statement separators are optional: the parser is greedy (see LANGUAGE_SPEC §2.3).

use crate::ast::*;
use crate::diag::{Diag, Span};
use crate::lexer::{StrPart, Tok, Token};

pub struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
    pub next_id: ExprId,
    /// > 0 while parsing a `|:` / `|?` body (where `_` is the element)
    elem_depth: u32,
    /// extra statements from `a=b=v` (emitted right after the current statement)
    pending: Vec<Stmt>,
}

const EXPR_START: &[&str] = &["number", "string", "name", "(", "[", "{", "@", "^", "\\", "-", "!", "true", "false", "_"];

fn can_start_expr(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::Ident(_)
            | Tok::True
            | Tok::False
            | Tok::Underscore
            | Tok::LParen
            | Tok::LBracket
            | Tok::LBrace
            | Tok::At
            | Tok::Caret
            | Tok::Backslash
            | Tok::Minus
            | Tok::Bang
            | Tok::Dollar
    )
}

pub fn parse_file(toks: &[Token], next_id: &mut ExprId) -> Result<Vec<Item>, Diag> {
    let mut p = Parser { toks, pos: 0, next_id: *next_id, elem_depth: 0, pending: Vec::new() };
    let items = p.items()?;
    *next_id = p.next_id;
    Ok(items)
}

/// Parse a single expression (used by tests and the REPL-style `deem eval`).
pub fn parse_expr_str(toks: &[Token], next_id: &mut ExprId) -> Result<Expr, Diag> {
    let mut p = Parser { toks, pos: 0, next_id: *next_id, elem_depth: 0, pending: Vec::new() };
    let e = p.expr()?;
    p.expect(&Tok::Eof, "end of input")?;
    *next_id = p.next_id;
    Ok(e)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos.min(self.toks.len() - 1)].tok
    }
    fn peek_at(&self, k: usize) -> &Tok {
        &self.toks[(self.pos + k).min(self.toks.len() - 1)].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos.min(self.toks.len() - 1)].span
    }
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos.min(self.toks.len() - 1)].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }
    fn found(&self) -> String {
        match self.peek() {
            Tok::Eof => "end of input".into(),
            Tok::Str(_) => "a string".into(),
            t => format!("`{}`", t.text()),
        }
    }
    fn expect(&mut self, t: &Tok, what: &str) -> Result<Span, Diag> {
        if self.peek() == t {
            Ok(self.bump().span)
        } else {
            let mut d = Diag::new("E0201", format!("expected {}, found {}", what, self.found()), self.span()).expected(vec![t.text()]);
            if self.peek() == &Tok::Eof && matches!(t, Tok::RParen | Tok::RBracket | Tok::RBrace) {
                let sp = self.span();
                d = d.fix(sp, t.text(), format!("insert `{}` at the end", t.text()));
            }
            Err(d)
        }
    }
    fn id(&mut self) -> ExprId {
        let i = self.next_id;
        self.next_id += 1;
        i
    }
    fn mk(&mut self, kind: ExprKind, span: Span) -> Expr {
        Expr { id: self.id(), kind, span }
    }
    fn ident(&mut self, what: &str) -> Result<(String, Span), Diag> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                let sp = self.bump().span;
                Ok((s, sp))
            }
            _ => Err(Diag::new("E0202", format!("expected {}, found {}", what, self.found()), self.span()).expected(vec!["name".into()])),
        }
    }

    // ---------------------------------------------------------------- items
    fn items(&mut self) -> Result<Vec<Item>, Diag> {
        let mut items = Vec::new();
        loop {
            while self.eat(&Tok::Semi) {}
            if self.peek() == &Tok::Eof {
                break;
            }
            items.push(self.item()?);
            items.extend(self.pending.drain(..).map(Item::Stmt));
        }
        Ok(items)
    }

    fn item(&mut self) -> Result<Item, Diag> {
        let start = self.span();
        if self.eat(&Tok::Hash) {
            return match self.peek().clone() {
                Tok::Ident(s) => {
                    self.bump();
                    Ok(Item::Import(s, start.to(self.prev_span())))
                }
                Tok::Str(parts) => {
                    self.bump();
                    let path = match parts.as_slice() {
                        [StrPart::Lit(s)] => s.clone(),
                        _ => return Err(Diag::new("E0204", "import path must be a plain string", start)),
                    };
                    Ok(Item::Import(path, start.to(self.prev_span())))
                }
                _ => Err(Diag::new("E0204", format!("expected module name after `#`, found {}", self.found()), self.span()).hint("write `#name` to import name.deem")),
            };
        }
        if let Tok::Ident(_) = self.peek() {
            if self.peek_at(1) == &Tok::LBrace {
                return Ok(Item::Struct(self.struct_def()?));
            }
            if self.is_fndef() {
                return Ok(Item::Func(self.fn_def()?));
            }
        }
        Ok(Item::Stmt(self.stmt()?))
    }

    /// `name(` … matching `)` followed by `=` or `:` → function definition.
    fn is_fndef(&self) -> bool {
        if !matches!(self.peek(), Tok::Ident(_)) || self.peek_at(1) != &Tok::LParen {
            return false;
        }
        let mut depth = 0i32;
        let mut k = self.pos + 1;
        while k < self.toks.len() {
            match &self.toks[k].tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(self.toks.get(k + 1).map(|t| &t.tok), Some(Tok::Assign) | Some(Tok::Colon));
                    }
                }
                Tok::Eof => return false,
                _ => {}
            }
            k += 1;
        }
        false
    }

    fn struct_def(&mut self) -> Result<StructDef, Diag> {
        let (name, sp) = self.ident("struct name")?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        while self.peek() != &Tok::RBrace {
            let (f, fsp) = self.ident("field name")?;
            if self.peek() != &Tok::Colon {
                return Err(Diag::new("E0205", format!("struct field `{}` needs a type", f), fsp).hint(format!("write `{}:float` (struct fields are always typed)", f)));
            }
            self.bump();
            let t = self.ty()?;
            fields.push((f, t));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}` or `,`")?;
        Ok(StructDef { name, fields, span: sp.to(self.prev_span()) })
    }

    fn fn_def(&mut self) -> Result<FuncDef, Diag> {
        let (name, sp) = self.ident("function name")?;
        self.expect(&Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        while self.peek() != &Tok::RParen {
            params.push(self.param()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        let ret = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
        self.expect(&Tok::Assign, "`=` before the function body")?;
        let body = self.expr()?;
        Ok(FuncDef { name, params, ret, span: sp.to(self.prev_span()), body })
    }

    fn param(&mut self) -> Result<Param, Diag> {
        let (name, sp) = match self.peek().clone() {
            Tok::Ident(s) => (s, self.bump().span),
            _ => {
                return Err(Diag::new("E0206", format!("expected parameter name, found {}", self.found()), self.span())
                    .hint("parameters are plain names, optionally typed: `f(a,b:int)=...`"))
            }
        };
        let ty = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
        Ok(Param { name, ty, span: sp })
    }

    pub fn ty(&mut self) -> Result<TypeAst, Diag> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                let sp = self.bump().span;
                Ok(TypeAst::Name(s, sp))
            }
            Tok::LBracket => {
                self.bump();
                let a = self.ty()?;
                if self.eat(&Tok::Colon) {
                    let b = self.ty()?;
                    self.expect(&Tok::RBracket, "`]`")?;
                    Ok(TypeAst::Map(Box::new(a), Box::new(b)))
                } else {
                    self.expect(&Tok::RBracket, "`]`")?;
                    Ok(TypeAst::Array(Box::new(a)))
                }
            }
            Tok::LParen => {
                self.bump();
                let mut ps = Vec::new();
                while self.peek() != &Tok::RParen {
                    ps.push(self.ty()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                self.expect(&Tok::Arrow, "`->` in function type")?;
                let r = self.ty()?;
                Ok(TypeAst::Func(ps, Box::new(r)))
            }
            _ => Err(Diag::new("E0207", format!("expected a type, found {}", self.found()), self.span())
                .expected(vec!["int".into(), "float".into(), "bool".into(), "str".into(), "[T]".into(), "[K:V]".into(), "(A)->R".into()])),
        }
    }

    // ----------------------------------------------------------- statements
    fn stmt(&mut self) -> Result<Stmt, Diag> {
        if self.is_fndef() {
            return Err(Diag::new("E0208", "functions can only be defined at the top level", self.span())
                .hint("use a lambda instead: `name=\\x.body`"));
        }
        if matches!(self.peek(), Tok::At | Tok::LBrace) {
            // block-like statement (loop / block): it ends here, `@..{..} -1` is two statements
            let e = if self.peek() == &Tok::At { self.loop_expr()? } else { self.block()? };
            if !matches!(e.kind, ExprKind::Block(_)) || !matches!(self.peek(), Tok::Question | Tok::Dot | Tok::Pipe | Tok::PipeColon | Tok::PipeQ | Tok::QQ) {
                return Ok(Stmt::Expr(e));
            }
            // `{..}?a:b`, `{..}|f` etc.: continue as a normal expression is not supported — keep simple
            return Ok(Stmt::Expr(e));
        }
        let e = self.expr()?;
        if self.peek() == &Tok::Comma && is_lvalue(&e) {
            if let Some(s) = self.multi_assign(&e)? {
                return Ok(s);
            }
        }
        let op = match self.peek() {
            Tok::Assign => Some(AssignOp::Set),
            Tok::PlusEq => Some(AssignOp::Add),
            Tok::MinusEq => Some(AssignOp::Sub),
            Tok::StarEq => Some(AssignOp::Mul),
            Tok::SlashEq => Some(AssignOp::Div),
            Tok::PercentEq => Some(AssignOp::Mod),
            Tok::Colon => {
                if !matches!(e.kind, ExprKind::Name(_)) {
                    return Err(Diag::new("E0209", format!("unexpected `:` after expression"), self.span())
                        .hint("type annotations are only allowed on a plain variable: `x:int=0`"));
                }
                self.bump();
                let t = self.ty()?;
                self.expect(&Tok::Assign, "`=` after type annotation")?;
                let value = self.expr()?;
                let span = e.span.to(value.span);
                let id = self.id();
                return Ok(Stmt::Assign { id, target: e, op: AssignOp::Set, ty: Some(t), value, span });
            }
            _ => None,
        };
        if let Some(op) = op {
            if !is_lvalue(&e) {
                return Err(Diag::new("E0210", "cannot assign to this expression", e.span)
                    .hint("assignment targets are variables `x`, elements `a[i]` or fields `p.f`; use `==` to compare"));
            }
            self.bump();
            let mut value = self.expr()?;
            // `a=b=v`: every target gets v (v is evaluated once)
            let mut targets = vec![e];
            while op == AssignOp::Set && self.peek() == &Tok::Assign && is_lvalue(&value) {
                self.bump();
                targets.push(std::mem::replace(&mut value, self.expr()?));
            }
            let last = targets.pop().unwrap();
            for t in targets.into_iter().rev() {
                let span = t.span;
                let id = self.id();
                self.pending.push(Stmt::Assign { id, target: t, op: AssignOp::Set, ty: None, value: last.clone(), span });
            }
            let span = last.span.to(value.span);
            let id = self.id();
            return Ok(Stmt::Assign { id, target: last, op, ty: None, value, span });
        }
        Ok(Stmt::Expr(e))
    }

    /// `a,b=x,y` (pairwise; all right sides are evaluated first, so `a,b=b,a` swaps) and
    /// `a,b=e` (elements 0,1,.. of `e`). Returns None (position restored) if this is not one.
    fn multi_assign(&mut self, first: &Expr) -> Result<Option<Stmt>, Diag> {
        let save = self.pos;
        let mut targets = vec![first.clone()];
        let mut rest_at: Option<usize> = None;
        while self.eat(&Tok::Comma) {
            // `k,*xs=e`: the last target takes the remaining elements
            if self.peek() == &Tok::Star && rest_at.is_none() {
                self.bump();
                rest_at = Some(targets.len());
            } else if rest_at.is_some() {
                self.pos = save;
                return Ok(None);
            }
            match self.postfix() {
                Ok(t) if is_lvalue(&t) => targets.push(t),
                _ => {
                    self.pos = save;
                    return Ok(None);
                }
            }
        }
        if self.peek() != &Tok::Assign || self.fat_arrow_at(0) {
            self.pos = save;
            return Ok(None);
        }
        self.bump();
        let mut values = vec![self.expr()?];
        while self.eat(&Tok::Comma) {
            values.push(self.expr()?);
        }
        let sp = first.span.to(values.last().unwrap().span);
        if rest_at.is_some() && values.len() != 1 {
            return Err(Diag::new("E0214", "`*rest` needs a single value on the right", sp).hint("write `k,*xs=list`"));
        }
        if values.len() != 1 && values.len() != targets.len() {
            return Err(Diag::new("E0214", format!("{} targets but {} values", targets.len(), values.len()), sp).hint("write `a,b=x,y` or `a,b=pair`"));
        }
        let mut out: Vec<Stmt> = Vec::new();
        let mut srcs: Vec<Expr> = Vec::new();
        if values.len() == 1 {
            let tmp = format!("{}d{}", GEN_PREFIX, self.next_id);
            let t = self.mk(ExprKind::Name(tmp.clone()), sp);
            let id = self.id();
            out.push(Stmt::Assign { id, target: t, op: AssignOp::Set, ty: None, value: values.pop().unwrap(), span: sp });
            for i in 0..targets.len() {
                let base = self.mk(ExprKind::Name(tmp.clone()), sp);
                let mut idx = self.mk(ExprKind::Int(i as i64), sp);
                if rest_at == Some(i) {
                    let b2 = self.mk(ExprKind::Name(tmp.clone()), sp);
                    let callee = self.mk(ExprKind::Name("len".into()), sp);
                    let hi = self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![b2], piped: false }, sp);
                    idx = self.mk(ExprKind::Range(Box::new(idx), Box::new(hi)), sp);
                }
                srcs.push(self.mk(ExprKind::Index(Box::new(base), Box::new(idx)), sp));
            }
        } else {
            for v in values {
                let tmp = format!("{}d{}", GEN_PREFIX, self.next_id);
                let t = self.mk(ExprKind::Name(tmp.clone()), sp);
                let id = self.id();
                out.push(Stmt::Assign { id, target: t, op: AssignOp::Set, ty: None, value: v, span: sp });
                srcs.push(self.mk(ExprKind::Name(tmp), sp));
            }
        }
        for (t, v) in targets.into_iter().zip(srcs) {
            let id = self.id();
            out.push(Stmt::Assign { id, target: t, op: AssignOp::Set, ty: None, value: v, span: sp });
        }
        let head = out.remove(0);
        self.pending.extend(out);
        Ok(Some(head))
    }

    /// After `if`: condition, then-branch, optional `else` / `else if` / `elif`.
    fn if_expr(&mut self, start: Span) -> Result<Expr, Diag> {
        let c = self.expr()?;
        let a = self.if_branch()?;
        let is_word = |p: &Self, w: &str| matches!(p.peek(), Tok::Ident(n) if n == w);
        // `if(c) x=1; else x=2`
        if self.peek() == &Tok::Semi && matches!(self.peek_at(1), Tok::Ident(n) if n == "else" || n == "elif") {
            self.bump();
        }
        let b = if is_word(self, "else") {
            self.bump();
            if is_word(self, "if") {
                let sp = self.bump().span;
                Some(self.if_expr(sp)?)
            } else {
                Some(self.if_branch()?)
            }
        } else if is_word(self, "elif") {
            let sp = self.bump().span;
            Some(self.if_expr(sp)?)
        } else {
            None
        };
        let end = b.as_ref().map(|b| b.span).unwrap_or(a.span);
        Ok(self.mk(ExprKind::Cond(Box::new(c), Box::new(a), b.map(Box::new)), start.to(end)))
    }

    /// Branch of `if`/`else`: a block, or a single statement (`if(c) x=1 else x=2`).
    fn if_branch(&mut self) -> Result<Expr, Diag> {
        if self.peek() == &Tok::LBrace {
            return self.block();
        }
        let s = self.stmt()?;
        let span = match &s {
            Stmt::Expr(e) => e.span,
            Stmt::Assign { span, .. } => *span,
        };
        let mut ss = vec![s];
        ss.extend(self.pending.drain(..));
        Ok(self.mk(ExprKind::Block(ss), span))
    }

    fn block(&mut self) -> Result<Expr, Diag> {
        let start = self.expect(&Tok::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        loop {
            while self.eat(&Tok::Semi) {}
            if self.peek() == &Tok::RBrace {
                break;
            }
            if self.peek() == &Tok::Eof {
                let eof = self.span();
                return Err(Diag::new("E0211", "unclosed block: expected `}`", start).expected(vec!["}".into()]).fix(eof, "}", "insert `}` at the end"));
            }
            stmts.push(self.stmt()?);
            stmts.extend(self.pending.drain(..));
        }
        let end = self.bump().span;
        Ok(self.mk(ExprKind::Block(stmts), start.to(end)))
    }

    // ---------------------------------------------------------- expressions
    pub fn expr(&mut self) -> Result<Expr, Diag> {
        if self.peek() == &Tok::Backslash {
            return self.lambda();
        }
        if let Some(l) = self.fat_arrow_lambda()? {
            return Ok(l);
        }
        self.pipe()
    }

    /// `=` immediately followed by `>` at token offset `k`
    fn fat_arrow_at(&self, k: usize) -> bool {
        self.peek_at(k) == &Tok::Assign && self.peek_at(k + 1) == &Tok::Gt && !self.toks[self.pos + k + 1].ws
    }

    /// `x=>body` / `(a,b)=>body`: second spelling of `\x.body` / `\a,b.body`.
    fn fat_arrow_lambda(&mut self) -> Result<Option<Expr>, Diag> {
        let start = self.span();
        let mut params = Vec::new();
        let mut k;
        if let Tok::Ident(n) = self.peek().clone() {
            if !self.fat_arrow_at(1) {
                return Ok(None);
            }
            params.push(Param { name: n, ty: None, span: start });
            k = 1;
        } else if self.peek() == &Tok::LParen {
            k = 1;
            loop {
                let Tok::Ident(n) = self.peek_at(k).clone() else { return Ok(None) };
                params.push(Param { name: n, ty: None, span: self.toks[self.pos + k].span });
                k += 1;
                match self.peek_at(k) {
                    Tok::Comma => k += 1,
                    Tok::RParen => break,
                    _ => return Ok(None),
                }
            }
            k += 1;
            if !self.fat_arrow_at(k) {
                return Ok(None);
            }
        } else {
            return Ok(None);
        }
        self.pos += k + 2;
        let body = self.expr()?;
        let span = start.to(body.span);
        Ok(Some(self.mk(ExprKind::Lambda(params, Box::new(body)), span)))
    }

    fn lambda(&mut self) -> Result<Expr, Diag> {
        let start = self.bump().span; // `\`
        let after_bs = self.pos;
        let mut params = Vec::new();
        let mut perr = None;
        loop {
            match self.param() {
                Ok(p) => params.push(p),
                Err(d) => {
                    perr = Some(d);
                    break;
                }
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        if perr.is_some() || self.peek() != &Tok::Dot {
            if let Some(ps) = self.lambda_alt_sep(after_bs) {
                let body = self.expr()?;
                let span = start.to(body.span);
                return Ok(self.mk(ExprKind::Lambda(ps, Box::new(body)), span));
            }
            if let Some(d) = perr {
                return Err(d);
            }
            let here = self.span();
            let arrowish = matches!(self.peek(), Tok::Arrow | Tok::Colon);
            let d = Diag::new("E0212", format!("expected `.` after lambda parameters, found {}", self.found()), here);
            let d = if arrowish { d.fix(here, ".", "use `.` between lambda parameters and body") } else { d };
            return Err(d
                .expected(vec![".".into(), ",".into()])
                .hint("lambdas are written `\\x.body` or `\\a,b.body`"));
        }
        self.bump();
        let body = self.expr()?;
        let span = start.to(body.span);
        Ok(self.mk(ExprKind::Lambda(params, Box::new(body)), span))
    }

    /// `\k:body` / `\a,b->body`: untyped parameters followed by `:` or `->` instead of `.`.
    fn lambda_alt_sep(&mut self, after_bs: usize) -> Option<Vec<Param>> {
        let save = self.pos;
        self.pos = after_bs;
        let mut params = Vec::new();
        loop {
            let t = &self.toks[self.pos];
            let Tok::Ident(n) = &t.tok else { break };
            params.push(Param { name: n.clone(), ty: None, span: t.span });
            self.pos += 1;
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        if !params.is_empty() && matches!(self.peek(), Tok::Colon | Tok::Arrow) {
            self.bump();
            return Some(params);
        }
        self.pos = save;
        None
    }

    fn pipe(&mut self) -> Result<Expr, Diag> {
        let mut lhs = self.tern()?;
        loop {
            match self.peek() {
                Tok::Pipe => {
                    self.bump();
                    let stage = if self.peek() == &Tok::Backslash { self.lambda()? } else { self.postfix()? };
                    let span = lhs.span.to(stage.span);
                    lhs = match stage.kind {
                        ExprKind::Call { callee, mut args, .. } => {
                            // `xs|f(a,_)`: a bare `_` argument marks where the piped value goes
                            match args.iter().position(|a| self.elem_depth == 0 && matches!(a.kind, ExprKind::Hole)) {
                                Some(i) => args[i] = lhs,
                                None => args.insert(0, lhs),
                            }
                            self.mk(ExprKind::Call { callee, args, piped: true }, span)
                        }
                        _ => self.mk(ExprKind::Call { callee: Box::new(stage), args: vec![lhs], piped: true }, span),
                    };
                }
                Tok::PipeColon if matches!(self.peek_at(1), Tok::Ident(_)) && (self.peek_at(2) == &Tok::Arrow || self.fat_arrow_at(2)) => {
                    self.bump();
                    lhs = self.named_elem_pipe(lhs, true)?;
                }
                Tok::PipeColon => {
                    self.bump();
                    self.elem_depth += 1;
                    let body = self.tern();
                    self.elem_depth -= 1;
                    let body = body?;
                    let span = lhs.span.to(body.span);
                    lhs = self.mk(ExprKind::MapPipe(Box::new(lhs), Box::new(body)), span);
                }
                Tok::PipeQ if matches!(self.peek_at(1), Tok::Ident(_)) && (self.peek_at(2) == &Tok::Arrow || self.fat_arrow_at(2)) => {
                    self.bump();
                    lhs = self.named_elem_pipe(lhs, false)?;
                }
                Tok::PipeQ => {
                    self.bump();
                    self.elem_depth += 1;
                    let body = self.tern();
                    self.elem_depth -= 1;
                    let body = body?;
                    let span = lhs.span.to(body.span);
                    lhs = self.mk(ExprKind::FilterPipe(Box::new(lhs), Box::new(body)), span);
                }
                _ => return Ok(lhs),
            }
        }
    }

    /// `xs|:c->body` / `xs|?c->body`: the element is named. A plain body becomes `xs|:body[c:=_]`
    /// (still fused); otherwise `map(xs,\c.body)` / `filter(xs,\c.body)`.
    fn named_elem_pipe(&mut self, lhs: Expr, is_map: bool) -> Result<Expr, Diag> {
        let Tok::Ident(name) = self.bump().tok.clone() else { unreachable!() };
        let psp = self.prev_span();
        if self.bump().tok == Tok::Assign {
            self.bump(); // `=>`
        }
        let mut body = self.tern()?;
        let span = lhs.span.to(body.span);
        if crate::sugar::plain(&body) {
            crate::sugar::to_hole(&mut body, &name);
            let k = if is_map { ExprKind::MapPipe(Box::new(lhs), Box::new(body)) } else { ExprKind::FilterPipe(Box::new(lhs), Box::new(body)) };
            return Ok(self.mk(k, span));
        }
        let bsp = body.span;
        let lam = self.mk(ExprKind::Lambda(vec![Param { name, ty: None, span: psp }], Box::new(body)), bsp);
        let callee = self.mk(ExprKind::Name(if is_map { "map" } else { "filter" }.into()), span);
        Ok(self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![lhs, lam], piped: true }, span))
    }

    fn tern(&mut self) -> Result<Expr, Diag> {
        let c = self.fallback()?;
        // `a if cond else b`: second spelling of `cond?a:b`
        if matches!(self.peek(), Tok::Ident(w) if w == "if") {
            let save = self.pos;
            self.bump();
            if let Ok(cond) = self.fallback() {
                if matches!(self.peek(), Tok::Ident(w) if w == "else") {
                    self.bump();
                    let b = self.tern()?;
                    let span = c.span.to(b.span);
                    return Ok(self.mk(ExprKind::Cond(Box::new(cond), Box::new(c), Some(Box::new(b))), span));
                }
            }
            self.pos = save;
        }
        if self.peek() != &Tok::Question {
            return Ok(c);
        }
        self.bump();
        let a = self.tern_branch()?;
        let b = if self.eat(&Tok::Colon) { Some(Box::new(self.tern_branch()?)) } else { None };
        let span = c.span.to(b.as_ref().map(|b| b.span).unwrap_or(a.span));
        Ok(self.mk(ExprKind::Cond(Box::new(c), Box::new(a), b), span))
    }

    fn tern_branch(&mut self) -> Result<Expr, Diag> {
        if self.peek() == &Tok::Backslash {
            return self.lambda();
        }
        let e = self.tern()?;
        // `c?x=1` / `c?xs+=[v]:..` — an assignment in a branch is sugar for `c?{x=1}`
        let op = match self.peek() {
            Tok::Assign => AssignOp::Set,
            Tok::PlusEq => AssignOp::Add,
            Tok::MinusEq => AssignOp::Sub,
            Tok::StarEq => AssignOp::Mul,
            Tok::SlashEq => AssignOp::Div,
            Tok::PercentEq => AssignOp::Mod,
            _ => return Ok(e),
        };
        if !is_lvalue(&e) {
            return Ok(e);
        }
        self.bump();
        let value = self.tern()?;
        let span = e.span.to(value.span);
        let id = self.id();
        let st = Stmt::Assign { id, target: e, op, ty: None, value, span };
        Ok(self.mk(ExprKind::Block(vec![st]), span))
    }

    fn fallback(&mut self) -> Result<Expr, Diag> {
        let mut l = self.or()?;
        while self.eat(&Tok::QQ) {
            let r = self.or()?;
            let span = l.span.to(r.span);
            l = self.mk(ExprKind::Fallback(Box::new(l), Box::new(r)), span);
        }
        Ok(l)
    }

    fn or(&mut self) -> Result<Expr, Diag> {
        let mut l = self.and()?;
        while self.eat(&Tok::OrOr) {
            let r = self.and()?;
            let span = l.span.to(r.span);
            l = self.mk(ExprKind::Binary(BinOp::Or, Box::new(l), Box::new(r)), span);
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<Expr, Diag> {
        let mut l = self.cmp()?;
        while self.eat(&Tok::AndAnd) {
            let r = self.cmp()?;
            let span = l.span.to(r.span);
            l = self.mk(ExprKind::Binary(BinOp::And, Box::new(l), Box::new(r)), span);
        }
        Ok(l)
    }

    fn cmp_op(&self) -> Option<BinOp> {
        Some(match self.peek() {
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            _ => return None,
        })
    }

    fn cmp(&mut self) -> Result<Expr, Diag> {
        let l = self.range()?;
        // `x in xs` — membership in an array, a map's keys or a text: `contains(xs,x)`
        if matches!(self.peek(), Tok::Ident(s) if s == "in") {
            let at = self.span();
            self.bump();
            let r = self.range()?;
            let span = l.span.to(r.span);
            let callee = self.mk(ExprKind::Name("contains".into()), at);
            return Ok(self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![r, l], piped: false }, span));
        }
        let Some(op) = self.cmp_op() else { return Ok(l) };
        self.bump();
        let r = self.range()?;
        if self.cmp_op().is_some() {
            return Err(Diag::new("E0203", "comparisons cannot be chained", self.span()).hint("combine them with `&&`, e.g. `a<b&&b<c`").fix(r.span, "$0&&$0", "split into `a<b&&b<c`"));
        }
        let span = l.span.to(r.span);
        Ok(self.mk(ExprKind::Binary(op, Box::new(l), Box::new(r)), span))
    }

    fn range(&mut self) -> Result<Expr, Diag> {
        let l = self.add()?;
        self.range_rest(l)
    }

    /// Marker for the open end of a slice `xs[a..]`; replaced by `len(xs)` in `postfix`.
    const OPEN_END: &'static str = "#end";

    fn range_rest(&mut self, l: Expr) -> Result<Expr, Diag> {
        // `a..b` includes b, `a..<b` excludes it; internally ranges are end-exclusive,
        // so `a..b` becomes Range(a, b+1) (the formatter prints it back as `a..b`).
        let inclusive = if self.eat(&Tok::DotDot) {
            true
        } else if self.eat(&Tok::DotDotLt) {
            false
        } else {
            return Ok(l);
        };
        if self.peek() == &Tok::RBracket {
            // open-ended slice `xs[a..]`
            let r = self.mk(ExprKind::Name(Self::OPEN_END.into()), self.span());
            let span = l.span.to(r.span);
            return Ok(self.mk(ExprKind::Range(Box::new(l), Box::new(r)), span));
        }
        let mut r = self.add()?;
        if inclusive {
            let one = self.mk(ExprKind::Int(1), r.span);
            let sp = r.span;
            r = self.mk(ExprKind::Binary(BinOp::Add, Box::new(r), Box::new(one)), sp);
        }
        let span = l.span.to(r.span);
        Ok(self.mk(ExprKind::Range(Box::new(l), Box::new(r)), span))
    }

    fn add(&mut self) -> Result<Expr, Diag> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.mul()?;
            let span = l.span.to(r.span);
            l = self.mk(ExprKind::Binary(op, Box::new(l), Box::new(r)), span);
        }
    }

    fn mul(&mut self) -> Result<Expr, Diag> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.unary()?;
            let span = l.span.to(r.span);
            l = self.mk(ExprKind::Binary(op, Box::new(l), Box::new(r)), span);
        }
    }

    fn unary(&mut self) -> Result<Expr, Diag> {
        let op = match self.peek() {
            Tok::Minus => UnOp::Neg,
            Tok::Bang => UnOp::Not,
            _ => return self.pow(),
        };
        let start = self.bump().span;
        let e = self.unary()?;
        let span = start.to(e.span);
        Ok(self.mk(ExprKind::Unary(op, Box::new(e)), span))
    }

    fn pow(&mut self) -> Result<Expr, Diag> {
        let b = self.postfix()?;
        if !self.eat(&Tok::StarStar) {
            return Ok(b);
        }
        let e = self.unary()?;
        let span = b.span.to(e.span);
        Ok(self.mk(ExprKind::Binary(BinOp::Pow, Box::new(b), Box::new(e)), span))
    }

    fn postfix(&mut self) -> Result<Expr, Diag> {
        let mut e = self.primary()?;
        loop {
            let ws = self.toks[self.pos.min(self.toks.len() - 1)].ws;
            match self.peek() {
                Tok::LParen | Tok::LBracket if ws => return Ok(e),
                Tok::LParen => {
                    self.bump();
                    let mut args = Vec::new();
                    while self.peek() != &Tok::RParen {
                        args.push(self.expr()?);
                        if self.eat(&Tok::Comma) {
                            continue;
                        }
                        // `print(a b)`: arguments separated by whitespace (as statements are)
                        let t = &self.toks[self.pos];
                        if !(t.ws && can_start_expr(&t.tok)) {
                            break;
                        }
                    }
                    if self.peek() != &Tok::RParen {
                        let mut d = Diag::new("E0201", format!("expected `,` or `)` in argument list, found {}", self.found()), self.span()).expected(vec![",".into(), ")".into()]);
        if self.peek() == &Tok::Eof {
                            d = d.fix(self.span(), ")", "insert `)` at the end");
                        }
                        d = d.repair("separate arguments with `,` and close with `)`: f(a,b); chain steps with `|`: xs|trim|len");
                        return Err(d);
                    }
                    let end = self.bump().span;
                    let span = e.span.to(end);
                    e = self.mk(ExprKind::Call { callee: Box::new(e), args, piped: false }, span);
                }
                // `x++`: the value of x, then x is incremented (`a[i++]`)
                Tok::Plus if self.peek_at(1) == &Tok::Plus && !self.toks[self.pos].ws && is_lvalue(&e) => {
                    let sp = e.span.to(self.toks[self.pos + 1].span);
                    self.pos += 2;
                    e = self.post_inc(e, sp);
                }
                Tok::LBracket => {
                    self.bump();
                    // `xs[..b]` / `xs[..<b]`: slice from the start
                    let mut i = if matches!(self.peek(), Tok::DotDot | Tok::DotDotLt) {
                        let zero = self.mk(ExprKind::Int(0), self.span());
                        self.range_rest(zero)?
                    } else if self.peek() == &Tok::Colon {
                        self.mk(ExprKind::Int(0), self.span())
                    } else {
                        self.expr()?
                    };
                    // `xs[a:b]`, `xs[a:]`, `xs[:b]` written with a colon: end excluded
                    if self.peek() == &Tok::Colon {
                        self.bump();
                        let hi = if self.peek() == &Tok::RBracket { self.mk(ExprKind::Name(Self::OPEN_END.into()), self.span()) } else { self.expr()? };
                        let sp2 = i.span.to(hi.span);
                        i = self.mk(ExprKind::Range(Box::new(i), Box::new(hi)), sp2);
                    }
                    // `xs[a..]`: slice to the end
                    if let ExprKind::Range(_, hi) = &mut i.kind {
                        if matches!(&hi.kind, ExprKind::Name(n) if n == Self::OPEN_END) {
                            let sp = hi.span;
                            let callee = self.mk(ExprKind::Name("len".into()), sp);
                            **hi = self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![e.clone()], piped: false }, sp);
                        }
                    }
                    let end = self.expect(&Tok::RBracket, "`]`")?;
                    let span = e.span.to(end);
                    e = self.mk(ExprKind::Index(Box::new(e), Box::new(i)), span);
                }
                Tok::Dot => {
                    self.bump();
                    let (f, fsp) = self.ident("field name after `.`")?;
                    let span = e.span.to(fsp);
                    e = self.mk(ExprKind::Field(Box::new(e), f), span);
                }
                _ => return Ok(e),
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, Diag> {
        let sp = self.span();
        match self.peek().clone() {
            Tok::Int(v) => {
                self.bump();
                Ok(self.mk(ExprKind::Int(v), sp))
            }
            Tok::Float(v) => {
                self.bump();
                Ok(self.mk(ExprKind::Float(v), sp))
            }
            Tok::True => {
                self.bump();
                Ok(self.mk(ExprKind::Bool(true), sp))
            }
            Tok::False => {
                self.bump();
                Ok(self.mk(ExprKind::Bool(false), sp))
            }
            // `if c {..} else {..}` — second spelling of `c?{..}:{..}` (the formatter prints the latter)
            // `while cond {..}`: second spelling of `@cond{..}` (the formatter prints the latter)
            Tok::Ident(s) if s == "while" && self.toks.get(self.pos + 1).is_some_and(|t| can_start_expr(&t.tok)) => {
                self.bump();
                let cond = self.expr()?;
                let body = self.loop_body()?;
                let span = sp.to(body.span);
                Ok(self.mk(ExprKind::While(Some(Box::new(cond)), Box::new(body)), span))
            }
            Tok::Ident(s) if s == "if" && self.toks.get(self.pos + 1).is_some_and(|t| can_start_expr(&t.tok)) => {
                self.bump();
                self.if_expr(sp)
            }
            Tok::Ident(s) => {
                self.bump();
                Ok(self.mk(ExprKind::Name(s), sp))
            }
            Tok::Underscore => {
                self.bump();
                Ok(self.mk(ExprKind::Hole, sp))
            }
            Tok::Dollar => {
                self.bump();
                let name = match self.peek().clone() {
                    Tok::Ident(n) if !self.toks[self.pos].ws => {
                        self.bump();
                        Some(n)
                    }
                    _ => None,
                };
                let span = sp.to(self.prev_span());
                Ok(self.mk(ExprKind::TypedHole(name), span))
            }
            Tok::Str(parts) => {
                self.bump();
                let mut segs = Vec::new();
                for p in parts {
                    match p {
                        StrPart::Lit(s) => segs.push(StrSeg::Lit(s)),
                        StrPart::Expr(toks) => {
                            let mut id = self.next_id;
                            let e = parse_expr_str(&toks, &mut id)?;
                            self.next_id = id;
                            segs.push(StrSeg::Expr(e));
                        }
                    }
                }
                Ok(self.mk(ExprKind::Str(segs), sp))
            }
            Tok::LParen => {
                self.bump();
                let e = self.expr()?;
                if self.peek() == &Tok::Comma {
                    // `(a,b)`: a tuple is written as an array
                    let mut xs = vec![e];
                    while self.eat(&Tok::Comma) {
                        if self.peek() == &Tok::RParen {
                            break;
                        }
                        xs.push(self.expr()?);
                    }
                    let end = self.expect(&Tok::RParen, "`)`")?;
                    return Ok(self.mk(ExprKind::Array(xs), sp.to(end)));
                }
                self.expect(&Tok::RParen, "`)`")?;
                Ok(e)
            }
            Tok::LBracket => self.array_or_map(),
            Tok::LBrace => self.block(),
            Tok::At => self.loop_expr(),
            Tok::Caret => {
                self.bump();
                let v = if can_start_expr(self.peek()) { Some(Box::new(self.expr()?)) } else { None };
                let span = v.as_ref().map(|v| sp.to(v.span)).unwrap_or(sp);
                Ok(self.mk(ExprKind::Return(v), span))
            }
            Tok::Backslash => self.lambda(),
            _ => {
                let mut d = Diag::new("E0201", format!("expected expression, found {}", self.found()), sp)
                    .expected(EXPR_START.iter().map(|s| s.to_string()).collect());
                if matches!(self.peek(), Tok::Slash | Tok::Star | Tok::Plus | Tok::Percent | Tok::StarStar | Tok::Lt | Tok::Gt | Tok::Le | Tok::Ge | Tok::EqEq | Tok::NotEq | Tok::AndAnd | Tok::OrOr) {
                    d = d.hint(format!("`{}` cannot start an expression; a pipeline `a|f` has the lowest precedence — to use its result write `(a|f){}x`", self.peek().text(), self.peek().text()));
                } else if self.peek() == &Tok::Eof {
                    d = d.hint("the program ended in the middle of an expression");
                } else if self.peek() == &Tok::Assign {
                    d = d.hint("use `==` to compare; `=` is only valid at the start of a statement");
                }
                Err(d)
            }
        }
    }

    fn array_or_map(&mut self) -> Result<Expr, Diag> {
        let start = self.bump().span; // `[`
        if self.peek() == &Tok::RBracket {
            let end = self.bump().span;
            return Ok(self.mk(ExprKind::Array(vec![]), start.to(end)));
        }
        if self.peek() == &Tok::Colon && self.peek_at(1) == &Tok::RBracket {
            self.bump();
            let end = self.bump().span;
            return Ok(self.mk(ExprKind::Map(vec![]), start.to(end)));
        }
        let first = self.expr()?;
        if self.peek() == &Tok::At {
            return self.comprehension(first, start);
        }
        if self.eat(&Tok::Colon) {
            let v = self.expr()?;
            let mut kv = vec![(first, v)];
            while self.eat(&Tok::Comma) {
                if self.peek() == &Tok::RBracket {
                    break;
                }
                let k = self.expr()?;
                self.expect(&Tok::Colon, "`:` between map key and value")?;
                let v = self.expr()?;
                kv.push((k, v));
            }
            let end = self.expect(&Tok::RBracket, "`]` or `,`")?;
            return Ok(self.mk(ExprKind::Map(kv), start.to(end)));
        }
        let mut xs = vec![first];
        while self.eat(&Tok::Comma) {
            if self.peek() == &Tok::RBracket {
                break;
            }
            xs.push(self.expr()?);
        }
        if self.peek() != &Tok::RBracket {
            let mut d = Diag::new("E0201", format!("expected `,` or `]` in array literal, found {}", self.found()), self.span()).expected(vec![",".into(), "]".into()]);
            if self.peek() == &Tok::Eof {
                d = d.fix(self.span(), "]", "insert `]` at the end");
            }
            return Err(d);
        }
        let end = self.bump().span;
        let span = start.to(end);
        // `[true..n]`: a range of bools has no meaning except "n+1 copies of true" (indices 0..n)
        if let [x] = xs.as_slice() {
            if let ExprKind::Range(lo, hi) = &x.kind {
                if matches!(lo.kind, ExprKind::Bool(_)) {
                    let (lo, hi) = ((**lo).clone(), (**hi).clone());
                    let callee = self.mk(ExprKind::Name("fill".into()), span);
                    return Ok(self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![hi, lo], piped: false }, span));
                }
            }
        }
        Ok(self.mk(ExprKind::Array(xs), span))
    }

    /// `[a,b]:` / `(a,b):` / `a,b,c:` (three or more names) after `@`: the element is taken
    /// apart into these names. Consumes the names and the `:`; None leaves the tokens alone.
    fn destructure_head(&mut self) -> Option<Vec<String>> {
        let (open, close) = match self.peek() {
            Tok::LBracket => (1, Tok::RBracket),
            Tok::LParen => (1, Tok::RParen),
            Tok::Ident(_) => (0, Tok::Colon),
            _ => return None,
        };
        let mut k = open;
        let mut names = Vec::new();
        loop {
            match self.peek_at(k).clone() {
                Tok::Ident(n) => names.push(n),
                Tok::Underscore if open == 1 => names.push("_".into()),
                _ => return None,
            }
            k += 1;
            match self.peek_at(k) {
                Tok::Comma => k += 1,
                t if *t == close => break,
                _ => return None,
            }
        }
        if open == 1 {
            k += 1;
            if self.peek_at(k) != &Tok::Colon {
                return None;
            }
        } else if names.len() < 3 {
            // `@x:xs` and `@i,x:xs` keep their meaning
            return None;
        }
        self.pos += k + 1;
        Some(names)
    }

    /// `name_i = tmp[i]` for each destructured name, then the rest of `body`.
    fn destructured_body(&mut self, tmp: &str, names: &[String], body: Expr) -> Expr {
        let sp = body.span;
        let mut ss = Vec::new();
        for (i, n) in names.iter().enumerate() {
            if n == "_" {
                continue;
            }
            let base = self.mk(ExprKind::Name(tmp.to_string()), sp);
            let idx = self.mk(ExprKind::Int(i as i64), sp);
            let value = self.mk(ExprKind::Index(Box::new(base), Box::new(idx)), sp);
            let target = self.mk(ExprKind::Name(n.clone()), sp);
            ss.push(Stmt::Assign { id: self.id(), target, op: AssignOp::Set, ty: None, value, span: sp });
        }
        match body.kind {
            ExprKind::Block(rest) => ss.extend(rest),
            _ => ss.push(Stmt::Expr(body)),
        }
        self.mk(ExprKind::Block(ss), sp)
    }

    fn loop_expr(&mut self) -> Result<Expr, Diag> {
        let start = self.bump().span; // `@`
        // `@[a,b]:pairs{..}` / `@a,b,c:rows{..}`: each element taken apart into names
        if let Some(names) = self.destructure_head() {
            let tmp = format!("{}e{}", crate::ast::GEN_PREFIX, self.next_id);
            let iter = self.expr()?;
            let body = self.loop_body()?;
            let body = self.destructured_body(&tmp, &names, body);
            let span = start.to(body.span);
            return Ok(self.mk(ExprKind::For { idx: None, var: tmp, iter: Box::new(iter), body: Box::new(body) }, span));
        }
        match self.peek().clone() {
            Tok::Caret => {
                let e = self.bump().span;
                return Ok(self.mk(ExprKind::Break, start.to(e)));
            }
            Tok::Gt => {
                let e = self.bump().span;
                return Ok(self.mk(ExprKind::Continue, start.to(e)));
            }
            Tok::LBrace => {
                let body = self.block()?;
                let span = start.to(body.span);
                return Ok(self.mk(ExprKind::While(None, Box::new(body)), span));
            }
            Tok::Ident(a) => {
                let (idx, var) = if self.peek_at(1) == &Tok::Colon {
                    self.bump();
                    self.bump();
                    (None, Some(a))
                } else if self.peek_at(1) == &Tok::Comma && matches!(self.peek_at(2), Tok::Ident(_)) && self.peek_at(3) == &Tok::Colon {
                    self.bump();
                    self.bump();
                    let Tok::Ident(b) = self.bump().tok else { unreachable!() };
                    self.bump();
                    (Some(a), Some(b))
                } else {
                    (None, None)
                };
                if let Some(var) = var {
                    let iter = self.expr()?;
                    // `@j:a..b step k{..}` / `@j:a..b:k{..}` / `@j:a..b k{..}`
                    let has_step = idx.is_none()
                        && matches!(iter.kind, ExprKind::Range(..))
                        && (matches!(self.peek(), Tok::Ident(w) if w == "step") || self.peek() == &Tok::Colon || (self.toks[self.pos].ws && self.peek() != &Tok::LBrace && self.peek() != &Tok::At && can_start_expr(self.peek())));
                    if has_step {
                        if self.peek() != &Tok::LBrace {
                            self.bump_if_step_word();
                        }
                        let step = self.expr()?;
                        let body = self.loop_body()?;
                        return Ok(self.stepped_loop(start, var, iter, step, body));
                    }
                    // `@i:0..<n|?p[_]` (no body): the pipeline itself
                    if idx.is_none() && !matches!(self.peek(), Tok::LBrace | Tok::At) && matches!(iter.kind, ExprKind::MapPipe(..) | ExprKind::FilterPipe(..)) {
                        return Ok(iter);
                    }
                    let body = self.loop_body()?;
                    let span = start.to(body.span);
                    return Ok(self.mk(ExprKind::For { idx, var, iter: Box::new(iter), body: Box::new(body) }, span));
                }
            }
            _ => {}
        }
        let cond = self.expr()?;
        let body = self.loop_body()?;
        let span = start.to(body.span);
        // `@c1 @c2{..}`: stacked conditions mean "while both hold"
        if let ExprKind::Block(ss) = &body.kind {
            if let [Stmt::Expr(inner)] = ss.as_slice() {
                if inner.span.lo == body.span.lo {
                    if let ExprKind::While(Some(c2), b2) = &inner.kind {
                        let both = self.mk(ExprKind::Binary(BinOp::And, Box::new(cond), c2.clone()), span);
                        return Ok(self.mk(ExprKind::While(Some(Box::new(both)), b2.clone()), span));
                    }
                }
            }
        }
        Ok(self.mk(ExprKind::While(Some(Box::new(cond)), Box::new(body)), span))
    }

    /// `x++` → `{#t=x x+=1 #t}`
    fn post_inc(&mut self, place: Expr, sp: Span) -> Expr {
        let tmp = format!("{}t{}", crate::ast::GEN_PREFIX, self.next_id);
        let t1 = self.mk(ExprKind::Name(tmp.clone()), sp);
        let t2 = self.mk(ExprKind::Name(tmp), sp);
        let one = self.mk(ExprKind::Int(1), sp);
        let save = Stmt::Assign { id: self.id(), target: t1, op: AssignOp::Set, ty: None, value: place.clone(), span: sp };
        let inc = Stmt::Assign { id: self.id(), target: place, op: AssignOp::Add, ty: None, value: one, span: sp };
        self.mk(ExprKind::Block(vec![save, inc, Stmt::Expr(t2)]), sp)
    }

    /// `[e @v:xs]` / `[e @i,v:xs]` → `{#a=[] @v:xs{#a=push(#a,e)} #a}`
    fn comprehension(&mut self, value: Expr, start: Span) -> Result<Expr, Diag> {
        // `[e @i:xs @j:ys ..]`: several heads are nested loops (the first is outermost)
        let mut heads = vec![self.loop_expr_head_only(value)?];
        while self.peek() == &Tok::At {
            let placeholder = self.mk(ExprKind::Int(0), self.span());
            heads.push(self.loop_expr_head_only(placeholder)?);
        }
        let mut lp = heads.pop().unwrap();
        if !heads.is_empty() {
            // the value belongs to the innermost loop
            let mut first_body = None;
            if let ExprKind::For { body, .. } = &mut heads[0].kind {
                first_body = Some(std::mem::replace(&mut **body, Expr { id: 0, kind: ExprKind::Break, span: start }));
            }
            if let (ExprKind::For { body, .. }, Some(b)) = (&mut lp.kind, first_body) {
                **body = b;
            }
            while let Some(mut outer) = heads.pop() {
                let sp = outer.span;
                if let ExprKind::For { body, .. } = &mut outer.kind {
                    **body = self.mk(ExprKind::Block(vec![Stmt::Expr(lp)]), sp);
                }
                lp = outer;
            }
        }
        let end = self.expect(&Tok::RBracket, "`]` after the comprehension")?;
        let sp = start.to(end);
        Ok(self.collect_into_array(lp, sp))
    }

    /// Parse `@v:iter` (no body) and build `For` whose body is `value`.
    fn loop_expr_head_only(&mut self, value: Expr) -> Result<Expr, Diag> {
        let start = self.bump().span; // `@`
        if let Some(names) = self.destructure_head() {
            let tmp = format!("{}e{}", crate::ast::GEN_PREFIX, self.next_id);
            let iter = self.expr()?;
            let span = start.to(iter.span);
            let body = self.destructured_body(&tmp, &names, value);
            return Ok(self.mk(ExprKind::For { idx: None, var: tmp, iter: Box::new(iter), body: Box::new(body) }, span));
        }
        let (idx, var) = match (self.peek().clone(), self.peek_at(1).clone()) {
            (Tok::Ident(a), Tok::Colon) => {
                self.pos += 2;
                (None, a)
            }
            (Tok::Ident(a), Tok::Comma) => {
                self.pos += 2;
                let Tok::Ident(b) = self.peek().clone() else { return Err(Diag::new("E0213", "expected `@i,x:xs` in the comprehension", self.span())) };
                self.pos += 1;
                self.expect(&Tok::Colon, "`:`")?;
                (Some(a), b)
            }
            _ => return Err(Diag::new("E0213", format!("expected `@x:xs` after the comprehension value, found {}", self.found()), self.span()).hint("write `[x*2 @x:xs]`")),
        };
        let iter = self.expr()?;
        let span = start.to(iter.span);
        let body = self.mk(ExprKind::Block(vec![Stmt::Expr(value)]), span);
        Ok(self.mk(ExprKind::For { idx, var, iter: Box::new(iter), body: Box::new(body) }, span))
    }

    /// `For` whose body ends in a value → block collecting those values into an array.
    fn collect_into_array(&mut self, mut lp: Expr, sp: Span) -> Expr {
        let acc = format!("{}a{}", crate::ast::GEN_PREFIX, self.next_id);
        let name = |p: &mut Self| p.mk(ExprKind::Name(acc.clone()), sp);
        // descend to the innermost loop of `[e @i:.. @j:..]`
        let mut inner = &mut lp;
        loop {
            let is_nest = matches!(&inner.kind, ExprKind::For { body, .. } if matches!(&body.kind, ExprKind::Block(ss) if matches!(ss.as_slice(), [Stmt::Expr(x)] if matches!(x.kind, ExprKind::For { .. }))));
            if !is_nest {
                break;
            }
            let ExprKind::For { body, .. } = &mut inner.kind else { unreachable!() };
            let ExprKind::Block(ss) = &mut body.kind else { unreachable!() };
            let Stmt::Expr(x) = &mut ss[0] else { unreachable!() };
            inner = x;
        }
        if let ExprKind::For { body, .. } = &mut inner.kind {
            if let ExprKind::Block(ss) = &mut body.kind {
                if let Some(Stmt::Expr(last)) = ss.pop() {
                    let (a1, a2) = (name(self), name(self));
                    let push = self.mk(ExprKind::Name("push".into()), sp);
                    let call = self.mk(ExprKind::Call { callee: Box::new(push), args: vec![a2, last], piped: false }, sp);
                    let id = self.id();
                    ss.push(Stmt::Assign { id, target: a1, op: AssignOp::Set, ty: None, value: call, span: sp });
                }
            }
        }
        let a3 = name(self);
        let empty = self.mk(ExprKind::Array(vec![]), sp);
        let init = Stmt::Assign { id: self.id(), target: a3, op: AssignOp::Set, ty: None, value: empty, span: sp };
        let a4 = name(self);
        self.mk(ExprKind::Block(vec![init, Stmt::Expr(lp), Stmt::Expr(a4)]), sp)
    }

    fn bump_if_step_word(&mut self) {
        if matches!(self.peek(), Tok::Ident(w) if w == "step") || self.peek() == &Tok::Colon {
            self.bump();
        }
    }

    /// `@v:a..<e step k{body}` → `{v=a-k @{v+=k v>=e?@^ body}}` (`@>` still advances `v`).
    fn stepped_loop(&mut self, start: Span, var: String, range: Expr, step: Expr, body: Expr) -> Expr {
        let span = start.to(body.span);
        let ExprKind::Range(lo, end) = range.kind else { unreachable!() };
        let name = |p: &mut Self| p.mk(ExprKind::Name(var.clone()), span);
        let init_v = {
            let s = step.clone();
            p_bin(self, BinOp::Sub, *lo, s, span)
        };
        let t0 = name(self);
        let init = Stmt::Assign { id: self.id(), target: t0, op: AssignOp::Set, ty: None, value: init_v, span };
        let t1 = name(self);
        let inc = Stmt::Assign { id: self.id(), target: t1, op: AssignOp::Add, ty: None, value: step, span };
        let v = name(self);
        let done = p_bin(self, BinOp::Ge, v, *end, span);
        let brk = self.mk(ExprKind::Break, span);
        let check = self.mk(ExprKind::Cond(Box::new(done), Box::new(brk), None), span);
        let mut stmts = vec![inc, Stmt::Expr(check)];
        match body.kind {
            ExprKind::Block(ss) => stmts.extend(ss),
            _ => stmts.push(Stmt::Expr(body)),
        }
        let inner = self.mk(ExprKind::Block(stmts), span);
        let lp = self.mk(ExprKind::While(None, Box::new(inner)), span);
        self.mk(ExprKind::Block(vec![init, Stmt::Expr(lp)]), span)
    }

    fn loop_body(&mut self) -> Result<Expr, Diag> {
        // stacked loop heads `@i:0..n @j:0..m{..}` share one body: nested loops
        if self.peek() == &Tok::At && !matches!(self.peek_at(1), Tok::Caret | Tok::Gt) {
            let inner = self.loop_expr()?;
            let span = inner.span;
            return Ok(self.mk(ExprKind::Block(vec![Stmt::Expr(inner)]), span));
        }
        if self.peek() != &Tok::LBrace {
            return Err(Diag::new("E0213", format!("expected `{{` to start the loop body, found {}", self.found()), self.span())
                .expected(vec!["{".into()])
                .hint("loops are `@cond{..}`, `@x:xs{..}` or `@i:0..n{..}`"));
        }
        self.block()
    }
}

fn p_bin(p: &mut Parser, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
    p.mk(ExprKind::Binary(op, Box::new(a), Box::new(b)), span)
}

fn is_lvalue(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) => true,
        ExprKind::Index(a, _) | ExprKind::Field(a, _) => is_lvalue(a),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    fn parse(s: &str) -> Result<Vec<Item>, Diag> {
        let t = lex(s, 0)?;
        let mut id = 0;
        parse_file(&t, &mut id)
    }
    #[test]
    fn fn_and_stmts() {
        let items = parse("f(a,b)=a+b x=1 y=2 print(f(x,y))").unwrap();
        assert_eq!(items.len(), 4);
        assert!(matches!(items[0], Item::Func(_)));
    }
    #[test]
    fn call_vs_def() {
        let items = parse("f(1)==2").unwrap();
        assert!(matches!(items[0], Item::Stmt(_)));
    }
    #[test]
    fn pipes_and_loops() {
        parse("s=xs|?_%2==0|:_*_|sum @i:0..10{s+=i} @i<n{i+=1;i>5?@^} @x:xs{print(x)}").unwrap();
    }
    #[test]
    fn maps_structs() {
        parse("P{x:float,y:float} m=[\"a\":1,\"b\":2] e=[:] p=P(1.0,2.0) p.x=3.0 m[\"c\"]=3").unwrap();
    }
    #[test]
    fn chained_cmp_error() {
        assert_eq!(parse("a<b<c").unwrap_err().code, "E0203");
    }
    #[test]
    fn lambda() {
        parse("g=\\x.x*2 h=\\a,b.a+b print(g(2),h(1,2))").unwrap();
    }
}
