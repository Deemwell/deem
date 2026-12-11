//! Normalisation of forms that have exactly one sensible meaning but would
//! otherwise be silent no-ops. Runs once after parsing, before type checking.
//!
//! * `push(xs,v)` / `xs.push(v)` / `sort(xs)` … used as a statement (result
//!   discarded) on an assignable place means "update the place":
//!   `xs=push(xs,v)`. Without this the call would compute a new array and
//!   throw it away — measured as a frequent, silent bug in LLM-written code.
//! * a loop whose value is used (assigned, a function's result) collects the
//!   value of its body's last expression: `t=@i:0..<n{i*i}` ≡ `t=0..<n|:_*_`.
//!   Written this way by both Qwen-7B and GPT-4o in Benchmark C.

use crate::ast::*;
use std::collections::HashSet;

/// Calls whose result is not a value worth collecting.
const NO_VALUE: &[&str] = &["print", "write", "append", "seed", "fail", "assert"];

/// Builtins that return an updated copy of their first argument.
const UPDATERS: &[&str] = &["push", "pop", "sort", "sortby", "rev", "del"];

/// Functions may read top-level variables that the program changes (`g=.. f(i)=g[i] .. g=..`):
/// such variables are passed to them as extra arguments at every call (also through
/// functions that call them), so a function sees the value current at the call.
fn pass_mutable_globals(items: &mut [Item], next_id: &mut ExprId, cells: &HashSet<String>) {
    use std::collections::HashMap;
    // top-level names assigned more than once, or inside a top-level loop/block
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut nested = HashSet::new();
    // `f[i]=..` / `f.push(..)` change `f` too (at the top level or inside a top-level loop)
    fn changed_roots(e: &Expr, out: &mut HashSet<String>) {
        if let ExprKind::Block(ss) = &e.kind {
            for st in ss {
                if let Stmt::Assign { target, .. } = st {
                    if !matches!(target.kind, ExprKind::Name(_)) {
                        let mut r = target;
                        while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &r.kind {
                            r = a;
                        }
                        if let ExprKind::Name(n) = &r.kind {
                            out.insert(n.clone());
                        }
                    }
                }
            }
        }
        if let ExprKind::Call { callee, args, .. } = &e.kind {
            let n = match &callee.kind {
                ExprKind::Name(u) if UPDATERS.contains(&u.as_str()) => args.first().and_then(|a| if let ExprKind::Name(n) = &a.kind { Some(n) } else { None }),
                ExprKind::Field(b, u) if UPDATERS.contains(&u.as_str()) => if let ExprKind::Name(n) = &b.kind { Some(n) } else { None },
                _ => None,
            };
            if let Some(n) = n {
                out.insert(n.clone());
            }
        }
        for c in e.children() {
            changed_roots(c, out);
        }
    }
    for it in items.iter() {
        match it {
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                match &target.kind {
                    ExprKind::Name(n) => *count.entry(n.clone()).or_default() += 1,
                    _ => {
                        let mut r = target;
                        while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &r.kind {
                            r = a;
                        }
                        if let ExprKind::Name(n) = &r.kind {
                            nested.insert(n.clone());
                        }
                    }
                }
                bound_names(value, &mut nested);
                changed_roots(value, &mut nested);
            }
            Item::Stmt(Stmt::Expr(e)) => {
                bound_names(e, &mut nested);
                changed_roots(e, &mut nested);
            }
            _ => {}
        }
    }
    let top: HashSet<String> = count.keys().cloned().collect();
    let mutable: HashSet<String> = top.iter().filter(|n| (count[*n] > 1 || nested.contains(*n)) && !cells.contains(*n)).cloned().collect();
    if mutable.is_empty() {
        return;
    }
    let funcs: Vec<String> = items.iter().filter_map(|i| if let Item::Func(f) = i { Some(f.name.clone()) } else { None }).collect();
    let fset: HashSet<String> = funcs.iter().cloned().collect();
    // direct needs and call graph
    let mut needs: HashMap<String, std::collections::BTreeSet<String>> = HashMap::new();
    let mut calls: HashMap<String, HashSet<String>> = HashMap::new();
    let mut locals: HashMap<String, HashSet<String>> = HashMap::new();
    for it in items.iter() {
        if let Item::Func(f) = it {
            let mut used = HashSet::new();
            names_in(&f.body, &mut used);
            let mut local: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
            bound_names(&f.body, &mut local);
            needs.insert(f.name.clone(), used.iter().filter(|n| mutable.contains(*n) && !local.contains(*n)).cloned().collect());
            // a local variable named like a function is not a call of it
            calls.insert(f.name.clone(), used.iter().filter(|n| fset.contains(*n) && !local.contains(*n)).cloned().collect());
            locals.insert(f.name.clone(), local);
        }
    }
    loop {
        let mut changed = false;
        for f in &funcs {
            let mut add = Vec::new();
            for g in &calls[f] {
                for x in &needs[g] {
                    if !needs[f].contains(x) {
                        add.push(x.clone());
                    }
                }
            }
            if !add.is_empty() {
                changed = true;
                needs.get_mut(f).unwrap().extend(add);
            }
        }
        if !changed {
            break;
        }
    }
    if needs.values().all(|v| v.is_empty()) {
        return;
    }
    // Inside functions the value travels in a hidden parameter with its own name, so a local
    // variable of the same name in a calling function cannot shadow it.
    fn hidden(x: &str) -> String {
        format!("{}g_{}", GEN_PREFIX, x)
    }
    // `local`: names the enclosing function defines (a parameter `f` is not the function `f`);
    // `inside`: the call is in a function (pass the hidden parameter) or at the top level (the variable)
    fn add_args(e: &mut Expr, needs: &HashMap<String, std::collections::BTreeSet<String>>, next_id: &mut ExprId, local: &HashSet<String>, inside: bool) {
        if let ExprKind::Call { callee, args, .. } = &mut e.kind {
            if let ExprKind::Name(n) = &callee.kind {
                if let Some(xs) = needs.get(n).filter(|_| !local.contains(n)) {
                    for x in xs {
                        let id = *next_id;
                        *next_id += 1;
                        let name = if inside { hidden(x) } else { x.clone() };
                        args.push(Expr { id, kind: ExprKind::Name(name), span: callee.span });
                    }
                }
            }
        }
        e.children_mut(&mut |c| match c {
            Child::E(x) => add_args(x, needs, next_id, local, inside),
            Child::Stmts(ss) => {
                for s in ss.iter_mut() {
                    match s {
                        Stmt::Expr(x) => add_args(x, needs, next_id, local, inside),
                        Stmt::Assign { target, value, .. } => {
                            add_args(target, needs, next_id, local, inside);
                            add_args(value, needs, next_id, local, inside);
                        }
                    }
                }
            }
        });
    }
    // reads of a global the function uses itself go to its hidden parameter
    fn rename(e: &mut Expr, from: &str, to: &str) {
        match &mut e.kind {
            ExprKind::Name(n) if n == from => *n = to.to_string(),
            _ => e.children_mut(&mut |c| match c {
                Child::E(x) => rename(x, from, to),
                Child::Stmts(ss) => {
                    for s in ss.iter_mut() {
                        match s {
                            Stmt::Expr(x) => rename(x, from, to),
                            Stmt::Assign { target, value, .. } => {
                                rename(target, from, to);
                                rename(value, from, to);
                            }
                        }
                    }
                }
            }),
        }
    }
    for it in items.iter_mut() {
        match it {
            Item::Func(f) => {
                let local = &locals[&f.name];
                for x in &needs[&f.name] {
                    f.params.push(Param { name: hidden(x), ty: None, span: f.span });
                    // only a name the function does not define itself is the global
                    if !local.contains(x) {
                        rename(&mut f.body, x, &hidden(x));
                    }
                }
                add_args(&mut f.body, &needs, next_id, local, true);
            }
            Item::Stmt(Stmt::Expr(e)) => add_args(e, &needs, next_id, &HashSet::new(), false),
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                add_args(target, &needs, next_id, &HashSet::new(), false);
                add_args(value, &needs, next_id, &HashSet::new(), false);
            }
            _ => {}
        }
    }
}

