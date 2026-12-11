//! Top-level variables that functions change.
//!
//! A function that updates a name it does not define itself (`p+=1`, `seen[x]=true`,
//! `st.push(c)`) can only mean the top-level variable of that name (before this pass such
//! a program was an error). Every such variable becomes one shared cell: all its reads and
//! writes, at the top level and in functions, go through `deem__sget/deem__sset/deem__stake`,
//! which are effectful, so the optimizer never reorders, caches or parallelises them.

use crate::ast::*;
use std::collections::{HashMap, HashSet};

const UPDATERS: &[&str] = &["push", "pop", "sort", "sortby", "rev", "del"];

/// Names a function defines: parameters, `x=..` targets, loop variables, lambda parameters.
fn defined(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Lambda(ps, _) => out.extend(ps.iter().map(|p| p.name.clone())),
        ExprKind::For { idx, var, .. } => {
            out.insert(var.clone());
            out.extend(idx.clone());
        }
        ExprKind::Block(ss) => {
            for st in ss {
                if let Stmt::Assign { target, op: AssignOp::Set, .. } = st {
                    if let ExprKind::Name(n) = &target.kind {
                        out.insert(n.clone());
                    }
                }
            }
        }
        _ => {}
    }
    for c in e.children() {
        defined(c, out);
    }
}

fn root(mut e: &Expr) -> Option<&str> {
    loop {
        match &e.kind {
            ExprKind::Index(a, _) | ExprKind::Field(a, _) => e = a,
            ExprKind::Name(n) => return Some(n),
            _ => return None,
        }
    }
}

