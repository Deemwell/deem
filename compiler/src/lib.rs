//! Deem compiler: compact text → tokens → AST → typed instances → Deem IR → optimized IR.
//!
//! The three program representations required by the spec are kept separate:
//! * text (`lexer`/`parser`/`format`),
//! * computation graph (`graph`, derived from the IR),
//! * binary (`binfmt`, serialised IR).

pub mod aitools;
pub mod ast;
pub mod binfmt;
pub mod builtins;
pub mod diag;
pub mod errcat;
pub mod format;
pub mod graph;
pub mod ir;
pub mod lexer;
pub mod lower;
pub mod opt;
pub mod outline;
pub mod parser;
pub mod state;
pub mod sugar;
pub mod lint;
pub mod typeck;
pub mod types;

use ast::*;
use diag::{Diag, SourceMap};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct Frontend {
    pub sm: SourceMap,
    pub program: Program,
    pub token_count: usize,
}

pub type LoadErr = (SourceMap, Diag);

/// Directory with the Deem standard library modules (`std/*.deem`).
pub fn std_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("DEEM_STD") {
        return Some(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..4 {
            if let Some(dir) = &d {
                if dir.join("std").is_dir() {
                    return Some(dir.join("std"));
                }
                d = dir.parent().map(|p| p.to_path_buf());
            }
        }
    }
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("std");
    if p.is_dir() {
        return Some(p);
    }
    None
}

fn load_rec(sm: &mut SourceMap, path: &Path, text: String, next_id: &mut ExprId, seen: &mut HashSet<PathBuf>, out: &mut Vec<Item>, tokens: &mut usize) -> Result<(), Diag> {
    let file = sm.add(&path.to_string_lossy(), text);
    let toks = lexer::lex(&sm.files[file as usize].text.clone(), file)?;
    *tokens += toks.len() - 1;
    let items = parser::parse_file(&toks, next_id)?;
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let mut own = Vec::new();
    for it in items {
        if let Item::Import(name, span) = &it {
            let fname = if name.ends_with(".deem") { name.clone() } else { format!("{}.deem", name) };
            let mut cands = vec![dir.join(&fname)];
            if let Some(sd) = std_dir() {
                cands.push(sd.join(&fname));
            }
            let me = path.canonicalize().ok();
            let Some(found) = cands.into_iter().find(|p| p.is_file() && p.canonicalize().ok() != me) else {
                return Err(Diag::new("E0501", format!("module `{}` not found", name), *span).hint(format!("looked for {} next to this file and in the standard library", fname)));
            };
            let canon = found.canonicalize().unwrap_or(found.clone());
            if seen.insert(canon.clone()) {
                let text = std::fs::read_to_string(&found).map_err(|e| Diag::new("E0502", format!("cannot read module `{}`: {}", name, e), *span))?;
                load_rec(sm, &found, text, next_id, seen, out, tokens)?;
            }
        } else {
            own.push(it);
        }
    }
    out.extend(own);
    Ok(())
}

fn collect_names(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Name(n) = &e.kind {
        out.insert(n.clone());
    }
    if let ExprKind::Field(_, n) = &e.kind {
        out.insert(n.clone()); // method style `xs.mean()`
    }
    for c in e.children() {
        collect_names(c, out);
    }
}

/// Concepts (std/concepts.deem) are attached when the program uses one of them and does
/// not define it itself. Their tokens are not counted as the program's tokens.
/// Implicit input: `line` (the input line), `nums` (its integers) and `ws` (its words) are
/// defined automatically when a program uses them without defining them.
fn implicit_input(sm: &mut SourceMap, items: &mut Vec<Item>, next_id: &mut ExprId) -> Result<(), Diag> {
    let mut used = HashSet::new();
    let mut bound = HashSet::new();
    for it in items.iter() {
        match it {
            Item::Func(f) => {
                bound.insert(f.name.clone());
                bound.extend(f.params.iter().map(|p| p.name.clone()));
                collect_names(&f.body, &mut used);
                sugar::bound_names(&f.body, &mut bound);
            }
            Item::Stmt(Stmt::Expr(e)) => {
                collect_names(e, &mut used);
                sugar::bound_names(e, &mut bound);
            }
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                if let ExprKind::Name(n) = &target.kind {
                    bound.insert(n.clone());
                }
                collect_names(value, &mut used);
                sugar::bound_names(value, &mut bound);
            }
            Item::Struct(s) => {
                bound.insert(s.name.clone());
            }
            _ => {}
        }
    }
    let want = |n: &str| used.contains(n) && !bound.contains(n);
    let (nums, ws) = (want("nums"), want("ws"));
    if !(want("line") || nums || ws) {
        return Ok(());
    }
    let mut src = String::from("line=input()");
    if nums {
        src.push_str(" nums=ints(line)");
    }
    if ws {
        src.push_str(" ws=words(line)");
    }
    let file = sm.add("<implicit input>", src.clone());
    let toks = lexer::lex(&src, file)?;
    let mut pre = parser::parse_file(&toks, next_id)?;
    pre.append(items);
    *items = pre;
    Ok(())
}