fn names_in(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Name(n) = &e.kind {
        out.insert(n.clone());
    }
    for c in e.children() {
        names_in(c, out);
    }
}

pub fn normalize(items: &mut Vec<Item>, next_id: &mut ExprId) {
    let cells = crate::state::find(items);
    pass_mutable_globals(items, next_id, &cells.ids.keys().cloned().collect());
    let user: HashSet<String> = items.iter().filter_map(|i| if let Item::Func(f) = i { Some(f.name.clone()) } else { None }).collect();
    // a program ending in a reordering updater (`ws|rev`, `sort(xs)`, `xs.sortby(..)`) prints the result
    if let Some(i) = items.iter().rposition(|it| matches!(it, Item::Stmt(_))) {
        if let Item::Stmt(Stmt::Expr(e)) = &items[i] {
            let place = match &e.kind {
                ExprKind::Call { callee, args, .. } => match &callee.kind {
                    ExprKind::Name(n) if matches!(n.as_str(), "sort" | "sortby" | "rev") && !user.contains(n) => args.first(),
                    ExprKind::Field(b, n) if matches!(n.as_str(), "sort" | "sortby" | "rev") && !user.contains(n) => Some(&**b),
                    _ => None,
                },
                _ => None,
            };
            if let Some(p) = place.filter(|p| matches!(p.kind, ExprKind::Name(_))) {
                let v = Expr { id: *next_id, kind: p.kind.clone(), span: e.span };
                *next_id += 1;
                items.insert(i + 1, Item::Stmt(Stmt::Expr(v)));
            }
        }
    }
    let mut bound = HashSet::new();
    for it in items.iter() {
        match it {
            Item::Func(f) => {
                bound.extend(f.params.iter().map(|p| p.name.clone()));
                bound_names(&f.body, &mut bound);
            }
            Item::Stmt(Stmt::Expr(e)) => bound_names(e, &mut bound),
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                if let ExprKind::Name(n) = &target.kind {
                    bound.insert(n.clone());
                }
                bound_names(value, &mut bound);
            }
            _ => {}
        }
    }
    let mut maps = HashSet::new();
    for it in items.iter() {
        match it {
            Item::Func(f) => map_vars(&f.body, &mut maps),
            Item::Stmt(Stmt::Assign { target, value, .. }) => {
                if let (ExprKind::Name(n), ExprKind::Map(_)) = (&target.kind, &value.kind) {
                    maps.insert(n.clone());
                }
                map_vars(value, &mut maps);
            }
            Item::Stmt(Stmt::Expr(e)) => map_vars(e, &mut maps),
            _ => {}
        }
    }
    let mut cx = Cx { user, bound, maps, next_id, fname: None, tail: false };
    for it in items.iter_mut() {
        match it {
            Item::Func(f) => {
                cx.fname = Some(f.name.clone());
                cx.expr(&mut f.body);
                cx.tail = true;
                cx.collect(&mut f.body);
                cx.tail = false;
                cx.fname = None;
            }
            Item::Stmt(s) => cx.stmt(s, false),
            _ => {}
        }
    }
    crate::state::rewrite(items, &cells, next_id);
}