/// Names a function changes in place: `n op= v`, `n[i]=v`, `n.push(..)`, `push(n,..)`.
fn changed(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Block(ss) => {
            for st in ss {
                if let Stmt::Assign { target, op, .. } = st {
                    match &target.kind {
                        ExprKind::Name(n) if *op != AssignOp::Set => {
                            out.insert(n.clone());
                        }
                        ExprKind::Index(..) | ExprKind::Field(..) => {
                            if let Some(n) = root(target) {
                                out.insert(n.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        ExprKind::Call { callee, args, .. } => match &callee.kind {
            ExprKind::Name(u) if UPDATERS.contains(&u.as_str()) => {
                if let Some(ExprKind::Name(n)) = args.first().map(|a| &a.kind) {
                    out.insert(n.clone());
                }
            }
            ExprKind::Field(b, u) if UPDATERS.contains(&u.as_str()) => {
                if let ExprKind::Name(n) = &b.kind {
                    out.insert(n.clone());
                }
            }
            _ => {}
        },
        _ => {}
    }
    for c in e.children() {
        changed(c, out);
    }
}

/// Names bound by loops and lambdas (they are never the top-level variable).
fn binders(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Lambda(ps, _) => out.extend(ps.iter().map(|p| p.name.clone())),
        ExprKind::For { idx, var, .. } => {
            out.insert(var.clone());
            out.extend(idx.clone());
        }
        _ => {}
    }
    for c in e.children() {
        binders(c, out);
    }
}

/// Is the first occurrence of `n` in `e`, in evaluation order, a read? (None: not mentioned.)
/// `g=[..g[i]..]` in a function reads `g` before it assigns it: that can only be the
/// top-level `g` (a local would not exist yet), so the assignment updates it too.
fn first_is_read(e: &Expr, n: &str) -> Option<bool> {
    match &e.kind {
        ExprKind::Name(x) => (x == n).then_some(true),
        ExprKind::Lambda(ps, body) => {
            if ps.iter().any(|p| p.name == n) {
                None
            } else {
                first_is_read(body, n)
            }
        }
        ExprKind::For { idx, var, iter, body } => first_is_read(iter, n).or_else(|| if var == n || idx.as_deref() == Some(n) { Some(false) } else { first_is_read(body, n) }),
        ExprKind::Block(ss) => {
            for st in ss {
                let r = match st {
                    Stmt::Expr(x) => first_is_read(x, n),
                    Stmt::Assign { target, op, value, .. } => match &target.kind {
                        ExprKind::Name(x) if x == n => first_is_read(value, n).or(Some(*op != AssignOp::Set)),
                        ExprKind::Name(_) => first_is_read(value, n),
                        _ => first_is_read(target, n).or_else(|| first_is_read(value, n)),
                    },
                };
                if r.is_some() {
                    return r;
                }
            }
            None
        }
        _ => e.children().into_iter().find_map(|c| first_is_read(c, n)),
    }
}

pub struct Cells {
    /// variable -> cell id
    pub ids: HashMap<String, i64>,
    /// per function: the names it defines itself (they shadow the cells)
    locals: HashMap<String, HashSet<String>>,
}

/// Find the cells (run on the program as written, before other rewrites).
pub fn find(items: &[Item]) -> Cells {
    let mut top = HashSet::new();
    for it in items {
        if let Item::Stmt(Stmt::Assign { target, .. }) = it {
            if let ExprKind::Name(n) = &target.kind {
                top.insert(n.clone());
            }
        }
    }
    let mut ids = HashMap::new();
    let mut locals = HashMap::new();
    for it in items {
        if let Item::Func(f) = it {
            let mut d: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
            defined(&f.body, &mut d);
            let mut c = HashSet::new();
            changed(&f.body, &mut c);
            // assigned with `=` after being read: the top-level variable, not a new local
            let mut hard: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
            binders(&f.body, &mut hard);
            for n in &top {
                if d.contains(n) && !hard.contains(n) && first_is_read(&f.body, n) == Some(true) {
                    c.insert(n.clone());
                }
            }
            for n in &c {
                if top.contains(n) && !hard.contains(n) && first_is_read(&f.body, n) == Some(true) {
                    d.remove(n);
                }
            }
            for n in c {
                if top.contains(&n) && !d.contains(&n) && !ids.contains_key(&n) {
                    let k = ids.len() as i64;
                    ids.insert(n, k);
                }
            }
            locals.insert(f.name.clone(), d);
        }
    }
    Cells { ids, locals }
}

struct Rw<'a> {
    ids: &'a HashMap<String, i64>,
    next_id: &'a mut ExprId,
}

impl Rw<'_> {
    fn mk(&mut self, kind: ExprKind, span: crate::diag::Span) -> Expr {
        let id = *self.next_id;
        *self.next_id += 1;
        Expr { id, kind, span }
    }
    fn call(&mut self, f: &str, k: i64, rest: Vec<Expr>, span: crate::diag::Span) -> Expr {
        let callee = self.mk(ExprKind::Name(f.into()), span);
        let mut args = vec![self.mk(ExprKind::Int(k), span)];
        args.extend(rest);
        self.mk(ExprKind::Call { callee: Box::new(callee), args, piped: false }, span)
    }
    fn cell(&self, n: &str, sh: &HashSet<String>) -> Option<i64> {
        if sh.contains(n) {
            None
        } else {
            self.ids.get(n).copied()
        }
    }

    /// `n.push(x)` / `push(n,x)` on a cell variable: its cell id.
    fn updater_on(&self, e: &Expr, sh: &HashSet<String>) -> Option<i64> {
        let ExprKind::Call { callee, args, .. } = &e.kind else { return None };
        let n = match &callee.kind {
            ExprKind::Name(u) if UPDATERS.contains(&u.as_str()) && u != "pop" => match args.first().map(|a| &a.kind) {
                Some(ExprKind::Name(n)) => n,
                _ => return None,
            },
            ExprKind::Field(b, u) if UPDATERS.contains(&u.as_str()) && u != "pop" => match &b.kind {
                ExprKind::Name(n) => n,
                _ => return None,
            },
            _ => return None,
        };
        self.cell(n, sh)
    }

    /// Children of a call only (the call itself stays).
    fn args_only(&mut self, e: &mut Expr, sh: &HashSet<String>) {
        e.children_mut(&mut |c| match c {
            Child::E(x) => self.expr(x, sh),
            Child::Stmts(ss) => self.stmts(ss, sh),
        });
    }

    fn expr(&mut self, e: &mut Expr, sh: &HashSet<String>) {
        // an updater used as a value (a function's last statement): change the cell, give its value
        if let Some(k) = self.updater_on(e, sh) {
            let sp = e.span;
            self.args_only(e, sh);
            let call = std::mem::replace(e, Expr { id: 0, kind: ExprKind::Hole, span: sp });
            let set = Stmt::Expr(self.call("deem__sset", k, vec![call], sp));
            let get = Stmt::Expr(self.call("deem__sget", k, vec![], sp));
            *e = self.mk(ExprKind::Block(vec![set, get]), sp);
            return;
        }
        match &mut e.kind {
            ExprKind::Name(n) => {
                if let Some(k) = self.cell(n, sh) {
                    *e = self.call("deem__sget", k, vec![], e.span);
                }
            }
            ExprKind::Lambda(ps, body) => {
                let mut s2 = sh.clone();
                s2.extend(ps.iter().map(|p| p.name.clone()));
                self.expr(body, &s2);
            }
            ExprKind::For { idx, var, iter, body } => {
                self.expr(iter, sh);
                let mut s2 = sh.clone();
                s2.insert(var.clone());
                s2.extend(idx.clone());
                self.expr(body, &s2);
            }
            ExprKind::Block(ss) => self.stmts(ss, sh),
            _ => e.children_mut(&mut |c| match c {
                Child::E(x) => self.expr(x, sh),
                Child::Stmts(ss) => self.stmts(ss, sh),
            }),
        }
    }

    /// Index expressions of a place, not its root.
    fn place_parts(&mut self, e: &mut Expr, sh: &HashSet<String>) {
        match &mut e.kind {
            ExprKind::Index(a, i) => {
                self.place_parts(a, sh);
                self.expr(i, sh);
            }
            ExprKind::Field(a, _) => self.place_parts(a, sh),
            _ => {}
        }
    }

    fn set_root(e: &mut Expr, to: &str) {
        match &mut e.kind {
            ExprKind::Index(a, _) | ExprKind::Field(a, _) => Self::set_root(a, to),
            ExprKind::Name(n) => *n = to.to_string(),
            _ => {}
        }
    }

    fn stmt(&mut self, s: &mut Stmt, sh: &HashSet<String>) {
        let Stmt::Assign { target, op, value, span, .. } = s else {
            if let Stmt::Expr(e) = s {
                self.expr(e, sh);
            }
            return;
        };
        let sp = *span;
        let cell = match &target.kind {
            ExprKind::Name(n) => self.cell(n, sh).map(|k| (k, true)),
            _ => root(target).and_then(|n| self.cell(n, sh)).map(|k| (k, false)),
        };
        let Some((k, whole)) = cell else {
            self.expr(target, sh);
            self.expr(value, sh);
            return;
        };
        if whole && self.updater_on(value, sh) == Some(k) {
            self.args_only(value, sh);
        } else {
            self.expr(value, sh);
        }
        let v = std::mem::replace(value, Expr { id: 0, kind: ExprKind::Hole, span: sp });
        if whole {
            // `n op= v` -> deem__sset(k, deem__sget(k) op v)
            let v = match op.bin() {
                Some(b) => {
                    let old = self.call("deem__sget", k, vec![], sp);
                    self.mk(ExprKind::Binary(b, Box::new(old), Box::new(v)), sp)
                }
                None => v,
            };
            *s = Stmt::Expr(self.call("deem__sset", k, vec![v], sp));
        } else {
            // `n[i] op= v` -> {v0=v t=deem__stake(k) t[i] op= v0 deem__sset(k,t)}
            let (v0, t) = (format!("{}cv{}", GEN_PREFIX, *self.next_id), format!("{}ct{}", GEN_PREFIX, *self.next_id));
            let mut place = target.clone();
            self.place_parts(&mut place, sh);
            Self::set_root(&mut place, &t);
            let v0n = self.mk(ExprKind::Name(v0.clone()), sp);
            let s1 = Stmt::Assign { id: { let i = *self.next_id; *self.next_id += 1; i }, target: v0n, op: AssignOp::Set, ty: None, value: v, span: sp };
            let tn = self.mk(ExprKind::Name(t.clone()), sp);
            let take = self.call("deem__stake", k, vec![], sp);
            let s2 = Stmt::Assign { id: { let i = *self.next_id; *self.next_id += 1; i }, target: tn, op: AssignOp::Set, ty: None, value: take, span: sp };
            let v0r = self.mk(ExprKind::Name(v0), sp);
            let s3 = Stmt::Assign { id: { let i = *self.next_id; *self.next_id += 1; i }, target: place, op: *op, ty: None, value: v0r, span: sp };
            let tr = self.mk(ExprKind::Name(t), sp);
            let s4 = Stmt::Expr(self.call("deem__sset", k, vec![tr], sp));
            let blk = self.mk(ExprKind::Block(vec![s1, s2, s3, s4]), sp);
            *s = Stmt::Expr(blk);
        }
    }

    fn stmts(&mut self, ss: &mut [Stmt], sh: &HashSet<String>) {
        for s in ss.iter_mut() {
            self.stmt(s, sh);
        }
    }
}

/// Route every access of a cell variable through its cell (run after the other rewrites).
pub fn rewrite(items: &mut [Item], cells: &Cells, next_id: &mut ExprId) {
    if cells.ids.is_empty() {
        return;
    }
    let mut rw = Rw { ids: &cells.ids, next_id };
    let none = HashSet::new();
    for it in items.iter_mut() {
        match it {
            Item::Func(f) => {
                let sh = cells.locals.get(&f.name).cloned().unwrap_or_default();
                rw.expr(&mut f.body, &sh);
            }
            Item::Stmt(s) => rw.stmt(s, &none),
            _ => {}
        }
    }
}