/// Names of the functions defined at the start of a line in a library text (superset-safe scan).
fn scan_defs(text: &str) -> HashSet<&str> {
    let mut out = HashSet::new();
    for line in text.lines() {
        let b = line.as_bytes();
        if b.is_empty() || !(b[0].is_ascii_alphabetic() || b[0] == b'_') {
            continue;
        }
        let end = b.iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'_')).unwrap_or(b.len());
        out.insert(&line[..end]);
    }
    out
}

/// Names of the library concepts (std/concepts.deem), for "did you mean" suggestions.
pub fn concept_names() -> Vec<String> {
    let Some(path) = std_dir().map(|d| d.join("concepts.deem")).filter(|p| p.is_file()) else { return vec![] };
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    scan_defs(&text).into_iter().map(|s| s.to_string()).collect()
}

/// `name(params)` of a library concept, read from its definition line.
pub fn concept_signature(name: &str) -> Option<String> {
    let path = std_dir().map(|d| d.join("concepts.deem")).filter(|p| p.is_file())?;
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().find(|l| l.starts_with(name) && l[name.len()..].starts_with('('))?;
    let end = line.find(')')?;
    Some(line[..=end].to_string())
}

fn attach_concepts(sm: &mut SourceMap, items: &mut Vec<Item>, next_id: &mut ExprId) -> Result<(), Diag> {
    let Some(path) = std_dir().map(|d| d.join("concepts.deem")).filter(|p| p.is_file()) else { return Ok(()) };
    let mut used = HashSet::new();
    let mut defined = HashSet::new();
    for it in items.iter() {
        match it {
            Item::Func(f) => {
                defined.insert(f.name.clone());
                collect_names(&f.body, &mut used);
            }
            Item::Stmt(Stmt::Expr(e)) => collect_names(e, &mut used),
            // a variable named like a concept (`primes=n|primes`) does not hide the concept
            Item::Stmt(Stmt::Assign { value, .. }) => collect_names(value, &mut used),
            Item::Struct(s) => {
                defined.insert(s.name.clone());
            }
            _ => {}
        }
    }
    let text = std::fs::read_to_string(&path).map_err(|e| Diag::new("E0502", format!("cannot read concepts: {}", e), Default::default()))?;
    // cheap pre-scan of the definitions (`name(` at the start of a line): most programs use no concept,
    // and then the library is neither lexed nor parsed (about 1.5 ms of every start)
    let scanned = scan_defs(&text);
    if !used.iter().any(|n| !defined.contains(n) && scanned.contains(n.as_str())) {
        return Ok(());
    }
    drop(scanned);
    let file = sm.add(&path.to_string_lossy(), text);
    let toks = lexer::lex(&sm.files[file as usize].text.clone(), file)?;
    let lib = parser::parse_file(&toks, next_id)?;
    let names: HashSet<String> = lib.iter().filter_map(|i| if let Item::Func(f) = i { Some(f.name.clone()) } else { None }).collect();
    if !used.iter().any(|n| names.contains(n) && !defined.contains(n)) {
        return Ok(());
    }
    items.extend(lib.into_iter().filter(|i| matches!(i, Item::Func(f) if !defined.contains(&f.name))));
    Ok(())
}

pub fn load_source(path: &str, text: String) -> Result<Frontend, LoadErr> {
    let mut sm = SourceMap::default();
    let mut next_id = 0;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let p = Path::new(path);
    if let Ok(c) = p.canonicalize() {
        seen.insert(c);
    }
    let mut tokens = 0;
    match load_rec(&mut sm, p, text, &mut next_id, &mut seen, &mut items, &mut tokens) {
        Ok(()) => {
            if let Err(d) = implicit_input(&mut sm, &mut items, &mut next_id) {
                return Err((sm, d));
            }
            if let Err(d) = attach_concepts(&mut sm, &mut items, &mut next_id) {
                return Err((sm, d));
            }
            sugar::normalize(&mut items, &mut next_id);
            Ok(Frontend { sm, program: Program { items, next_id }, token_count: tokens })
        }
        Err(d) => Err((sm, d)),
    }
}

