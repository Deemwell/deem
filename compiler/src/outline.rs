//! Top-level loops become functions ("kernels") so that they can be compiled to machine
//! code even though `main` itself cannot (it reads input, prints strings, assigns
//! constants). Models write `n=int(input()) s=0 @i:0..<n{..} print(s)` at the top level;
//! without this the loop would run in the interpreter.
//!
//!   s=0 @i:0..<n{s+=i*i%7}          =>   deem__kN(n,s)={@i:0..<n{s+=i*i%7} s}
//!                                        s=0 s=deem__kN(n,s)
//!
//! Variables assigned before the loop and used in it become parameters; those the loop
//! assigns are returned (one value, or an array of several). The transformation is
//! speculative: `to_ir` falls back to the original program if the outlined one does not
//! type-check (e.g. results of different types).

use crate::ast::*;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Default)]
struct Scan {
    used: BTreeSet<String>,
    assigned: BTreeSet<String>,
    unsafe_: bool,
}

fn root(e: &Expr) -> Option<&String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index(a, _) | ExprKind::Field(a, _) => root(a),
        _ => None,
    }
}

fn scan(e: &Expr, s: &mut Scan) {
    match &e.kind {
        ExprKind::Name(n) => {
            s.used.insert(n.clone());
        }
        // a top-level `^` ends the program; inside a function it would only leave the kernel
        ExprKind::Return(_) | ExprKind::TypedHole(_) => s.unsafe_ = true,
        ExprKind::Block(ss) => {
            for st in ss {
                if let Stmt::Assign { target, .. } = st {
                    if let Some(n) = root(target) {
                        s.assigned.insert(n.clone());
                    }
                }
            }
        }
        _ => {}
    }
    for c in e.children() {
        scan(c, s);
    }
}

/// Occurrences of every name: reads, and bindings (assignment roots, loop variables).
#[derive(Default, Clone)]
struct Counts {
    uses: HashMap<String, usize>,
    binds: HashMap<String, usize>,
}

fn count(e: &Expr, c: &mut Counts) {
    match &e.kind {
        ExprKind::Name(n) => *c.uses.entry(n.clone()).or_default() += 1,
        ExprKind::For { idx, var, .. } => {
            *c.binds.entry(var.clone()).or_default() += 1;
            if let Some(i) = idx {
                *c.binds.entry(i.clone()).or_default() += 1;
            }
        }
        ExprKind::Block(ss) => {
            for st in ss {
                if let Stmt::Assign { target, .. } = st {
                    if let Some(n) = root(target) {
                        *c.binds.entry(n.clone()).or_default() += 1;
                    }
                }
            }
        }
        _ => {}
    }
    for x in e.children() {
        count(x, c);
    }
}

const PH: ExprId = ExprId::MAX; // placeholder id, replaced by `renumber`

fn mk(kind: ExprKind, span: crate::diag::Span) -> Expr {
    Expr { id: PH, kind, span }
}

struct Outliner<'a> {
    kernels: Vec<Item>,
    /// loops (by ordinal) that must stay in place: their kernel would return a record
    skip: &'a HashSet<usize>,
    next: usize,
    /// loops inside loops become kernels too
    nested: bool,
    /// whole top-level code and all functions
    all: Counts,
}