/// Functions taking a function argument, and one-argument builtins that may be passed by name.
const HOFS: &[&str] = &["map", "filter", "sortby", "any", "all"];
const UNARY: &[&str] = &[
    "str", "int", "float", "bool", "len", "abs", "sqrt", "floor", "ceil", "round", "sum", "prod", "sort", "rev", "chars", "trim", "upper", "lower", "ord", "chr", "isalpha", "isdigit", "isspace", "isupper",
    "islower", "keys", "vals", "tojson", "json", "print",
];

/// Names that are variables somewhere in the program (assigned, parameters, loop variables).
pub(crate) fn bound_names(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Lambda(ps, _) => out.extend(ps.iter().map(|p| p.name.clone())),
        ExprKind::For { idx, var, .. } => {
            out.insert(var.clone());
            out.extend(idx.clone());
        }
        ExprKind::Block(ss) => {
            for st in ss {
                if let Stmt::Assign { target, .. } = st {
                    if let ExprKind::Name(n) = &target.kind {
                        out.insert(n.clone());
                    }
                }
            }
        }
        _ => {}
    }
    for c in e.children() {
        bound_names(c, out);
    }
}

/// `_` used outside nested `|:`/`|?` bodies and lambdas.
fn has_hole(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Hole => true,
        ExprKind::Lambda(..) => false,
        ExprKind::MapPipe(xs, _) | ExprKind::FilterPipe(xs, _) => has_hole(xs),
        _ => e.children().into_iter().any(has_hole),
    }
}

fn hole_to_name(e: &mut Expr, name: &str) {
    match &mut e.kind {
        ExprKind::Hole => e.kind = ExprKind::Name(name.to_string()),
        ExprKind::Lambda(..) => {}
        ExprKind::MapPipe(xs, _) | ExprKind::FilterPipe(xs, _) => hole_to_name(xs, name),
        _ => e.children_mut(&mut |c| {
            if let Child::E(x) = c {
                hole_to_name(x, name)
            }
        }),
    }
}

/// Variables assigned a map literal (`c=[:]`) somewhere in the program.
fn map_vars(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Block(ss) = &e.kind {
        for st in ss {
            if let Stmt::Assign { target, value, .. } = st {
                if let (ExprKind::Name(n), ExprKind::Map(_)) = (&target.kind, &value.kind) {
                    out.insert(n.clone());
                }
            }
        }
    }
    for c in e.children() {
        map_vars(c, out);
    }
}

struct Cx<'a> {
    user: HashSet<String>,
    bound: HashSet<String>,
    maps: HashSet<String>,
    next_id: &'a mut ExprId,
    /// the function being normalized: a loop whose value is a call of it is a statement (recursion)
    fname: Option<String>,
    /// collecting the tail of that function's body
    tail: bool,
}

