//! Static checks against "silently wrong" programs (goal 11). They run after type checking and
//! reject only patterns that are meaningless in a correct program, found by mutating solved
//! programs (`benchmarks/developer/errors_before_run.py`): a changed variable name, an operand
//! replaced by a copy of the other one, a dropped argument. Every check is an error and must
//! never fire on a program that solves its task (verified on ~1000 solved programs).

use crate::ast::*;
use crate::builtins::Builtin;
use crate::diag::Diag;
use std::collections::{HashMap, HashSet};

type R = Result<(), Diag>;

pub fn lint(prog: &Program) -> R {
    let funcs: HashSet<&str> = prog.items.iter().filter_map(|i| if let Item::Func(f) = i { Some(f.name.as_str()) } else { None }).collect();

    let mut main_w: HashMap<String, crate::diag::Span> = HashMap::new();
    let mut all_reads: HashSet<String> = HashSet::new();
    for it in &prog.items {
        match it {
            Item::Func(f) => {
                walk(&f.body, &funcs)?;
                let mut w = HashMap::new();
                let mut r = HashSet::new();
                usage(&f.body, &mut w, &mut r);
                unused(&w, &r, &[])?;
                // a name the function declares itself (parameter, local, loop variable) is not
                // a read of the top-level variable of the same name
                let mut own: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
                own.extend(w.keys().cloned());
                declared(&f.body, &mut own);
                all_reads.extend(r.into_iter().filter(|n| !own.contains(n)));
            }
            Item::Stmt(s) => {
                let mut res = Ok(());
                stmt_exprs(s, &mut |e| {
                    if res.is_ok() {
                        res = walk(e, &funcs);
                    }
                });
                res?;
                usage_stmt(s, &mut main_w, &mut all_reads);
            }
            _ => {}
        }
    }
    // top-level variables are visible to functions: a read anywhere counts
    // (function bodies were already added to `all_reads` by `walk`)
    unused(&main_w, &all_reads, &[])?;
    // useless statements at top level: all but the last expression statement
    let stmts: Vec<&Stmt> = prog.items.iter().filter_map(|i| if let Item::Stmt(s) = i { Some(s) } else { None }).collect();
    for (i, s) in stmts.iter().enumerate() {
        if let Stmt::Expr(e) = s {
            if i + 1 < stmts.len() {
                useless(e)?;
            }
        }
    }
    Ok(())
}

fn stmt_exprs(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Expr(e) => f(e),
        Stmt::Assign { target, value, .. } => {
            f(target);
            f(value)
        }
    }
}

/// Side-effect free expression (an expression statement of this kind does nothing).
fn is_pure(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Name(_) => true,
        ExprKind::Str(segs) => segs.iter().all(|s| matches!(s, StrSeg::Lit(_))),
        ExprKind::Binary(_, a, b) => is_pure(a) && is_pure(b),
        ExprKind::Unary(_, a) => is_pure(a),
        _ => false,
    }
}

fn useless(e: &Expr) -> R {
    if is_pure(e) && !matches!(&e.kind, ExprKind::Name(n) if n.starts_with(GEN_PREFIX)) && !matches!(&e.kind, ExprKind::Name(_)) {
        return Err(Diag::new("E0423", "this statement computes a value that is never used", e.span).hint("assign it (`x=...`), print it, or remove it"));
    }
    Ok(())
}

fn same(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Name(x), ExprKind::Name(y)) => x == y,
        (ExprKind::Int(x), ExprKind::Int(y)) => x == y,
        (ExprKind::Index(a1, a2), ExprKind::Index(b1, b2)) => same(a1, b1) && same(a2, b2),
        (ExprKind::Field(a1, f), ExprKind::Field(b1, g)) => f == g && same(a1, b1),
        _ => false,
    }
}