impl Outliner<'_> {
    /// The kernel of loop `e` (already holding its rewritten body) and the statements that
    /// replace the loop. `params`: outside variables it touches; `outs`: those it changes
    /// and the rest of the program reads.
    fn kernel(&mut self, ord: usize, e: Expr, params: Vec<String>, outs: Vec<String>) -> Vec<Stmt> {
        let sp = e.span;
        let fname = format!("{}k{}", GEN_PREFIX, ord);
        let mut body = vec![Stmt::Expr(e)];
        match outs.len() {
            0 => {}
            1 => body.push(Stmt::Expr(mk(ExprKind::Name(outs[0].clone()), sp))),
            _ => {
                let xs = outs.iter().map(|o| mk(ExprKind::Name(o.clone()), sp)).collect();
                body.push(Stmt::Expr(mk(ExprKind::Array(xs), sp)));
            }
        }
        let body = mk(ExprKind::Block(body), sp);
        self.kernels.push(Item::Func(FuncDef { name: fname.clone(), params: params.iter().map(|p| Param { name: p.clone(), ty: None, span: sp }).collect(), ret: None, body, span: sp }));
        let callee = mk(ExprKind::Name(fname), sp);
        let args = params.iter().map(|p| mk(ExprKind::Name(p.clone()), sp)).collect();
        let call = mk(ExprKind::Call { callee: Box::new(callee), args, piped: false }, sp);
        let assign = |target: Expr, value: Expr| Stmt::Assign { id: PH, target, op: AssignOp::Set, ty: None, value, span: sp };
        match outs.len() {
            0 => vec![Stmt::Expr(call)],
            1 => vec![assign(mk(ExprKind::Name(outs[0].clone()), sp), call)],
            _ => {
                let tmp = format!("{}r{}", GEN_PREFIX, ord);
                let mut v = vec![assign(mk(ExprKind::Name(tmp.clone()), sp), call)];
                for (i, o) in outs.iter().enumerate() {
                    let base = mk(ExprKind::Name(tmp.clone()), sp);
                    let idx = mk(ExprKind::Int(i as i64), sp);
                    v.push(assign(mk(ExprKind::Name(o.clone()), sp), mk(ExprKind::Index(Box::new(base), Box::new(idx)), sp)));
                }
                v
            }
        }
    }

    /// Loops in statement position inside `e` (a loop body, at any block depth) become kernels.
    fn inner(&mut self, e: &mut Expr) {
        if !self.nested {
            return;
        }
        match &mut e.kind {
            ExprKind::Lambda(..) => {}
            ExprKind::Block(ss) => {
                let old = std::mem::take(ss);
                for mut st in old {
                    let is_loop = matches!(&st, Stmt::Expr(x) if matches!(x.kind, ExprKind::For { .. } | ExprKind::While(..)));
                    if is_loop {
                        let Stmt::Expr(x) = st else { unreachable!() };
                        ss.extend(self.nested_loop(x));
                    } else {
                        match &mut st {
                            Stmt::Expr(x) => self.inner(x),
                            Stmt::Assign { value, .. } => self.inner(value),
                        }
                        ss.push(st);
                    }
                }
            }
            ExprKind::Cond(_, a, b) => {
                self.inner(a);
                if let Some(b) = b {
                    self.inner(b);
                }
            }
            _ => {}
        }
    }

    fn loop_body(e: &mut Expr) -> &mut Expr {
        match &mut e.kind {
            ExprKind::For { body, .. } | ExprKind::While(_, body) => body,
            _ => unreachable!(),
        }
    }

    /// A loop inside another loop.
    fn nested_loop(&mut self, mut e: Expr) -> Vec<Stmt> {
        let ord = self.next;
        self.next += 1;
        let mut s = Scan::default();
        scan(&e, &mut s);
        let mut own = Counts::default();
        count(&e, &mut own);
        self.inner(Self::loop_body(&mut e));
        if s.unsafe_ || self.skip.contains(&ord) || has_jump_out(&e) {
            return vec![Stmt::Expr(e)];
        }
        // the loop's own variables are rebound by it
        let mine: BTreeSet<String> = match &e.kind {
            ExprKind::For { idx, var, .. } => idx.iter().cloned().chain([var.clone()]).collect(),
            _ => BTreeSet::new(),
        };
        let n_of = |m: &HashMap<String, usize>, k: &str| m.get(k).copied().unwrap_or(0);
        // bound outside the loop: an outside variable
        let outside = |n: &String| !mine.contains(n) && n_of(&self.all.binds, n) > n_of(&own.binds, n);
        let params: Vec<String> = s.used.union(&s.assigned).filter(|n| outside(n)).cloned().collect();
        let outs: Vec<String> = s.assigned.iter().filter(|n| outside(n) && n_of(&self.all.uses, n) > n_of(&own.uses, n)).cloned().collect();
        self.kernel(ord, e, params, outs)
    }
}

/// `@^` / `@>` that would leave the loop being outlined cannot occur (they bind to the
/// innermost loop), but a loop used as a value must stay: its kernel would not collect.
fn has_jump_out(_e: &Expr) -> bool {
    false
}

