//! Tooling for AI agents: the compiler answers questions about a program so
//! that a model does not have to read whole files.
//!
//! * `outline`  — one line per function: signature(s), purity, effects, calls, size, content hash
//! * `query`    — definition / callers / callees / uses of a name
//! * `slice`    — the minimal source needed to understand one function
//! * `grep`     — structural (AST) search with `_` as a wildcard
//! * `view`     — a token-budgeted view of a file
//! * `prefix`   — is this (partial) program a valid prefix? (streaming checks during generation)

use crate::ast::*;
use crate::builtins::Builtin;
use crate::diag::{json_str, Diag, Span};
use crate::typeck::{CallTarget, InstKind, NameRes, TypedProgram};
use crate::Frontend;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct FnInfo {
    pub name: String,
    pub file: String,
    pub params: Vec<String>,
    pub signatures: Vec<String>,
    pub pure: bool,
    pub heavy: bool,
    pub native: Option<bool>,
    pub calls: Vec<String>,
    pub builtins: Vec<String>,
    pub called_by: Vec<String>,
    pub effects: Vec<String>,
    pub globals: Vec<String>,
    pub line: usize,
    pub end_line: usize,
    pub tokens: usize,
    pub hash: String,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub file: String,
    pub imports: Vec<String>,
    pub structs: Vec<(String, String, usize)>,
    pub constants: Vec<(String, String, usize)>,
    pub functions: Vec<FnInfo>,
    pub main_effects: Vec<String>,
    pub main_calls: Vec<String>,
    pub statements: usize,
}

/// Effect category of a built-in (for sandboxing and summaries).
pub fn effect_category(b: Builtin) -> Option<&'static str> {
    use Builtin as B;
    Some(match b {
        B::Print => "io.print",
        B::Read | B::Write | B::Append | B::Lines | B::Exists => "fs",
        B::Time => "time",
        B::Rand | B::Randint | B::Seed => "rand",
        B::Args => "args",
        B::Input => "input",
        _ => return None,
    })
}

pub fn fnv_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

fn item_text(it: &Item) -> String {
    crate::format::compact(std::slice::from_ref(it))
}

/// Names (callee names, struct types, plain names) referenced in an expression.
fn refs(e: &Expr, out: &mut BTreeSet<String>) {
    match &e.kind {
        ExprKind::Name(n) => {
            out.insert(n.clone());
        }
        ExprKind::Call { callee, .. } => {
            if let ExprKind::Field(_, m) = &callee.kind {
                out.insert(m.clone());
            }
        }
        _ => {}
    }
    for c in e.children() {
        refs(c, out);
    }
}

fn type_refs(t: &TypeAst, out: &mut BTreeSet<String>) {
    match t {
        TypeAst::Name(n, _) => {
            out.insert(n.clone());
        }
        TypeAst::Array(a) => type_refs(a, out),
        TypeAst::Map(a, b) => {
            type_refs(a, out);
            type_refs(b, out)
        }
        TypeAst::Func(ps, r) => {
            for p in ps {
                type_refs(p, out)
            }
            type_refs(r, out)
        }
    }
}