/// Meaningless-expression checks; also collects every name that is read (for functions).
fn walk(e: &Expr, funcs: &HashSet<&str>) -> R {
    match &e.kind {
        ExprKind::Binary(op, a, b) => {
            if matches!(op, BinOp::Sub | BinOp::Div | BinOp::Mod) && same(a, b) && !matches!(a.kind, ExprKind::Int(_)) {
                let what = match op {
                    BinOp::Sub => "is always 0",
                    BinOp::Div => "is always 1",
                    _ => "is always 0",
                };
                return Err(Diag::new("E0421", format!("both operands of `{}` are the same expression: the result {}", op.text(), what), e.span)
                    .hint("one of the operands was probably meant to be a different variable"));
            }
        }
        ExprKind::Call { callee, args, .. } => {
            if let ExprKind::Name(n) = &callee.kind {
                if n == "split" && args.len() == 1 && !funcs.contains("split") {
                    if let ExprKind::Str(segs) = &args[0].kind {
                        if segs.iter().all(|s| matches!(s, StrSeg::Lit(t) if !t.is_empty() && !t.chars().any(|c| c.is_whitespace()))) && !segs.is_empty() {
                            return Err(Diag::new("E0424", "`split` with one argument splits that argument itself (by whitespace): the string to split is missing", e.span)
                                .hint("write `split(text,\"sep\")` or `text|split(\"sep\")`"));
                        }
                    }
                }
            }
        }
        ExprKind::Block(stmts) => {
            for (i, s) in stmts.iter().enumerate() {
                if let Stmt::Expr(x) = s {
                    if i + 1 < stmts.len() {
                        useless(x)?;
                    }
                }
            }
        }
        _ => {}
    }
    for c in e.children() {
        walk(c, funcs)?;
    }
    Ok(())
}

fn declared(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::For { idx, var, .. } => {
            out.insert(var.clone());
            if let Some(i) = idx {
                out.insert(i.clone());
            }
        }
        ExprKind::Lambda(ps, _) => out.extend(ps.iter().map(|p| p.name.clone())),
        _ => {}
    }
    for c in e.children() {
        declared(c, out);
    }
}

// ---- written but never read -------------------------------------------------------------

fn usage_stmt(s: &Stmt, w: &mut HashMap<String, crate::diag::Span>, r: &mut HashSet<String>) {
    match s {
        Stmt::Expr(e) => usage(e, w, r),
        Stmt::Assign { target, op: _, value, .. } => {
            // destructuring (`[q,e]` / `a,b=...`) desugars to `e = tmp[1]`: an unused part is fine
            if let (ExprKind::Name(_), ExprKind::Index(a, _)) = (&target.kind, &value.kind) {
                if matches!(&a.kind, ExprKind::Name(n) if n.starts_with(GEN_PREFIX)) {
                    return;
                }
            }
            target_usage(target, w, r);
            usage(value, w, r);
        }
    }
}

/// An assignment target: the root name is written (a compound `x+=1` does not count as a read);
/// index expressions inside the target are reads.
fn target_usage(t: &Expr, w: &mut HashMap<String, crate::diag::Span>, r: &mut HashSet<String>) {
    match &t.kind {
        ExprKind::Name(n) => {
            w.entry(n.clone()).or_insert(t.span);
        }
        ExprKind::Index(a, i) => {
            target_usage(a, w, r);
            usage(i, w, r);
        }
        ExprKind::Field(a, _) => target_usage(a, w, r),
        _ => usage(t, w, r),
    }
}

fn usage(e: &Expr, w: &mut HashMap<String, crate::diag::Span>, r: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Name(n) => {
            r.insert(n.clone());
        }
        // `len(a)` calls the built-in, it does not read a variable named `len`
        ExprKind::Call { callee, args, .. } if matches!(&callee.kind, ExprKind::Name(n) if Builtin::from_name(n).is_some()) => {
            for a in args {
                usage(a, w, r);
            }
        }
        ExprKind::Block(stmts) => {
            for s in stmts {
                usage_stmt(s, w, r);
            }
        }
        _ => {
            for c in e.children() {
                usage(c, w, r);
            }
        }
    }
}

fn unused(w: &HashMap<String, crate::diag::Span>, r: &HashSet<String>, _params: &[String]) -> R {
    let mut v: Vec<(&String, &crate::diag::Span)> = w.iter().filter(|(n, _)| !r.contains(*n) && !n.starts_with('_') && !n.starts_with(GEN_PREFIX)).collect();
    v.sort_by_key(|(_, s)| s.lo);
    if let Some((n, s)) = v.first() {
        return Err(Diag::new("E0425", format!("`{}` is assigned but its value is never used", n), **s)
            .hint("use it, or remove it; a mistyped variable name elsewhere often leaves a variable unused"));
    }
    Ok(())
}