/// `skip`: ordinals of loops to leave in place. `nested`: also outline loops inside loops.
pub fn outline_main_loops(prog: &Program, skip: &HashSet<usize>, nested: bool) -> Option<Program> {
    let mut top: BTreeSet<String> = BTreeSet::new();
    let mut items: Vec<Item> = Vec::new();
    // names read by the rest of the program after each item (functions count for every item)
    let mut later: Vec<BTreeSet<String>> = vec![BTreeSet::new(); prog.items.len() + 1];
    let mut in_funcs = Scan::default();
    let mut all = Counts::default();
    for it in &prog.items {
        match it {
            Item::Func(f) => {
                scan(&f.body, &mut in_funcs);
                // reads inside functions keep a variable alive; their bindings are their own
                let mut c = Counts::default();
                count(&f.body, &mut c);
                for (k, v) in c.uses {
                    *all.uses.entry(k).or_default() += v;
                }
            }
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                if let Some(n) = root(target) {
                    *all.binds.entry(n.clone()).or_default() += 1;
                }
                count(target, &mut all);
                count(value, &mut all);
            }
            Item::Stmt(Stmt::Expr(e)) => count(e, &mut all),
            _ => {}
        }
    }
    for (i, it) in prog.items.iter().enumerate().rev() {
        let mut s = Scan::default();
        match it {
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                scan(target, &mut s);
                scan(value, &mut s);
            }
            Item::Stmt(Stmt::Expr(e)) => scan(e, &mut s),
            _ => {}
        }
        later[i] = later[i + 1].union(&s.used).cloned().collect();
    }
    let mut o = Outliner { kernels: vec![], skip, next: 0, nested, all };
    for (idx, it) in prog.items.iter().enumerate() {
        match it {
            Item::Stmt(Stmt::Assign { target, .. }) => {
                if let ExprKind::Name(n) = &target.kind {
                    top.insert(n.clone());
                }
                items.push(it.clone());
            }
            Item::Stmt(Stmt::Expr(e)) if matches!(e.kind, ExprKind::For { .. } | ExprKind::While(..)) => {
                let ord = o.next;
                o.next += 1;
                let mut s = Scan::default();
                scan(e, &mut s);
                let mut e2 = e.clone();
                o.inner(Outliner::loop_body(&mut e2));
                if s.unsafe_ || skip.contains(&ord) {
                    items.push(Item::Stmt(Stmt::Expr(e2)));
                    continue;
                }
                // only what the rest of the program reads is returned (a dead loop counter would
                // turn the result into a record of different types, which is not machine code)
                let outs: Vec<String> = s.assigned.intersection(&top).filter(|n| later[idx + 1].contains(*n) || in_funcs.used.contains(*n)).cloned().collect();
                let params: Vec<String> = s.used.union(&s.assigned).filter(|n| top.contains(*n)).cloned().collect();
                items.extend(o.kernel(ord, e2, params, outs).into_iter().map(Item::Stmt));
            }
            _ => items.push(it.clone()),
        }
    }
    if o.kernels.is_empty() {
        return None;
    }
    items.extend(o.kernels);
    let mut p = Program { items, next_id: prog.next_id };
    renumber(&mut p);
    Some(p)
}

/// Give every expression created with a placeholder id a fresh unique id.
fn renumber(p: &mut Program) {
    fn fix(e: &mut Expr, next: &mut ExprId) {
        if e.id == ExprId::MAX {
            e.id = *next;
            *next += 1;
        }
        e.children_mut(&mut |c| match c {
            Child::E(x) => fix(x, next),
            Child::Stmts(ss) => {
                for s in ss.iter_mut() {
                    match s {
                        Stmt::Expr(x) => fix(x, next),
                        Stmt::Assign { id, target, value, .. } => {
                            if *id == ExprId::MAX {
                                *id = *next;
                                *next += 1;
                            }
                            fix(target, next);
                            fix(value, next);
                        }
                    }
                }
            }
        });
    }
    let mut next = p.next_id;
    for it in p.items.iter_mut() {
        match it {
            Item::Func(f) => fix(&mut f.body, &mut next),
            Item::Stmt(Stmt::Expr(e)) => fix(e, &mut next),
            Item::Stmt(Stmt::Assign { id, target, value, .. }) => {
                if *id == ExprId::MAX {
                    *id = next;
                    next += 1;
                }
                fix(target, &mut next);
                fix(value, &mut next);
            }
            _ => {}
        }
    }
    p.next_id = next;
}