pub fn load_file(path: &str) -> Result<Frontend, LoadErr> {
    match std::fs::read_to_string(path) {
        Ok(t) => load_source(path, t),
        Err(e) => {
            let sm = SourceMap::default();
            Err((sm, Diag::new("E0500", format!("cannot read {}: {}", path, e), Default::default())))
        }
    }
}

fn collect_lambdas<'a>(e: &'a Expr, out: &mut HashMap<ExprId, &'a Expr>) {
    if matches!(e.kind, ExprKind::Lambda(..) | ExprKind::MapPipe(..) | ExprKind::FilterPipe(..)) {
        out.insert(e.id, e);
    }
    for c in e.children() {
        collect_lambdas(c, out);
    }
}

/// Type-check and lower to (unoptimized) IR.
pub fn to_ir(prog: &Program) -> Result<(typeck::TypedProgram, ir::Module), Diag> {
    let (tp, m) = to_ir_with_holes(prog)?;
    if let Some(h) = tp.holes.first() {
        let mut d = Diag::new("E0600", format!("hole `${}` must be filled: expected {}", h.name.clone().unwrap_or_default(), h.expected), h.span);
        let mut cands: Vec<String> = h.locals.clone();
        cands.extend(h.functions.iter().take(8).cloned());
        if !cands.is_empty() {
            d = d.hint(format!("candidates: {}", cands.join(", ")));
        }
        return Err(d);
    }
    Ok((tp, m))
}

/// Type-check and lower even if the program contains typed holes (`$`), for tooling.
pub fn to_ir_with_holes(prog: &Program) -> Result<(typeck::TypedProgram, ir::Module), Diag> {
    let r = to_ir_outlined(prog)?;
    // meaningless-code checks run on the program as written (outlining rewrites loops into
    // functions, which makes every loop variable look "used"), after the type errors
    lint::lint(prog)?;
    Ok(r)
}

fn to_ir_outlined(prog: &Program) -> Result<(typeck::TypedProgram, ir::Module), Diag> {
    // top-level loops as kernels (machine code inside a non-native `main`); the original
    // program is used if the outlined one does not type-check
    // nested loops first (inner loops over plain arrays become machine code inside loops that
    // cannot), then top-level loops only, then the program as written
    for nested in [true, false] {
        let mut skip = std::collections::HashSet::new();
        // a kernel returning a record (results of different types) is not machine code:
        // that loop stays in place and the rest is outlined again
        for _ in 0..8 {
            let Some(p2) = outline::outline_main_loops(prog, &skip, nested) else { break };
            let Ok(r) = ir_of(&p2) else { break };
            let pre = format!("{}k", ast::GEN_PREFIX);
            let records: Vec<usize> = r.0.insts.iter().filter(|i| i.name.starts_with(&pre) && matches!(i.ret, types::Type::Tuple(_)))
                .filter_map(|i| i.name[pre.len()..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()).collect();
            if records.is_empty() {
                return Ok(r);
            }
            skip.extend(records);
        }
    }
    ir_of(prog)
}

fn ir_of(prog: &Program) -> Result<(typeck::TypedProgram, ir::Module), Diag> {
    let tp = typeck::check(prog)?;
    let mut defs: HashMap<String, &FuncDef> = HashMap::new();
    let mut stmts: Vec<&Stmt> = Vec::new();
    let mut lambdas = HashMap::new();
    for it in &prog.items {
        match it {
            Item::Func(f) => {
                defs.insert(f.name.clone(), f);
                collect_lambdas(&f.body, &mut lambdas);
            }
            Item::Stmt(s) => {
                stmts.push(s);
                match s {
                    Stmt::Expr(e) => collect_lambdas(e, &mut lambdas),
                    Stmt::Assign { target, value, .. } => {
                        collect_lambdas(target, &mut lambdas);
                        collect_lambdas(value, &mut lambdas);
                    }
                }
            }
            _ => {}
        }
    }
    let m = lower::lower(&tp, &defs, &stmts, &lambdas);
    Ok((tp, m))
}

/// Full pipeline: typed IR + optimization passes.
pub fn compile(prog: &Program, cfg: &opt::OptConfig) -> Result<(ir::Module, opt::Report), Diag> {
    let (_tp, mut m) = to_ir(prog)?;
    let rep = opt::run(&mut m, cfg);
    Ok((m, rep))
}