/// `xs.pop()` with a variable (the method form; `pop(xs)` is the array without its last element).
fn pop_place(e: &Expr) -> Option<&Expr> {
    let ExprKind::Call { callee, args, .. } = &e.kind else { return None };
    let p = match &callee.kind {
        ExprKind::Field(b, n) if n == "pop" && args.is_empty() => &**b,
        _ => return None,
    };
    matches!(p.kind, ExprKind::Name(_)).then_some(p)
}

fn is_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) => true,
        ExprKind::Index(a, _) | ExprKind::Field(a, _) => is_place(a),
        _ => false,
    }
}

impl Cx<'_> {
    fn fresh(&mut self) -> ExprId {
        let i = *self.next_id;
        *self.next_id += 1;
        i
    }

    /// `f(place,..)` with `f` an updater → `place=f(place,..)`.
    fn updater_assign(&mut self, e: &Expr) -> Option<Stmt> {
        let ExprKind::Call { callee, args, .. } = &e.kind else { return None };
        // `f(place,..)` or method form `place.f(..)`
        let (n, place) = match &callee.kind {
            ExprKind::Name(n) => (n, args.first()?),
            ExprKind::Field(base, n) => (n, &**base),
            _ => return None,
        };
        if !UPDATERS.contains(&n.as_str()) || self.user.contains(n) || !is_place(place) {
            return None;
        }
        let target = place.clone();
        Some(Stmt::Assign { id: self.fresh(), target, op: AssignOp::Set, ty: None, value: e.clone(), span: e.span })
    }

    /// Rewrite an expression that sits in statement position (its value is unused).
    fn stmt_expr(&mut self, e: &mut Expr) {
        if let Some(s) = self.updater_assign(e) {
            *e = Expr { id: self.fresh(), kind: ExprKind::Block(vec![s]), span: e.span };
            if let ExprKind::Block(ss) = &mut e.kind {
                if let Some(Stmt::Assign { target, value, .. }) = ss.first_mut() {
                    let t = target.clone();
                    self.assigned(&t, value);
                }
            }
            return;
        }
        match &mut e.kind {
            // `c?push(xs,v)` / `c?{..}:sort(xs)` — branches of a statement-level conditional
            ExprKind::Cond(c, a, b) => {
                self.expr(c);
                self.stmt_expr(a);
                if let Some(b) = b {
                    self.stmt_expr(b);
                }
            }
            ExprKind::Block(ss) => self.stmts(ss, false),
            _ => self.expr(e),
        }
    }

    fn stmt(&mut self, s: &mut Stmt, value: bool) {
        // `c[k]+=1` on a key that is not there yet starts from 0 (1 for `*=`): `c[k]=(c[k]??0)+1`
        if let Stmt::Assign { target, op, value: v, .. } = s {
            // `xs+=[v]` appends one element: `xs=push(xs,v)` (in place, no temporary array)
            if *op == AssignOp::Add && matches!(&v.kind, ExprKind::Array(xs) if xs.len() == 1) && !self.user.contains("push") {
                let sp = target.span;
                let on_map = matches!(&target.kind, ExprKind::Index(b, _) if matches!(&b.kind, ExprKind::Name(n) if self.maps.contains(n)));
                let ExprKind::Array(mut xs) = std::mem::replace(&mut v.kind, ExprKind::Hole) else { unreachable!() };
                let elem = xs.pop().unwrap();
                let base = if on_map {
                    let empty = self.mk(ExprKind::Array(vec![]), sp);
                    self.mk(ExprKind::Fallback(Box::new(target.clone()), Box::new(empty)), sp)
                } else {
                    target.clone()
                };
                let callee = self.mk(ExprKind::Name("push".into()), sp);
                *v = self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![base, elem], piped: false }, sp);
                *op = AssignOp::Set;
            }
            let on_map = matches!(&target.kind, ExprKind::Index(b, _) if matches!(&b.kind, ExprKind::Name(n) if self.maps.contains(n)));
            if on_map && *op != AssignOp::Set {
                if let Some(b) = op.bin() {
                    let sp = target.span;
                    // the starting value has the kind of the added value: [] for arrays, "" for text, 0 (1 for `*=`) otherwise
                    let unit = match &v.kind {
                        ExprKind::Array(_) => self.mk(ExprKind::Array(vec![]), sp),
                        ExprKind::Str(_) => self.mk(ExprKind::Str(vec![]), sp),
                        _ => self.mk(ExprKind::Int(if *op == AssignOp::Mul { 1 } else { 0 }), sp),
                    };
                    let old = self.mk(ExprKind::Fallback(Box::new(target.clone()), Box::new(unit)), sp);
                    let rhs = std::mem::replace(v, Expr { id: 0, kind: ExprKind::Hole, span: sp });
                    *v = self.mk(ExprKind::Binary(b, Box::new(old), Box::new(rhs)), sp);
                    *op = AssignOp::Set;
                }
            }
        }
        match s {
            Stmt::Expr(e) if value => {
                self.expr(e);
                let t = std::mem::replace(&mut self.tail, true);
                self.collect(e);
                self.tail = t;
            }
            Stmt::Expr(e) => {
                if let Some(a) = self.updater_assign(e) {
                    *s = a;
                    if let Stmt::Assign { target, value, .. } = s {
                        let t = target.clone();
                        self.assigned(&t, value); // the arguments of the call are ordinary expressions
                    }
                } else {
                    self.stmt_expr(e);
                }
            }
            Stmt::Assign { target, value, .. } => {
                self.expr(target);
                self.assigned(target, value);
                self.collect(value);
            }
        }
    }

    fn mk(&mut self, kind: ExprKind, span: crate::diag::Span) -> Expr {
        Expr { id: self.fresh(), kind, span }
    }

    /// A loop in value position → `{acc=[] @..{.. acc=push(acc,last)} acc}`.
    /// Only when the body ends in a plain value (not an assignment, `print`, `c?x`, …).
    /// `@v:g[u]{!seen[v]?d(v)}` inside d: a recursive call is done for its effect, not collected.
    fn recursive_loop(&self, e: &Expr) -> bool {
        if !self.tail {
            return false;
        }
        let body = match &e.kind {
            ExprKind::For { body, .. } | ExprKind::While(_, body) => body,
            _ => return false,
        };
        let last = match &body.kind {
            ExprKind::Block(ss) => match ss.last() {
                Some(Stmt::Expr(x)) => x,
                _ => return false,
            },
            _ => &**body,
        };
        let inner = match &last.kind {
            ExprKind::Cond(_, a, None) => &**a,
            _ => last,
        };
        matches!(&inner.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if Some(n) == self.fname.as_ref()))
    }

    fn collect(&mut self, e: &mut Expr) {
        if let ExprKind::Block(ss) = &mut e.kind {
            if let Some(Stmt::Expr(last)) = ss.last_mut() {
                return self.collect(last);
            }
            return;
        }
        if self.recursive_loop(e) {
            return;
        }
        if self.collect_as_pipe(e) {
            return;
        }
        let body = match &mut e.kind {
            ExprKind::For { body, .. } | ExprKind::While(_, body) => body,
            _ => return,
        };
        let ExprKind::Block(ss) = &mut body.kind else { return };
        // a loop ending in a loop: the inner one collects too (`@j:..{@i:..{m[i][j]}}`)
        if let Some(Stmt::Expr(inner)) = ss.last_mut() {
            if matches!(inner.kind, ExprKind::For { .. } | ExprKind::While(..)) {
                self.collect(inner);
            }
        }
        let Some(Stmt::Expr(last)) = ss.last() else { return };
        // `c?v` / `c?v:[]` as the collected value: collect v only when c holds
        let conditional = cond_skip(last).is_some();
        let is_value = conditional || match &last.kind {
            // a block ending in a value (e.g. a comprehension `[e @x:xs]`, `a[i++]`) is a value
            ExprKind::Block(bs) => matches!(bs.last(), Some(Stmt::Expr(x)) if matches!(&x.kind, ExprKind::Name(n) if n.starts_with(GEN_PREFIX))),
            ExprKind::Cond(_, _, None) | ExprKind::For { .. } | ExprKind::While(..) | ExprKind::Break | ExprKind::Continue | ExprKind::Return(_) => false,
            ExprKind::Call { callee, .. } => !matches!(&callee.kind, ExprKind::Name(n) if NO_VALUE.contains(&n.as_str()) || UPDATERS.contains(&n.as_str())),
            _ => true,
        };
        if !is_value {
            return;
        }
        let sp = e.span;
        let acc = format!("{}acc{}", GEN_PREFIX, self.fresh());
        let Some(Stmt::Expr(last)) = ss.pop() else { unreachable!() };
        let (a1, a2, a3, a4) = (self.mk(ExprKind::Name(acc.clone()), sp), self.mk(ExprKind::Name(acc.clone()), sp), self.mk(ExprKind::Name(acc.clone()), sp), self.mk(ExprKind::Name(acc.clone()), sp));
        let push = self.mk(ExprKind::Name("push".into()), sp);
        let (cond, last) = match cond_skip(&last) {
            Some(_) => match last.kind {
                ExprKind::Cond(c, a, _) => (Some(*c), *a),
                _ => unreachable!(),
            },
            None => (None, last),
        };
        let call = self.mk(ExprKind::Call { callee: Box::new(push), args: vec![a2, last], piped: false }, sp);
        let assign = Stmt::Assign { id: self.fresh(), target: a1, op: AssignOp::Set, ty: None, value: call, span: sp };
        match cond {
            None => ss.push(assign),
            Some(c) => {
                let blk = self.mk(ExprKind::Block(vec![assign]), sp);
                let k = self.mk(ExprKind::Cond(Box::new(c), Box::new(blk), None), sp);
                ss.push(Stmt::Expr(k));
            }
        }
        let empty = self.mk(ExprKind::Array(vec![]), sp);
        let init = Stmt::Assign { id: self.fresh(), target: a3, op: AssignOp::Set, ty: None, value: empty, span: sp };
        let lp = std::mem::replace(e, Expr { id: 0, kind: ExprKind::Break, span: sp });
        *e = self.mk(ExprKind::Block(vec![init, Stmt::Expr(lp), Stmt::Expr(a4)]), sp);
    }

    /// `@x:xs{e}` / `@x:xs{c?e}` with a single plain expression → `xs|:e` / `xs|?c|:e`
    /// (`x` becomes `_`), so pipeline fusion turns it into one machine-code loop.
    fn collect_as_pipe(&mut self, e: &mut Expr) -> bool {
        let ExprKind::For { idx: None, var, iter, body } = &e.kind else { return false };
        let ExprKind::Block(ss) = &body.kind else { return false };
        let [Stmt::Expr(x)] = ss.as_slice() else { return false };
        let (cond, val) = match cond_skip(x) {
            Some(()) => match &x.kind {
                ExprKind::Cond(c, a, _) => (Some((**c).clone()), (**a).clone()),
                _ => unreachable!(),
            },
            None => (None, x.clone()),
        };
        let simple = |e: &Expr| plain(e) && !matches!(&e.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if NO_VALUE.contains(&n.as_str())));
        if !simple(&val) || !cond.as_ref().map(simple).unwrap_or(true) {
            return false;
        }
        let (var, sp) = (var.clone(), e.span);
        let mut base = (**iter).clone();
        if let Some(mut c) = cond {
            to_hole(&mut c, &var);
            base = self.mk(ExprKind::FilterPipe(Box::new(base), Box::new(c)), sp);
        }
        let mut v = val;
        to_hole(&mut v, &var);
        *e = if matches!(v.kind, ExprKind::Hole) { base } else { self.mk(ExprKind::MapPipe(Box::new(base), Box::new(v)), sp) };
        true
    }

    /// `last_is_value`: the block's last statement is its result (function bodies,
    /// value blocks) and is left alone; loop bodies and statement blocks pass false.
    fn stmts(&mut self, ss: &mut [Stmt], last_is_value: bool) {
        let n = ss.len();
        for (i, s) in ss.iter_mut().enumerate() {
            self.stmt(s, last_is_value && i + 1 == n);
        }
    }

    /// Calls of map/filter/sortby/any/all, as models write them:
    /// * `map(xs,int)` — a one-argument builtin passed by name becomes `\x.int(x)`;
    /// * `map(xs,split(_," "))` — an argument using `_` becomes a lambda of `_`;
    /// * `map(f,xs)` — function first: the arguments are swapped;
    /// * `sortby(xs,\w.[len(w),w])` — a list of keys sorts by the first, then the second, …
    ///   (nested stable sorts, so the keys may have different types).
    fn hof(&mut self, e: &mut Expr) {
        let sp = e.span;
        let ExprKind::Call { callee, args, .. } = &mut e.kind else { return };
        let (name, method) = match &callee.kind {
            ExprKind::Name(n) => (n.clone(), false),
            ExprKind::Field(_, n) => (n.clone(), true),
            _ => return,
        };
        if !HOFS.contains(&name.as_str()) || self.user.contains(&name) || self.bound.contains(&name) {
            return;
        }
        for a in args.iter_mut() {
            let asp = a.span;
            let by_name = matches!(&a.kind, ExprKind::Name(b) if UNARY.contains(&b.as_str()) && !self.bound.contains(b) && !self.user.contains(b));
            let placeholder = !matches!(a.kind, ExprKind::Hole | ExprKind::Lambda(..)) && has_hole(a);
            if !by_name && !placeholder {
                continue;
            }
            let pn = format!("{}p{}", GEN_PREFIX, *self.next_id);
            let body = if by_name {
                let f = std::mem::replace(a, Expr { id: 0, kind: ExprKind::Hole, span: asp });
                let x = self.mk(ExprKind::Name(pn.clone()), asp);
                self.mk(ExprKind::Call { callee: Box::new(f), args: vec![x], piped: false }, asp)
            } else {
                let mut b = std::mem::replace(a, Expr { id: 0, kind: ExprKind::Hole, span: asp });
                hole_to_name(&mut b, &pn);
                b
            };
            *a = self.mk(ExprKind::Lambda(vec![Param { name: pn, ty: None, span: asp }], Box::new(body)), asp);
        }
        if !method && args.len() == 2 && matches!(args[0].kind, ExprKind::Lambda(..)) && !matches!(args[1].kind, ExprKind::Lambda(..)) {
            args.swap(0, 1);
        }
        // several sort keys
        if name == "sortby" {
            let li = if method { 0 } else { 1 };
            let keys = match args.get(li).map(|a| &a.kind) {
                Some(ExprKind::Lambda(ps, body)) => match &body.kind {
                    ExprKind::Array(ks) if ks.len() >= 2 => Some((ps.clone(), ks.clone())),
                    _ => None,
                },
                _ => None,
            };
            if let Some((ps, ks)) = keys {
                let mut coll = if method {
                    match &callee.kind {
                        ExprKind::Field(base, _) => (**base).clone(),
                        _ => unreachable!(),
                    }
                } else {
                    args[0].clone()
                };
                for k in ks.into_iter().rev() {
                    let ksp = k.span;
                    let lam = self.mk(ExprKind::Lambda(ps.clone(), Box::new(k)), ksp);
                    let f = self.mk(ExprKind::Name("sortby".into()), sp);
                    coll = self.mk(ExprKind::Call { callee: Box::new(f), args: vec![coll, lam], piped: false }, sp);
                }
                *e = coll;
            }
        }
    }

    /// `xs|:int`, `xs|?isalpha`, `xs|:f` — a function name as the body means `f(_)`.
    fn pointfree(&mut self, e: &mut Expr) {
        // `xs|:\r.expr` — an explicit one-parameter lambda as the body is `map(xs,\r.expr)`
        let sp0 = e.span;
        let is_map = matches!(e.kind, ExprKind::MapPipe(..));
        if let ExprKind::MapPipe(xs, body) | ExprKind::FilterPipe(xs, body) = &mut e.kind {
            if matches!(&body.kind, ExprKind::Lambda(ps, _) if ps.len() == 1) {
                let xs = std::mem::replace(&mut **xs, Expr { id: 0, kind: ExprKind::Hole, span: sp0 });
                let lam = std::mem::replace(&mut **body, Expr { id: 0, kind: ExprKind::Hole, span: sp0 });
                let f = self.mk(ExprKind::Name(if is_map { "map" } else { "filter" }.into()), sp0);
                *e = self.mk(ExprKind::Call { callee: Box::new(f), args: vec![xs, lam], piped: true }, sp0);
                return;
            }
        }
        let (ExprKind::MapPipe(_, body) | ExprKind::FilterPipe(_, body)) = &mut e.kind else { return };
        let is_fn = matches!(&body.kind, ExprKind::Name(n) if !self.bound.contains(n) && (self.user.contains(n) || UNARY.contains(&n.as_str())));
        if is_fn {
            let sp = body.span;
            let f = std::mem::replace(&mut **body, Expr { id: 0, kind: ExprKind::Hole, span: sp });
            let x = self.mk(ExprKind::Hole, sp);
            **body = self.mk(ExprKind::Call { callee: Box::new(f), args: vec![x], piped: false }, sp);
        }
    }

    /// The value of an assignment; `xs=pop(xs)` keeps the array meaning.
    fn assigned(&mut self, target: &Expr, value: &mut Expr) {
        let same = matches!((pop_place(value).map(|p| &p.kind), &target.kind), (Some(ExprKind::Name(a)), ExprKind::Name(b)) if a == b);
        if same {
            value.children_mut(&mut |c| match c {
                Child::E(x) => self.expr(x),
                Child::Stmts(ss) => self.stmts(ss, true),
            });
        } else {
            self.expr(value);
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        // `xs.pop()` used as a value is the removed last element: `{t=xs[-1] xs=pop(xs) t}`
        if !self.user.contains("pop") {
            if let Some(p) = pop_place(e).cloned() {
                let sp = e.span;
                let t = format!("{}pop{}", GEN_PREFIX, self.fresh());
                let m1 = self.mk(ExprKind::Int(-1), sp);
                let last = self.mk(ExprKind::Index(Box::new(p.clone()), Box::new(m1)), sp);
                let tv = self.mk(ExprKind::Name(t.clone()), sp);
                let s1 = Stmt::Assign { id: self.fresh(), target: tv, op: AssignOp::Set, ty: None, value: last, span: sp };
                let callee = self.mk(ExprKind::Name("pop".into()), sp);
                let call = self.mk(ExprKind::Call { callee: Box::new(callee), args: vec![p.clone()], piped: false }, sp);
                let s2 = Stmt::Assign { id: self.fresh(), target: p, op: AssignOp::Set, ty: None, value: call, span: sp };
                let tv2 = self.mk(ExprKind::Name(t), sp);
                *e = self.mk(ExprKind::Block(vec![s1, s2, Stmt::Expr(tv2)]), sp);
                return;
            }
        }
        // `join(rows,";","")`: rows joined by the first separator, items of a row by the second
        if !self.user.contains("join") {
            let nested = matches!(&e.kind, ExprKind::Call { callee, args, .. } if args.len() == 3 && matches!(&callee.kind, ExprKind::Name(n) if n == "join"));
            if nested {
                let sp = e.span;
                let ExprKind::Call { callee, mut args, piped } = std::mem::replace(&mut e.kind, ExprKind::Hole) else { unreachable!() };
                let inner_sep = args.pop().unwrap();
                let outer_sep = args.pop().unwrap();
                let rows = args.pop().unwrap();
                let hole = self.mk(ExprKind::Hole, sp);
                let jn = self.mk(ExprKind::Name("join".into()), sp);
                let row = self.mk(ExprKind::Call { callee: Box::new(jn), args: vec![hole, inner_sep], piped: false }, sp);
                let mapped = self.mk(ExprKind::MapPipe(Box::new(rows), Box::new(row)), sp);
                e.kind = ExprKind::Call { callee, args: vec![mapped, outer_sep], piped };
            }
        }
        // `a+[v]` is `a` with one more element: `push(a,v)`
        if !self.user.contains("push") {
            let one = matches!(&e.kind, ExprKind::Binary(BinOp::Add, a, b) if matches!(&b.kind, ExprKind::Array(xs) if xs.len() == 1) && !matches!(a.kind, ExprKind::Array(_)));
            if one {
                let sp = e.span;
                let ExprKind::Binary(_, a, b) = std::mem::replace(&mut e.kind, ExprKind::Hole) else { unreachable!() };
                let ExprKind::Array(mut xs) = b.kind else { unreachable!() };
                let callee = self.mk(ExprKind::Name("push".into()), sp);
                e.kind = ExprKind::Call { callee: Box::new(callee), args: vec![*a, xs.pop().unwrap()], piped: false };
            }
        }
        self.hof(e);
        self.pointfree(e);
        match &mut e.kind {
            ExprKind::While(c, body) => {
                if let Some(c) = c {
                    self.expr(c);
                }
                self.stmt_expr(body);
            }
            ExprKind::For { iter, body, .. } => {
                self.expr(iter);
                self.stmt_expr(body);
            }
            // children of an expression are values: a loop there collects (`print(@i:0..n{i*i}|sum)`)
            _ => e.children_mut(&mut |c| match c {
                Child::E(x) => {
                    self.expr(x);
                    self.collect(x);
                }
                Child::Stmts(ss) => self.stmts(ss, true),
            }),
        }
    }
}