pub fn outline(fe: &Frontend) -> Result<(Outline, TypedProgram, crate::ir::Module), Diag> {
    let (tp, mut m) = crate::to_ir_with_holes(&fe.program)?;
    crate::opt::effects::run(&mut m);
    let sn = tp.struct_names();
    let main_file: u16 = 0;
    let mut o = Outline { file: fe.sm.path(main_file).to_string(), ..Default::default() };
    // per-function facts from typed instances (incl. lambdas nested in them)
    let owner = |mut i: usize| -> Option<usize> {
        loop {
            match &tp.insts[i].kind {
                InstKind::Func(fi) => return Some(*fi),
                InstKind::Lambda { parent, .. } => i = *parent as usize,
                InstKind::Main => return None,
            }
        }
    };
    let nf = tp.func_names.len();
    let mut calls: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nf + 1];
    let mut bis: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nf + 1];
    let mut globs: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nf + 1];
    let mut sigs: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nf];
    let mut direct_effects: Vec<BTreeSet<String>> = vec![BTreeSet::new(); nf + 1];
    for (i, inst) in tp.insts.iter().enumerate() {
        let k = owner(i).unwrap_or(nf);
        if let InstKind::Func(fi) = inst.kind {
            if !inst.dry && inst.canonical as usize == i {
                let ps: Vec<String> = inst.params.iter().map(|&p| inst.vars[p as usize].ty.display(&sn)).collect();
                sigs[fi].insert(format!("({})->{}", ps.join(","), inst.ret.display(&sn)));
            }
        }
        for t in inst.calls.values() {
            match t {
                CallTarget::Inst(id) => {
                    if let InstKind::Func(g) = tp.insts[*id as usize].kind {
                        calls[k].insert(tp.func_names[g].clone());
                    }
                }
                CallTarget::Builtin(b) => {
                    bis[k].insert(b.name().to_string());
                    if let Some(c) = effect_category(*b) {
                        direct_effects[k].insert(c.to_string());
                    }
                }
                _ => {}
            }
        }
        for r in inst.names.values() {
            match r {
                NameRes::Global(g) => {
                    globs[k].insert(tp.globals[*g as usize].name.clone());
                }
                NameRes::FuncValue(id) => {
                    if let InstKind::Func(g) = tp.insts[*id as usize].kind {
                        calls[k].insert(tp.func_names[g].clone());
                    }
                }
                _ => {}
            }
        }
    }
    // transitive effects
    let idx: HashMap<&str, usize> = tp.func_names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let mut eff = direct_effects.clone();
    loop {
        let mut changed = false;
        for k in 0..=nf {
            let add: Vec<String> = calls[k].iter().filter_map(|c| idx.get(c.as_str())).flat_map(|&j| eff[j].iter().cloned().collect::<Vec<_>>()).collect();
            for a in add {
                changed |= eff[k].insert(a);
            }
        }
        if !changed {
            break;
        }
    }
    let ir_flags = |name: &str| -> (bool, bool) {
        let fs: Vec<&crate::ir::Function> = m.funcs.iter().filter(|f| f.name == name || f.name.starts_with(&format!("{}<", name))).collect();
        if fs.is_empty() {
            (eff[idx.get(name).copied().unwrap_or(nf)].is_empty(), false)
        } else {
            (fs.iter().all(|f| f.pure), fs.iter().any(|f| f.heavy))
        }
    };
    for it in &fe.program.items {
        match it {
            Item::Import(n, _) => o.imports.push(n.clone()),
            Item::Struct(s) if s.span.file == main_file => {
                o.structs.push((s.name.clone(), s.fields.iter().map(|(f, t)| format!("{}:{}", f, crate::format::type_str(t))).collect::<Vec<_>>().join(","), fe.sm.line_col(s.span.file, s.span.lo).0));
            }
            Item::Stmt(st) if st_file(st) == Some(main_file) => {
                o.statements += 1;
                if let Stmt::Assign { target, op: AssignOp::Set, span, .. } = st {
                    if let ExprKind::Name(n) = &target.kind {
                        if let Some(g) = tp.globals.iter().find(|g| &g.name == n) {
                            o.constants.push((n.clone(), g.ty.display(&sn), fe.sm.line_col(span.file, span.lo).0));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for it in &fe.program.items {
        let Item::Func(f) = it else { continue };
        let Some(&fi) = idx.get(f.name.as_str()) else { continue };
        let (pure, heavy) = ir_flags(&f.name);
        let text = item_text(it);
        let src = &fe.sm.files[f.span.file as usize].text;
        let tokens = crate::lexer::lex(&src[f.span.lo as usize..f.span.hi as usize], 0).map(|t| t.len() - 1).unwrap_or(0);
        o.functions.push(FnInfo {
            name: f.name.clone(),
            file: fe.sm.path(f.span.file).to_string(),
            params: f.params.iter().map(|p| p.name.clone()).collect(),
            signatures: if sigs[fi].is_empty() { vec!["(generic, unused)".into()] } else { sigs[fi].iter().cloned().collect() },
            pure,
            heavy,
            native: None,
            calls: calls[fi].iter().cloned().collect(),
            builtins: bis[fi].iter().cloned().collect(),
            called_by: vec![],
            effects: eff[fi].iter().cloned().collect(),
            globals: globs[fi].iter().cloned().collect(),
            line: fe.sm.line_col(f.span.file, f.span.lo).0,
            end_line: fe.sm.line_col(f.span.file, f.span.hi).0,
            tokens,
            hash: fnv_hex(&text),
            span: f.span,
        });
    }
    let callers: Vec<(String, Vec<String>)> = o.functions.iter().map(|f| (f.name.clone(), f.calls.clone())).collect();
    for f in o.functions.iter_mut() {
        f.called_by = callers.iter().filter(|(n, cs)| n != &f.name && cs.contains(&f.name)).map(|(n, _)| n.clone()).collect();
        if calls[nf].contains(&f.name) {
            f.called_by.push("main".into());
        }
    }
    o.main_effects = eff[nf].iter().cloned().collect();
    o.main_calls = calls[nf].iter().cloned().collect();
    Ok((o, tp, m))
}

fn st_file(s: &Stmt) -> Option<u16> {
    Some(match s {
        Stmt::Expr(e) => e.span.file,
        Stmt::Assign { span, .. } => span.file,
    })
}

impl Outline {
    pub fn text(&self) -> String {
        let mut s = format!("// {} — {} functions, {} structs, {} constants, {} top-level statements\n", self.file, self.functions.len(), self.structs.len(), self.constants.len(), self.statements);
        for i in &self.imports {
            s += &format!("#{}\n", i);
        }
        for (n, f, l) in &self.structs {
            s += &format!("{}{{{}}}  :{}\n", n, f, l);
        }
        for (n, t, l) in &self.constants {
            s += &format!("const {}:{}  :{}\n", n, t, l);
        }
        for f in &self.functions {
            let mut flags = vec![if f.pure { "pure" } else { "effectful" }];
            if f.heavy {
                flags.push("heavy");
            }
            if f.native == Some(true) {
                flags.push("native");
            }
            s += &format!(
                "{}({}) {}  {}{}{}{}{}  :{}-{} {}tok #{}\n",
                f.name,
                f.params.join(","),
                f.signatures.join(" | "),
                flags.join(" "),
                if f.effects.is_empty() { String::new() } else { format!("  effects:{}", f.effects.join(",")) },
                if f.calls.is_empty() { String::new() } else { format!("  calls:{}", f.calls.join(",")) },
                if f.called_by.is_empty() { String::new() } else { format!("  ←{}", f.called_by.join(",")) },
                if f.globals.is_empty() { String::new() } else { format!("  reads:{}", f.globals.join(",")) },
                f.line,
                f.end_line,
                f.tokens,
                &f.hash[..8]
            );
        }
        s += &format!("main: effects:{}  calls:{}\n", if self.main_effects.is_empty() { "none".into() } else { self.main_effects.join(",") }, self.main_calls.join(","));
        s
    }

    pub fn json(&self) -> String {
        let arr = |v: &[String]| format!("[{}]", v.iter().map(|x| json_str(x)).collect::<Vec<_>>().join(","));
        let fns: Vec<String> = self
            .functions
            .iter()
            .map(|f| {
                format!(
                    "{{\"name\":{},\"file\":{},\"params\":{},\"signatures\":{},\"pure\":{},\"heavy\":{},\"native\":{},\"effects\":{},\"calls\":{},\"called_by\":{},\"builtins\":{},\"reads_constants\":{},\"line\":{},\"end_line\":{},\"tokens\":{},\"hash\":\"{}\"}}",
                    json_str(&f.name),
                    json_str(&f.file),
                    arr(&f.params),
                    arr(&f.signatures),
                    f.pure,
                    f.heavy,
                    f.native.map(|b| b.to_string()).unwrap_or("null".into()),
                    arr(&f.effects),
                    arr(&f.calls),
                    arr(&f.called_by),
                    arr(&f.builtins),
                    arr(&f.globals),
                    f.line,
                    f.end_line,
                    f.tokens,
                    f.hash
                )
            })
            .collect();
        format!(
            "{{\"file\":{},\"imports\":{},\"structs\":[{}],\"constants\":[{}],\"functions\":[{}],\"main\":{{\"statements\":{},\"effects\":{},\"calls\":{}}}}}",
            json_str(&self.file),
            arr(&self.imports),
            self.structs.iter().map(|(n, f, l)| format!("{{\"name\":{},\"fields\":{},\"line\":{}}}", json_str(n), json_str(f), l)).collect::<Vec<_>>().join(","),
            self.constants.iter().map(|(n, t, l)| format!("{{\"name\":{},\"type\":{},\"line\":{}}}", json_str(n), json_str(t), l)).collect::<Vec<_>>().join(","),
            fns.join(","),
            self.statements,
            arr(&self.main_effects),
            arr(&self.main_calls)
        )
    }
}

/// Source text of an item's span.
fn span_text(fe: &Frontend, sp: Span) -> String {
    let t = &fe.sm.files[sp.file as usize].text;
    t[sp.lo as usize..(sp.hi as usize).min(t.len())].to_string()
}

fn item_span(it: &Item) -> Option<Span> {
    match it {
        Item::Func(f) => Some(f.span),
        Item::Struct(s) => Some(s.span),
        Item::Stmt(Stmt::Assign { span, .. }) => Some(*span),
        Item::Stmt(Stmt::Expr(e)) => Some(e.span),
        Item::Import(_, sp) => Some(*sp),
    }
}

/// Minimal program text needed to understand `name`: the function, everything it
/// transitively calls, the structs it mentions and the constants it reads.
pub fn slice(fe: &Frontend, name: &str) -> Option<String> {
    let funcs: HashMap<&str, &FuncDef> = fe.program.items.iter().filter_map(|i| if let Item::Func(f) = i { Some((f.name.as_str(), f)) } else { None }).collect();
    let structs: HashMap<&str, &StructDef> = fe.program.items.iter().filter_map(|i| if let Item::Struct(s) = i { Some((s.name.as_str(), s)) } else { None }).collect();
    let mut consts: HashMap<String, usize> = HashMap::new();
    for (k, it) in fe.program.items.iter().enumerate() {
        if let Item::Stmt(Stmt::Assign { target, op: AssignOp::Set, .. }) = it {
            if let ExprKind::Name(n) = &target.kind {
                *consts.entry(n.clone()).or_insert(k) = k;
            }
        }
    }
    if !funcs.contains_key(name) {
        return None;
    }
    let mut need: HashSet<String> = HashSet::new();
    let mut work = vec![name.to_string()];
    while let Some(n) = work.pop() {
        if !need.insert(n.clone()) {
            continue;
        }
        let mut r = BTreeSet::new();
        if let Some(f) = funcs.get(n.as_str()) {
            refs(&f.body, &mut r);
            for p in &f.params {
                if let Some(t) = &p.ty {
                    type_refs(t, &mut r);
                }
            }
            if let Some(t) = &f.ret {
                type_refs(t, &mut r);
            }
        } else if let Some(s) = structs.get(n.as_str()) {
            for (_, t) in &s.fields {
                type_refs(t, &mut r);
            }
        } else if let Some(&k) = consts.get(&n) {
            if let Item::Stmt(Stmt::Assign { value, .. }) = &fe.program.items[k] {
                refs(value, &mut r);
            }
        }
        for x in r {
            if (funcs.contains_key(x.as_str()) || structs.contains_key(x.as_str()) || consts.contains_key(&x)) && !need.contains(&x) {
                work.push(x);
            }
        }
    }
    let mut out = String::new();
    let mut last_file = u16::MAX;
    for (k, it) in fe.program.items.iter().enumerate() {
        let keep = match it {
            Item::Func(f) => need.contains(&f.name),
            Item::Struct(s) => need.contains(&s.name),
            Item::Stmt(Stmt::Assign { target, .. }) => matches!(&target.kind, ExprKind::Name(n) if need.contains(n) && consts.get(n) == Some(&k)),
            _ => false,
        };
        if keep {
            let sp = item_span(it).unwrap();
            if sp.file != last_file && fe.sm.files.len() > 1 {
                out += &format!("// from {}\n", fe.sm.path(sp.file));
                last_file = sp.file;
            }
            out += &span_text(fe, sp);
            out.push('\n');
        }
    }
    Some(out)
}

/// Structural match: `_` in the pattern matches any subexpression.
fn matches(p: &Expr, e: &Expr) -> bool {
    use ExprKind::*;
    match (&p.kind, &e.kind) {
        (Hole, _) => true,
        (Name(a), Name(b)) => a == b,
        (Int(a), Int(b)) => a == b,
        (Float(a), Float(b)) => a == b,
        (Bool(a), Bool(b)) => a == b,
        (Binary(o1, ..), Binary(o2, ..)) if o1 != o2 => false,
        (Unary(o1, _), Unary(o2, _)) if o1 != o2 => false,
        (Field(_, a), Field(_, b)) if a != b => false,
        (Str(a), Str(b)) if a.len() != b.len() => false,
        (Str(a), Str(b)) => a.iter().zip(b).all(|(x, y)| match (x, y) {
            (StrSeg::Lit(s), StrSeg::Lit(t)) => s == t,
            (StrSeg::Expr(x), StrSeg::Expr(y)) => matches(x, y),
            _ => false,
        }),
        (a, b) if std::mem::discriminant(a) == std::mem::discriminant(b) => {
            let (pc, ec) = (p.children(), e.children());
            pc.len() == ec.len() && pc.iter().zip(ec.iter()).all(|(x, y)| matches(x, y))
        }
        _ => false,
    }
}

fn walk_all<'a>(e: &'a Expr, f: &mut dyn FnMut(&'a Expr)) {
    f(e);
    for c in e.children() {
        walk_all(c, f);
    }
}

fn item_exprs(it: &Item) -> Vec<&Expr> {
    match it {
        Item::Func(f) => vec![&f.body],
        Item::Stmt(Stmt::Expr(e)) => vec![e],
        Item::Stmt(Stmt::Assign { target, value, .. }) => vec![target, value],
        _ => vec![],
    }
}

/// Structural search; returns (span, matched text, enclosing function).
pub fn grep(fe: &Frontend, pattern: &str) -> Result<Vec<(Span, String, String)>, Diag> {
    let toks = crate::lexer::lex(pattern, 9999)?;
    let mut id = 1 << 30;
    let pat = crate::parser::parse_expr_str(&toks, &mut id)?;
    let mut out = Vec::new();
    for it in &fe.program.items {
        let owner = if let Item::Func(f) = it { f.name.clone() } else { "main".into() };
        for root in item_exprs(it) {
            walk_all(root, &mut |e| {
                if matches(&pat, e) {
                    out.push((e.span, span_text(fe, e.span), owner.clone()));
                }
            });
        }
    }
    Ok(out)
}

/// All references to `name` (definitions and uses) as spans.
pub fn uses(fe: &Frontend, name: &str) -> Vec<(Span, &'static str)> {
    let mut out = Vec::new();
    for it in &fe.program.items {
        match it {
            Item::Func(f) if f.name == name => out.push((f.span, "definition")),
            Item::Struct(s) if s.name == name => out.push((s.span, "definition")),
            _ => {}
        }
        for root in item_exprs(it) {
            walk_all(root, &mut |e| {
                if let ExprKind::Name(n) = &e.kind {
                    if n == name {
                        out.push((e.span, "use"));
                    }
                }
                if let ExprKind::Call { callee, .. } = &e.kind {
                    if let ExprKind::Field(_, m) = &callee.kind {
                        if m == name {
                            out.push((callee.span, "method-call"));
                        }
                    }
                }
            });
        }
    }
    out.sort_by_key(|x| (x.0.file, x.0.lo));
    out
}

/// Token-budgeted view: outline first, then full source of the most-used
/// functions while the budget (in Deem tokens) allows.
pub fn view(fe: &Frontend, o: &Outline, budget: usize) -> String {
    let main_file: u16 = 0;
    let src = &fe.sm.files[main_file as usize].text;
    let total = crate::lexer::lex(src, 0).map(|t| t.len() - 1).unwrap_or(0);
    if total <= budget {
        return src.clone();
    }
    let mut s = o.text();
    let mut used = crate::lexer::lex(&s, 0).map(|t| t.len()).unwrap_or(s.len() / 3);
    let mut order: Vec<&FnInfo> = o.functions.iter().filter(|f| f.span.file == main_file).collect();
    order.sort_by_key(|f| (std::cmp::Reverse(f.called_by.len()), f.tokens));
    let mut shown = 0;
    for f in order.iter() {
        if used + f.tokens > budget {
            continue;
        }
        used += f.tokens;
        shown += 1;
        s += &span_text(fe, f.span);
        s.push('\n');
    }
    s += &format!("// view: {} of {} tokens, {}/{} function bodies shown; `deem slice <fn>` for any other\n", used, total, shown, o.functions.len());
    s
}

/// Prefix validity for streaming generation: Ok(true) = complete & valid,
/// Ok(false) = valid so far but incomplete, Err = invalid already.
pub fn prefix_check(src: &str) -> Result<bool, Diag> {
    let end = src.len() as u32;
    let toks = match crate::lexer::lex(src, 0) {
        Ok(t) => t,
        Err(d) if d.span.hi >= end && matches!(d.code, "E0104" | "E0106") => return Ok(false),
        Err(d) => return Err(d),
    };
    let mut id = 0;
    match crate::parser::parse_file(&toks, &mut id) {
        Ok(_) => Ok(true),
        Err(d) if d.span.lo >= end => Ok(false),
        Err(d) => Err(d),
    }
}