/// `c?v` or `c?v:[]` (v not itself `[]`): a value that is only present when c holds.
fn cond_skip(e: &Expr) -> Option<()> {
    let empty = |e: &Expr| matches!(&e.kind, ExprKind::Array(xs) if xs.is_empty());
    match &e.kind {
        ExprKind::Cond(_, a, None) if is_plain_value(a) => Some(()),
        ExprKind::Cond(_, a, Some(b)) if empty(b) && !empty(a) && is_plain_value(a) => Some(()),
        _ => None,
    }
}

fn is_plain_value(e: &Expr) -> bool {
    !matches!(e.kind, ExprKind::Block(_) | ExprKind::For { .. } | ExprKind::While(..) | ExprKind::Break | ExprKind::Continue | ExprKind::Return(_))
}

/// No binding constructs, statements or element placeholders inside: renaming is safe.
pub(crate) fn plain(e: &Expr) -> bool {
    !matches!(
        e.kind,
        ExprKind::MapPipe(..) | ExprKind::FilterPipe(..) | ExprKind::Lambda(..) | ExprKind::For { .. } | ExprKind::While(..) | ExprKind::Block(_) | ExprKind::Hole | ExprKind::Return(_) | ExprKind::Break | ExprKind::Continue
    ) && e.children().into_iter().all(plain)
}

pub(crate) fn to_hole(e: &mut Expr, var: &str) {
    if matches!(&e.kind, ExprKind::Name(n) if n == var) {
        e.kind = ExprKind::Hole;
        return;
    }
    e.children_mut(&mut |c| match c {
        Child::E(x) => to_hole(x, var),
        Child::Stmts(_) => {}
    });
}
